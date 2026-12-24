//! The BN254 (alt_bn128) curve and its optimal ate pairing, for the
//! precompiles at 0x06, 0x07 and 0x08.

use super::curve::{Affine, Curve, Point};
use super::mont::{Fe, Field};
use crate::u256::U256;

const P: [u64; 4] = [0x3c208c16d87cfd47, 0x97816a916871ca8d, 0xb85045b68181585d, 0x30644e72e131a029];
const R: [u64; 4] = [0x43e1f593f0000001, 0x2833e84879b97091, 0xb85045b68181585d, 0x30644e72e131a029];
/// `Field::new(P)`, written out. A test compares the two.
const F: Field = Field {
    m: P,
    inv: 0x87d20782e4866389,
    r2: [0xf32cfc5b538afa89, 0xb5e71911d44501fb, 0x47ab1eff0a417ff6, 0x06d89f71cab8351f],
    one: Fe([0xd35d438dc58f0d9d, 0x0a78eb28f5c70b3d, 0x666ea36f7879462c, 0x0e0a77c19a07df2f]),
};
/// The field as it is written out here, and as `Field::new` computes it.
#[cfg(test)]
pub fn field_constants() -> (Field, Field) {
    (F, Field::new(P))
}

/// The curve's parameter x.
const X: u64 = 4965661367192848881;

/// a + bi, with i^2 = -1
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Fp2(Fe, Fe);

impl Fp2 {
    const ZERO: Fp2 = Fp2(Fe::ZERO, Fe::ZERO);

    fn one() -> Fp2 {
        Fp2(F.one, Fe::ZERO)
    }

    fn is_zero(&self) -> bool {
        self.0.is_zero() && self.1.is_zero()
    }

    fn add(self, o: Fp2) -> Fp2 {
        Fp2(F.add(self.0, o.0), F.add(self.1, o.1))
    }

    fn sub(self, o: Fp2) -> Fp2 {
        Fp2(F.sub(self.0, o.0), F.sub(self.1, o.1))
    }

    fn neg(self) -> Fp2 {
        Fp2(F.neg(self.0), F.neg(self.1))
    }

    fn mul(self, o: Fp2) -> Fp2 {
        let a = F.mul(self.0, o.0);
        let b = F.mul(self.1, o.1);
        let c = F.mul(F.add(self.0, self.1), F.add(o.0, o.1));
        Fp2(F.sub(a, b), F.sub(F.sub(c, a), b))
    }

    fn sqr(self) -> Fp2 {
        let a = F.mul(F.add(self.0, self.1), F.sub(self.0, self.1));
        let b = F.mul(self.0, self.1);
        Fp2(a, F.dbl(b))
    }

    fn scale(self, k: Fe) -> Fp2 {
        Fp2(F.mul(self.0, k), F.mul(self.1, k))
    }

    fn conj(self) -> Fp2 {
        Fp2(self.0, F.neg(self.1))
    }

    fn inv(self) -> Fp2 {
        let n = F.inv(F.add(F.sqr(self.0), F.sqr(self.1)));
        Fp2(F.mul(self.0, n), F.neg(F.mul(self.1, n)))
    }

    /// Multiplies by xi = 9 + i.
    fn mul_xi(self) -> Fp2 {
        let n = F.small(9);
        Fp2(F.sub(F.mul(self.0, n), self.1), F.add(F.mul(self.1, n), self.0))
    }

    fn pow(self, e: U256) -> Fp2 {
        let mut out = Fp2::one();
        let mut i = e.bits() as usize;
        while i > 0 {
            i -= 1;
            out = out.sqr();
            if e.bit(i) {
                out = out.mul(self);
            }
        }
        out
    }
}

/// A polynomial in w of degree below 6, with w^6 = xi.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fp12([Fp2; 6]);

impl Fp12 {
    fn one() -> Fp12 {
        let mut c = [Fp2::ZERO; 6];
        c[0] = Fp2::one();
        Fp12(c)
    }

    fn mul(&self, o: &Fp12) -> Fp12 {
        let mut wide = [Fp2::ZERO; 11];
        for i in 0..6 {
            if self.0[i].is_zero() {
                continue;
            }
            for j in 0..6 {
                if !o.0[j].is_zero() {
                    wide[i + j] = wide[i + j].add(self.0[i].mul(o.0[j]));
                }
            }
        }
        let mut out = [Fp2::ZERO; 6];
        for i in 0..6 {
            out[i] = if i < 5 { wide[i].add(wide[i + 6].mul_xi()) } else { wide[i] };
        }
        Fp12(out)
    }

