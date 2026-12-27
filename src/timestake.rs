//! Stakes, and the budget of new coins. The contract at `TIME`
//! (contracts/YinStake.sol) keeps the stakes, and this module ends its
//! days: with the first block of a new day, before that block's transactions, it
//! mints what the stakes earned on the day that is over, raises the share rate,
//! burns half of the penalties, and lets shares and validators begin and stop to
//! count. No transaction has to do any of this, and none can.
//!
//! It also decides how much a day can make at all: 99 millionths of all coins,
//! which is 3.69% in 366 days (`a_year_makes_at_most` in verified/proofs). A
//! third is for the stakes and two thirds are for the blocks. What isn't
//! earned is never made. Only the blocks of the launch make more.

pub use crate::account::TIME;
use crate::config::Config;
use crate::crypto::keccak::keccak256_parts;
use crate::rules;
use crate::shares;
use crate::stake;
use crate::state::{Account, Address, State};
use crate::u256::U256;

// The slots of YinStake.sol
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
const EARNING: u64 = 10;
const DAY_PART: u64 = 11;
const BLOCK_POT: u64 = 12;
const PER_UNIT_AT: u64 = 13;
const ENDING: u64 = 14;
const LOCKED: u64 = 15;
const LAST_ID: u64 = 16;
const STAKES: u64 = 17;
const LISTS: u64 = 18;
/// Who may move one stake, and who may move all of an owner's.
pub const APPROVALS: (u64, u64) = (19, 20);

pub fn slot(n: u64) -> U256 {
    U256::from_u64(n)
}

/// The slot of an entry of the mapping at `mapping`.
pub fn entry(mapping: U256, key: U256) -> U256 {
    U256::from_be(&keccak256_parts(&[&key.to_be(), &mapping.to_be()]))
}

/// The slot of a list's first entry.
pub fn first_of(list: U256) -> U256 {
    U256::from_be(&crate::crypto::keccak::keccak256(&list.to_be()))
}

/// What the stakes can get for a day that begins with so many coins.
pub fn day_part(supply: U256) -> U256 {
    U256::from_u128(rules::day_part(supply.to_u128().unwrap_or(u128::MAX)))
}

/// What genesis writes into the contract, given all coins that it makes and the
/// stakes of its validators, which begin at once.
pub fn genesis(config: &Config, supply: U256) -> Vec<(U256, U256)> {
    let mut out = Vec::new();
    let (mut active, mut locked) = (U256::ZERO, U256::ZERO);
    let days = shares::MAX_DAYS;
    let mut lists: Vec<(Address, Vec<u64>)> = Vec::new();
    for (i, (owner, _)) in config.validators.iter().enumerate() {
        let id = i as u64 + 1;
        let amount = config.genesis_stake;
        let place = match lists.iter_mut().find(|l| l.0 == *owner) {
            Some(l) => {
                l.1.push(id);
                l.1.len() as u64 - 1
            }
            None => {
                lists.push((*owner, vec![id]));
                0
            }
        };
        let at = entry(slot(STAKES), slot(id));
        // The first share rate makes the base of a stake equal to its amount.
        let packed = U256::from_address(owner).wadd(slot(1 | days << 40).shl(160));
        out.push((at, packed));
        out.push((at.wadd(slot(1)), amount.wadd(amount.shl(128))));
        out.push((at.wadd(slot(2)), slot(place).wadd(slot(1 + days).shl(64))));
        active = active.wadd(shares::units(amount, days));
        locked = locked.wadd(amount);
    }
    for (owner, ids) in &lists {
        let list = entry(slot(LISTS), U256::from_address(owner));
        out.push((list, slot(ids.len() as u64)));
        for (i, id) in ids.iter().enumerate() {
            out.push((first_of(list).wadd(slot(i as u64)), slot(*id)));
        }
    }
    let part = day_part(supply);
    out.extend([
        (slot(TODAY), U256::ONE),
        (slot(SUPPLY), supply),
        (slot(ACTIVE), active),
        (slot(RATE), shares::RATE_ONE),
        (slot(DAY_LENGTH), slot(config.day)),
        (slot(EARNING), shares::earned(part, active, shares::whole(supply, shares::RATE_ONE))),
        (slot(DAY_PART), part),
        (slot(BLOCK_POT), part.wmul(slot(2))),
        (entry(slot(ENDING), slot(1 + days)), active),
        (slot(LOCKED), locked),
        (slot(LAST_ID), slot(config.validators.len() as u64)),
    ]);
    out
}

