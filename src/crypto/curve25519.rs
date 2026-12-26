//! X25519 (RFC 7748) and Ed25519 (RFC 8032), which IPFS nodes use to greet each
//! other. They only carry public images here. No key of a Yin account is of this
//! kind, since a quantum computer could break it.

use super::sha2::sha512;
use crate::u256::U256;
use crate::wide;

/// 2^255 - 19
const P: U256 = U256([0xffffffffffffffed, u64::MAX, u64::MAX, 0x7fffffffffffffff]);
/// The number of points that signatures count in.
const L: U256 = U256([0x5812631a5cf5d3ed, 0x14def9dea2f79cd6, 0, 0x1000000000000000]);
/// The curve's constant, and the point from which all others come
const D: U256 = U256([0x75eb4dca135978a3, 0x00700a4d4141d8ab, 0x8cc740797779e898, 0x52036cee2b6ffe73]);
const X: U256 = U256([0xc9562d608f25d51a, 0x692cc7609525a7b2, 0xc0a4e231fdd6dc5c, 0x216936d3cd6e53fe]);
const Y: U256 = U256([0x6666666666666658, 0x6666666666666666, 0x6666666666666666, 0x6666666666666666]);

// Numbers modulo P. In between, they can be anything below 2^256.

fn mul(a: U256, b: U256) -> U256 {
    let n = a.full_mul(b);
    // 2^256 is 38.
    let (mut out, mut carry) = ([0u64; 4], 0);
    for i in 0..4 {
        (out[i], carry) = wide::mac(n[i], n[i + 4], 38, carry);
    }
    let (r, over) = U256(out).overflowing_add(U256::from_u64(carry * 38));
    if over { r.wadd(U256::from_u64(38)) } else { r }
}

fn add(a: U256, b: U256) -> U256 {
    let (r, over) = a.overflowing_add(b);
    let (r, again) = r.overflowing_add(U256::from_u64(if over { 38 } else { 0 }));
    if again { r.wadd(U256::from_u64(38)) } else { r }
}

fn sub(a: U256, b: U256) -> U256 {
    let (r, under) = a.overflowing_sub(b);
    let (r, again) = r.overflowing_sub(U256::from_u64(if under { 38 } else { 0 }));
    if again { r.wsub(U256::from_u64(38)) } else { r }
}

fn least(a: U256) -> U256 {
    a.rem(P)
}

fn power(a: U256, e: U256) -> U256 {
    let mut out = U256::ONE;
    for i in (0..e.bits() as usize).rev() {
        out = mul(out, out);
        if e.bit(i) {
            out = mul(out, a);
        }
    }
    out
}

fn invert(a: U256) -> U256 {
    power(a, P.wsub(U256::from_u64(2)))
}

fn from_le(b: &[u8; 32]) -> U256 {
    let mut b = *b;
    b.reverse();
    U256::from_be(&b)
}

fn to_le(v: U256) -> [u8; 32] {
    let mut b = v.to_be();
    b.reverse();
    b
}

/// The secret that two sides share, from one's secret key and the other's public key.
pub fn x25519(secret: &[u8; 32], public: &[u8; 32]) -> [u8; 32] {
    let mut k = *secret;
    k[0] &= 248;
    k[31] = k[31] & 127 | 64;
    let mut u = *public;
    u[31] &= 127;
    let (k, x1) = (from_le(&k), from_le(&u));
    let (mut a, mut b) = ((U256::ONE, U256::ZERO), (x1, U256::ONE));
    let mut swapped = false;
    for t in (0..255).rev() {
        let bit = k.bit(t);
        if swapped != bit {
            (a, b) = (b, a);
        }
        swapped = bit;
        let (p, m) = (add(a.0, a.1), sub(a.0, a.1));
        let (q, n) = (add(b.0, b.1), sub(b.0, b.1));
        let (pp, mm) = (mul(p, p), mul(m, m));
        let e = sub(pp, mm);
        let (one, two) = (mul(n, p), mul(q, m));
        let (s, d) = (add(one, two), sub(one, two));
        b = (mul(s, s), mul(x1, mul(d, d)));
        a = (mul(pp, mm), mul(e, add(pp, mul(U256::from_u64(121665), e))));
    }
    if swapped {
        a = b;
    }
    to_le(least(mul(a.0, invert(a.1))))
}

pub fn x25519_public(secret: &[u8; 32]) -> [u8; 32] {
    x25519(secret, &to_le(U256::from_u64(9)))
}

/// A point as X, Y, Z and T, where x = X/Z, y = Y/Z and xy = T/Z.
type Point = [U256; 4];

fn join(p: &Point, q: &Point) -> Point {
    let a = mul(sub(p[1], p[0]), sub(q[1], q[0]));
    let b = mul(add(p[1], p[0]), add(q[1], q[0]));
    let c = mul(mul(add(p[3], p[3]), q[3]), D);
    let d = mul(add(p[2], p[2]), q[2]);
    let (e, f, g, h) = (sub(b, a), sub(d, c), add(d, c), add(b, a));
    [mul(e, f), mul(g, h), mul(f, g), mul(e, h)]
}

fn times(p: &Point, n: U256) -> Point {
    let mut out = [U256::ZERO, U256::ONE, U256::ONE, U256::ZERO];
    for i in (0..n.bits() as usize).rev() {
        out = join(&out, &out);
        if n.bit(i) {
            out = join(&out, p);
        }
    }
    out
}