    /// Raises to the power p^6, which sends w to -w.
    fn conj(&self) -> Fp12 {
        let c = &self.0;
        Fp12([c[0], c[1].neg(), c[2], c[3].neg(), c[4], c[5].neg()])
    }

    fn inv(&self) -> Fp12 {
        let conj = self.conj();
        let norm = self.mul(&conj);
        let (a, b, c) = (norm.0[0], norm.0[2], norm.0[4]);
        let x = a.sqr().sub(b.mul(c).mul_xi());
        let y = c.sqr().mul_xi().sub(a.mul(b));
        let z = b.sqr().sub(a.mul(c));
        let t = a.mul(x).add(b.mul(z).add(c.mul(y)).mul_xi()).inv();
        let i = Fp12([x.mul(t), Fp2::ZERO, y.mul(t), Fp2::ZERO, z.mul(t), Fp2::ZERO]);
        conj.mul(&i)
    }

    /// Raises to the power p. `gamma` is xi^((p - 1) / 6).
    fn frobenius(&self, gamma: Fp2) -> Fp12 {
        let mut out = [Fp2::ZERO; 6];
        let mut k = Fp2::one();
        for i in 0..6 {
            out[i] = self.0[i].conj().mul(k);
            k = k.mul(gamma);
        }
        Fp12(out)
    }

    fn pow(&self, e: &[u64]) -> Fp12 {
        let mut out = Fp12::one();
        let mut started = false;
        for limb in e.iter().rev() {
            for i in (0..64).rev() {
                if started {
                    out = out.mul(&out);
                }
                if (limb >> i) & 1 == 1 {
                    out = out.mul(self);
                    started = true;
                }
            }
        }
        out
    }
}

/// A point of the twist, or None for infinity.
type G2 = Option<(Fp2, Fp2)>;

fn gamma() -> Fp2 {
    let xi = Fp2(F.small(9), F.one);
    let e = U256(P).wsub(U256::ONE).div(U256::from_u64(6));
    xi.pow(e)
}

/// Adds two points and returns the slope of the line through them. There is
/// none if the line is vertical or either point is infinity.
fn g2_add(p: G2, q: G2) -> (G2, Option<Fp2>) {
    let (p, q) = match (p, q) {
        (None, _) => return (q, None),
        (_, None) => return (p, None),
        (Some(p), Some(q)) => (p, q),
    };
    let slope = if p.0 == q.0 {
        if p.1 != q.1 || p.1.is_zero() {
            return (None, None);
        }
        let xx = p.0.sqr();
        xx.add(xx).add(xx).mul(p.1.add(p.1).inv())
    } else {
        q.1.sub(p.1).mul(q.0.sub(p.0).inv())
    };
    let x = slope.sqr().sub(p.0).sub(q.0);
    let y = slope.mul(p.0.sub(x)).sub(p.1);
    (Some((x, y)), Some(slope))
}

fn g2_mul(p: G2, k: U256) -> G2 {
    let mut out: G2 = None;
    let mut i = k.bits() as usize;
    while i > 0 {
        i -= 1;
        out = g2_add(out, out).0;
        if k.bit(i) {
            out = g2_add(out, p).0;
        }
    }
    out
}

/// The untwist-Frobenius-twist endomorphism.
fn psi(q: (Fp2, Fp2), g: Fp2) -> (Fp2, Fp2) {
    let g2 = g.sqr();
    (q.0.conj().mul(g2), q.1.conj().mul(g2.mul(g)))
}

fn g2_valid(q: (Fp2, Fp2), g: Fp2) -> bool {
    let b = Fp2(F.small(3), Fe::ZERO).mul(Fp2(F.small(9), F.one).inv());
    if q.1.sqr() != q.0.sqr().mul(q.0).add(b) {
        return false;
    }
    // On the subgroup of order r, psi multiplies by 6x^2.
    let k = U256::from_u64(X).wmul(U256::from_u64(X)).wmul(U256::from_u64(6));
    g2_mul(Some(q), k) == Some(psi(q, g))
}

fn line(at: (Fp2, Fp2), slope: Option<Fp2>, p: Affine) -> Fp12 {
    let mut c = [Fp2::ZERO; 6];
    match slope {
        Some(l) => {
            c[0] = Fp2(p.y, Fe::ZERO);
            c[1] = l.scale(p.x).neg();
            c[3] = l.mul(at.0).sub(at.1);
        }
        None => {
            c[0] = Fp2(p.x, Fe::ZERO);
            c[2] = at.0.neg();
        }
    }
    Fp12(c)
}

