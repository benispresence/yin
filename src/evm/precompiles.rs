//! The precompiled contracts at 0x01 to 0x09 and 0x100.

use super::{Evm, Exit, Message, Outcome};
use crate::crypto::{blake2, bn254, curve, modexp, ripemd, sha2};
use crate::state::Address;
use crate::u256::U256;

fn number(a: &Address) -> Option<u32> {
    if a[..18].iter().any(|b| *b != 0) { None } else { Some(((a[18] as u32) << 8) | a[19] as u32) }
}

pub fn exists(a: &Address) -> bool {
    matches!(number(a), Some(1..=9) | Some(0x100))
}

/// The precompiles that Ethereum has at Osaka and Yin does not.
pub fn ethereum_only(a: &Address) -> bool {
    matches!(number(a), Some(0x0a..=0x11))
}

pub fn all(ethereum: bool) -> Vec<Address> {
    let mut out = Vec::new();
    for n in 1..=0x100u32 {
        let mut a = [0u8; 20];
        a[18] = (n >> 8) as u8;
        a[19] = n as u8;
        if exists(&a) || (ethereum && ethereum_only(&a)) {
            out.push(a);
        }
    }
    out
}

fn words(len: usize) -> u64 {
    (len as u64).div_ceil(32)
}

/// A slice of the input that reads as zeros past its end.
fn part(input: &[u8], from: usize, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    if from < input.len() {
        let n = len.min(input.len() - from);
        out[..n].copy_from_slice(&input[from..from + n]);
    }
    out
}

/// EIP-7823's limits and EIP-7883's gas, with the lengths of the operands.
fn modexp_plan(input: &[u8]) -> Option<(u64, usize, usize, usize)> {
    let mut size = [0usize; 3];
    for i in 0..3 {
        let v = U256::from_be(&part(input, 32 * i, 32)).to_u64()?;
        if v > 1024 {
            return None;
        }
        size[i] = v as usize;
    }
    let [b, e, m] = size;
    let widest = b.max(m) as u64;
    let work = if widest <= 32 { 16 } else { 2 * widest.div_ceil(8) * widest.div_ceil(8) };
    let head = U256::from_be(&part(input, 96 + b, e.min(32)));
    let bits = (head.bits() as u64).saturating_sub(1);
    let steps = if e <= 32 { bits } else { 16 * (e as u64 - 32) + bits };
    Some(((work * steps.max(1)).max(500), b, e, m))
}

pub fn run(evm: &mut Evm, m: &Message) -> Outcome {
    let input = &m.input[..];
    let which = number(&m.code_address).unwrap_or(0);
    let mut plan = (0, 0, 0, 0);
    let cost = match which {
        1 => 3000,
        2 => 60 + 12 * words(input.len()),
        3 => 600 + 120 * words(input.len()),
        4 => 15 + 3 * words(input.len()),
        5 => match modexp_plan(input) {
            Some(p) => {
                plan = p;
                p.0
            }
            None => u64::MAX,
        },
        6 => 150,
        7 => 6000,
        8 => 45000 + 34000 * (input.len() as u64 / 192),
        9 => {
            if input.len() == 213 {
                u32::from_be_bytes([input[0], input[1], input[2], input[3]]) as u64
            } else {
                u64::MAX
            }
        }
        _ => 6900,
    };
    if cost > m.gas {
        return Outcome { exit: Exit::Halt("out of gas"), gas_left: 0 };
    }
    let output = match which {
        1 => Some(ecrecover(evm, input)),
        2 => Some(sha2::sha256(input).to_vec()),
        3 => {
            let mut out = vec![0u8; 12];
            out.extend_from_slice(&ripemd::ripemd160(input));
            Some(out)
        }
        4 => Some(input.to_vec()),
        5 => {
            let (_, b, e, n) = plan;
            Some(modexp::modexp(&part(input, 96, b), &part(input, 96 + b, e), &part(input, 96 + b + e, n)))
        }
        6 => bn254::add(input),
        7 => bn254::mul(input),
        8 => bn254::pairing(input).map(|ok| U256::from_u64(ok as u64).to_be().to_vec()),
        9 => blake2f(input),
        _ => Some(if curve::p256_verify(input) { U256::ONE.to_be().to_vec() } else { Vec::new() }),
    };
    match output {
        Some(out) => Outcome { exit: Exit::Success(out), gas_left: m.gas - cost },
        None => Outcome { exit: Exit::Halt("invalid precompile input"), gas_left: 0 },
    }
}

/// On Yin no account has an ECDSA key, so ECRECOVER finds no signer, for any
/// input. Contracts see the same answer as for an invalid signature.
#[cfg(not(feature = "ethereum"))]
fn ecrecover(_evm: &mut Evm, _input: &[u8]) -> Vec<u8> {
    Vec::new()
}

/// For Ethereum's state tests, this recovers a signer as Ethereum does.
#[cfg(feature = "ethereum")]
fn ecrecover(evm: &mut Evm, input: &[u8]) -> Vec<u8> {
    let data = part(input, 0, 128);
    let v = U256::from_be(&data[32..64]).sat_u64();
    if !evm.env.ethereum || (v != 27 && v != 28) {
        return Vec::new();
    }
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&data[..32]);
    let (r, s) = (U256::from_be(&data[64..96]), U256::from_be(&data[96..]));
    match crate::crypto::secp256k1::recover_address(&digest, v == 28, r, s) {
        Some(a) => {
            let mut out = vec![0u8; 12];
            out.extend_from_slice(&a);
            out
        }
        None => Vec::new(),
    }
}

pub fn blake2f(input: &[u8]) -> Option<Vec<u8>> {
    if input.len() != 213 || input[212] > 1 {
        return None;
    }
    let word = |at: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&input[at..at + 8]);
        u64::from_le_bytes(b)
    };
    let mut h = [0u64; 8];
    let mut m = [0u64; 16];
    for i in 0..8 {
        h[i] = word(4 + 8 * i);
    }
    for i in 0..16 {
        m[i] = word(68 + 8 * i);
    }
    let rounds = u32::from_be_bytes([input[0], input[1], input[2], input[3]]);
    blake2::compress(rounds, &mut h, &m, [word(196), word(204)], input[212] == 1);
    let mut out = Vec::with_capacity(64);
    for x in h {
        out.extend_from_slice(&x.to_le_bytes());
    }
    Some(out)
}
