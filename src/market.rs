//! The exchange's pools: which there are, what has been swapped in them, and
//! the best way for a swap. This follows the contracts' events, so it changes
//! nothing on the chain.

use crate::account::{Address, ASYMMETRICAL, SYMMETRICAL, WYIN};
use crate::battle::Launch;
use crate::block::Receipt;
use crate::crypto::keccak::keccak256;
use crate::trade::{in_pools, Part};
use crate::trie::H256;
use crate::u256::U256;
use std::collections::{HashMap, VecDeque};

/// The fees of asymmetrical pools in millionths, with the distances of the
/// ticks that their liquidity can begin and end at.
pub const FEES: [(u32, i32); 4] = [(100, 1), (500, 10), (3000, 60), (10_000, 200)];
/// What a swap in a symmetrical pool costs, and what of it burns, in millionths.
pub const SYMMETRICAL_FEE: u32 = 2900;
pub const SYMMETRICAL_BURN: u32 = 700;

/// How long the past of a pool is kept, in seconds.
const KEPT: u64 = 2 * 86_400;

/// What all swaps until some block have moved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Point {
    number: u64,
    time: u64,
    sums: [U256; 2],
}

/// Sums that grow with the blocks.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Past(VecDeque<Point>);

impl Past {
    fn add(&mut self, number: u64, time: u64, more: [U256; 2]) {
        let sums = self.0.back().map_or([U256::ZERO; 2], |p| p.sums);
        let sums = [sums[0].wadd(more[0]), sums[1].wadd(more[1])];
        match self.0.back_mut().filter(|p| p.number == number) {
            Some(p) => p.sums = sums,
            None => self.0.push_back(Point { number, time, sums }),
        }
        // The latest of the old ones says what was there before the others.
        while self.0.get(1).is_some_and(|p| p.time + KEPT < time) {
            self.0.pop_front();
        }
    }

    fn cut(&mut self, number: u64) {
        while self.0.back().is_some_and(|p| p.number >= number) {
            self.0.pop_back();
        }
    }

