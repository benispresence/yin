//! Which blocks are proof of work and which are proof of stake.
//!
//! The chain starts with proof of work alone. Over the transition, the share of
//! proof of stake grows with every block along a straight line, from none to
//! one half, and it stays at one half from then on. For a transition of T
//! blocks, the share at block n is min(n, T) / 2T.
//!
//! No randomness decides which blocks these are. Block n is proof of stake if
//! the sum of all shares up to n reaches a new whole number there. So after any
//! block, the count of proof-of-stake blocks is exactly the sum of the shares,
//! rounded down: miners and stakers can both see their blocks in advance, and
//! neither can influence them.

/// Sums of shares are counted in units of 1 / 4T, which keeps them whole.
fn units(height: u64, transition: u64) -> u128 {
    let (n, t) = (height as u128, transition as u128);
    if n <= t {
        // 2 * (1 + 2 + .. + n)
        n * (n + 1)
    } else {
        t * (t + 1) + 2 * t * (n - t)
    }
}

/// How many of the blocks 1 to `height` are proof of stake.
pub fn stake_blocks(height: u64, transition: u64) -> u64 {
    if transition == 0 {
        return height / 2;
    }
    (units(height, transition) / (4 * transition as u128)) as u64
}

/// Whether the block at `height` is proof of stake. Genesis is not.
pub fn is_stake(height: u64, transition: u64) -> bool {
    height > 0 && stake_blocks(height, transition) > stake_blocks(height - 1, transition)
}

/// The share of proof of stake at `height`, in millionths.
pub fn stake_share_ppm(height: u64, transition: u64) -> u64 {
    if height >= transition {
        return 500_000;
    }
    (height as u128 * 500_000 / transition as u128) as u64
}
