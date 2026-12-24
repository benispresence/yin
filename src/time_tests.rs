//! Tests of time staking, with the contract that genesis deploys.

use crate::config::{Config, COIN};
use crate::crypto::keccak::keccak256;
use crate::evm::transaction::{execute, Checks, Executed};
use crate::evm::Env;
use crate::rpc::a_call;
use crate::state::{Address, State, World};
use crate::timestake::{self, TimeStake, Totals, TIME};
use crate::u256::U256;
use crate::{rules, shares};
use std::sync::Arc;

fn big(v: u64) -> U256 {
    U256::from_u64(v)
}

fn yin(v: u64) -> U256 {
    COIN.wmul(big(v))
}

fn deep(test: fn()) {
    let t = std::thread::Builder::new().stack_size(crate::evm::THREAD_STACK).spawn(test).unwrap();
    assert!(t.join().is_ok());
}

fn input(function: &str, words: &[U256]) -> Vec<u8> {
    let mut out = keccak256(function.as_bytes())[..4].to_vec();
    for w in words {
        out.extend_from_slice(&w.to_be());
    }
    out
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// The contract and some people, without blocks around them.
struct Market {
    state: State,
    config: Config,
    env: Env,
    day: u64,
    people: Vec<Address>,
}

impl Market {
    fn new(people: &[(Address, U256)]) -> Market {
        let config = Config { alloc: people.to_vec(), ..Config::mainnet() };
        let env = Env {
            chain_id: config.chain_id,
            number: 1,
            timestamp: config.genesis_time,
            coinbase: [0; 20],
            gas_limit: 30_000_000,
            base_fee: U256::ZERO,
            randomness: [0; 32],
            blob_base_fee: U256::ONE,
            hashes: Arc::new(Vec::new()),
            ethereum: false,
        };
        let state = State::new(config.genesis_world());
        Market { state, config, env, day: 0, people: people.iter().map(|p| p.0).collect() }
    }

    fn go_to(&mut self, day: u64) {
        self.day = day;
        // Any time of the day will do.
        self.env.timestamp = self.config.genesis_time + 86_400 * day + 86_399 * (day % 2);
        timestake::open_day(&mut self.state, &self.config, self.env.timestamp);
    }

    fn call(&mut self, from: Address, value: U256, data: Vec<u8>) -> Executed {
        let mut tx = a_call(from, Some(TIME), value, data);
        tx.gas = 2_000_000;
        execute(&mut self.state, &self.env, &tx, Checks::Simulate).unwrap()
    }

    fn try_start(&mut self, who: Address, amount: U256, days: u64) -> Option<u64> {
        let done = self.call(who, amount, input("stakeStart(uint256)", &[big(days)]));
        done.success.then(|| U256::from_be(&done.output).sat_u64())
    }

    fn start(&mut self, who: Address, amount: U256, days: u64) -> u64 {
        self.try_start(who, amount, days).expect("the stake starts")
    }

    fn end(&mut self, who: Address, id: u64) -> U256 {
        let done = self.call(who, U256::ZERO, input("stakeEnd(uint256)", &[big(id)]));
        assert!(done.success, "stake {} of {:?} does not end: {:?}", id, who, done.error);
        U256::from_be(&done.output)
    }

    fn view(&mut self, function: &str, words: &[U256]) -> Vec<U256> {
        let done = self.call([0; 20], U256::ZERO, input(function, words));
        assert!(done.success, "{}", function);
        done.output.chunks(32).map(U256::from_be).collect()
    }

    /// What a stake would pay now, what it earned and its penalty.
    fn value(&mut self, id: u64) -> (U256, U256, U256) {
        let v = self.view("stakeValue(uint256)", &[big(id)]);
        (v[0], v[1], v[2])
    }

    fn balance(&mut self, who: &Address) -> U256 {
        self.state.balance(who)
    }

    /// Commits, for the functions that read the contract without running it.
    fn world(&mut self) -> World {
        let state = std::mem::replace(&mut self.state, State::new(World::new()));
        let world = state.commit();
        self.state = State::new(world.clone());
        world
    }

    fn totals(&mut self) -> Totals {
        Totals::read(self.world().get(&TIME)).unwrap()
    }

    /// Checks that the books balance: the supply is all coins that there are,
    /// the units are those of the open stakes, and the contract has what it owes.
    fn audit(&mut self) {
        let world = self.world();
        let contract = world.get(&TIME).unwrap();
        let t = Totals::read(Some(contract)).unwrap();
        let mut coins = contract.balance;
        let (mut active, mut pending, mut locked, mut owed) = (U256::ZERO, U256::ZERO, U256::ZERO, t.pool);
        owed = owed.wadd(contract.slot(&big(4)));
        for p in self.people.clone() {
            coins = coins.wadd(self.balance(&p));
            for s in timestake::stakes_of(contract, &p, 1000) {
                assert_eq!(s.owner, p);
                locked = locked.wadd(s.amount);
                if self.day < s.first {
                    pending = pending.wadd(s.units);
                } else if self.day < s.end() {
                    active = active.wadd(s.units);
                }
                let (back, payout, penalty) = self.value(s.id);
                let whole = s.amount.wadd(payout);
                assert_eq!(back.wadd(penalty), whole);
                // Once a stake is settled, its penalty has left it.
                owed = owed.wadd(if s.settled == 0 { whole } else { back });
            }
        }
        assert_eq!((active, pending, locked), (t.active, t.pending, t.locked), "day {}", self.day);
        assert_eq!(coins, t.supply, "day {}", self.day);
        assert!(owed <= contract.balance, "day {}: the contract owes more than it has", self.day);
        // What is left over is dust, from rounding in its favour.
        let dust = contract.balance.wsub(owed);
        assert!(dust < big(1_000_000), "day {}: {} wei are nobody's", self.day, dust.to_dec());
    }
}

/// Somebody who stakes the same coins again as soon as a stake is over: for
/// `days`, or if that is 0, for another length each time.
struct Roller {
    who: Address,
    dice: Dice,
    days: u64,
    open: Option<(u64, u64)>,
}

impl Roller {
    fn new(who: Address, days: u64) -> Roller {
        Roller { who, dice: Dice(who[0] as u64 + days), days, open: None }
    }

    /// Ends what is over and stakes everything again, but never beyond `last`.
    fn act(&mut self, m: &mut Market, last: u64) {
        if let Some((id, end)) = self.open {
            if m.day < end {
                return;
            }
            m.end(self.who, id);
            self.open = None;
        }
        let most = if self.days == 0 { last } else { self.days };
        let days = most.min((last - m.day).saturating_sub(1));
        if days > 0 {
            let days = if self.days == 0 { 1 + self.dice.below(days) } else { days };
            let all = m.balance(&self.who);
            self.open = m.try_start(self.who, all, days).map(|id| (id, m.day + 1 + days));
        }
    }
}

#[test]
fn the_contract_counts_like_the_node() {
    deep(|| {
        let me = [1; 20];
        let mut m = Market::new(&[(me, yin(1_000_000_000))]);
        for days in 1..=5556 {
            assert_eq!(m.view("weight(uint256)", &[big(days)]), [big(rules::weight(days))]);
        }
        assert_eq!([1, 365, 3640, 3641, 5555].map(rules::weight), [1820, 2184, 5459, 5460, 5460]);
        assert_eq!([1, 365, 3641, 5555].map(shares::bonus), [0, 2000, 20_000, 20_000]);
        assert_eq!(m.view("RATE_ONE()", &[]), [shares::RATE_ONE]);
        assert_eq!(m.view("MAX_DAYS()", &[]), [big(shares::MAX_DAYS)]);
        // Only 1 to 5555 days, and not too little.
        assert!(m.try_start(me, yin(1), 0).is_none());
        assert!(m.try_start(me, yin(1), 5556).is_none());
        assert!(m.try_start(me, U256::ZERO, 5555).is_none());
        assert!(m.try_start(me, U256::ONE, 1).is_some());
        let mut dice = Dice(7);
        for round in 0..300u64 {
            m.go_to(1 + 40 * round);
            let amount = yin(1 + dice.below(3_000_000)).wadd(big(dice.below(1 << 30)));
            let days = 1 + dice.below(5555);
            let expected = m.totals();
            let id = m.start(me, amount, days);
            let world = m.world();
            let s = timestake::stake(world.get(&TIME).unwrap(), id).unwrap();
            let units = expected.units_for(amount, days);
            assert_eq!(s, TimeStake { id, owner: me, first: m.day + 1, days, settled: 0, amount, units });
            // A larger stake gets no better price.
            assert!(s.units <= amount.wmul(big(rules::weight(days))));
            let reserve = shares::reserve(expected.supply, expected.rate);
            assert_eq!(m.view("reserveUnits()", &[]), [reserve]);
            assert_eq!(m.view("dailyReward()", &[])[0].wadd(expected.pool), expected.pot());
            if round % 3 == 0 {
                let mine = timestake::stakes_of(world.get(&TIME).unwrap(), &me, 1000);
                let done = mine.iter().find(|s| s.end() <= m.day).map(|s| s.id);
                if let Some(id) = done {
                    m.end(me, id);
                }
            }
        }
        assert!(m.totals().rate > shares::RATE_ONE);
        m.audit();
    });
}

/// What HEX charges, computed from the payout of each single day as HEX does.
/// `paid[d]` is what a unit earned on day d, in wei * 2^96.
fn hex_penalty(paid: &[U256], s: &TimeStake, day: u64) -> Option<(U256, U256)> {
    let sum = |from: u64, count: u64| {
        let all = (from..from + count).fold(U256::ZERO, |sum, d| sum.wadd(paid[d as usize]));
        s.units.wmul(all).shr(96)
    };
    if day < s.first {
        return Some((U256::ZERO, U256::ZERO));
    }
    let served = (day - s.first).min(s.days);
    let payout = sum(s.first, served);
    let whole = s.amount.wadd(payout);
    if served == s.days {
        let late = (day - s.end()).saturating_sub(14);
        return Some((payout, whole.wmul(big(late)).div(big(700)).min(whole)));
    }
    let lost = s.days.div_ceil(2).max(90);
    let penalty = match served {
        0 => return None,
        _ if lost < served => sum(s.first, lost),
        _ if lost == served => payout,
        _ => payout.wmul(big(lost)).div(big(served)),
    };
    Some((payout, penalty.min(whole)))
}

#[test]
fn penalties_are_those_of_hex() {
    deep(|| {
        let (me, other) = ([1; 20], [2; 20]);
        let mut m = Market::new(&[(me, yin(10_000_000)), (other, yin(10_000_000))]);
        let mut paid = vec![U256::ZERO];
        let mut before = U256::ZERO;
        let lengths = [1u64, 2, 30, 89, 90, 179, 180, 181, 182, 400, 1000];
        let ids: Vec<u64> = lengths.iter().map(|d| m.start(me, yin(1000), *d)).collect();
        m.start(other, yin(100_000), 5555);
        for day in 1..1800 {
            m.go_to(day);
            let sum = m.view("perUnit()", &[])[0];
            paid.push(sum.wsub(before));
            before = sum;
            // The payout of day d is written when day d + 1 begins.
            let paid = &paid[1..];
            if day % 7 != 0 && day > 200 {
                continue;
            }
            let world = m.world();
            for id in &ids {
                let s = timestake::stake(world.get(&TIME).unwrap(), *id).unwrap();
                let (back, payout, penalty) = m.value(*id);
                assert_eq!(back.wadd(penalty), s.amount.wadd(payout));
                match hex_penalty(paid, &s, day) {
                    Some(expected) => assert_eq!((payout, penalty), expected, "{} days on day {}", s.days, day),
                    // On its first day a stake loses what HEX estimates.
                    None => assert!(payout.is_zero() && !penalty.is_zero()),
                }
            }
        }
        m.audit();

        // Whoever starts a stake can take it back until its first day begins.
        let had = m.balance(&other);
        let id = m.start(other, yin(500), 100);
        assert_eq!(m.end(other, id), yin(500));
        assert_eq!(m.balance(&other), had);

        // Nobody can end the stake of somebody else, or twice.
        let end = |id: u64| input("stakeEnd(uint256)", &[big(id)]);
        assert!(!m.call(other, U256::ZERO, end(ids[0])).success);
        // More than 714 days late, all of a stake is lost.
        assert_eq!(m.end(me, ids[0]), U256::ZERO);
        assert!(!m.call(me, U256::ZERO, end(ids[0])).success);

        // Somebody else can stop the penalty for lateness, once.
        let good = |id: u64| input("stakeGoodAccounting(uint256)", &[big(id)]);
        let finished = ids[10];
        let (back, ..) = m.value(finished);
        assert!(m.call(other, U256::ZERO, good(finished)).success);
        assert!(!m.call(other, U256::ZERO, good(finished)).success);
        m.audit();
        m.go_to(2600);
        assert_eq!(m.value(finished).0, back);
        m.audit();
        assert_eq!(m.end(me, finished), back);
        let open = m.start(me, yin(5), 10);
        assert!(!m.call(other, U256::ZERO, good(open)).success);
        m.audit();
    });
}

#[test]
fn half_of_a_penalty_burns() {
    deep(|| {
        let (me, other) = ([1; 20], [2; 20]);
        let mut m = Market::new(&[(me, yin(100_000)), (other, yin(100_000))]);
        let mine = m.start(me, yin(50_000), 200);
        let theirs = m.start(other, yin(50_000), 200);
        m.go_to(50);
        let (_, payout, penalty) = m.value(mine);
        // After 49 of 200 days, 100 days are lost: more than was earned.
        assert_eq!(penalty, payout.wmul(big(100)).div(big(49)));
        let (supply, earned) = (m.totals().supply, m.value(theirs).1);
        assert!(m.end(me, mine) < yin(50_000));
        assert_eq!(m.totals().pool, penalty.wsub(penalty.shr(1)));
        m.go_to(51);
        // The other stake has 55000 of the 75000 shares that count: 20000 are
        // nobody's. It gets its part of one half, and the other half is gone.
        let t = m.totals();
        let reward = U256::from_u128(rules::day_reward(supply.to_u128().unwrap()));
        let gained = m.value(theirs).1.wsub(earned);
        assert!(gained > penalty.shr(1).wmul(big(7)).div(big(10)));
        assert!(gained <= penalty.shr(1).wadd(reward).wadd(U256::ONE));
        let minted = t.supply.wadd(penalty.shr(1)).wsub(supply);
        assert!(minted <= reward);
        m.audit();
        // Nobody stakes any more. Then nothing is minted, however long it takes.
        m.end(other, theirs);
        m.go_to(60);
        m.audit();
        let supply = m.totals().supply;
        m.go_to(1_000_000);
        assert_eq!((m.totals().supply, m.totals().today), (supply, 1_000_000));
        m.audit();
    });
}

/// Somebody who stakes alone, with very little, can't make shares so dear that
/// the next ones get nothing.
#[test]
fn a_lone_staker_does_not_drive_up_the_price() {
    deep(|| {
        let (me, other) = ([1; 20], [2; 20]);
        let mut m = Market::new(&[(me, yin(1)), (other, yin(99_999_999))]);
        let mut lone = Roller::new(me, 1);
        let mut rates = Vec::new();
        for day in 0..=730 {
            m.go_to(day);
            lone.act(&mut m, 10_000);
            if day % 365 == 0 {
                rates.push(m.totals().rate.div(big(1_000_000_000)).sat_u64() as f64 / 1e9);
            }
        }
        println!("the share rate after 0, 1 and 2 years: {:?}", rates);
        // Shares count on every second day, and then pay at most 0.3%.
        assert!(rates[1] < 1.003f64.powi(183) && rates[2] < 1.003f64.powi(366));
        assert!(m.balance(&me).wadd(m.totals().locked) < yin(2));
        assert!(m.try_start(other, yin(1), 1).is_some());
        m.audit();
    });
}

/// Everybody starts on the same day with the same coins, on one chain. One long
/// stake has to end with more than any way to stake again and again, while a
/// crowd of others comes and goes. Returns how much of the long stake's gain
/// each way got, in thousandths.
fn race(seed: u64, crowd: u64, whole: u64) -> Vec<(u64, u64)> {
    let coins = yin(1000);
    let me = [1; 20];
    let mut dice = Dice(seed);
    let mut people = vec![(me, coins)];
    let mut person = |coins: U256| {
        let a = [people.len() as u8 + 1; 20];
        people.push((a, coins));
        a
    };
    let mut teams: Vec<Vec<Roller>> = Vec::new();
    for each in [0u64, 0, 1, 2, 7, 30, 90, 364, 1820, 3641] {
        if each < whole {
            teams.push(vec![Roller::new(person(coins), each)]);
        }
    }
    // Two halves that take turns, so that some coins earn every day.
    teams.push((0..2).map(|_| Roller::new(person(coins.shr(1)), 1)).collect());
    let mut others: Vec<Roller> = (0..crowd).map(|_| Roller::new(person(yin(1 + dice.below(20_000))), 1)).collect();

    let mut m = Market::new(&people);
    let begin = 1 + dice.below(5);
    m.go_to(begin);
    let last = begin + 1 + whole;
    let long = m.start(me, coins, whole);
    for day in begin..=last {
        m.go_to(day);
        for team in &mut teams {
            for (turn, r) in team.iter_mut().enumerate() {
                if day >= begin + turn as u64 {
                    r.act(&mut m, last);
                }
            }
        }
        for o in &mut others {
            // They stop early, stop late, and stay away for a while.
            match (dice.below(60), o.open) {
                (0, Some((id, _))) => {
                    m.end(o.who, id);
                    o.open = None;
                }
                (1, Some((id, end))) if day >= end => {
                    m.end(o.who, id);
                    o.open = None;
                }
                (2, None) => {
                    let amount = m.balance(&o.who).shr(dice.below(3));
                    let most = [5, 100, 5555][dice.below(3) as usize];
                    let days = 1 + dice.below(most);
                    o.open = m.try_start(o.who, amount, days).map(|id| (id, day + 1 + days));
                }
                _ => {}
            }
        }
        if day % 397 == 0 || day == last {
            m.audit();
        }
    }
    m.end(me, long);
    m.audit();
    let best = m.balance(&me);
    assert!(best > coins);
    let mut out = Vec::new();
    for team in &teams {
        let mut got = U256::ZERO;
        for r in team {
            assert!(r.open.is_none(), "every stake is over by now");
            got = got.wadd(m.balance(&r.who));
        }
        // By chance, random lengths can be the whole length at once.
        let tie = team[0].days == 0 && got == best;
        assert!(got < best || tie, "{} days beat {} days", team[0].days, whole);
        out.push((team[0].days, got.wsub(coins).wmul(big(1000)).div(best.wsub(coins)).sat_u64()));
    }
    out
}

#[test]
fn longer_always_pays_better() {
    let mut races = Vec::new();
    for (seed, crowd) in [(1, 40), (2, 6), (3, 0)] {
        for whole in [2u64, 3, 8, 31, 91, 365, 1000, 3641, 5555] {
            races.push((seed, crowd, whole));
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            let work = || loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // The longest first.
                let Some((seed, crowd, whole)) = races.iter().rev().nth(i).copied() else { break };
                println!("{} days, a crowd of {}: {:?}", whole, crowd, race(seed, crowd, whole));
            };
            std::thread::Builder::new().stack_size(crate::evm::THREAD_STACK).spawn_scoped(s, work).unwrap();
        }
    });
}

