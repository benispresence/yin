//! Short Weierstrass curves y^2 = x^3 + ax + b over a 256-bit prime field, in
//! Jacobian coordinates. This code is not constant time: use it for
//! verification, and for signing only on a machine that you control.

use super::mont::{Fe, Field};
use crate::u256::U256;

pub struct Curve {
    pub field: Field,
    pub order: Field,
    pub a: Fe,
    pub b: Fe,
    pub g: Affine,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Affine {
    pub x: Fe,
    pub y: Fe,
}

/// The point at infinity has z = 0.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: Fe,
    pub y: Fe,
    pub z: Fe,
}

impl Point {
    pub const INFINITY: Point = Point { x: Fe::ZERO, y: Fe::ZERO, z: Fe::ZERO };

    pub fn is_infinity(&self) -> bool {
        self.z.is_zero()
    }
}

impl Curve {
    pub fn lift(&self, p: Affine) -> Point {
        Point { x: p.x, y: p.y, z: self.field.one }
    }

    pub fn on_curve(&self, p: Affine) -> bool {
        let f = &self.field;
        let rhs = f.add(f.mul(f.add(f.sqr(p.x), self.a), p.x), self.b);
        f.sqr(p.y) == rhs
    }

    pub fn double(&self, p: Point) -> Point {
        if p.is_infinity() || p.y.is_zero() {
            return Point::INFINITY;
        }
        let f = &self.field;
        let yy = f.sqr(p.y);
        let s = f.dbl(f.dbl(f.mul(p.x, yy)));
        let xx = f.sqr(p.x);
        let mut m = f.add(f.dbl(xx), xx);
        if !self.a.is_zero() {
            m = f.add(m, f.mul(self.a, f.sqr(f.sqr(p.z))));
        }
        let x = f.sub(f.sqr(m), f.dbl(s));
        let y4 = f.dbl(f.dbl(f.dbl(f.sqr(yy))));
        let y = f.sub(f.mul(m, f.sub(s, x)), y4);
        Point { x, y, z: f.dbl(f.mul(p.y, p.z)) }
    }

    pub fn add(&self, p: Point, q: Point) -> Point {
        if p.is_infinity() {
            return q;
        }
        if q.is_infinity() {
            return p;
        }
        let f = &self.field;
        let z1 = f.sqr(p.z);
        let z2 = f.sqr(q.z);
        let u1 = f.mul(p.x, z2);
        let u2 = f.mul(q.x, z1);
        let s1 = f.mul(p.y, f.mul(z2, q.z));
        let s2 = f.mul(q.y, f.mul(z1, p.z));
        if u1 == u2 {
            return if s1 == s2 { self.double(p) } else { Point::INFINITY };
        }
        let h = f.sub(u2, u1);
        let r = f.sub(s2, s1);
        let hh = f.sqr(h);
        let hhh = f.mul(h, hh);
        let v = f.mul(u1, hh);
        let x = f.sub(f.sub(f.sqr(r), hhh), f.dbl(v));
        let y = f.sub(f.mul(r, f.sub(v, x)), f.mul(s1, hhh));
        Point { x, y, z: f.mul(h, f.mul(p.z, q.z)) }
    }

    pub fn to_affine(&self, p: Point) -> Option<Affine> {
        if p.is_infinity() {
            return None;
        }
        let f = &self.field;
        let zi = f.inv(p.z);
        let zz = f.sqr(zi);
        Some(Affine { x: f.mul(p.x, zz), y: f.mul(p.y, f.mul(zz, zi)) })
    }

    pub fn mul(&self, p: Point, k: U256) -> Point {
        self.mul_two(p, k, Point::INFINITY, U256::ZERO)
    }

    /// k p + l q
    pub fn mul_two(&self, p: Point, k: U256, q: Point, l: U256) -> Point {
        let both = self.add(p, q);
        let mut out = Point::INFINITY;
        let mut i = k.bits().max(l.bits()) as usize;
        while i > 0 {
            i -= 1;
            out = self.double(out);
            match (k.bit(i), l.bit(i)) {
                (true, true) => out = self.add(out, both),
                (true, false) => out = self.add(out, p),
                (false, true) => out = self.add(out, q),
                (false, false) => {}
            }
        }
        out
    }

    /// Verifies an ECDSA signature of the digest `z` under the public key `q`.
    pub fn verify(&self, z: U256, r: U256, s: U256, q: Affine) -> bool {
        let n = &self.order;
        let order = n.modulus();
        if r.is_zero() || s.is_zero() || r >= order || s >= order || !self.on_curve(q) {
            return false;
        }
        let si = n.inv(n.enter(s));
        let u1 = n.leave(n.mul(n.enter(z.rem(order)), si));
        let u2 = n.leave(n.mul(n.enter(r), si));
        match self.to_affine(self.mul_two(self.lift(self.g), u1, self.lift(q), u2)) {
            Some(p) => self.field.leave(p.x).rem(order) == r,
            None => false,
        }
    }
}

const P256_P: [u64; 4] = [0xffffffffffffffff, 0x00000000ffffffff, 0x0000000000000000, 0xffffffff00000001];
const P256_N: [u64; 4] = [0xf3b9cac2fc632551, 0xbce6faada7179e84, 0xffffffffffffffff, 0xffffffff00000000];

pub fn p256() -> Curve {
    let field = Field::new(P256_P);
    let a = field.neg(field.small(3));
    let b = field.enter(U256([0x3bce3c3e27d2604b, 0x651d06b0cc53b0f6, 0xb3ebbd55769886bc, 0x5ac635d8aa3a93e7]));
    let x = field.enter(U256([0xf4a13945d898c296, 0x77037d812deb33a0, 0xf8bce6e563a440f2, 0x6b17d1f2e12c4247]));
    let y = field.enter(U256([0xcbb6406837bf51f5, 0x2bce33576b315ece, 0x8ee7eb4a7c0f9e16, 0x4fe342e2fe1a7f9b]));
    Curve { field, order: Field::new(P256_N), a, b, g: Affine { x, y } }
}

/// The P256VERIFY precompile's input: hash, r, s, x and y.
pub fn p256_verify(input: &[u8]) -> bool {
    if input.len() != 160 {
        return false;
    }
    let c = p256();
    let word = |i: usize| U256::from_be(&input[32 * i..32 * i + 32]);
    let (x, y) = (word(3), word(4));
    let p = c.field.modulus();
    if x >= p || y >= p || (x.is_zero() && y.is_zero()) {
        return false;
    }
    let q = Affine { x: c.field.enter(x), y: c.field.enter(y) };
    c.verify(word(0), word(1), word(2), q)
}
