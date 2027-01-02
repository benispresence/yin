//! The battle of the memes. The contract at `MEME` (contracts/meme/YinMeme.sol)
//! keeps who committed how much. This module ends its rounds: with the first
//! block after a round, before that block's transactions, it lets the contract
//! launch the meme with the most YIN. No transaction has to do that, and none
//! can. The rest here only reads the contract, for pages and for questions.

use crate::account::{Address, H256, IMAGES, MEME, NEW_IMAGES};
use crate::config::Config;
use crate::evm::Env;
use crate::exchange;
use crate::meme::HALF;
use crate::state::{Account, State, World};
use crate::ticks::mul_div;
use crate::timestake::{entry, first_of, slot};
use crate::u256::U256;

/// How long a round is, and for how long YIN can be taken back after it, in days
/// of staking.
pub const ROUND_DAYS: u64 = 14;
pub const OPEN_DAYS: u64 = 3;

// The slots of YinMeme.sol
const ROUND_END: u64 = 0;
const ROUND_LENGTH: u64 = 1;
const OPEN_LENGTH: u64 = 2;
const ROUNDS: u64 = 3;
const OPEN_UNTIL: u64 = 4;
const COUNT: u64 = 5;
const MEMES: u64 = 6;
const RANKING: u64 = 7;
const WINNERS: u64 = 8;
const COMMITTED: u64 = 9;
const JOINED: u64 = 10;

/// work()
const WORK: [u8; 4] = [0x32, 0x2e, 0x9f, 0x04];
/// More than a launch can take: it creates a token and a pool.
const WORK_GAS: u64 = 12_000_000;

/// What genesis writes into the contract. On a network whose genesis is long
/// ago, the first block begins the first round.
pub fn genesis(config: &Config) -> Vec<(U256, U256)> {
    let end = if config.alloc.is_empty() { config.genesis_time + ROUND_DAYS * config.day } else { 0 };
    vec![
        (slot(ROUND_END), slot(end)),
        (slot(ROUND_LENGTH), slot(ROUND_DAYS * config.day)),
        (slot(OPEN_LENGTH), slot(OPEN_DAYS * config.day)),
    ]
}

/// What a block launched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launch {
    pub id: u64,
    pub token: Address,
    pub pool: Address,
}

/// Ends the round if it is over at the block's time.
pub fn end_round(state: &mut State, env: &Env) -> Option<Launch> {
    if U256::from_u64(env.timestamp) < state.sload(&MEME, &slot(ROUND_END)) {
        return None;
    }
    let output = exchange::client_call(state, env, &MEME, WORK.to_vec(), WORK_GAS);
    // It can't fail. If it did, the next block would try again.
    debug_assert!(output.is_some());
    let word = |i: usize| output.as_ref()?.get(32 * i..32 * i + 32).map(U256::from_be);
    let id = word(0)?.to_u64().filter(|id| *id != 0)?;
    Some(Launch { id, token: word(1)?.to_address(), pool: word(2)?.to_address() })
}

/// The state of the battle.
#[derive(Clone, Copy, Debug)]
pub struct Battle {
    pub round_end: u64,
    pub round_length: u64,
    /// Until when YIN can be taken back.
    pub open_until: u64,
    pub open_length: u64,
    /// How many rounds are over.
    pub rounds: u64,
    /// How many memes there are, how many of them have YIN and haven't launched,
    /// and how many have launched.
    pub count: u64,
    pub ranked: u64,
    pub launched: u64,
}

/// A meme.
#[derive(Clone, Debug)]
pub struct Contender {
    pub id: u64,
    pub creator: Address,
    pub created: u64,
    /// The round that it won, or 0.
    pub round: u64,
    pub launched: u64,
    pub total: U256,
    pub backers: u64,
    pub name: String,
    pub symbol: String,
    pub about: String,
    pub link: String,
    /// Also before it exists.
    pub token: Address,
}

impl Contender {
    pub fn has_launched(&self) -> bool {
        self.round != 0
    }

    /// The tokens for somebody's part of the total, if more of their YIN joins it.
    pub fn tokens(&self, part: U256, more: U256) -> U256 {
        let (half, total) = (U256::from_u64(HALF).wmul(crate::config::COIN), self.total.wadd(more));
        if total.is_zero() { U256::ZERO } else { mul_div(part.wadd(more), half, total).unwrap_or(U256::ZERO) }
    }
}

pub fn part(word: U256, from: u64, bits: u64) -> U256 {
    word.shr(from).and(U256::ONE.shl(bits).wsub(U256::ONE))
}

