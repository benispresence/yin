//! Staking for time. The contract at `TIME` (contracts/YinTimeStaking.sol)
//! keeps the stakes, and this module ends its days: with the first block of a
//! new day, before that block's transactions, it mints the reward of the day
//! that is over, spreads it over the shares, raises the share rate, burns half
//! of the penalties, and lets shares begin and stop to count. No transaction
//! has to do any of this, and none can.

pub use crate::account::TIME;
use crate::config::Config;
use crate::crypto::keccak::keccak256_parts;
use crate::rules;
use crate::shares;
use crate::state::{Account, Address, State};
use crate::u256::U256;

// The slots of YinTimeStaking.sol
const TODAY: u64 = 0;
const SUPPLY: u64 = 1;
const PER_UNIT: u64 = 2;
const POOL: u64 = 3;
const BURNING: u64 = 4;
const ACTIVE: u64 = 5;
const PENDING: u64 = 6;
const RATE: u64 = 7;
const DAY_LENGTH: u64 = 8;
const DAY_ZERO: u64 = 9;
const PER_UNIT_AT: u64 = 10;
const ENDING: u64 = 11;
const LOCKED: u64 = 12;
const LAST_ID: u64 = 13;
const STAKES: u64 = 14;
const LISTS: u64 = 15;

fn slot(n: u64) -> U256 {
    U256::from_u64(n)
}

/// The slot of a mapping's entry.
fn entry(mapping: u64, key: U256) -> U256 {
    U256::from_be(&keccak256_parts(&[&key.to_be(), &slot(mapping).to_be()]))
}

/// What genesis writes into the contract, given all coins that it makes.
pub fn genesis(config: &Config, supply: U256) -> [(U256, U256); 4] {
    [
        (slot(SUPPLY), supply),
        (slot(RATE), shares::RATE_ONE),
        (slot(DAY_LENGTH), slot(config.day)),
        (slot(DAY_ZERO), slot(config.genesis_time)),
    ]
}

/// The number of the day at a time. Days count from genesis.
pub fn day_at(config: &Config, time: u64) -> u64 {
    time.saturating_sub(config.genesis_time) / config.day
}

/// Ends the days that are over at `time`. This runs before the first
/// transaction of every block.
pub fn open_day(state: &mut State, config: &Config, time: u64) {
    let day = day_at(config, time);
    let mut today = state.sload(&TIME, &slot(TODAY)).sat_u64();
    if day <= today {
        return;
    }
    while today < day {
        let [mut supply, mut per_unit, mut pool, burning, mut active, pending, mut rate] =
            [SUPPLY, PER_UNIT, POOL, BURNING, ACTIVE, PENDING, RATE].map(|n| state.sload(&TIME, &slot(n)));
        // Days on which nothing is staked change nothing, however many.
        let next = if active.is_zero() && pending.is_zero() { day } else { today + 1 };
        if !active.is_zero() {
            let pot = U256::from_u128(rules::day_reward(supply.to_u128().unwrap_or(u128::MAX))).wadd(pool);
            let earned = pot.shl(96).div(active.wadd(shares::reserve(supply, rate)));
            rate = shares::next_rate(rate, earned);
            per_unit = per_unit.wadd(earned);
            // Rounded up, so that the contract always has what it owes.
            let part = U256::ONE.shl(96);
            let paid = active.wmul(earned).wadd(part.wsub(U256::ONE)).div(part);
            let from_pool = pool.min(paid);
            let minted = paid.wsub(from_pool);
            pool = pool.wsub(from_pool);
            supply = supply.wadd(minted);
            state.credit(&TIME, minted);
        }
        if !burning.is_zero() {
            state.debit(&TIME, burning);
            supply = supply.wsub(burning);
        }
        let ending = entry(ENDING, slot(next));
        active = active.wadd(pending).wsub(state.sload(&TIME, &ending));
        for (n, v) in [
            (TODAY, slot(next)),
            (SUPPLY, supply),
            (PER_UNIT, per_unit),
            (POOL, pool),
            (BURNING, U256::ZERO),
            (ACTIVE, active),
            (PENDING, U256::ZERO),
            (RATE, rate),
        ] {
            state.sstore(&TIME, &slot(n), v);
        }
        state.sstore(&TIME, &entry(PER_UNIT_AT, slot(next)), per_unit);
        state.sstore(&TIME, &ending, U256::ZERO);
        today = next;
    }
    // Transactions begin with these values.
    state.end_transaction();
}

/// Counts the coins that a block made, and those that it burned.
pub fn count_supply(state: &mut State, made: U256, burned: U256) {
    let burned = burned.wadd(state.destroyed);
    let supply = state.sload(&TIME, &slot(SUPPLY)).wadd(made);
    state.sstore(&TIME, &slot(SUPPLY), supply.checked_sub(burned).unwrap_or(U256::ZERO));
}

