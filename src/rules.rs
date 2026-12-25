//! The rules that keep the chain's promises, as functions of plain numbers.
//! `verified/` holds these functions with their contracts, and the proofs.

/// The least number of blocks between two checkpoints.
pub const EPOCH: u64 = 32;
/// The most votes of a block.
pub const MAX_VOTES: u64 = 64;

/// The blocks from a checkpoint to the next one, by the number of validators.
/// There is room for every vote twice.
pub fn epoch_blocks(validators: u64) -> u64 {
    EPOCH * (validators / (EPOCH * MAX_VOTES / 2) + 1)
}

/// Whether `votes` is at least two thirds of `all`, without rounding.
pub fn two_thirds(votes: u128, all: u128) -> bool {
    votes >= all - all / 3
}

/// Whether a vote from epoch `source` to epoch `target` makes its source final:
/// only if the target is the very next checkpoint.
pub fn finalizes(source: u64, target: u64) -> bool {
    target > source && target - source == 1
}

/// Whether one validator may be slashed for two votes, by the epochs of their
/// checkpoints: they have different targets for one epoch, or one surrounds the
/// other.
pub fn votes_clash(source: u64, target: u64, other_source: u64, other_target: u64, same_target: bool) -> bool {
    (target == other_target && !same_target)
        || (source < other_source && other_target < target)
        || (other_source < source && target < other_target)
}

/// Whether a key that last voted from `last_source` to `last_target` may sign
/// a vote from `source` to `target`.
pub fn may_vote(last_source: u64, last_target: u64, source: u64, target: u64) -> bool {
    target > last_target && source >= last_source
}

/// Whether a key that last proposed at `last_height` in `last_round` may sign
/// a proposal for this turn.
pub fn may_propose(last_height: u64, last_round: u64, height: u64, round: u64) -> bool {
    height > last_height || (height == last_height && round > last_round)
}

/// The count of a key's signatures after one more, unless it has reached the
/// limit.
pub fn count_signature(used: u64, limit: u64) -> Option<u64> {
    if used < limit { Some(used + 1) } else { None }
}

/// Whose turn it is: the place of the validator whose stake covers `draw`,
/// when all stakes stand in a row. Without one, this is the row's length.
pub fn pick(stakes: &[u128], draw: u128) -> usize {
    let mut rest = draw;
    let mut place = 0;
    for &stake in stakes {
        if rest < stake {
            return place;
        }
        rest -= stake;
        place += 1;
    }
    place
}

/// The gas that a transaction pays for: refunds take off up to a fifth of what
/// it spent, its size sets a floor, and it never pays for more than its limit.
pub fn charge(spent: u64, refund: u64, floor: u64, limit: u64) -> u64 {
    let most = spent / 5;
    let less = if refund < most { refund } else { most };
    let left = spent - less;
    let due = if left < floor { floor } else { left };
    if due < limit { due } else { limit }
}

/// What each day of a time stake counts for, by the days that it was started
/// for: 1820 for one day and 1 more for every further day, up to three times
/// as much. So longer pays better, and the amount changes nothing.
pub fn weight(days: u64) -> u64 {
    if days <= 1 {
        1820
    } else if days <= 3640 {
        1819 + days
    } else {
        5460
    }
}

/// The most that a day can make for the time stakes, by all coins that there
/// are at its beginning. The blocks of the day can make twice as much. So a day
/// adds at most 99 millionths, and 366 days at most 3.69%. The product can't
/// overflow, as it is made in two parts.
pub fn day_part(supply: u128) -> u128 {
    supply / 1_000_000 * 33 + supply % 1_000_000 * 33 / 1_000_000
}

/// What a block of the launch makes on top: `first` for the first ones, and less
/// with each block, until the transition is over.
pub fn launch(height: u64, transition: u64, first: u64) -> u128 {
    if height >= transition {
        return 0;
    }
    first as u128 * (transition - height) as u128 / transition as u128
}