fn base() -> Point {
    [X, Y, U256::ONE, mul(X, Y)]
}

fn pack(p: &Point) -> [u8; 32] {
    let z = invert(p[2]);
    let mut out = to_le(least(mul(p[1], z)));
    if least(mul(p[0], z)).bit(0) {
        out[31] |= 128;
    }
    out
}

fn unpack(b: &[u8; 32]) -> Option<Point> {
    let mut y = *b;
    y[31] &= 127;
    let y = from_le(&y);
    if y >= P {
        return None;
    }
    let yy = mul(y, y);
    let xx = mul(sub(yy, U256::ONE), invert(add(mul(D, yy), U256::ONE)));
    // The root is xx^((P+3)/8), or that times the root of -1.
    let mut x = power(xx, P.wadd(U256::from_u64(3)).shr(3));
    if least(mul(x, x)) != least(xx) {
        x = mul(x, power(U256::from_u64(2), P.wsub(U256::ONE).shr(2)));
    }
    if least(mul(x, x)) != least(xx) {
        return None;
    }
    let mut x = least(x);
    if x.is_zero() && b[31] & 128 != 0 {
        return None;
    }
    if x.bit(0) != (b[31] & 128 != 0) {
        x = P.wsub(x);
    }
    Some([x, y, U256::ONE, mul(x, y)])
}

/// 64 bytes, the lowest first, as a number modulo L
fn count(b: &[u8; 64]) -> U256 {
    let (mut low, mut high) = ([0; 32], [0; 32]);
    low.copy_from_slice(&b[..32]);
    high.copy_from_slice(&b[32..]);
    // 2^256 is one more than the largest number there is.
    let all = U256::MAX.rem(L).wadd(U256::ONE);
    from_le(&high).rem(L).mul_mod(all, L).add_mod(from_le(&low).rem(L), L)
}

fn hash(parts: [&[u8]; 3]) -> U256 {
    count(&sha512(&parts.concat()))
}

fn expand(seed: &[u8; 32]) -> (U256, [u8; 32]) {
    let h = sha512(seed);
    let (mut a, mut rest) = ([0; 32], [0; 32]);
    a.copy_from_slice(&h[..32]);
    rest.copy_from_slice(&h[32..]);
    a[0] &= 248;
    a[31] = a[31] & 127 | 64;
    (from_le(&a), rest)
}

pub fn ed25519_public(seed: &[u8; 32]) -> [u8; 32] {
    pack(&times(&base(), expand(seed).0))
}

pub fn ed25519_sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    let (a, rest) = expand(seed);
    let public = pack(&times(&base(), a));
    let r = hash([&rest, message, &[]]);
    let point = pack(&times(&base(), r));
    let k = hash([&point, &public, message]);
    let s = k.mul_mod(a.rem(L), L).add_mod(r, L);
    let mut out = [0; 64];
    out[..32].copy_from_slice(&point);
    out[32..].copy_from_slice(&to_le(s));
    out
}

pub fn ed25519_check(public: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    let (mut point, mut s) = ([0; 32], [0; 32]);
    point.copy_from_slice(&signature[..32]);
    s.copy_from_slice(&signature[32..]);
    let s = from_le(&s);
    let a = match unpack(public) {
        Some(a) if s < L => a,
        _ => return false,
    };
    // s times the base is the point plus k times the key.
    let k = hash([&point, public, message]);
    let minus = [sub(U256::ZERO, a[0]), a[1], a[2], sub(U256::ZERO, a[3])];
    pack(&join(&times(&base(), s), &times(&minus, k))) == point
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hex;

    fn b<const N: usize>(s: &str) -> [u8; N] {
        hex::decode(s).unwrap().try_into().unwrap()
    }

    #[test]
    fn x25519_is_the_one_of_rfc_7748() {
        let k = b("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4");
        let u = b("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c");
        assert_eq!(x25519(&k, &u), b("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"));
        let mut one = to_le(U256::from_u64(9));
        let mut u = one;
        for _ in 0..1000 {
            (one, u) = (x25519(&one, &u), one);
        }
        assert_eq!(one, b("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51"));
        let (x, y) = ([3; 32], [250; 32]);
        assert_eq!(x25519(&x, &x25519_public(&y)), x25519(&y, &x25519_public(&x)));
    }

    #[test]
    fn ed25519_is_the_one_of_rfc_8032() {
        for (seed, public, message, signature) in [
            (
                "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
                "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
                "",
                "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
            ),
            (
                "c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7",
                "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
                "af82",
                "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
            ),
        ] {
            let (seed, public, signature): ([u8; 32], [u8; 32], [u8; 64]) = (b(seed), b(public), b(signature));
            let message = hex::decode(message).unwrap();
            assert_eq!(ed25519_public(&seed), public);
            assert_eq!(ed25519_sign(&seed, &message), signature);
            assert!(ed25519_check(&public, &message, &signature));
            assert!(!ed25519_check(&public, b"other", &signature));
            for i in [0, 31, 32, 63] {
                let mut bad = signature;
                bad[i] ^= 1;
                assert!(!ed25519_check(&public, &message, &bad));
            }
        }
    }

    #[test]
    fn sha512_is_right() {
        let h = sha512(b"abc");
        assert_eq!(hex::encode0x(&h[..8]), "0xddaf35a193617aba");
        assert_eq!(hex::encode0x(&h[56..]), "0x2a9ac94fa54ca49f");
    }
}
