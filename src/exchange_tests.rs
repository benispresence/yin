//! Tests of the exchange on a chain: its contracts, what the node burns, and
//! what it knows about the pools.

use crate::account::{Address, BURN, POSITIONS, ROUTER, WYIN};
use crate::chain::Chain;
use crate::chain_tests::{big, coins, deep, key, owner, same, Net};
use crate::config::Config;
use crate::evm::interpreter::create_address;
use crate::exchange::{price_at, root_for, Asker};
use crate::keys::{sign_tx, Signer};
use crate::market::{Market, Route};
use crate::ticks::{mul_div, other_amount, root, root_at, root_of, tick_at, MAX_TICK};
use crate::trade::{self, Both, Call, Open, Swap, YIN};
use crate::u256::U256;
use crate::{hex, predeploys, wallet};
use std::sync::Arc;

/// Somebody who trades on a chain without validators.
struct Trader {
    net: Net,
    key: Signer,
    nonce: u64,
}

fn mined() -> Net {
    Net { chain: Chain::new(Config::dev(4, 12, 0), true), signers: Vec::new() }
}

impl Trader {
    fn new() -> Trader {
        Trader { net: mined(), key: key(0), nonce: 0 }
    }

    fn me(&self) -> Address {
        owner(0)
    }

    fn submit(&mut self, calls: Vec<(Option<Address>, U256, Vec<u8>)>) {
        let frames = wallet::batch(&self.key.public(), calls.into_iter().map(|c| (c.0, c.1, c.2, 6_000_000)).collect());
        let id = self.net.chain.config.chain_id;
        let mut tx = wallet::build(id, self.me(), self.nonce, big(1), big(100_000_000_000), frames);
        self.net.chain.submit(sign_tx(&mut tx, &mut [&mut self.key]).unwrap()).unwrap();
        self.nonce += 1;
    }

    /// Sends calls that belong together in a block. Returns whether they worked.
    fn send(&mut self, calls: Vec<Call>) -> bool {
        self.submit(calls.into_iter().map(|c| (Some(c.to), c.value, c.data)).collect());
        self.net.run(1);
        self.net.chain.head().receipts.last().unwrap().success
    }

    /// A token that anybody gets for YIN: another contract like the wrapped YIN.
    fn token(&mut self, amount: U256) -> Address {
        let code = hex::decode(predeploys::WYIN).unwrap();
        let mut init = hex::decode(&format!("61{:04x}80600a5f395ff3", code.len())).unwrap();
        init.extend_from_slice(&code);
        let at = create_address(&self.me(), self.nonce);
        self.submit(vec![(None, U256::ZERO, init)]);
        self.net.run(1);
        assert!(self.net.chain.head().receipts[0].success);
        assert!(self.send(vec![Call { to: at, value: amount, data: Vec::new() }]));
        at
    }

    fn asker(&self) -> Asker {
        let head = self.net.chain.head();
        let env = self.net.chain.env(&head, [0; 20], head.block.header.timestamp + 1, 30_000_000);
        Asker { world: self.net.chain.head_world().clone(), env }
    }

    fn market(&self) -> Arc<Market> {
        self.net.chain.market.clone()
    }

    fn route(&self, give: Address, get: Address, amount: U256, exact_in: bool) -> Option<Route> {
        self.asker().route(&self.market(), &give, &get, amount, exact_in)
    }

    fn with_approvals(&self, spender: Address, tokens: &[(Address, U256)], call: Call) -> Vec<Call> {
        let a = self.asker();
        let mut out: Vec<Call> = tokens.iter().flat_map(|t| a.allow(&t.0, &self.me(), &spender, t.1)).collect();
        out.push(call);
        out
    }

    fn symmetrical(&mut self, tokens: [Address; 2], amounts: [U256; 2]) -> bool {
        let both = Both { tokens, amounts, least: [U256::ZERO; 2], to: self.me(), deadline: u64::MAX };
        let needed = [(tokens[0], amounts[0]), (tokens[1], amounts[1])];
        let calls = self.with_approvals(ROUTER, &needed, both.add());
        self.send(calls)
    }

