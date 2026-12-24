//! The shares of time stakes, as contracts/YinTimeStaking.sol counts them. The
//! node and the wallet show with these what a stake would get. The contract
//! does the same arithmetic itself, and tests compare the two.

pub use crate::account::MAX_DAYS;
use crate::rules;
use crate::u256::U256;

/// The weight of a day of the shortest stake.
pub const WEIGHT_ONE: u64 = 1820;
/// The unit of the share rate, and its first value.
pub const RATE_ONE: U256 = U256::from_u64(1_000_000_000_000_000_000);

/// Units that always count and belong to nobody: what a tenth of the supply buys
/// for one day. Nobody gets their part of the reward. So less is minted when
/// few stake, and a day never pays more than 0.1% to the shortest stakes and
/// 0.3% to the longest.
pub fn reserve(supply: U256, rate: U256) -> U256 {
    supply.wmul(RATE_ONE).div(U256::from_u64(10)).div(rate).wmul(U256::from_u64(WEIGHT_ONE))
}

/// The share rate after a day on which each unit earned `earned` / 2^96 wei. It
/// rises by what the longest stakes got for their base, rounded up. So what a
/// stake pays out never buys more base than the stake had.
pub fn next_rate(rate: U256, earned: U256) -> U256 {
    let part = U256::ONE.shl(96);
    let most = earned.wmul(U256::from_u64(rules::weight(MAX_DAYS))).wmul(RATE_ONE);
    rate.wadd(most.wadd(part.wsub(U256::ONE)).div(part))
}

/// The base of a new stake: how many times its amount pays the share rate.
pub fn base(amount: U256, rate: U256) -> U256 {
    amount.wmul(RATE_ONE).div(rate)
}

pub fn units(base: U256, days: u64) -> U256 {
    base.wmul(U256::from_u64(rules::weight(days)))
}

/// Units as shares with 18 decimal places. One share is what 1 YIN bought for
/// one day at the first share rate.
pub fn shares(units: U256) -> U256 {
    units.div(U256::from_u64(WEIGHT_ONE))
}

/// How much more each day of a stake of `days` counts than that of one day, in
/// hundredths of a percent.
pub fn bonus(days: u64) -> u64 {
    (rules::weight(days) - WEIGHT_ONE) * 10_000 / WEIGHT_ONE
}

/// What part of the payout of one stake of `whole` days somebody gets who
/// stakes the same coins for `each` days over and over in that time, in
/// thousandths. This is for days that all pay the same. Stakes that begin after
/// a day that paid buy fewer shares than this assumes, never more.
pub fn over_and_over(each: u64, whole: u64) -> u64 {
    let mut paid = 0;
    let mut left = whole;
    while left > 0 {
        let days = each.min(left);
        paid += days * rules::weight(days);
        // The day on which one stake ends and the next one starts pays nothing.
        left = (left - days).saturating_sub(1);
    }
    paid * 1000 / (whole * rules::weight(whole)).max(1)
}
