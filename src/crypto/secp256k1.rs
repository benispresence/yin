//! secp256k1 ECDSA, for the accounts of today's wallets. It is not
//! post-quantum: see leansphincs.rs for the accounts that are.

use super::curve::{Affine, Curve};
use super::keccak::keccak256;
use super::mont::{Fe, Field};
use super::sha2::hmac_sha256;
use crate::u256::U256;

const P: [u64; 4] = [0xfffffffefffffc2f, 0xffffffffffffffff, 0xffffffffffffffff, 0xffffffffffffffff];
pub const N: U256 = U256([0xbfd25e8cd0364141, 0xbaaedce6af48a03b, 0xfffffffffffffffe, 0xffffffffffffffff]);
const GX: U256 = U256([0x59f2815b16f81798, 0x029bfcdb2dce28d9, 0x55a06295ce870b07, 0x79be667ef9dcbbac]);
const GY: U256 = U256([0x9c47d08ffb10d4b8, 0xfd17b448a6855419, 0x5da4fbfc0e1108a8, 0x483ada7726a3c465]);

const FIELD: Field = Field::new(P);
const ORDER: Field = Field::new(N.0);

fn curve() -> Curve {
    let field = FIELD;
    let g = Affine { x: field.enter(GX), y: field.enter(GY) };
    let b = field.small(7);
    Curve { field, order: ORDER, a: Fe::ZERO, b, g }
}

pub fn half_order() -> U256 {
    N.shr(1)
}

/// The uncompressed public key (x || y) that signed `digest`, for a recovery id
/// of 0 or 1.
pub fn recover(digest: &[u8; 32], odd: bool, r: U256, s: U256) -> Option<[u8; 64]> {
    if r.is_zero() || s.is_zero() || r >= N || s >= N {
        return None;
    }
    let c = curve();
    let f = &c.field;
    let x = f.enter(r);
    let mut y = f.sqrt(f.add(f.mul(f.sqr(x), x), c.b))?;
    if f.leave(y).bit(0) != odd {
        y = f.neg(y);
    }
    let n = &c.order;
    let ri = n.inv(n.enter(r));
    let z = n.enter(U256::from_be(digest).rem(N));
    let u1 = n.leave(n.neg(n.mul(z, ri)));
    let u2 = n.leave(n.mul(n.enter(s), ri));
    let q = c.to_affine(c.mul_two(c.lift(c.g), u1, c.lift(Affine { x, y }), u2))?;
    Some(encode(&c, q))
}

fn encode(c: &Curve, q: Affine) -> [u8; 64] {
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&c.field.leave(q.x).to_be());
    out[32..].copy_from_slice(&c.field.leave(q.y).to_be());
    out
}

pub fn address_of(public: &[u8; 64]) -> [u8; 20] {
    let mut out = [0u8; 20];
    out.copy_from_slice(&keccak256(public)[12..]);
    out
}

pub fn recover_address(digest: &[u8; 32], odd: bool, r: U256, s: U256) -> Option<[u8; 20]> {
    recover(digest, odd, r, s).map(|q| address_of(&q))
}

pub fn public_key(secret: &[u8; 32]) -> Option<[u8; 64]> {
    let d = U256::from_be(secret);
    if d.is_zero() || d >= N {
        return None;
    }
    let c = curve();
    let q = c.to_affine(c.mul(c.lift(c.g), d))?;
    Some(encode(&c, q))
}

/// Signs with the deterministic nonce of RFC 6979 and a low s, as wallets do.
/// Returns the recovery id, r and s.
pub fn sign(secret: &[u8; 32], digest: &[u8; 32]) -> Option<(bool, U256, U256)> {
    let d = U256::from_be(secret);
    if d.is_zero() || d >= N {
        return None;
    }
    let c = curve();
    let n = &c.order;
    let reduced = U256::from_be(digest).rem(N);
    let mut v = [1u8; 32];
    let mut k = [0u8; 32];
    for tag in 0..2u8 {
        let mut data = v.to_vec();
        data.push(tag);
        data.extend_from_slice(secret);
        data.extend_from_slice(&reduced.to_be());
        k = hmac_sha256(&k, &data);
        v = hmac_sha256(&k, &v);
    }
    loop {
        v = hmac_sha256(&k, &v);
        let nonce = U256::from_be(&v);
        if !nonce.is_zero() && nonce < N {
            let p = c.to_affine(c.mul(c.lift(c.g), nonce))?;
            let x = c.field.leave(p.x);
            let r = x.rem(N);
            let sum = n.add(n.enter(reduced), n.mul(n.enter(r), n.enter(d)));
            let s = n.leave(n.mul(sum, n.inv(n.enter(nonce))));
            if x < N && !r.is_zero() && !s.is_zero() {
                let odd = c.field.leave(p.y).bit(0);
                return Some(if s > half_order() { (!odd, r, N.wsub(s)) } else { (odd, r, s) });
            }
        }
        let mut data = v.to_vec();
        data.push(0);
        k = hmac_sha256(&k, &data);
        v = hmac_sha256(&k, &v);
    }
}