// Reading the contract

/// The state of all time stakes together.
pub struct Totals {
    pub today: u64,
    /// All coins that there are.
    pub supply: U256,
    /// Penalties that go to the stakers at the end of the day.
    pub pool: U256,
    pub active: U256,
    pub pending: U256,
    /// The price of a share in wei.
    pub rate: U256,
    pub day_length: u64,
    pub day_zero: u64,
    /// The coins in open stakes.
    pub locked: U256,
    pub last_id: u64,
}

impl Totals {
    pub fn read(account: Option<&Account>) -> Option<Totals> {
        let a = account?;
        let v = |n: u64| a.slot(&slot(n));
        Some(Totals {
            today: v(TODAY).sat_u64(),
            supply: v(SUPPLY),
            pool: v(POOL),
            active: v(ACTIVE),
            pending: v(PENDING),
            rate: v(RATE),
            day_length: v(DAY_LENGTH).sat_u64().max(1),
            day_zero: v(DAY_ZERO).sat_u64(),
            locked: v(LOCKED),
            last_id: v(LAST_ID).sat_u64(),
        })
    }

    /// What the stakers share for today, if there are any.
    pub fn pot(&self) -> U256 {
        U256::from_u128(rules::day_reward(self.supply.to_u128().unwrap_or(u128::MAX))).wadd(self.pool)
    }

    /// When a day begins.
    pub fn time_of(&self, day: u64) -> u64 {
        self.day_zero.saturating_add(day.saturating_mul(self.day_length))
    }

    /// The units that a new stake would get.
    pub fn units_for(&self, amount: U256, days: u64) -> U256 {
        shares::units(shares::base(amount, self.rate), days)
    }

    /// What `more` new units would earn a day, if nothing else changes.
    pub fn day_payout(&self, more: U256) -> U256 {
        let all = self.active.wadd(self.pending).wadd(more).wadd(shares::reserve(self.supply, self.rate));
        self.pot().wmul(more).div(all)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeStake {
    pub id: u64,
    pub owner: Address,
    /// The first day that pays.
    pub first: u64,
    pub days: u64,
    /// The day on which somebody stopped the penalty for lateness, or 0.
    pub settled: u64,
    pub amount: U256,
    pub units: U256,
}

impl TimeStake {
    /// The first day on which it can end without a penalty.
    pub fn end(&self) -> u64 {
        self.first + self.days
    }

    pub fn state(&self, today: u64) -> &'static str {
        if today < self.first {
            "pending"
        } else if today < self.end() {
            "active"
        } else if self.settled == 0 && today > self.end() + GRACE_DAYS {
            "late"
        } else {
            "finished"
        }
    }
}

/// How many days after its end a stake begins to lose coins.
pub const GRACE_DAYS: u64 = 14;

/// How many days' payout somebody loses who ends a stake early.
pub fn penalty_days(days: u64) -> u64 {
    days.div_ceil(2).max(90)
}

/// The data of a call to one of the contract's functions with one number.
pub fn call(function: &str, number: u64) -> Vec<u8> {
    let mut out = crate::crypto::keccak::keccak256(function.as_bytes())[..4].to_vec();
    out.extend_from_slice(&slot(number).to_be());
    out
}

pub fn stake(contract: &Account, id: u64) -> Option<TimeStake> {
    let at = entry(STAKES, slot(id));
    // Packed from the low end: owner (160 bits), first day (40), days (16) and
    // the settled day (40). Then the amount and the base, of 128 bits each.
    let packed = contract.slot(&at);
    if packed.is_zero() {
        return None;
    }
    let high = packed.shr(160).0;
    let amounts = contract.slot(&at.wadd(U256::ONE)).0;
    let days = high[0] >> 40 & 0xffff;
    let base = U256([amounts[2], amounts[3], 0, 0]);
    Some(TimeStake {
        id,
        owner: packed.to_address(),
        first: high[0] & ((1 << 40) - 1),
        days,
        settled: high[0] >> 56 | (high[1] & 0xffff_ffff) << 8,
        amount: U256([amounts[0], amounts[1], 0, 0]),
        units: shares::units(base, days),
    })
}

/// Up to `most` stakes of an account.
pub fn stakes_of(contract: &Account, owner: &Address, most: u64) -> Vec<TimeStake> {
    let list = entry(LISTS, U256::from_address(owner));
    let count = contract.slot(&list).sat_u64().min(most);
    let first = U256::from_be(&crate::crypto::keccak::keccak256(&list.to_be()));
    (0..count).filter_map(|i| stake(contract, contract.slot(&first.wadd(slot(i))).sat_u64())).collect()
}