    /// What was added since a time.
    pub fn since(&self, time: u64) -> [U256; 2] {
        let last = self.0.back().map_or([U256::ZERO; 2], |p| p.sums);
        let at = self.0.partition_point(|p| p.time < time);
        let before = at.checked_sub(1).and_then(|i| self.0.get(i)).map_or([U256::ZERO; 2], |p| p.sums);
        [last[0].wsub(before[0]), last[1].wsub(before[1])]
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pool {
    pub at: Address,
    /// In millionths. None for a symmetrical pool.
    pub fee: Option<u32>,
    /// The lower address first, so YIN always is.
    pub tokens: [Address; 2],
    /// The block that made it.
    pub since: u64,
    pub past: Past,
}

impl Pool {
    pub fn has_yin(&self) -> bool {
        self.tokens[0] == WYIN
    }

    /// The fee as it is in a path.
    pub fn tier(&self) -> u32 {
        self.fee.unwrap_or(0)
    }

    pub fn other(&self, token: &Address) -> Address {
        if self.tokens[0] == *token { self.tokens[1] } else { self.tokens[0] }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Market {
    pub pools: Vec<Pool>,
    places: HashMap<Address, usize>,
    /// The pools of each token.
    of: HashMap<Address, Vec<usize>>,
    /// What the exchange burned.
    pub burned: Past,
    topics: [H256; 4],
}

impl Market {
    pub fn new() -> Market {
        let topics = [
            "PairCreated(address,address,address,uint256)",
            "PoolCreated(address,address,uint24,int24,address)",
            "Swap(address,uint256,uint256,uint256,uint256,address)",
            "Swap(address,address,int256,int256,uint160,uint128,int24)",
        ]
        .map(|e| keccak256(e.as_bytes()));
        Market { pools: Vec::new(), places: HashMap::new(), of: HashMap::new(), burned: Past::default(), topics }
    }

    pub fn get(&self, pool: &Address) -> Option<&Pool> {
        self.pools.get(*self.places.get(pool)?)
    }

    pub fn with(&self, token: &Address) -> impl Iterator<Item = &Pool> {
        self.of.get(token).into_iter().flatten().filter_map(|i| self.pools.get(*i))
    }

    fn between(&self, a: &Address, b: &Address) -> Vec<&Pool> {
        self.with(a).filter(|p| p.other(a) == *b).collect()
    }

    /// Adds what a new block of the chain did.
    pub fn add(&mut self, launch: Option<&Launch>, receipts: &[Receipt], burned: U256, number: u64, time: u64) {
        // A launch comes first in its block. Its pool has no event, since no
        // transaction made it, unless somebody did before.
        if let Some(l) = launch.filter(|l| !self.places.contains_key(&l.pool)) {
            self.open(l.pool, None, [WYIN, l.token].map(|t| U256::from_address(&t)), number);
        }
        for l in receipts.iter().flat_map(|r| &r.logs) {
            let word = |i: usize| l.data.get(32 * i..32 * i + 32).map_or(U256::ZERO, U256::from_be);
            let topic = |i: usize| l.topics.get(i).map_or(U256::ZERO, |t| U256::from_be(t));
            let first = l.topics.first();
            if l.address == SYMMETRICAL && first == Some(&self.topics[0]) {
                self.open(word(0).to_address(), None, [topic(1), topic(2)], number);
            } else if l.address == ASYMMETRICAL && first == Some(&self.topics[1]) {
                let fee = topic(3).sat_u64() as u32;
                self.open(word(1).to_address(), Some(fee), [topic(1), topic(2)], number);
            } else if let Some(p) = self.places.get(&l.address).and_then(|i| self.pools.get_mut(*i)) {
                // Of each token, what came in or went out.
                let size = |v: U256| if v.is_neg() { v.neg() } else { v };
                if p.fee.is_none() && first == Some(&self.topics[2]) {
                    p.past.add(number, time, [word(0).max(word(2)), word(1).max(word(3))]);
                } else if p.fee.is_some() && first == Some(&self.topics[3]) {
                    p.past.add(number, time, [size(word(0)), size(word(1))]);
                }
            }
        }
        if !burned.is_zero() {
            self.burned.add(number, time, [burned, U256::ZERO]);
        }
    }

    fn open(&mut self, at: Address, fee: Option<u32>, tokens: [U256; 2], since: u64) {
        let tokens = tokens.map(|t| t.to_address());
        let place = self.pools.len();
        self.places.insert(at, place);
        for t in tokens {
            self.of.entry(t).or_default().push(place);
        }
        self.pools.push(Pool { at, fee, tokens, since, past: Past::default() });
    }

    /// Takes back what the blocks from `number` on did.
    pub fn cut(&mut self, number: u64) {
        while self.pools.last().is_some_and(|p| p.since >= number) {
            if let Some(p) = self.pools.pop() {
                self.places.remove(&p.at);
                for t in p.tokens {
                    if let Some(list) = self.of.get_mut(&t) {
                        list.pop();
                    }
                }
            }
        }
        self.of.retain(|_, list| !list.is_empty());
        for p in &mut self.pools {
            p.past.cut(number);
        }
        self.burned.cut(number);
    }
}

// Finding the best way

/// One pool on the way.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Step {
    pub pool: Address,
    pub fee: Option<u32>,
    pub from: Address,
    pub into: Address,
    /// What goes in and what comes out.
    pub paid: U256,
    pub got: U256,
}

impl Step {
    /// The part of the fee that burns: a token, and about how much of it.
    /// What isn't YIN is sold for it.
    fn burns(&self) -> (Address, U256) {
        let rate = self.fee.map_or(SYMMETRICAL_BURN, |f| f / 4);
        let of = |v: U256| v.wmul(U256::from_u64(rate as u64)).div(U256::from_u64(1_000_000));
        if self.into == WYIN { (WYIN, of(self.got)) } else { (self.from, of(self.paid)) }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Way {
    pub steps: Vec<Step>,
}

impl Way {
    pub fn paid(&self) -> U256 {
        self.steps.first().map_or(U256::ZERO, |s| s.paid)
    }

    pub fn got(&self) -> U256 {
        self.steps.last().map_or(U256::ZERO, |s| s.got)
    }

    pub fn path(&self) -> Vec<u8> {
        let steps: Vec<(u32, Address)> = self.steps.iter().map(|s| (s.fee.unwrap_or(0), s.into)).collect();
        crate::trade::path(&self.steps.first().map_or([0; 20], |s| s.from), &steps)
    }
}

/// How to swap. Its parts go through different pools.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Route {
    pub exact_in: bool,
    pub ways: Vec<Way>,
    pub paid: U256,
    pub got: U256,
    /// How much worse the price is than for a tiny swap, in hundredths of a
    /// percent. None if the amounts are too small to say.
    pub impact: Option<u64>,
    /// About what burns, by token.
    pub burned: Vec<(Address, U256)>,
}

impl Route {
    pub fn parts(&self) -> Vec<Part> {
        let amount = |w: &Way| if self.exact_in { w.paid() } else { w.got() };
        self.ways.iter().map(|w| Part { amount: amount(w), path: w.path() }).collect()
    }

    /// What it may come to at worst, if the price can move by so many
    /// hundredths of a percent: the least to get, or the most to pay.
    pub fn limit(&self, slippage: u64) -> U256 {
        let part = |v: U256, n: u64| v.wmul(U256::from_u64(n));
        let whole = U256::from_u64(10_000);
        if self.exact_in {
            part(self.got, 10_000 - slippage.min(10_000)).div(whole)
        } else {
            part(self.paid, 10_000 + slippage).wadd(whole.wsub(U256::ONE)).div(whole)
        }
    }
}

/// Asks a pool: from its token, a path of one pool, an amount and whether that
/// goes in. Gives the other amount.
pub type Ask<'a> = &'a dyn Fn(&[u8], U256, bool) -> Option<U256>;

/// How much YIN the pools of YIN and a token have.
pub type Depth<'a> = &'a dyn Fn(&Pool) -> U256;

/// The most tokens between the two that are tried.
const BETWEEN: usize = 6;
/// The most parts of a swap, and the steps in which the parts grow.
const WAYS: usize = 4;
const TENTHS: usize = 10;

struct Search<'a> {
    market: &'a Market,
    ask: Ask<'a>,
    exact_in: bool,
}

impl Search<'_> {
    /// Whether one other amount is better than another.
    fn better(&self, a: U256, b: U256) -> bool {
        if self.exact_in { a > b } else { a < b }
    }

    fn step(&self, p: &Pool, from: &Address, amount: U256) -> Option<Step> {
        let into = p.other(from);
        let other = (self.ask)(&crate::trade::path(from, &[(p.tier(), into)]), amount, self.exact_in)?;
        let (paid, got) = if self.exact_in { (amount, other) } else { (other, amount) };
        if paid.is_zero() || got.is_zero() {
            return None;
        }
        Some(Step { pool: p.at, fee: p.fee, from: *from, into, paid, got })
    }

    /// The best pool between two tokens.
    fn hop(&self, from: &Address, into: &Address, amount: U256) -> Option<Step> {
        let mut best: Option<Step> = None;
        for s in self.market.between(from, into).iter().filter_map(|p| self.step(p, from, amount)) {
            let other = |s: &Step| if self.exact_in { s.got } else { s.paid };
            if best.as_ref().is_none_or(|b| self.better(other(&s), other(b))) {
                best = Some(s);
            }
        }
        best
    }

    fn other(&self, w: &Way) -> U256 {
        if self.exact_in { w.got() } else { w.paid() }
    }

    /// All ways for an amount, from the best to the worst: each pool between the
    /// two, and the best ones over each of the tokens in the middle.
    fn ways(&self, give: &Address, get: &Address, middle: &[Address], amount: U256) -> Vec<Way> {
        let mut found: Vec<Way> = Vec::new();
        for p in self.market.between(give, get) {
            found.extend(self.step(p, give, amount).map(|step| Way { steps: vec![step] }));
        }
        for m in middle {
            let steps = if self.exact_in {
                self.hop(give, m, amount).and_then(|a| self.hop(m, get, a.got).map(|b| vec![a, b]))
            } else {
                self.hop(m, get, amount).and_then(|b| self.hop(give, m, b.paid).map(|a| vec![a, b]))
            };
            found.extend(steps.map(|steps| Way { steps }));
        }
        found.sort_by(|a, b| if self.exact_in { b.got().cmp(&a.got()) } else { a.paid().cmp(&b.paid()) });
        found
    }

    /// The same way for another amount.
    fn again(&self, w: &Way, amount: U256) -> Option<Way> {
        let mut steps = Vec::new();
        let mut now = amount;
        let mut order: Vec<&Step> = w.steps.iter().collect();
        if !self.exact_in {
            order.reverse();
        }
        for s in order {
            let next = self.step(self.market.get(&s.pool)?, &s.from, now)?;
            now = if self.exact_in { next.got } else { next.paid };
            steps.push(next);
        }
        if !self.exact_in {
            steps.reverse();
        }
        Some(Way { steps })
    }
}

/// The best route that this finds between two tokens: straight or over one
/// other token, in up to four parts.
pub fn best(market: &Market, ask: Ask, depth: Depth, give: &Address, get: &Address, amount: U256, exact_in: bool) -> Option<Route> {
    let (give, get) = (in_pools(give), in_pools(get));
    if give == get || amount.is_zero() || amount.bits() > 200 {
        return None;
    }
    let s = Search { market, ask, exact_in };
    // Tokens that have a pool with both. Those with much YIN in their own pools
    // come first, so that nobody can fill the list with worthless ones.
    let mut middle: Vec<(U256, Address)> = Vec::new();
    for p in market.with(&give) {
        let m = p.other(&give);
        if m != get && !middle.iter().any(|x| x.1 == m) && !market.between(&m, &get).is_empty() {
            let yin = market.between(&WYIN, &m).iter().fold(U256::ZERO, |sum, p| sum.wadd(depth(p)));
            middle.push((if m == WYIN { U256::ZERO.not() } else { yin }, m));
        }
    }
    middle.sort_by(|a, b| b.cmp(a));
    let middle: Vec<Address> = middle.iter().take(BETWEEN).map(|m| m.1).collect();
    let single = s.ways(&give, &get, &middle, amount).first().cloned();
    // For the parts, what is good for a tenth: a pool can be too small for all
    // of it. Two parts must not share a pool.
    let mut apart: Vec<Way> = single.iter().cloned().collect();
    for w in s.ways(&give, &get, &middle, amount.div(U256::from_u64(TENTHS as u64))) {
        let shares = |x: &Way| x.steps.iter().any(|a| w.steps.iter().any(|b| a.pool == b.pool));
        if apart.len() < WAYS && !apart.iter().any(shares) {
            apart.push(w);
        }
    }
    let split = share_out(&s, &apart, amount);
    let total = |ways: &[Way]| ways.iter().fold(U256::ZERO, |sum, w| sum.wadd(s.other(w)));
    let ways = match (single, split) {
        (Some(one), Some(more)) => {
            // Another part has to be worth its gas: a twentieth of a percent.
            let (a, b) = (s.other(&one), total(&more));
            let gain = if exact_in { b.checked_sub(a) } else { a.checked_sub(b) };
            if gain.is_some_and(|g| g.wmul(U256::from_u64(2000)) > a) { more } else { vec![one] }
        }
        (Some(one), None) => vec![one],
        (None, more) => more?,
    };
    let sum = |of: fn(&Way) -> U256| ways.iter().fold(U256::ZERO, |sum, w| sum.wadd(of(w)));
    let (paid, got) = (sum(Way::paid), sum(Way::got));
    let mut burned: Vec<(Address, U256)> = Vec::new();
    for (token, v) in ways.iter().flat_map(|w| &w.steps).map(Step::burns) {
        match burned.iter_mut().find(|b| b.0 == token) {
            Some(b) => b.1 = b.1.wadd(v),
            None => burned.push((token, v)),
        }
    }
    let impact = impact(&s, &ways, paid, got);
    Some(Route { exact_in, ways, paid, got, impact, burned })
}

/// Shares an amount out between ways in tenths, so that it comes to the most.
fn share_out(s: &Search, ways: &[Way], amount: U256) -> Option<Vec<Way>> {
    if ways.is_empty() || amount < U256::from_u64(TENTHS as u64) {
        return None;
    }
    let tenth = |t: usize| amount.wmul(U256::from_u64(t as u64)).div(U256::from_u64(TENTHS as u64));
    // The best for so many tenths with the ways until now, and who took what.
    let mut best: Vec<Option<(U256, Vec<usize>)>> = vec![None; TENTHS + 1];
    best[0] = Some((U256::ZERO, Vec::new()));
    for w in ways {
        let mut each = vec![Some(U256::ZERO)];
        for t in 1..=TENTHS {
            each.push(s.again(w, tenth(t)).map(|w| s.other(&w)));
        }
        let mut next: Vec<Option<(U256, Vec<usize>)>> = vec![None; TENTHS + 1];
        for (have, known) in best.iter().enumerate() {
            let (sum, taken) = match known {
                Some(k) => k,
                None => continue,
            };
            for (t, v) in each.iter().enumerate().take(TENTHS + 1 - have) {
                if let Some(v) = v {
                    let sum = sum.wadd(*v);
                    if next[have + t].as_ref().is_none_or(|n| s.better(sum, n.0)) {
                        let mut taken = taken.clone();
                        taken.push(t);
                        next[have + t] = Some((sum, taken));
                    }
                }
            }
        }
        best = next;
    }
    let (_, taken) = best.pop()??;
    let mut out = Vec::new();
    let mut left = amount;
    let last = taken.iter().rposition(|t| *t > 0)?;
    for (i, (w, t)) in ways.iter().zip(&taken).enumerate().filter(|(_, (_, t))| **t > 0) {
        // The last one takes what rounding left.
        let part = if i == last { left } else { tenth(*t) };
        left = left.wsub(part);
        out.push(s.again(w, part)?);
    }
    Some(out)
}

/// How much worse the price is than for a small swap, in hundredths of a percent.
/// None if the amount has too few digits to tell.
fn impact(s: &Search, ways: &[Way], paid: U256, got: U256) -> Option<u64> {
    // Some tokens have few digits, so that a thousandth says too little.
    [1000, 100, 10].into_iter().find_map(|small| impact_by(s, ways, paid, got, small))
}

fn impact_by(s: &Search, ways: &[Way], paid: U256, got: U256, small: u64) -> Option<u64> {
    let times = U256::from_u64(small);
    // What it would come to at the price of a small part of it.
    let mut ideal = U256::ZERO;
    for w in ways {
        let part = (if s.exact_in { w.paid() } else { w.got() }).div(times);
        let v = s.other(&s.again(w, part)?);
        if v < U256::from_u64(10_000) {
            return None;
        }
        ideal = ideal.wadd(v.wmul(times));
    }
    let (worse, better) = if s.exact_in { (got, ideal) } else { (ideal, paid) };
    let lost = better.checked_sub(worse).unwrap_or(U256::ZERO);
    // The small part has its own share of the change, and a pool's price moves about
    // evenly with the amount.
    let whole = lost.wmul(U256::from_u64(10_000 * small)).div(U256::from_u64(small - 1));
    Some(whole.div(better.max(U256::ONE)).sat_u64())
}
