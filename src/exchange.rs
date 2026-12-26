//! Yin's own exchange, as the chain sees it. The contracts in
//! contracts/exchange do all of the trading. The node only burns what they
//! send to the burn contract, with every block and without a transaction.

use crate::account::{H256, BURN, IMAGES, POSITIONS, QUOTER, ROUTER, WYIN};
use crate::battle;
use crate::crypto::keccak::keccak256;
use crate::evm::transaction::{execute, Checks};
use crate::evm::{Env, Evm, Exit, Message, MAX_TX_GAS};
use crate::market::{self, Market, Pool, Route};
use crate::state::{Address, State, World};
use crate::timestake::entry;
use crate::trade::{self, Call, YIN};
use crate::tx::Tx;
use crate::u256::U256;
use crate::ticks;
use std::collections::HashMap;

/// Who calls when the client does, as on Ethereum.
const CLIENT: Address = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xfe,
];

/// work()
const WORK: [u8; 4] = [0x32, 0x2e, 0x9f, 0x04];

/// More than the contract's work can take: four sales of at most 300,000 gas.
const WORK_GAS: u64 = 3_000_000;

/// Burns what the transactions of a block brought in: lets the contract turn
/// it into YIN, and takes all of its coins out of the world. Returns how many
/// they were. This runs after the last transaction of every block.
pub fn burn(state: &mut State, env: &Env) -> U256 {
    let output = client_call(state, env, &BURN, WORK.to_vec(), WORK_GAS);
    // It can't fail. If it did, its coins would go anyway, and the rest later.
    debug_assert!(output.is_some());
    let burned = state.balance(&BURN);
    state.debit(&BURN, burned);
    state.end_transaction();
    burned
}

/// Calls one of genesis's contracts for the client, which nobody pays for.
/// Returns what it answers, or None if it fails, which changes nothing.
pub fn client_call(state: &mut State, env: &Env, to: &Address, input: Vec<u8>, gas: u64) -> Option<Vec<u8>> {
    let tx = Tx { sender: CLIENT, ..Tx::default() };
    let done = Evm::new(state, env, &tx, env.base_fee).call(Message {
        caller: CLIENT,
        address: *to,
        code_address: *to,
        value: U256::ZERO,
        transfers: false,
        input,
        gas,
        is_static: false,
        depth: 0,
    });
    state.end_transaction();
    match done.exit {
        Exit::Success(output) => Some(output),
        _ => None,
    }
}

// Asking the contracts

/// The chain after its latest block, for questions to contracts. They change
/// nothing.
pub struct Asker {
    pub world: World,
    pub env: Env,
}

/// The decimal places of prices.
const PRICE_PLACES: u64 = 18;

/// How a token shows itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub at: Address,
    pub symbol: String,
    pub decimals: u8,
    /// Its picture in the registry.
    pub image: Option<H256>,
}

pub fn power(n: u64) -> U256 {
    U256::from_u64(10).wpow(U256::from_u64(n))
}

fn words(output: &[u8]) -> Vec<U256> {
    output.chunks_exact(32).map(U256::from_be).collect()
}

impl Asker {
    pub fn ask(&self, from: &Address, to: &Address, input: Vec<u8>, gas: u64) -> Option<Vec<u8>> {
        let tx = Tx { kind: 2, sender: *from, to: Some(*to), data: input, gas, ..Tx::default() };
        let done = execute(&mut State::new(self.world.clone()), &self.env, &tx, Checks::Simulate).ok()?;
        if done.success { Some(done.output) } else { None }
    }

    pub fn slot(&self, contract: &Address, key: &U256) -> U256 {
        self.world.get(contract).map_or(U256::ZERO, |a| a.slot(key))
    }

    pub fn balance(&self, token: &Address, who: &Address) -> U256 {
        match *token {
            YIN => self.world.get(who).map_or(U256::ZERO, |a| a.balance),
            WYIN => self.slot(&WYIN, &entry(U256::ZERO, U256::from_address(who))),
            _ => {
                let input = trade::input("balanceOf(address)", &[U256::from_address(who)]);
                self.ask(&[0; 20], token, input, 200_000).and_then(|o| words(&o).first().copied()).unwrap_or(U256::ZERO)
            }
        }
    }

