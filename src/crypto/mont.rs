//! Montgomery arithmetic modulo a 256-bit odd prime.

use crate::u256::{adc, mac, sbb, U256};

pub struct Field {
    pub m: [u64; 4],
    /// -m^-1 mod 2^64
    pub inv: u64,
    /// 2^512 mod m
    pub r2: [u64; 4],
    /// 2^256 mod m, which is one in Montgomery form
    pub one: Fe,
}

/// An element in Montgomery form, always reduced.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fe(pub [u64; 4]);

impl Fe {
    pub const ZERO: Fe = Fe([0; 4]);

    pub fn is_zero(&self) -> bool {
        self.0 == [0; 4]
    }
}

const fn less(a: &[u64; 4], b: &[u64; 4]) -> bool {
    let mut i = 4;
    while i > 0 {
        i -= 1;
        if a[i] != b[i] {
            return a[i] < b[i];
        }
    }
    false
}

const fn sub_words(a: &[u64; 4], b: &[u64; 4]) -> [u64; 4] {
    let mut out = [0u64; 4];
    let mut borrow = 0u64;
    let mut i = 0;
    while i < 4 {
        let (d, x) = a[i].overflowing_sub(b[i]);
        let (d, y) = d.overflowing_sub(borrow);
        out[i] = d;
        borrow = (x | y) as u64;
        i += 1;
    }
    out
}

const fn double_mod(a: &[u64; 4], m: &[u64; 4]) -> [u64; 4] {
    let top = a[3] >> 63;
    let d = [a[0] << 1, (a[1] << 1) | (a[0] >> 63), (a[2] << 1) | (a[1] >> 63), (a[3] << 1) | (a[2] >> 63)];
    if top == 1 || !less(&d, m) { sub_words(&d, m) } else { d }
}

impl Field {
    /// `m` must be odd and at least 2^253.
    pub const fn new(m: [u64; 4]) -> Field {
        let mut inv = 1u64;
        let mut i = 0;
        while i < 6 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(m[0].wrapping_mul(inv)));
            i += 1;
        }
        let mut r = [1u64, 0, 0, 0];
        let mut i = 0;
        while i < 256 {
            r = double_mod(&r, &m);
            i += 1;
        }
        let one = Fe(r);
        while i < 512 {
            r = double_mod(&r, &m);
            i += 1;
        }
        Field { m, inv: inv.wrapping_neg(), r2: r, one }
    }

    fn reduce_once(&self, v: [u64; 4], carry: u64) -> Fe {
        if carry != 0 || !less(&v, &self.m) { Fe(sub_words(&v, &self.m)) } else { Fe(v) }
    }

    pub fn add(&self, a: Fe, b: Fe) -> Fe {
        let mut out = [0u64; 4];
        let mut c = 0;
        for i in 0..4 {
            let (s, k) = adc(a.0[i], b.0[i], c);
            out[i] = s;
            c = k;
        }
        self.reduce_once(out, c)
    }

    pub fn sub(&self, a: Fe, b: Fe) -> Fe {
        let mut out = [0u64; 4];
        let mut c = 0;
        for i in 0..4 {
            let (s, k) = sbb(a.0[i], b.0[i], c);
            out[i] = s;
            c = k;
        }
        if c != 0 {
            let mut k = 0;
            for i in 0..4 {
                let (s, n) = adc(out[i], self.m[i], k);
                out[i] = s;
                k = n;
            }
        }
        Fe(out)
    }

    pub fn neg(&self, a: Fe) -> Fe {
        if a.is_zero() { a } else { Fe(sub_words(&self.m, &a.0)) }
    }

    pub fn dbl(&self, a: Fe) -> Fe {
        self.add(a, a)
    }

    pub fn mul(&self, a: Fe, b: Fe) -> Fe {
        let mut t = [0u64; 6];
        for i in 0..4 {
            let mut c = 0;
            for j in 0..4 {
                let (l, h) = mac(t[j], a.0[i], b.0[j], c);
                t[j] = l;
                c = h;
            }
            let (l, h) = adc(t[4], c, 0);
            t[4] = l;
            t[5] = h;
            let k = t[0].wrapping_mul(self.inv);
            let (_, mut c) = mac(t[0], k, self.m[0], 0);
            for j in 1..4 {
                let (l, h) = mac(t[j], k, self.m[j], c);
                t[j - 1] = l;
                c = h;
            }
            let (l, h) = adc(t[4], c, 0);
            t[3] = l;
            t[4] = t[5] + h;
        }
        self.reduce_once([t[0], t[1], t[2], t[3]], t[4])
    }

    pub fn sqr(&self, a: Fe) -> Fe {
        self.mul(a, a)
    }

    /// Enters Montgomery form. `v` must be below the modulus.
    pub fn enter(&self, v: U256) -> Fe {
        self.mul(Fe(v.0), Fe(self.r2))
    }

    pub fn leave(&self, a: Fe) -> U256 {
        U256(self.mul(a, Fe([1, 0, 0, 0])).0)
    }

    pub fn small(&self, v: u64) -> Fe {
        self.enter(U256::from_u64(v))
    }

    pub fn modulus(&self) -> U256 {
        U256(self.m)
    }

    pub fn pow(&self, a: Fe, e: U256) -> Fe {
        let mut out = self.one;
        let mut i = e.bits() as usize;
        while i > 0 {
            i -= 1;
            out = self.sqr(out);
            if e.bit(i) {
                out = self.mul(out, a);
            }
        }
        out
    }

    /// The inverse, or zero for zero.
    pub fn inv(&self, a: Fe) -> Fe {
        self.pow(a, self.modulus().wsub(U256::from_u64(2)))
    }

    #[cfg(feature = "ethereum")]
    /// A square root, if the modulus is 3 mod 4 and `a` has one.
    pub fn sqrt(&self, a: Fe) -> Option<Fe> {
        let e = self.modulus().shr(2).wadd(U256::ONE);
        let r = self.pow(a, e);
        if self.sqr(r) == a { Some(r) } else { None }
    }
}