/// Ends the days that are over at `time`. This runs before the first transaction
/// of every block. Returns the validators for whom something began or ended.
pub fn open_day(state: &mut State, time: u64) -> Vec<u32> {
    let mut changed = Vec::new();
    let mut load = |n: u64| state.sload(&TIME, &slot(n));
    let (mut today, length) = (load(TODAY).sat_u64(), load(DAY_LENGTH).sat_u64().max(1));
    let mut zero = load(DAY_ZERO).sat_u64();
    if zero == 0 {
        // Day 1 begins with the first block.
        zero = time.saturating_sub(length);
        state.sstore(&TIME, &slot(DAY_ZERO), slot(zero));
    }
    let day = time.saturating_sub(zero) / length;
    if day <= today {
        state.end_transaction();
        return changed;
    }
    let last_change = stake::last_change(state);
    while today < day {
        let [mut supply, mut per_unit, mut pool, burning, mut active, pending, mut rate, part] =
            [SUPPLY, PER_UNIT, POOL, BURNING, ACTIVE, PENDING, RATE, DAY_PART].map(|n| state.sload(&TIME, &slot(n)));
        // Days on which nothing is staked change nothing, however many.
        let quiet = active.is_zero() && pending.is_zero() && today >= last_change;
        let next = if quiet { day } else { today + 1 };
        if !active.is_zero() {
            let earned = shares::earned(part.wadd(pool), active, shares::whole(supply, rate));
            rate = shares::next_rate(rate, earned);
            per_unit = per_unit.wadd(earned);
            // Rounded up, so that the contract always has what it owes.
            let one = U256::ONE.shl(96);
            let paid = active.wmul(earned).wadd(one.wsub(U256::ONE)).div(one);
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
        let ending = entry(slot(ENDING), slot(next));
        active = active.wadd(pending).wsub(state.sload(&TIME, &ending));
        let part = day_part(supply);
        for (n, v) in [
            (TODAY, slot(next)),
            (SUPPLY, supply),
            (PER_UNIT, per_unit),
            (POOL, pool),
            (BURNING, U256::ZERO),
            (ACTIVE, active),
            (PENDING, U256::ZERO),
            (RATE, rate),
            (EARNING, shares::earned(part.wadd(pool), active, shares::whole(supply, rate))),
            (DAY_PART, part),
            (BLOCK_POT, part.wmul(slot(2))),
        ] {
            state.sstore(&TIME, &slot(n), v);
        }
        state.sstore(&TIME, &entry(slot(PER_UNIT_AT), slot(next)), per_unit);
        state.sstore(&TIME, &ending, U256::ZERO);
        if !quiet {
            changed.extend(stake::open_day(state, next));
        }
        today = next;
    }
    // Transactions begin with these values.
    state.end_transaction();
    changed
}

/// The number of the current day.
pub fn today(state: &mut State) -> u64 {
    state.sload(&TIME, &slot(TODAY)).sat_u64()
}

/// The coins that a block may make, taken from what the blocks of its day can
/// still make. If blocks come faster than they should, each one gets less, and
/// the day never makes more. A block of the launch makes some on top.
pub fn block_reward(state: &mut State, config: &Config, height: u64, time: u64) -> U256 {
    let [today, zero, part, pot] = [TODAY, DAY_ZERO, DAY_PART, BLOCK_POT].map(|n| state.sload(&TIME, &slot(n)));
    let end = zero.sat_u64().saturating_add((today.sat_u64() + 1).saturating_mul(config.day));
    let left = end.saturating_sub(time);
    let full = part.wmul(slot(2 * config.slot)).div(slot(config.day));
    let reward = pot.wmul(slot(config.slot)).div(slot(left.max(config.slot))).min(full);
    state.sstore(&TIME, &slot(BLOCK_POT), pot.wsub(reward));
    reward.wadd(U256::from_u128(rules::launch(height, config.transition, config.launch)))
}

/// The part of a proof-of-stake block's reward that so many units earn.
pub fn stakers_part(state: &mut State, reward: U256, units: U256) -> U256 {
    let [supply, rate] = [SUPPLY, RATE].map(|n| state.sload(&TIME, &slot(n)));
    shares::part(reward, units, units, shares::whole(supply, rate))
}

/// Counts the coins that a block made, and those that it burned.
pub fn count_supply(state: &mut State, made: U256, burned: U256) {
    let burned = burned.wadd(state.destroyed);
    let supply = state.sload(&TIME, &slot(SUPPLY)).wadd(made);
    state.sstore(&TIME, &slot(SUPPLY), supply.checked_sub(burned).unwrap_or(U256::ZERO));
}

// Reading the contract

/// The state of all stakes together.
#[derive(Clone, Copy)]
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
    /// What the stakes can get for today, without the penalties. The blocks
    /// of a day can make twice as much.
    pub part: U256,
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
            part: v(DAY_PART),
            day_length: v(DAY_LENGTH).sat_u64().max(1),
            day_zero: v(DAY_ZERO).sat_u64(),
            locked: v(LOCKED),
            last_id: v(LAST_ID).sat_u64(),
        })
    }

    /// What the stakers would share for today if all coins were staked for the
    /// longest time.
    pub fn pot(&self) -> U256 {
        self.part.wadd(self.pool)
    }

    /// The units that there would be then.
    pub fn whole(&self) -> U256 {
        shares::whole(self.supply, self.rate)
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
        shares::part(self.pot(), more, self.next_units().wadd(more), self.whole())
    }

    /// The units that count from tomorrow on, unless a stake is over by then.
    pub fn next_units(&self) -> U256 {
        self.active.wadd(self.pending)
    }

    /// The ratio that the yield follows: these units, compared with all that
    /// there would be if all coins were staked for the longest time. In
    /// hundredths of a percent.
    pub fn ratio(&self, units: U256) -> u64 {
        units.wmul(slot(10_000)).div(self.whole().max(U256::ONE)).sat_u64()
    }

    /// What a new stake would earn in 365 days if so many units shared each
    /// day's part, in hundredths of a percent of its amount. Penalties are extra:
    /// there may be none tomorrow.
    pub fn yearly(&self, days: u64, units: U256) -> u64 {
        let coin = shares::RATE_ONE;
        yearly(shares::part(self.part, self.units_for(coin, days), units, self.whole()), coin)
    }

    /// The same, but with a million coins if there are none yet, to show what
    /// will pay how much.
    pub fn with_coins(&self) -> Totals {
        let some = shares::RATE_ONE.wmul(slot(1_000_000));
        if self.supply.is_zero() { Totals { supply: some, part: day_part(some), ..*self } } else { *self }
    }

    /// What a stake earns now in 365 days, in hundredths of a percent of its
    /// amount. None once it is over.
    pub fn yearly_of(&self, s: &TimeStake) -> Option<u64> {
        let units = match s.state(self.today) {
            "pending" => self.next_units(),
            "active" => self.active,
            _ => return None,
        };
        Some(yearly(shares::part(self.part, s.units, units, self.whole()), s.amount))
    }
}