    /// What a token calls itself, and how many decimal places it has.
    pub fn token(&self, at: &Address) -> Option<Token> {
        if *at == YIN || *at == WYIN {
            return Some(Token { at: *at, symbol: String::from("YIN"), decimals: 18, image: None });
        }
        let ask = |function: &str| self.ask(&[0; 20], at, trade::input(function, &[]), 200_000);
        let decimals = words(&ask("decimals()")?).first()?.to_u64().filter(|d| *d <= 36)? as u8;
        let symbol = crate::json::abi_text(&ask("symbol()")?)?;
        let image = battle::image_of(self.world.get(&IMAGES), at);
        Some(Token { at: *at, symbol: trade::symbol(at, &symbol), decimals, image })
    }

    /// The tokens that pools have, with how much YIN is in their pools. Those
    /// with the most come first.
    pub fn tokens(&self, market: &Market, most: usize) -> Vec<(Token, U256)> {
        let mut sums: HashMap<Address, U256> = HashMap::new();
        for p in &market.pools {
            let depth = self.depth(p);
            for t in p.tokens.iter().filter(|t| **t != WYIN) {
                let sum = sums.entry(*t).or_insert(U256::ZERO);
                *sum = sum.wadd(depth);
            }
        }
        let mut list: Vec<(U256, Address)> = sums.into_iter().map(|(t, sum)| (sum, t)).collect();
        list.sort_by(|a, b| b.cmp(a));
        list.iter().take(most).filter_map(|(sum, t)| Some((self.token(t)?, *sum))).collect()
    }

    /// How much an address may take of somebody's tokens.
    pub fn allowance(&self, token: &Address, owner: &Address, spender: &Address) -> U256 {
        let input = trade::input("allowance(address,address)", &[U256::from_address(owner), U256::from_address(spender)]);
        self.ask(&[0; 20], token, input, 200_000).and_then(|o| words(&o).first().copied()).unwrap_or(U256::ZERO)
    }

    /// What a contract of the exchange has to be allowed first, so that it can
    /// take this much from the owner.
    pub fn allow(&self, token: &Address, owner: &Address, spender: &Address, amount: U256) -> Vec<Call> {
        if *token == YIN || amount.is_zero() {
            return Vec::new();
        }
        let now = self.allowance(token, owner, spender);
        if now >= amount {
            return Vec::new();
        }
        let mut out = Vec::new();
        // Some tokens only let an allowance change from or to nothing.
        if !now.is_zero() {
            out.push(trade::approve(token, spender, U256::ZERO));
        }
        out.push(trade::approve(token, spender, amount));
        out
    }

    /// A swap with the approval that it needs before.
    pub fn swap(&self, who: &Address, give: &Address, get: &Address, route: &Route, limit: U256, deadline: u64) -> Vec<Call> {
        let parts = route.parts();
        let swap = trade::Swap { exact_in: route.exact_in, give: *give, get: *get, parts, limit, to: *who, deadline };
        let mut out = self.allow(give, who, &ROUTER, swap.most());
        out.push(swap.call());
        out
    }

    /// How much YIN a pool has.
    pub fn depth(&self, p: &Pool) -> U256 {
        if p.has_yin() { self.balance(&WYIN, &p.at) } else { U256::ZERO }
    }