    fn asymmetrical(&mut self, tokens: [Address; 2], fee: u32, range: (i32, i32), most: [U256; 2]) -> bool {
        let least = [U256::ZERO; 2];
        let open = Open { tokens, fee, range, most, least, to: self.me(), deadline: u64::MAX, root: root_at(0) };
        let native = if tokens[0] == WYIN { YIN } else { tokens[0] };
        let calls = self.with_approvals(POSITIONS, &[(native, most[0]), (tokens[1], most[1])], open.call());
        self.send(calls)
    }

    fn take(&mut self, route: &Route, give: Address, get: Address, slippage: u64) -> bool {
        let swap = Swap {
            exact_in: route.exact_in,
            give,
            get,
            parts: route.parts(),
            limit: route.limit(slippage),
            to: self.me(),
            deadline: u64::MAX,
        };
        assert_eq!(Swap::read(&swap.call()), Some(swap.clone()));
        let calls = self.with_approvals(ROUTER, &[(give, swap.most())], swap.call());
        self.send(calls)
    }

    /// What the chain has burned here, by the contract's own count.
    fn burned(&self) -> U256 {
        self.net.chain.head_world().get(&BURN).unwrap().slot(&U256::ZERO)
    }
}

/// a and b differ by less than a billionth.
fn close(a: U256, b: U256) {
    let gap = if a > b { a.wsub(b) } else { b.wsub(a) };
    assert!(gap.wmul(big(1_000_000_000)) <= a.max(b).wadd(big(2_000_000_000)), "{} is not {}", a.to_dec(), b.to_dec());
}

fn low_first(a: Address, b: Address) -> [Address; 2] {
    if a < b { [a, b] } else { [b, a] }
}

#[test]
fn prices_are_those_of_the_contracts() {
    let dec = |s: &str| U256::from_dec(s).unwrap();
    assert_eq!(root_at(-MAX_TICK), dec("4295128739"));
    assert_eq!(root_at(MAX_TICK), dec("1461446703485210103287273052203988822378723970342"));
    assert_eq!(root_at(0), U256::ONE.shl(96));
    assert_eq!(root_at(50), dec("79426470787362580746886972461"));
    assert_eq!(root_at(-250_000), dec("295440463448801648376846"));
    for t in (-887_000..887_000).step_by(1237) {
        assert_eq!(tick_at(root_at(t)), t);
        assert_eq!(tick_at(root_at(t).wsub(U256::ONE)), t - 1);
    }
    // 1.0001^23027 is just under 10, and so is its inverse just over 1/10.
    assert_eq!(tick_at(root_of(big(10), big(1)).unwrap()), 23_027);
    assert_eq!(tick_at(root_of(big(1), big(10)).unwrap()), -23_028);
    assert_eq!(root_of(big(100), big(1)).unwrap(), U256::ONE.shl(96).wmul(big(10)));
    assert_eq!(root_of(U256::ONE.shl(250), big(1)).unwrap(), root_at(MAX_TICK).wsub(U256::ONE));
    assert_eq!(root_of(big(1), U256::ONE.shl(250)).unwrap(), root_at(-MAX_TICK));
    assert_eq!(root_of(big(0), big(1)), None);
    for v in [0u64, 1, 2, 3, 4, 15, 16, 17, 99, 100, u64::MAX] {
        let r = root(big(v));
        assert!(r.wmul(r) <= big(v) && r.wadd(U256::ONE).wmul(r.wadd(U256::ONE)) > big(v));
    }
    assert_eq!(root(U256::ZERO.not()), U256::ONE.shl(128).wsub(U256::ONE));
    assert_eq!(mul_div(U256::ZERO.not(), U256::ZERO.not(), U256::ZERO.not()), Some(U256::ZERO.not()));
    assert_eq!(mul_div(U256::ZERO.not(), big(2), big(1)), None);
    // Prices as people write them, for tokens with 18 and 6 places.
    for (price, decimals) in [(coins(2), [18, 18]), (coins(3000), [18, 6]), (coins(1).div(big(3000)), [6, 18])] {
        let tick = tick_at(root_for(price, decimals).unwrap());
        let (a, b) = (price_at(tick, decimals).unwrap(), price_at(tick + 1, decimals).unwrap());
        assert!(b <= price && price <= a, "{} {} {}", a.to_dec(), price.to_dec(), b.to_dec());
    }
}

