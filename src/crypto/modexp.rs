//! Modular exponentiation of large integers, for the precompile at 0x05.

use crate::u256::{div_rem_limbs, mac};

fn to_limbs(be: &[u8]) -> Vec<u64> {
    let mut out = vec![0u64; be.len().div_ceil(8).max(1)];
    for (i, b) in be.iter().rev().enumerate() {
        out[i / 8] |= (*b as u64) << (8 * (i % 8));
    }
    out
}

fn mul(a: &[u64], b: &[u64]) -> Vec<u64> {
    let mut out = vec![0u64; a.len() + b.len()];
    for i in 0..a.len() {
        if a[i] == 0 {
            continue;
        }
        let mut carry = 0;
        for j in 0..b.len() {
            let (l, h) = mac(out[i + j], a[i], b[j], carry);
            out[i + j] = l;
            carry = h;
        }
        out[i + b.len()] = carry;
    }
    out
}

/// base ^ exp mod modulus, as big-endian bytes of the modulus's length.
pub fn modexp(base: &[u8], exp: &[u8], modulus: &[u8]) -> Vec<u8> {
    let size = modulus.len();
    let m = to_limbs(modulus);
    if m.iter().all(|x| *x == 0) {
        return vec![0; size];
    }
    let (_, b) = div_rem_limbs(&to_limbs(base), &m);
    let (_, mut acc) = div_rem_limbs(&[1], &m);
    let mut started = false;
    for byte in exp {
        for i in (0..8).rev() {
            if started {
                acc = div_rem_limbs(&mul(&acc, &acc), &m).1;
            }
            if (byte >> i) & 1 == 1 {
                acc = div_rem_limbs(&mul(&acc, &b), &m).1;
                started = true;
            }
        }
    }
    let mut out = vec![0u8; size];
    for i in 0..size {
        let limb = acc.get(i / 8).copied().unwrap_or(0);
        out[size - 1 - i] = (limb >> (8 * (i % 8))) as u8;
    }
    out
}