    /// The pools, or those of one token. Those with the most YIN come first, and
    /// after them the newest.
    pub fn deepest<'m>(&self, market: &'m Market, token: Option<&Address>) -> Vec<&'m Pool> {
        let has = |p: &&Pool| token.is_none_or(|t| p.tokens.contains(t));
        let mut list: Vec<(U256, &Pool)> = market.pools.iter().rev().filter(has).map(|p| (self.depth(p), p)).collect();
        list.sort_by(|a, b| b.0.cmp(&a.0));
        list.into_iter().map(|x| x.1).collect()
    }

    pub fn route(&self, market: &Market, give: &Address, get: &Address, amount: U256, exact_in: bool) -> Option<Route> {
        let quote = |path: &[u8], amount: U256, exact_in: bool| {
            let function = if exact_in { "quoteIn(bytes,uint256)" } else { "quoteOut(bytes,uint256)" };
            let mut input = trade::input(function, &[U256::from_u64(64), amount, U256::from_u64(path.len() as u64)]);
            input.extend_from_slice(path);
            input.resize(4 + (input.len() - 4).next_multiple_of(32), 0);
            // An offset, the number of tokens, and an amount for each.
            let out = words(&self.ask(&[0; 20], &QUOTER, input, MAX_TX_GAS)?);
            out.get(if exact_in { 3 } else { 2 }).copied()
        };
        market::best(market, &quote, &|p| self.depth(p), give, get, amount, exact_in)
    }

    pub fn look(&self, p: &Pool) -> Now {
        if p.fee.is_none() {
            let packed = self.slot(&p.at, &U256::from_u64(2));
            let limit = U256::ONE.shl(112).wsub(U256::ONE);
            let held = [packed.and(limit), packed.shr(112).and(limit)];
            return Now { held, root: None, tick: 0, liquidity: self.slot(&p.at, &U256::from_u64(5)) };
        }
        let held = p.tokens.map(|t| self.balance(&t, &p.at));
        let packed = self.slot(&p.at, &U256::ZERO);
        let root = packed.and(U256::ONE.shl(160).wsub(U256::ONE));
        let tick = packed.shr(160).and(U256::from_u64(0xff_ffff)).sat_u64() as i32;
        let tick = if tick >= 1 << 23 { tick - (1 << 24) } else { tick };
        let root = if root.is_zero() { None } else { Some(root) };
        Now { held, root, tick, liquidity: self.slot(&p.at, &U256::from_u64(3)) }
    }

    /// The liquidity that an account has in all pools.
    pub fn holdings(&self, market: &Market, who: &Address) -> Vec<Holding> {
        let mut out = Vec::new();
        let me = U256::from_address(who);
        for p in market.pools.iter().filter(|p| p.fee.is_none()) {
            let mine = self.slot(&p.at, &entry(U256::from_u64(6), me));
            if !mine.is_zero() {
                let now = self.look(p);
                let part = |v: U256| ticks::mul_div(v, mine, now.liquidity).unwrap_or(U256::ZERO);
                let amounts = now.held.map(part);
                out.push(Holding { pool: p.clone(), id: None, liquidity: mine, range: None, amounts, fees: [U256::ZERO; 2], now });
            }
        }
        let list = trade::input("idsOf(address,uint256,uint256)", &[me, U256::ZERO, U256::from_u64(200)]);
        let list = self.ask(who, &POSITIONS, list, MAX_TX_GAS).map(|o| words(&o)).unwrap_or_default();
        out.extend(list.iter().skip(2).filter_map(|id| self.position(market, id.to_u64()?)));
        out
    }

    /// One position in an asymmetrical pool, whoever has it.
    pub fn position(&self, market: &Market, id: u64) -> Option<Holding> {
        let number = U256::from_u64(id);
        let p = words(&self.ask(&[0; 20], &POSITIONS, trade::input("positions(uint256)", &[number]), 200_000)?);
        let (owner, at, liquidity) = (p.first()?.to_address(), p.get(2)?.to_address(), *p.get(5)?);
        let tick = |v: &U256| if v.is_neg() { -(v.neg().sat_u64() as i32) } else { v.sat_u64() as i32 };
        let range = Some((tick(p.get(3)?), tick(p.get(4)?)));
        let pool = market.get(&at)?.clone();
        let two = |input: Vec<u8>| -> Option<[U256; 2]> {
            let w = words(&self.ask(&owner, &POSITIONS, input, 1_000_000)?);
            Some([*w.first()?, *w.get(1)?])
        };
        let fees = two(trade::input("fees(uint256)", &[number]))?;
        let amounts = two(trade::take_out(id, liquidity, [U256::ZERO; 2], &owner, u64::MAX).data).unwrap_or(fees);
        let now = self.look(&pool);
        Some(Holding { pool, id: Some(id), liquidity, range, amounts, fees, now })
    }
}