/// What `mine` becomes after `whole` days in a market, staked for `each` days
/// over and over. `parts` stakes take turns, one starting each day. The others
/// do the same whatever I do: `share` is my part of all coins in thousandths,
/// and they stake with a chance of 1 in `rare` on each day.
fn alone(seed: u64, share: u64, rare: u64, others: u64, whole: u64, each: u64, parts: u64) -> U256 {
    let me = |i: u64| [1 + i as u8; 20];
    let mine = yin(1000 * share);
    let theirs = yin(1000 * (1000 - share)).div(big(others));
    let mut people: Vec<(Address, U256)> = (0..parts).map(|i| (me(i), mine.div(big(parts)))).collect();
    people.extend((0..others).map(|i| ([100 + i as u8; 20], theirs)));
    let mut m = Market::new(&people);
    let mut turns: Vec<Roller> = (0..parts).map(|i| Roller::new(me(i), each)).collect();
    let mut open: Vec<Option<(u64, u64)>> = vec![None; others as usize];
    let last = whole + 1;
    for day in 0..=last {
        m.go_to(day);
        for (i, r) in turns.iter_mut().enumerate() {
            if day >= i as u64 {
                r.act(&mut m, last);
            }
        }
        for (i, o) in open.iter_mut().enumerate() {
            let mut dice = Dice(seed * 1_000_003 + day * 1009 + i as u64);
            dice.below(2);
            let who = [100 + i as u8; 20];
            let days = 1 + dice.below([10, 400, 5555][i % 3]);
            match *o {
                Some((id, end)) if day >= end => {
                    m.end(who, id);
                    *o = None;
                }
                None if dice.below(rare) == 0 => {
                    let amount = m.balance(&who);
                    *o = m.try_start(who, amount, days).map(|id| (id, day + 1 + days));
                }
                _ => {}
            }
        }
    }
    (0..parts).fold(U256::ZERO, |sum, i| sum.wadd(m.balance(&me(i)))).wsub(mine)
}