#[test]
fn only_a_plain_swap_reads_as_one() {
    let part = |n: u64, len: usize| trade::Part { amount: coins(n), path: vec![n as u8; len] };
    for exact_in in [true, false] {
        for give in [YIN, [7; 20]] {
            let parts = vec![part(1, 43), part(2, 66), part(3, 89)];
            let swap = Swap { exact_in, give, get: [9; 20], parts, limit: coins(5), to: [3; 20], deadline: 77 };
            let call = swap.call();
            assert_eq!(call.value, if give == YIN { if exact_in { coins(6) } else { coins(5) } } else { U256::ZERO });
            assert_eq!(Swap::read(&call), Some(swap));
            // Nothing that isn't exactly this gets through, whatever its bytes say.
            for i in (0..call.data.len()).step_by(7) {
                let mut other = call.clone();
                other.data[i] ^= 0x10;
                assert!(Swap::read(&other).is_none_or(|s| s.call() == other), "byte {}", i);
            }
            for cut in 0..call.data.len() {
                assert_eq!(Swap::read(&Call { data: call.data[..cut].to_vec(), ..call.clone() }), None);
            }
            assert_eq!(Swap::read(&Call { to: BURN, ..call.clone() }), None);
            assert_eq!(Swap::read(&Call { value: call.value.wadd(U256::ONE), ..call }), None);
        }
    }
}

#[test]
fn the_exchange_burns_with_every_block() {
    deep(|| {
        let mut t = Trader::new();
        let (a, b) = (t.token(coins(100_000)), t.token(coins(100_000)));
        assert!(t.symmetrical([YIN, a], [coins(1000), coins(2000)]));
        assert!(t.asymmetrical([WYIN, a], 3000, (-60_000, 60_000), [coins(1000), coins(1000)]));
        assert!(t.symmetrical([b, YIN], [coins(1000), coins(1000)]));
        let m = t.market();
        let fees: Vec<Option<u32>> = m.pools.iter().map(|p| p.fee).collect();
        assert_eq!(fees, [None, Some(3000), None]);
        assert!(m.pools.iter().all(|p| p.has_yin()));
        assert_eq!((m.with(&WYIN).count(), m.with(&a).count(), m.with(&b).count()), (3, 2, 1));
        assert!(t.burned().is_zero());

        // YIN comes in. At 2 tokens for one YIN, the symmetrical pool is better.
        let had = t.asker().balance(&a, &t.me());
        let r = t.route(YIN, a, coins(1), true).unwrap();
        assert_eq!((r.ways.len(), r.ways[0].steps.len(), r.ways[0].steps[0].fee), (1, 1, None));
        assert_eq!(r.burned, [(WYIN, coins(1).wmul(big(7)).div(big(10_000)))]);
        assert!(t.take(&r, YIN, a, 0));
        assert_eq!(t.asker().balance(&a, &t.me()).wsub(had), r.got);
        let head = t.net.chain.head();
        assert_eq!(head.burned, r.burned[0].1);
        assert_eq!(t.burned(), head.burned);
        assert!(balance(&t, &BURN).is_zero(), "the coins are gone");

        // Over a token that only one side knows, and both kinds of pools.
        let r = t.route(a, b, coins(30), true).unwrap();
        assert!(r.ways.iter().all(|w| w.steps.len() == 2 && w.steps[0].into == WYIN));
        let before = t.burned();
        let had = t.asker().balance(&b, &t.me());
        assert!(t.take(&r, a, b, 0));
        assert_eq!(t.asker().balance(&b, &t.me()).wsub(had), r.got);
        assert_eq!(r.burned.len(), 1);
        // The forecast is a little off, since the burned part has the price after the swap.
        let (real, forecast) = (t.burned().wsub(before), r.burned[0].1);
        assert!(real.wmul(big(99)) <= forecast.wmul(big(100)) && forecast.wmul(big(99)) <= real.wmul(big(100)));

        // Exactly what somebody wants, for the least.
        let had = t.asker().balance(&b, &t.me());
        let r = t.route(a, b, coins(5), false).unwrap();
        assert_eq!(r.got, coins(5));
        assert!(t.take(&r, a, b, 0));
        assert_eq!(t.asker().balance(&b, &t.me()).wsub(had), coins(5));

        // In a pool without YIN, the part waits as a token until the node knows
        // its price for half an hour. Then a block sells it, by itself.
        let [x, y] = low_first(a, b);
        assert!(t.symmetrical([x, y], [coins(1000), coins(1000)]));
        let swap = Swap {
            exact_in: true,
            give: b,
            get: a,
            parts: vec![trade::Part { amount: coins(10), path: trade::path(&b, &[(0, a)]) }],
            limit: U256::ZERO,
            to: t.me(),
            deadline: u64::MAX,
        };
        let calls = t.with_approvals(ROUTER, &[(b, coins(10))], swap.call());
        let before = t.burned();
        assert!(t.send(calls));
        assert_eq!(t.asker().balance(&b, &BURN), coins(7).div(big(1000)));
        assert_eq!(t.burned(), before);
        let late = t.net.make(1, 1900);
        assert_eq!(t.net.add(late), Ok(true));
        let head = t.net.chain.head();
        assert!(head.block.txs.is_empty() && !head.burned.is_zero());
        assert_eq!(t.burned().wsub(before), head.burned);
        assert!(t.asker().balance(&b, &BURN).is_zero());

        // The market and the blocks count the same.
        let sum = (0..=head.block.header.number).fold(U256::ZERO, |s, n| s.wadd(t.net.chain.at(n).unwrap().burned));
        assert_eq!((sum, t.market().burned.since(0)[0]), (t.burned(), t.burned()));

        // Anybody can burn YIN by sending it there.
        assert!(t.send(vec![Call { to: BURN, value: coins(3), data: Vec::new() }]));
        assert_eq!(t.net.chain.head().burned, coins(3));
    });
}