fn miller(p: Affine, q: (Fp2, Fp2), g: Fp2) -> Fp12 {
    let steps: u128 = 6 * X as u128 + 2;
    let mut f = Fp12::one();
    let mut t = q;
    let add = |f: &mut Fp12, t: &mut (Fp2, Fp2), q: (Fp2, Fp2)| {
        let (sum, slope) = g2_add(Some(*t), Some(q));
        *f = f.mul(&line(*t, slope, p));
        if let Some(s) = sum {
            *t = s;
        }
    };
    let mut i = 127 - steps.leading_zeros();
    while i > 0 {
        i -= 1;
        f = f.mul(&f);
        let same = t;
        add(&mut f, &mut t, same);
        if (steps >> i) & 1 == 1 {
            add(&mut f, &mut t, q);
        }
    }
    let q1 = psi(q, g);
    let q2 = psi(q1, g);
    add(&mut f, &mut t, q1);
    add(&mut f, &mut t, (q2.0, q2.1.neg()));
    f
}

/// (p^4 - p^2 + 1) / r
const HARD: [u64; 12] = [
    0xe81bb482ccdf42b1, 0x5abf5cc4f49c36d4, 0xf1154e7e1da014fd, 0xdcc7b44c87cdbacf,
    0xaaa441e3954bcf8a, 0x6b887d56d5095f23, 0x79581e16f3fd90c6, 0x3b1b1355d189227d,
    0x4e529a5861876f6b, 0x6c0eb522d5b12278, 0x331ec15183177faf, 0x01baaa710b0759ad,
];

fn final_exp(f: &Fp12, g: Fp2) -> Fp12 {
    let easy = f.conj().mul(&f.inv());
    let easy = easy.frobenius(g).frobenius(g).mul(&easy);
    easy.pow(&HARD)
}

fn g1() -> Curve {
    let g = Affine { x: F.one, y: F.small(2) };
    Curve { field: F, order: Field::new(R), a: Fe::ZERO, b: F.small(3), g }
}

fn read_fe(bytes: &[u8]) -> Option<Fe> {
    let v = U256::from_be(bytes);
    if v >= U256(P) { None } else { Some(F.enter(v)) }
}

fn read_g1(c: &Curve, bytes: &[u8]) -> Option<Point> {
    let p = Affine { x: read_fe(&bytes[..32])?, y: read_fe(&bytes[32..64])? };
    if p.x.is_zero() && p.y.is_zero() {
        return Some(Point::INFINITY);
    }
    if c.on_curve(p) { Some(c.lift(p)) } else { None }
}

fn write_g1(c: &Curve, p: Point) -> Vec<u8> {
    match c.to_affine(p) {
        None => vec![0; 64],
        Some(p) => {
            let mut out = F.leave(p.x).to_be().to_vec();
            out.extend_from_slice(&F.leave(p.y).to_be());
            out
        }
    }
}

fn padded(input: &[u8], size: usize) -> Vec<u8> {
    let mut data = input[..input.len().min(size)].to_vec();
    data.resize(size, 0);
    data
}

pub fn add(input: &[u8]) -> Option<Vec<u8>> {
    let data = padded(input, 128);
    let c = g1();
    let sum = c.add(read_g1(&c, &data[..64])?, read_g1(&c, &data[64..])?);
    Some(write_g1(&c, sum))
}

pub fn mul(input: &[u8]) -> Option<Vec<u8>> {
    let data = padded(input, 96);
    let c = g1();
    let p = c.mul(read_g1(&c, &data[..64])?, U256::from_be(&data[64..]));
    Some(write_g1(&c, p))
}

/// Whether the product of the pairings is one. None if the input is malformed.
pub fn pairing(input: &[u8]) -> Option<bool> {
    if input.len() % 192 != 0 {
        return None;
    }
    let c = g1();
    let g = gamma();
    let mut acc = Fp12::one();
    for pair in input.chunks(192) {
        let p = read_g1(&c, &pair[..64])?;
        // The imaginary part comes first.
        let x = Fp2(read_fe(&pair[96..128])?, read_fe(&pair[64..96])?);
        let y = Fp2(read_fe(&pair[160..192])?, read_fe(&pair[128..160])?);
        let infinite = x.is_zero() && y.is_zero();
        if !infinite && !g2_valid((x, y), g) {
            return None;
        }
        if let (false, Some(p)) = (infinite, c.to_affine(p)) {
            acc = acc.mul(&miller(p, (x, y), g));
        }
    }
    Some(final_exp(&acc, g) == Fp12::one())
}