/// One person's choice, in two copies of the same world: a long stake or short
/// ones over and over. What the person does changes what everybody earns, up to
/// somebody who has nearly all coins. This isn't proved, so it is tried out.
#[test]
fn longer_is_also_the_better_choice() {
    let mut jobs = Vec::new();
    for share in [1u64, 100, 500, 999] {
        for (rare, others) in [(1u64, 3u64), (30, 12), (1000, 12), (100_000, 3)] {
            for whole in [2u64, 7, 60, 365, 1500, 5555].into_iter().filter(|w| *w < 1500 || others == 3) {
                jobs.push((share, rare, others, whole));
            }
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let worst = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            let work = || loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some((share, rare, others, whole)) = jobs.iter().rev().nth(i).copied() else { break };
                let long = alone(i as u64, share, rare, others, whole, whole, 1);
                for (each, parts) in [(1, 1), (1, 2), (whole / 2, 1), ((whole / 10).max(1), 1), ((whole / 10).max(1), 5), (0, 1), (0, 3)] {
                    if each >= whole || parts > whole {
                        continue;
                    }
                    let short = alone(i as u64, share, rare, others, whole, each, parts);
                    assert!(short < long || (each == 0 && short == long), "{} days beat {}: {:?}", each, whole, (share, rare, others, parts));
                    let part = short.wmul(big(1_000_000)).div(long).sat_u64();
                    worst.lock().unwrap().push((part, share, rare, others, whole, each, parts));
                }
            };
            std::thread::Builder::new().stack_size(crate::evm::THREAD_STACK).spawn_scoped(s, work).unwrap();
        }
    });
    let worst = worst.into_inner().unwrap();
    println!("{} pairs of worlds, the closest: {:?}", worst.len(), worst.iter().max());
}