fn balance(t: &Trader, who: &Address) -> U256 {
    t.net.chain.head_world().get(who).map_or(U256::ZERO, |a| a.balance)
}

#[test]
fn a_large_swap_goes_several_ways() {
    deep(|| {
        let mut t = Trader::new();
        let (a, b, c) = (t.token(coins(100_000)), t.token(coins(100_000)), t.token(coins(100_000)));
        assert!(t.symmetrical([YIN, a], [coins(1000), coins(1000)]));
        assert!(t.asymmetrical([WYIN, a], 500, (-6000, 6000), [coins(1000), coins(1000)]));
        assert!(t.asymmetrical([WYIN, a], 10_000, (-60_000, 60_000), [coins(1000), coins(1000)]));
        assert!(t.symmetrical([YIN, b], [coins(1000), coins(1000)]));
        // A hundredth of a pool makes the price about 1% worse, also for a token with
        // few digits.
        assert!(t.symmetrical([YIN, c], [coins(1000), U256::from_u64(20_000_000)]));
        for get in [b, c] {
            let impact = t.route(YIN, get, coins(10), true).unwrap().impact.unwrap();
            assert!((95..=102).contains(&impact), "{}", impact);
        }
        assert!(t.route(YIN, c, coins(1).div(U256::from_u64(100)), true).unwrap().impact.is_none());
        let [x, y] = low_first(a, b);
        assert!(t.symmetrical([x, y], [coins(1000), coins(1000)]));
        for (give, get, amount) in [(YIN, a, 900), (a, YIN, 1500), (b, a, 200)] {
            for exact_in in [true, false] {
                let r = t.route(give, get, coins(amount), exact_in).unwrap();
                assert!(r.ways.len() > 1, "{} {}", amount, exact_in);
                let sum = r.parts().iter().fold(U256::ZERO, |s, p| s.wadd(p.amount));
                assert_eq!(sum, coins(amount));
                assert_eq!(if exact_in { r.paid } else { r.got }, coins(amount));
                assert!(r.impact.unwrap() > 100);
                // No single pool does it as well.
                for p in t.market().with(&trade::in_pools(&give)).filter(|p| p.other(&trade::in_pools(&give)) == trade::in_pools(&get)) {
                    let mut one = (*t.market()).clone();
                    one.pools.iter_mut().filter(|q| q.at != p.at).for_each(|q| q.tokens = [[1; 20], [2; 20]]);
                    let alone = t.asker().route(&one, &give, &get, coins(amount), exact_in);
                    if let Some(alone) = alone {
                        assert!(if exact_in { alone.got < r.got } else { alone.paid > r.paid });
                    }
                }
                let had = [t.asker().balance(&give, &t.me()), t.asker().balance(&get, &t.me())];
                assert!(t.take(&r, give, get, 0));
                let has = [t.asker().balance(&give, &t.me()), t.asker().balance(&get, &t.me())];
                let paid = had[0].wsub(has[0]);
                // Fees for the gas come on top of YIN.
                assert!(paid >= r.paid && paid <= r.paid.wadd(if give == YIN { COIN_PART } else { U256::ZERO }));
                assert!(get == YIN || has[1].wsub(had[1]) == r.got);
            }
        }
        // There is no way, or not enough.
        assert_eq!(t.route(a, [5; 20], coins(1), true), None);
        assert_eq!(t.route(YIN, b, coins(5000), false), None);
        assert_eq!(t.route(a, a, coins(1), true), None);
        assert_eq!(t.route(YIN, WYIN, coins(1), true), None);
    });
}