/// What earns so much a day earns in 365 days, in hundredths of a percent.
fn yearly(daily: U256, amount: U256) -> u64 {
    daily.wmul(slot(365 * 10_000)).div(amount.max(U256::ONE)).sat_u64()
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
    /// The day until which it can't be given away, or 0 if it never validated.
    pub locked_until: u64,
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

/// The data of a call to one of the contracts' functions.
pub fn call_with(function: &str, words: &[U256]) -> Vec<u8> {
    let mut out = crate::crypto::keccak::keccak256(function.as_bytes())[..4].to_vec();
    for w in words {
        out.extend_from_slice(&w.to_be());
    }
    out
}

/// The same with one number.
pub fn call(function: &str, number: u64) -> Vec<u8> {
    call_with(function, &[slot(number)])
}

pub fn stake(contract: &Account, id: u64) -> Option<TimeStake> {
    let at = entry(slot(STAKES), slot(id));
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
        locked_until: contract.slot(&at.wadd(slot(2))).shr(64).0[0] & ((1 << 40) - 1),
    })
}

/// Up to `most` stakes of an account.
pub fn stakes_of(contract: &Account, owner: &Address, most: u64) -> Vec<TimeStake> {
    let list = entry(slot(LISTS), U256::from_address(owner));
    let count = contract.slot(&list).sat_u64().min(most);
    let first = first_of(list);
    (0..count).filter_map(|i| stake(contract, contract.slot(&first.wadd(slot(i))).sat_u64())).collect()
}
