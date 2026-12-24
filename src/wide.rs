//! The sums and products of 256-bit numbers, of which every balance is made.
//! A number is four limbs of 64 bits, the lowest first.

const BASE: u128 = 18_446_744_073_709_551_616;

/// a + b + carry
pub fn adc(a: u64, b: u64, carry: bool) -> (u64, bool) {
    let sum = a as u128 + b as u128 + (if carry { 1 } else { 0 });
    ((sum % BASE) as u64, sum >= BASE)
}

/// a - b - borrow
pub fn sbb(a: u64, b: u64, borrow: bool) -> (u64, bool) {
    let less = b as u128 + (if borrow { 1 } else { 0 });
    if a as u128 >= less {
        ((a as u128 - less) as u64, false)
    } else {
        ((BASE + a as u128 - less) as u64, true)
    }
}

/// a * b + add + carry, as its low and its high limb
pub fn mac(add: u64, a: u64, b: u64, carry: u64) -> (u64, u64) {
    let sum = add as u128 + a as u128 * b as u128 + carry as u128;
    ((sum % BASE) as u64, (sum / BASE) as u64)
}

/// a + b, and whether it is 2^256 or more.
pub fn add(a0: u64, a1: u64, a2: u64, a3: u64, b0: u64, b1: u64, b2: u64, b3: u64) -> ((u64, u64), (u64, u64), bool) {
    let (r0, c) = adc(a0, b0, false);
    let (r1, c) = adc(a1, b1, c);
    let (r2, c) = adc(a2, b2, c);
    let (r3, c) = adc(a3, b3, c);
    ((r0, r1), (r2, r3), c)
}

/// a - b, and whether b is more than a.
pub fn sub(a0: u64, a1: u64, a2: u64, a3: u64, b0: u64, b1: u64, b2: u64, b3: u64) -> ((u64, u64), (u64, u64), bool) {
    let (r0, c) = sbb(a0, b0, false);
    let (r1, c) = sbb(a1, b1, c);
    let (r2, c) = sbb(a2, b2, c);
    let (r3, c) = sbb(a3, b3, c);
    ((r0, r1), (r2, r3), c)
}

/// a * b + r for one limb a: four limbs and a fifth.
fn row(a: u64, b0: u64, b1: u64, b2: u64, b3: u64, r0: u64, r1: u64, r2: u64, r3: u64) -> ((u64, u64), (u64, u64), u64) {
    let (s0, c) = mac(r0, a, b0, 0);
    let (s1, c) = mac(r1, a, b1, c);
    let (s2, c) = mac(r2, a, b2, c);
    let (s3, c) = mac(r3, a, b3, c);
    ((s0, s1), (s2, s3), c)
}

/// a * b, as its low and its high 256 bits
pub fn mul(
    a0: u64, a1: u64, a2: u64, a3: u64, b0: u64, b1: u64, b2: u64, b3: u64,
) -> (((u64, u64), (u64, u64)), ((u64, u64), (u64, u64))) {
    let ((r0, r1), (r2, r3), r4) = row(a0, b0, b1, b2, b3, 0, 0, 0, 0);
    let ((r1, r2), (r3, r4), r5) = row(a1, b0, b1, b2, b3, r1, r2, r3, r4);
    let ((r2, r3), (r4, r5), r6) = row(a2, b0, b1, b2, b3, r2, r3, r4, r5);
    let ((r3, r4), (r5, r6), r7) = row(a3, b0, b1, b2, b3, r3, r4, r5, r6);
    (((r0, r1), (r2, r3)), ((r4, r5), (r6, r7)))
}

/// Whether a is less than b.
pub fn less(a0: u64, a1: u64, a2: u64, a3: u64, b0: u64, b1: u64, b2: u64, b3: u64) -> bool {
    if a3 != b3 {
        a3 < b3
    } else if a2 != b2 {
        a2 < b2
    } else if a1 != b1 {
        a1 < b1
    } else {
        a0 < b0
    }
}