/// More than a transaction's gas costs here.
const COIN_PART: U256 = U256::from_u64(100_000_000_000_000_000);

#[test]
fn liquidity_comes_back_with_its_fees() {
    deep(|| {
        let mut t = Trader::new();
        let a = t.token(coins(100_000));
        assert!(t.symmetrical([a, YIN], [coins(1000), coins(500)]));
        assert!(t.asymmetrical([WYIN, a], 3000, (-600, 600), [coins(100), coins(100)]));
        let held = t.asker().holdings(&t.market(), &t.me());
        assert_eq!(held.len(), 2);
        assert_eq!((held[0].id, held[1].id, held[1].range), (None, Some(1), Some((-600, 600))));
        // YIN comes first in each pool, whatever the order was.
        close(held[0].amounts[0], coins(500));
        close(held[0].amounts[1], coins(1000));
        close(held[1].amounts[0], coins(100));
        assert!(held[1].in_use() && held[1].fees == [U256::ZERO; 2]);
        // A price of 2 tokens for one YIN is one of half a YIN for a token.
        assert_eq!(held[0].now.price([18, 18]).unwrap(), coins(1).div(big(2)));
        assert_eq!(held[1].now.price([18, 18]).unwrap(), coins(1));

        // How much of the other token goes with an amount.
        let (low, high) = (root_at(-600), root_at(600));
        let other = other_amount(coins(10), root_at(0), low, high, false).unwrap();
        close(other, coins(10));
        let other = other_amount(coins(10), root_at(300), low, high, false).unwrap();
        close(other_amount(other, root_at(300), low, high, true).unwrap(), coins(10));
        assert_eq!(other_amount(coins(10), root_at(700), low, high, false), None);
        assert_eq!(other_amount(coins(10), root_at(700), low, high, true), Some(U256::ZERO));

        // Its fees are three quarters of what a swap pays.
        let route = |t: &Trader| t.route(YIN, a, coins(10), true).unwrap();
        let mut one = (*t.market()).clone();
        one.pools[0].tokens = [[1; 20], [2; 20]];
        let r = t.asker().route(&one, &YIN, &a, coins(10), true).unwrap();
        assert!(t.take(&r, YIN, a, 0));
        assert!(route(&t).got > U256::ZERO);
        let held = t.asker().holdings(&t.market(), &t.me());
        close(held[1].fees[0], coins(10).wmul(big(225)).div(big(100_000)));
        assert!(held[1].fees[1].is_zero());

        // Out with half of it, and then with all.
        let half = held[1].liquidity.shr(1);
        assert!(t.send(vec![trade::take_out(1, half, [U256::ZERO; 2], &t.me(), u64::MAX)]));
        let held = t.asker().holdings(&t.market(), &t.me());
        assert_eq!(held[1].fees, [U256::ZERO; 2]);
        assert!(t.send(trade_in(&t, 1, [WYIN, a], [coins(5), coins(5)])));
        let held = t.asker().holdings(&t.market(), &t.me());
        assert!(t.send(vec![trade::take_out(1, held[1].liquidity, [U256::ZERO; 2], &t.me(), u64::MAX)]));
        let pool = t.market().pools[0].at;
        let both = Both { tokens: [YIN, a], amounts: [U256::ZERO; 2], least: [U256::ZERO; 2], to: t.me(), deadline: u64::MAX };
        let calls = t.with_approvals(ROUTER, &[(pool, held[0].liquidity)], both.remove(held[0].liquidity));
        assert!(t.send(calls));
        assert!(t.asker().holdings(&t.market(), &t.me()).is_empty());
        for p in &t.market().pools {
            assert!(t.asker().balance(&WYIN, &p.at) < big(2000), "nothing but dust stays");
        }
    });
}

