//! Calls to the exchange's contracts, which the node and the wallet share. The
//! contracts are in contracts/exchange.

use crate::account::{Address, POSITIONS, ROUTER, WYIN};
use crate::crypto::keccak::keccak256;
use crate::u256::U256;

/// Stands for YIN itself where a token's address is expected.
pub const YIN: Address = [0; 20];

/// How long a call may wait for a block, in seconds. After that it fails.
pub const PATIENCE: u64 = 1800;

/// A call with what it sends along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub to: Address,
    pub value: U256,
    pub data: Vec<u8>,
}

/// What the pools know a token by: they hold YIN in its wrapped form.
pub fn in_pools(token: &Address) -> Address {
    if *token == YIN { WYIN } else { *token }
}

/// How a token's own symbol is shown. Anybody can give a token any name, so one
/// that looks like YIN is marked, and so are characters that could look like
/// others.
pub fn symbol(token: &Address, given: &str) -> String {
    let plain = |c: char| if c.is_ascii_graphic() { c } else { '?' };
    let shown: String = given.chars().take(16).map(plain).collect();
    let letters: String = shown.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if *token == WYIN {
        return String::from("WYIN");
    }
    if letters.is_empty() {
        return String::from("unnamed");
    }
    if ["YIN", "WYIN", "Y1N", "YLN", "WY1N", "WYLN"].contains(&letters.to_ascii_uppercase().as_str()) {
        return String::from("not-YIN");
    }
    shown
}

fn number(v: u64) -> U256 {
    U256::from_u64(v)
}

/// The input of a function whose arguments are all single words.
pub fn input(function: &str, words: &[U256]) -> Vec<u8> {
    let mut out = keccak256(function.as_bytes())[..4].to_vec();
    for w in words {
        out.extend_from_slice(&w.to_be());
    }
    out
}

/// Lets a contract take an amount of a token.
pub fn approve(token: &Address, spender: &Address, amount: U256) -> Call {
    let data = input("approve(address,uint256)", &[U256::from_address(spender), amount]);
    Call { to: *token, value: U256::ZERO, data }
}

/// A way through pools: the first token, and then for each pool its fee in
/// millionths and the token that it gives. No fee stands for the symmetrical
/// pool.
pub fn path(first: &Address, steps: &[(u32, Address)]) -> Vec<u8> {
    let mut out = in_pools(first).to_vec();
    for (fee, token) in steps {
        out.extend_from_slice(&fee.to_be_bytes()[1..]);
        out.extend_from_slice(&in_pools(token));
    }
    out
}

/// A part of a swap that goes its own way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// How much of it goes in, or comes out if that is what is given.
    pub amount: U256,
    pub path: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swap {
    /// Whether the amounts are what goes in, and not what comes out.
    pub exact_in: bool,
    pub give: Address,
    pub get: Address,
    pub parts: Vec<Part>,
    /// The least that may come out, or the most that may go in.
    pub limit: U256,
    pub to: Address,
    pub deadline: u64,
}

const SWAP_IN: &str = "swapIn((address,address,(uint256,bytes)[],uint256,address,uint256))";
const SWAP_OUT: &str = "swapOut((address,address,(uint256,bytes)[],uint256,address,uint256))";

impl Swap {
    fn sum(&self) -> U256 {
        self.parts.iter().fold(U256::ZERO, |sum, p| sum.wadd(p.amount))
    }

    /// The most that it can take from its sender.
    pub fn most(&self) -> U256 {
        if self.exact_in { self.sum() } else { self.limit }
    }

    /// The least that it gives.
    pub fn least(&self) -> U256 {
        if self.exact_in { self.limit } else { self.sum() }
    }

    pub fn call(&self) -> Call {
        let mut parts = Vec::new();
        let mut places = Vec::new();
        for p in &self.parts {
            places.push(number((32 * self.parts.len() + parts.len()) as u64));
            for w in [p.amount, number(64), number(p.path.len() as u64)] {
                parts.extend_from_slice(&w.to_be());
            }
            parts.extend_from_slice(&p.path);
            parts.resize(parts.len().next_multiple_of(32), 0);
        }
        let mut data = input(if self.exact_in { SWAP_IN } else { SWAP_OUT }, &[
            number(32),
            U256::from_address(&self.give),
            U256::from_address(&self.get),
            number(6 * 32),
            self.limit,
            U256::from_address(&self.to),
            number(self.deadline),
            number(self.parts.len() as u64),
        ]);
        for p in &places {
            data.extend_from_slice(&p.to_be());
        }
        data.extend_from_slice(&parts);
        let value = if self.give == YIN { self.most() } else { U256::ZERO };
        Call { to: ROUTER, value, data }
    }

    /// Whether some input for the router is a swap.
    pub fn is_one(input: &[u8]) -> bool {
        [SWAP_IN, SWAP_OUT].iter().any(|f| input.get(..4) == Some(&keccak256(f.as_bytes())[..4]))
    }

