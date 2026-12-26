//! Prices of asymmetrical pools: a pool knows the square root of its price,
//! times 2^96, and liquidity begins and ends at ticks. Tick t is the price
//! 1.0001^t. The contracts calculate with the same numbers
//! (contracts/exchange/uniswap/TickMath.sol).

use crate::u256::{div_rem_limbs, U256};

/// The lowest tick is minus this.
pub const MAX_TICK: i32 = 887_272;

/// a * b / d, rounded down, or None if it is 2^256 or more.
pub fn mul_div(a: U256, b: U256, d: U256) -> Option<U256> {
    if d.is_zero() {
        return None;
    }
    let (q, _) = div_rem_limbs(&a.full_mul(b), &d.0);
    if q.iter().skip(4).any(|l| *l != 0) {
        return None;
    }
    let limb = |i: usize| q.get(i).copied().unwrap_or(0);
    Some(U256([limb(0), limb(1), limb(2), limb(3)]))
}

/// The square root of a number, rounded down.
pub fn root(v: U256) -> U256 {
    if v.is_zero() {
        return v;
    }
    let mut x = U256::ONE.shl((v.bits() as u64).div_ceil(2));
    loop {
        let y = x.wadd(v.div(x)).shr(1);
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// The factors of the 20 bits of a tick, as in Uniswap's TickMath.
const FACTORS: [u128; 20] = [
    0xfffcb933bd6fad37aa2d162d1a594001,
    0xfff97272373d413259a46990580e213a,
    0xfff2e50f5f656932ef12357cf3c7fdcc,
    0xffe5caca7e10e4e61c3624eaa0941cd0,
    0xffcb9843d60f6159c9db58835c926644,
    0xff973b41fa98c081472e6896dfb254c0,
    0xff2ea16466c96a3843ec78b326b52861,
    0xfe5dee046a99a2a811c461f1969c3053,
    0xfcbe86c7900a88aedcffc83b479aa3a4,
    0xf987a7253ac413176f2b074cf7815e54,
    0xf3392b0822b70005940c7a398e4b70f3,
    0xe7159475a2c29b7443b29c7fa6e889d9,
    0xd097f3bdfd2022b8845ad8f792aa5825,
    0xa9f746462d870fdf8a65dc1f90e061e5,
    0x70d869a156d2a1b890bb3df62baf32f7,
    0x31be135f97d08fd981231505542fcfa6,
    0x9aa508b5b7a84e1c677de54f3e99bc9,
    0x5d6af8dedb81196699c329225ee604,
    0x2216e584f5fa1ea926041bedfe98,
    0x48a170391f7dc42444e8fa2,
];

/// The square root of the price at a tick, times 2^96.
pub fn root_at(tick: i32) -> U256 {
    let size = tick.unsigned_abs().min(MAX_TICK as u32);
    let mut ratio = U256::ONE.shl(128);
    for (i, f) in FACTORS.iter().enumerate() {
        if size >> i & 1 == 1 {
            ratio = ratio.wmul(U256::from_u128(*f)).shr(128);
        }
    }
    if tick > 0 {
        ratio = U256::ZERO.not().div(ratio);
    }
    // Rounded up, so that `tick_at` finds the same tick again.
    let rest = !ratio.and(U256::from_u64(u32::MAX as u64)).is_zero();
    ratio.shr(32).wadd(if rest { U256::ONE } else { U256::ZERO })
}

/// The highest tick whose price is not above this one.
pub fn tick_at(root: U256) -> i32 {
    let (mut low, mut high) = (-MAX_TICK, MAX_TICK);
    while low < high {
        let mid = low + (high - low + 1) / 2;
        if root_at(mid) <= root {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}

/// The root of the price `up / down`, times 2^96, within what a pool can have.
pub fn root_of(up: U256, down: U256) -> Option<U256> {
    if up.is_zero() || down.is_zero() {
        return None;
    }
    // As many bits as fit: an even number, so that the root of 2^shift is exact.
    let size = up.bits() as i64 - down.bits() as i64;
    let shift = ((250 - size) / 2 * 2).clamp(0, 192 + 254) as u64;
    let (first, rest) = (shift.min(255 - up.bits() as u64), shift - shift.min(255 - up.bits() as u64));
    let v = mul_div(up.shl(first), if rest < 256 { U256::ONE.shl(rest) } else { return None }, down)?;
    let r = root(v);
    let r = if shift / 2 >= 96 { r.shr(shift / 2 - 96) } else { r.shl(96 - shift / 2) };
    Some(r.max(root_at(-MAX_TICK)).min(root_at(MAX_TICK).wsub(U256::ONE)))
}

/// How much of token 1 an amount of token 0 needs next to it between two
/// prices, if the price is `now`, or the other way round for `back`. None if it
/// takes none of the given token.
pub fn other_amount(amount: U256, now: U256, low: U256, high: U256, back: bool) -> Option<U256> {
    let now = now.max(low).min(high);
    let one = U256::ONE.shl(96);
    if back {
        // liquidity = amount / (now - low)
        let liquidity = mul_div(amount, one, now.checked_sub(low)?)?;
        mul_div(mul_div(liquidity, high.wsub(now), high)?, one, now)
    } else {
        // liquidity = amount * now * high / (high - now)
        let liquidity = mul_div(amount, mul_div(now, high, one)?, high.checked_sub(now)?)?;
        mul_div(liquidity, now.wsub(low), one)
    }
}