/// What a pool has now.
#[derive(Clone)]
pub struct Now {
    pub held: [U256; 2],
    /// The root of an asymmetrical pool's price.
    pub root: Option<U256>,
    pub tick: i32,
    /// All liquidity of a symmetrical pool, or what is in use now of an
    /// asymmetrical one.
    pub liquidity: U256,
}

impl Now {
    /// What one of token 1 costs in token 0, with 18 decimal places.
    pub fn price(&self, decimals: [u8; 2]) -> Option<U256> {
        let one = power(PRICE_PLACES + decimals[1] as u64);
        let v = match self.root {
            // The pool knows the root of the price the other way round.
            Some(r) => ticks::mul_div(ticks::mul_div(one, U256::ONE.shl(96), r)?, U256::ONE.shl(96), r)?,
            None => ticks::mul_div(one, self.held[0], self.held[1])?,
        };
        Some(v.div(power(decimals[0] as u64)))
    }
}

/// The price at a tick, in the same way.
pub fn price_at(tick: i32, decimals: [u8; 2]) -> Option<U256> {
    let zero = U256::ZERO;
    Now { held: [zero, zero], root: Some(ticks::root_at(tick)), tick, liquidity: zero }.price(decimals)
}

/// The root of a price that a person gave in the same way.
pub fn root_for(price: U256, decimals: [u8; 2]) -> Option<U256> {
    let up = power(PRICE_PLACES + decimals[1] as u64);
    ticks::root_of(up, price.checked_mul(power(decimals[0] as u64))?)
}

/// Somebody's liquidity in a pool.
pub struct Holding {
    pub pool: Pool,
    /// The number of a position in an asymmetrical pool.
    pub id: Option<u64>,
    pub liquidity: U256,
    /// The ticks between which a position is in use.
    pub range: Option<(i32, i32)>,
    /// What taking all of it out gives, with the fees.
    pub amounts: [U256; 2],
    /// Of that, the fees that a position has earned. Those of symmetrical
    /// liquidity are a part of it.
    pub fees: [U256; 2],
    pub now: Now,
}

impl Holding {
    /// Whether the price is where this liquidity is in use.
    pub fn in_use(&self) -> bool {
        self.range.is_none_or(|(low, high)| low <= self.now.tick && self.now.tick < high)
    }
}

/// The contracts' errors in words.
pub fn reason(output: &[u8]) -> Option<&'static str> {
    let is = |e: &str| output.get(..4) == Some(&keccak256(e.as_bytes())[..4]);
    let known = [
        ("PriceMoved(uint256)", "the price has moved too far, so try again"),
        ("PriceMoved(uint256,uint256)", "the price has moved too far, so try again"),
        ("TooLate()", "it took too long, so try again"),
        ("NoPool()", "there is no such pool"),
        ("NoLiquidity()", "the pool has too little liquidity"),
        ("TransferFailed()", "a token did not let itself be moved: is there enough of it?"),
        ("TooLittle()", "the amount is too small"),
        ("TooMuch()", "the amount is too large"),
        ("WrongTokens()", "these two tokens can't be swapped"),
        ("NotOwner()", "the account doesn't own this"),
        ("Launched()", "this meme has launched"),
        ("Closed()", "YIN can only be taken back in the days after a launch"),
        ("NoSuchMeme()", "there is no such meme"),
        ("BadText()", "a name or a text is too long, empty or has unusual characters"),
        ("WrongPrice()", "this costs exactly 1 YIN"),
        ("NotAllowed()", "this account can't do that, or it is done already"),
    ];
    known.iter().find(|k| is(k.0)).map(|k| k.1)
}