fn trade_in(t: &Trader, id: u64, tokens: [Address; 2], most: [U256; 2]) -> Vec<Call> {
    let call = trade::put_in(id, &tokens, most, [U256::ZERO; 2], u64::MAX);
    t.with_approvals(POSITIONS, &[(tokens[1], most[1])], call)
}

/// Either all calls of a transaction happen, or none.
#[test]
fn a_failed_swap_leaves_no_approval() {
    deep(|| {
        let mut t = Trader::new();
        let a = t.token(coins(1000));
        assert!(t.symmetrical([YIN, a], [coins(100), coins(100)]));
        let mut r = t.route(a, YIN, coins(1), true).unwrap();
        r.got = coins(2); // more than there is
        let had = t.asker().balance(&a, &t.me());
        assert!(!t.take(&r, a, YIN, 0));
        assert_eq!(t.asker().balance(&a, &t.me()), had);
        assert_eq!(t.asker().allow(&a, &t.me(), &ROUTER, U256::ONE).len(), 1);
        // The approval was for exactly the swap, so none is left after one either.
        let r = t.route(a, YIN, coins(1), true).unwrap();
        assert!(t.take(&r, a, YIN, 0));
        assert_eq!(t.asker().allow(&a, &t.me(), &ROUTER, U256::ONE).len(), 1);
        // What tools see of it is the swap.
        let head = t.net.chain.head();
        assert_eq!(head.block.txs[0].main_call().0, Some(ROUTER));
    });
}

/// Another branch of the chain and a restart know the same pools as a node that
/// saw nothing else.
#[test]
fn the_pools_follow_the_chain() {
    deep(|| {
        let path = format!("{}/yin-pools-{}.rlp", std::env::temp_dir().display(), std::process::id());
        let mut t = Trader::new();
        t.net.chain.open(&path).unwrap();
        let mut other = mined();
        let a = t.token(coins(100_000));
        assert!(t.symmetrical([YIN, a], [coins(100), coins(100)]));
        let r = t.route(YIN, a, coins(1), true).unwrap();
        assert!(t.take(&r, YIN, a, 100));
        for n in 1..=t.net.chain.head().block.header.number {
            assert_eq!(other.add(t.net.chain.at(n).unwrap().block.clone()), Ok(true));
        }
        assert_eq!(other.chain.market, t.net.chain.market);
        let common = t.market();
        // Here a pool and swaps come that the other branch never has.
        assert!(t.asymmetrical([WYIN, a], 3000, (-600, 600), [coins(10), coins(10)]));
        assert!(t.take(&r, YIN, a, 9000));
        assert!(t.market().pools.len() == 2 && *t.market() != *common);
        while other.chain.head().total_difficulty <= t.net.chain.head().total_difficulty {
            let block = other.make(2, 1);
            assert_eq!(other.add(block), Ok(true));
        }
        for n in t.net.chain.finalized.number + 1..=other.chain.head().block.header.number {
            let _ = t.net.chain.import(other.chain.at(n).unwrap().block.clone(), true);
        }
        same(&t.net.chain, &other.chain);
        assert_eq!((&t.market(), &t.market()), (&common, &other.chain.market));
        drop(t);
        let mut again = mined();
        again.chain.open(&path).unwrap();
        same(&again.chain, &other.chain);
        assert_eq!(again.chain.market, other.chain.market);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(format!("{}.receipts", path)).unwrap();
    });
}