/// A text as Solidity stores it: up to 31 bytes in its slot, or else in those
/// that begin at the hash of its slot.
pub fn text_at(a: &Account, at: U256) -> String {
    let word = a.slot(&at);
    let bytes = word.to_be();
    let mut out = Vec::new();
    if bytes[31] & 1 == 0 {
        out.extend_from_slice(&bytes[..(bytes[31] / 2).min(31) as usize]);
    } else {
        // No contract here takes a text of more than 500 bytes.
        let len = (word.sat_u64() / 2).min(1024) as usize;
        for i in 0..len.div_ceil(32) {
            out.extend_from_slice(&a.slot(&first_of(at).wadd(slot(i as u64))).to_be());
        }
        out.truncate(len);
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn at_place(a: &Account, list: u64, i: u64) -> u64 {
    a.slot(&first_of(slot(list)).wadd(slot(i))).sat_u64()
}

impl Battle {
    pub fn read(a: &Account) -> Battle {
        let load = |n: u64| a.slot(&slot(n)).sat_u64();
        Battle {
            round_end: load(ROUND_END),
            round_length: load(ROUND_LENGTH),
            open_until: load(OPEN_UNTIL),
            open_length: load(OPEN_LENGTH),
            rounds: load(ROUNDS),
            count: load(COUNT),
            ranked: load(RANKING),
            launched: load(WINNERS),
        }
    }

    pub fn is_open(&self, now: u64) -> bool {
        now < self.open_until
    }
}

pub fn contender(a: &Account, id: u64) -> Option<Contender> {
    let at = entry(slot(MEMES), slot(id));
    let field = |n: u64| at.wadd(slot(n));
    let (first, second) = (a.slot(&at), a.slot(&field(1)));
    if first.is_zero() {
        return None;
    }
    Some(Contender {
        id,
        creator: first.to_address(),
        created: part(first, 160, 40).sat_u64(),
        round: part(first, 200, 24).sat_u64(),
        total: part(second, 0, 128),
        backers: part(second, 128, 64).sat_u64(),
        launched: second.shr(192).sat_u64(),
        name: text_at(a, field(2)),
        symbol: text_at(a, field(3)),
        about: text_at(a, field(4)),
        link: text_at(a, field(5)),
        token: a.slot(&field(6)).to_address(),
    })
}

/// The memes in the battle, from the one with the most YIN. The contract keeps
/// them as a heap, so this looks at few more than it returns.
pub fn ranking(a: &Account, most: usize) -> Vec<Contender> {
    let len = a.slot(&slot(RANKING)).sat_u64();
    let mut out = Vec::new();
    // Those that could be next: their places have to be below the ones that are out.
    let mut open: Vec<(u64, Contender)> = Vec::new();
    let look = |open: &mut Vec<(u64, Contender)>, place: u64| {
        if place <= len {
            open.extend(contender(a, at_place(a, RANKING, place - 1)).map(|c| (place, c)));
        }
    };
    look(&mut open, 1);
    while out.len() < most && !open.is_empty() {
        let mut best = 0;
        for i in 1..open.len() {
            let (x, y) = (&open[i].1, &open[best].1);
            if x.total > y.total || (x.total == y.total && x.id < y.id) {
                best = i;
            }
        }
        let (place, c) = open.swap_remove(best);
        out.push(c);
        look(&mut open, 2 * place);
        look(&mut open, 2 * place + 1);
    }
    out
}

/// The memes that have launched, from the latest.
pub fn winners(a: &Account, most: usize) -> Vec<Contender> {
    let len = a.slot(&slot(WINNERS)).sat_u64();
    (0..len).rev().take(most).filter_map(|i| contender(a, at_place(a, WINNERS, i))).collect()
}

/// The latest memes that are still in the battle.
pub fn newest(a: &Account, most: usize) -> Vec<Contender> {
    let count = a.slot(&slot(COUNT)).sat_u64();
    let looked = (1..=count).rev().take(4 * most);
    looked.filter_map(|id| contender(a, id)).filter(|c| !c.has_launched() && !c.total.is_zero()).take(most).collect()
}

pub fn committed(a: &Account, id: u64, who: &Address) -> U256 {
    a.slot(&entry(entry(slot(COMMITTED), slot(id)), U256::from_address(who)))
}

/// The memes that an account has committed to, and how much, from the latest.
pub fn commitments(a: &Account, who: &Address, most: usize) -> Vec<(Contender, U256)> {
    let list = entry(slot(JOINED), U256::from_address(who));
    let len = a.slot(&list).sat_u64();
    let ids = (0..len).rev().take(most).map(|i| a.slot(&first_of(list).wadd(slot(i))).sat_u64());
    ids.filter_map(|id| Some((contender(a, id)?, committed(a, id, who)))).collect()
}

// The registry of images: slot 0 has the images by token, and slot 1 the tokens.
// The contract with the images that replaced others begins with the same slots.

/// The hash of a token's image: the one that its creator chose last. None if it
/// has none.
pub fn picture(world: &World, token: &Address) -> Option<H256> {
    image_of(world.get(&NEW_IMAGES), token).or_else(|| image_of(world.get(&IMAGES), token))
}

/// Whether nobody can change a token's image any more. `id` is the number of the
/// meme that it belongs to.
pub fn is_final(world: &World, token: &Address, id: Option<u64>) -> bool {
    let meme = world.get(&MEME).zip(id).and_then(|(memes, id)| contender(memes, id));
    let is_open = meme.is_some_and(|c| !c.has_launched());
    let is_replaced = image_of(world.get(&NEW_IMAGES), token).is_some();
    !is_open && (is_replaced || world.get(&IMAGES).is_some_and(|i| is_last(i, token)))
}

/// The hash of an image in one of the two contracts.
pub fn image_of(images: Option<&Account>, token: &Address) -> Option<H256> {
    let file = images?.slot(&entry(U256::ZERO, U256::from_address(token)));
    if file.is_zero() { None } else { Some(file.to_be()) }
}

/// Whether nobody can change a token's image in the registry any more.
pub fn is_last(images: &Account, token: &Address) -> bool {
    !images.slot(&entry(U256::ZERO, U256::from_address(token)).wadd(U256::ONE)).is_zero()
}

pub fn images_count(images: &Account) -> u64 {
    images.slot(&U256::ONE).sat_u64()
}

/// The token whose image was the i-th to be set.
pub fn image_token(images: &Account, i: u64) -> Address {
    images.slot(&first_of(U256::ONE).wadd(slot(i))).to_address()
}

/// The two contracts after a block.
pub fn contracts(world: &World) -> (Option<&Account>, Option<&Account>) {
    (world.get(&MEME), world.get(&IMAGES))
}

/// The token of a meme, without the rest of it.
pub fn token_of(a: &Account, id: u64) -> Option<Address> {
    let token = a.slot(&entry(slot(MEMES), slot(id)).wadd(slot(6)));
    if token.is_zero() { None } else { Some(token.to_address()) }
}