    /// Reads what `call` writes. None for everything else.
    pub fn read(call: &Call) -> Option<Swap> {
        let selector = |f: &str| call.data.get(..4) == Some(&keccak256(f.as_bytes())[..4]);
        let exact_in = selector(SWAP_IN);
        if call.to != ROUTER || !(exact_in || selector(SWAP_OUT)) {
            return None;
        }
        let data = &call.data[4..];
        let word = |at: usize| data.get(at..at.checked_add(32)?).map(U256::from_be);
        let small = |at: usize| word(at)?.to_u64().filter(|v| *v < 1 << 20).map(|v| v as usize);
        let who = |at: usize| word(at).filter(|w| w.bits() <= 160).map(|w| w.to_address());
        let mut parts = Vec::new();
        let list = 7 * 32;
        for i in 0..small(list)?.min(64) {
            let at = list + 32 + small(list + 32 + 32 * i)?;
            let len = small(at + 64)?;
            parts.push(Part { amount: word(at)?, path: data.get(at + 96..at + 96 + len)?.to_vec() });
        }
        let (give, get) = (who(32)?, who(64)?);
        let (limit, to, deadline) = (word(4 * 32)?, who(5 * 32)?, word(6 * 32)?.sat_u64());
        let out = Swap { exact_in, give, get, parts, limit, to, deadline };
        // Another way to write the same could hide something.
        if out.call().data == call.data && out.call().value == call.value { Some(out) } else { None }
    }
}

/// Tokens for a symmetrical pool, or how much of it to take out.
pub struct Both {
    pub tokens: [Address; 2],
    pub amounts: [U256; 2],
    pub least: [U256; 2],
    pub to: Address,
    pub deadline: u64,
}

impl Both {
    fn words(&self) -> Vec<U256> {
        let [a, b] = [0, 1].map(|i| U256::from_address(&self.tokens[i]));
        let end = [U256::from_address(&self.to), number(self.deadline)];
        [&[a, b][..], &self.amounts, &self.least, &end].concat()
    }

    pub fn add(&self) -> Call {
        let value = (0..2).filter(|i| self.tokens[*i] == YIN).fold(U256::ZERO, |sum, i| sum.wadd(self.amounts[i]));
        let function = "addLiquidity((address,address,uint256,uint256,uint256,uint256,address,uint256))";
        Call { to: ROUTER, value, data: input(function, &self.words()) }
    }

    pub fn remove(&self, liquidity: U256) -> Call {
        let mut words = vec![liquidity];
        words.extend(self.words());
        let function = "removeLiquidity(uint256,(address,address,uint256,uint256,uint256,uint256,address,uint256))";
        Call { to: ROUTER, value: U256::ZERO, data: input(function, &words) }
    }
}

/// A new position in an asymmetrical pool.
pub struct Open {
    /// The lower address first.
    pub tokens: [Address; 2],
    pub fee: u32,
    pub range: (i32, i32),
    pub most: [U256; 2],
    pub least: [U256; 2],
    pub to: Address,
    pub deadline: u64,
    /// The root of the price if the pool is new.
    pub root: U256,
}

fn signed(v: i32) -> U256 {
    let size = number(v.unsigned_abs() as u64);
    if v < 0 { size.neg() } else { size }
}

/// The YIN to send along when a pool's first token may be YIN.
fn yin_of(tokens: &[Address; 2], most: &[U256; 2]) -> U256 {
    if tokens[0] == WYIN { most[0] } else { U256::ZERO }
}

impl Open {
    pub fn call(&self) -> Call {
        let [a, b] = self.tokens.map(|t| U256::from_address(&t));
        let ends = [signed(self.range.0), signed(self.range.1)];
        let rest = [U256::from_address(&self.to), number(self.deadline), self.root];
        let words = [&[a, b, number(self.fee as u64)][..], &ends, &self.most, &self.least, &rest].concat();
        let function = "mint((address,address,uint24,int24,int24,uint256,uint256,uint256,uint256,address,uint256,uint160))";
        Call { to: POSITIONS, value: yin_of(&self.tokens, &self.most), data: input(function, &words) }
    }
}

/// Adds to a position.
pub fn put_in(id: u64, tokens: &[Address; 2], most: [U256; 2], least: [U256; 2], deadline: u64) -> Call {
    let words = [&[number(id)][..], &most, &least, &[number(deadline)]].concat();
    let function = "increase(uint256,uint256,uint256,uint256,uint256,uint256)";
    Call { to: POSITIONS, value: yin_of(tokens, &most), data: input(function, &words) }
}

/// Takes liquidity out of a position, and all of its fees.
pub fn take_out(id: u64, liquidity: U256, least: [U256; 2], to: &Address, deadline: u64) -> Call {
    let words = [&[number(id), liquidity][..], &least, &[U256::from_address(to), number(deadline)]].concat();
    let function = "decrease((uint256,uint128,uint256,uint256,address,uint256))";
    Call { to: POSITIONS, value: U256::ZERO, data: input(function, &words) }
}
