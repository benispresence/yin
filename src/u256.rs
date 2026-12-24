//! 256-bit unsigned integers, as the EVM defines them, and the limb arithmetic
//! that modular exponentiation shares. Limbs are little-endian u64s.

use std::cmp::Ordering;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct U256(pub [u64; 4]);

impl PartialOrd for U256 {
    fn partial_cmp(&self, other: &U256) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for U256 {
    fn cmp(&self, other: &U256) -> Ordering {
        let mut i = 4;
        while i > 0 {
            i -= 1;
            if self.0[i] != other.0[i] {
                return if self.0[i] < other.0[i] { Ordering::Less } else { Ordering::Greater };
            }
        }
        Ordering::Equal
    }
}

/// a + b + carry
#[inline]
pub fn adc(a: u64, b: u64, carry: u64) -> (u64, u64) {
    let t = a as u128 + b as u128 + carry as u128;
    (t as u64, (t >> 64) as u64)
}

/// a - b - borrow
#[inline]
pub fn sbb(a: u64, b: u64, borrow: u64) -> (u64, u64) {
    let (d, x) = a.overflowing_sub(b);
    let (d, y) = d.overflowing_sub(borrow);
    (d, (x | y) as u64)
}

/// acc + a * b + carry
#[inline]
pub fn mac(acc: u64, a: u64, b: u64, carry: u64) -> (u64, u64) {
    let t = acc as u128 + (a as u128) * (b as u128) + carry as u128;
    (t as u64, (t >> 64) as u64)
}

/// Divides `num` by `den` (Knuth's algorithm D). Returns the quotient and the
/// remainder. `den` must not be zero.
pub fn div_rem_limbs(num: &[u64], den: &[u64]) -> (Vec<u64>, Vec<u64>) {
    let mut n = den.len();
    while n > 0 && den[n - 1] == 0 {
        n -= 1;
    }
    assert!(n > 0, "division by zero");
    let mut m = num.len();
    while m > 0 && num[m - 1] == 0 {
        m -= 1;
    }
    let mut quotient = vec![0u64; num.len()];
    if m < n {
        let mut rem = num[..m].to_vec();
        rem.resize(den.len(), 0);
        return (quotient, rem);
    }
    if n == 1 {
        let d = den[0] as u128;
        let mut r = 0u128;
        let mut i = m;
        while i > 0 {
            i -= 1;
            let cur = (r << 64) | num[i] as u128;
            quotient[i] = (cur / d) as u64;
            r = cur % d;
        }
        let mut rem = vec![0u64; den.len()];
        rem[0] = r as u64;
        return (quotient, rem);
    }
    let shift = den[n - 1].leading_zeros();
    let mut v = vec![0u64; n];
    let mut u = vec![0u64; m + 1];
    if shift == 0 {
        v.copy_from_slice(&den[..n]);
        u[..m].copy_from_slice(&num[..m]);
    } else {
        for i in 0..n {
            let low = if i == 0 { 0 } else { den[i - 1] >> (64 - shift) };
            v[i] = (den[i] << shift) | low;
        }
        for i in 0..m {
            let low = if i == 0 { 0 } else { num[i - 1] >> (64 - shift) };
            u[i] = (num[i] << shift) | low;
        }
        u[m] = num[m - 1] >> (64 - shift);
    }
    let top = v[n - 1] as u128;
    let next = v[n - 2] as u128;
    let mut j = m - n + 1;
    while j > 0 {
        j -= 1;
        let head = ((u[j + n] as u128) << 64) | u[j + n - 1] as u128;
        let (mut q, mut r) = if u[j + n] as u128 >= top {
            (u64::MAX as u128, head - (u64::MAX as u128) * top)
        } else {
            (head / top, head % top)
        };
        while (r >> 64) == 0 && q * next > ((r << 64) | u[j + n - 2] as u128) {
            q -= 1;
            r += top;
        }
        let mut borrow = 0u64;
        let mut carry = 0u64;
        for i in 0..n {
            let (low, high) = mac(0, q as u64, v[i], carry);
            carry = high;
            let (d, b) = sbb(u[i + j], low, borrow);
            u[i + j] = d;
            borrow = b;
        }
        let (d, b) = sbb(u[j + n], carry, borrow);
        u[j + n] = d;
        if b != 0 {
            q -= 1;
            let mut c = 0u64;
            for i in 0..n {
                let (s, k) = adc(u[i + j], v[i], c);
                u[i + j] = s;
                c = k;
            }
            u[j + n] = u[j + n].wrapping_add(c);
        }
        quotient[j] = q as u64;
    }
    let mut rem = vec![0u64; den.len()];
    for i in 0..n {
        rem[i] = if shift == 0 { u[i] } else { (u[i] >> shift) | (u[i + 1] << (64 - shift)) };
    }
    (quotient, rem)
}

impl U256 {
    pub const ZERO: U256 = U256([0; 4]);
    pub const ONE: U256 = U256([1, 0, 0, 0]);
    pub const MAX: U256 = U256([u64::MAX; 4]);

    pub const fn from_u64(v: u64) -> U256 {
        U256([v, 0, 0, 0])
    }

    pub const fn from_u128(v: u128) -> U256 {
        U256([v as u64, (v >> 64) as u64, 0, 0])
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0; 4]
    }

    /// The value as a u64, if it fits.
    pub fn to_u64(&self) -> Option<u64> {
        if self.0[1] | self.0[2] | self.0[3] == 0 { Some(self.0[0]) } else { None }
    }

    /// The value as a u64, or u64::MAX if it does not fit.
    pub fn sat_u64(&self) -> u64 {
        self.to_u64().unwrap_or(u64::MAX)
    }

    pub fn to_u128(&self) -> Option<u128> {
        if self.0[2] | self.0[3] == 0 { Some(self.0[0] as u128 | ((self.0[1] as u128) << 64)) } else { None }
    }

    /// Reads up to 32 big-endian bytes.
    pub fn from_be(bytes: &[u8]) -> U256 {
        let mut buf = [0u8; 32];
        let n = bytes.len().min(32);
        buf[32 - n..].copy_from_slice(&bytes[bytes.len() - n..]);
        let mut out = [0u64; 4];
        for i in 0..4 {
            let mut limb = [0u8; 8];
            limb.copy_from_slice(&buf[24 - 8 * i..32 - 8 * i]);
            out[i] = u64::from_be_bytes(limb);
        }
        U256(out)
    }

    pub fn to_be(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        for i in 0..4 {
            out[24 - 8 * i..32 - 8 * i].copy_from_slice(&self.0[i].to_be_bytes());
        }
        out
    }

    /// Big-endian bytes without leading zeros, as RLP wants integers.
    pub fn to_be_trimmed(&self) -> Vec<u8> {
        let all = self.to_be();
        let skip = all.iter().take_while(|b| **b == 0).count();
        all[skip..].to_vec()
    }

    pub fn from_address(a: &[u8; 20]) -> U256 {
        U256::from_be(a)
    }

    pub fn to_address(&self) -> [u8; 20] {
        let mut out = [0u8; 20];
        out.copy_from_slice(&self.to_be()[12..]);
        out
    }

    pub fn bits(&self) -> u32 {
        let mut i = 4;
        while i > 0 {
            i -= 1;
            if self.0[i] != 0 {
                return 64 * i as u32 + 64 - self.0[i].leading_zeros();
            }
        }
        0
    }

    pub fn bit(&self, i: usize) -> bool {
        i < 256 && (self.0[i / 64] >> (i % 64)) & 1 == 1
    }

    pub fn overflowing_add(self, o: U256) -> (U256, bool) {
        let mut out = [0u64; 4];
        let mut c = 0;
        for i in 0..4 {
            let (s, k) = adc(self.0[i], o.0[i], c);
            out[i] = s;
            c = k;
        }
        (U256(out), c != 0)
    }

    pub fn overflowing_sub(self, o: U256) -> (U256, bool) {
        let mut out = [0u64; 4];
        let mut b = 0;
        for i in 0..4 {
            let (d, k) = sbb(self.0[i], o.0[i], b);
            out[i] = d;
            b = k;
        }
        (U256(out), b != 0)
    }

    pub fn wadd(self, o: U256) -> U256 {
        self.overflowing_add(o).0
    }

    pub fn wsub(self, o: U256) -> U256 {
        self.overflowing_sub(o).0
    }

    pub fn checked_add(self, o: U256) -> Option<U256> {
        let (v, over) = self.overflowing_add(o);
        if over { None } else { Some(v) }
    }

    pub fn checked_sub(self, o: U256) -> Option<U256> {
        let (v, over) = self.overflowing_sub(o);
        if over { None } else { Some(v) }
    }

    pub fn full_mul(self, o: U256) -> [u64; 8] {
        let mut out = [0u64; 8];
        for i in 0..4 {
            let mut c = 0;
            for j in 0..4 {
                let (l, h) = mac(out[i + j], self.0[i], o.0[j], c);
                out[i + j] = l;
                c = h;
            }
            out[i + 4] = c;
        }
        out
    }

    pub fn wmul(self, o: U256) -> U256 {
        let p = self.full_mul(o);
        U256([p[0], p[1], p[2], p[3]])
    }

    pub fn checked_mul(self, o: U256) -> Option<U256> {
        let p = self.full_mul(o);
        if p[4] | p[5] | p[6] | p[7] != 0 { None } else { Some(U256([p[0], p[1], p[2], p[3]])) }
    }

    /// Quotient and remainder. Both are zero for a zero divisor, as in the EVM.
    pub fn div_rem(self, d: U256) -> (U256, U256) {
        if d.is_zero() {
            return (U256::ZERO, U256::ZERO);
        }
        if self < d {
            return (U256::ZERO, self);
        }
        if let (Some(a), Some(b)) = (self.to_u128(), d.to_u128()) {
            return (U256::from_u128(a / b), U256::from_u128(a % b));
        }
        let (q, r) = div_rem_limbs(&self.0, &d.0);
        (U256([q[0], q[1], q[2], q[3]]), U256([r[0], r[1], r[2], r[3]]))
    }

    pub fn div(self, d: U256) -> U256 {
        self.div_rem(d).0
    }

    pub fn rem(self, d: U256) -> U256 {
        self.div_rem(d).1
    }

    pub fn is_neg(&self) -> bool {
        self.0[3] >> 63 == 1
    }

    pub fn neg(self) -> U256 {
        U256::ZERO.wsub(self)
    }

    pub fn not(self) -> U256 {
        U256([!self.0[0], !self.0[1], !self.0[2], !self.0[3]])
    }

    pub fn and(self, o: U256) -> U256 {
        U256([self.0[0] & o.0[0], self.0[1] & o.0[1], self.0[2] & o.0[2], self.0[3] & o.0[3]])
    }

    pub fn or(self, o: U256) -> U256 {
        U256([self.0[0] | o.0[0], self.0[1] | o.0[1], self.0[2] | o.0[2], self.0[3] | o.0[3]])
    }

    pub fn xor(self, o: U256) -> U256 {
        U256([self.0[0] ^ o.0[0], self.0[1] ^ o.0[1], self.0[2] ^ o.0[2], self.0[3] ^ o.0[3]])
    }

    pub fn sdiv(self, d: U256) -> U256 {
        let a = if self.is_neg() { self.neg() } else { self };
        let b = if d.is_neg() { d.neg() } else { d };
        let q = a.div(b);
        if self.is_neg() != d.is_neg() { q.neg() } else { q }
    }

    pub fn smod(self, d: U256) -> U256 {
        let a = if self.is_neg() { self.neg() } else { self };
        let b = if d.is_neg() { d.neg() } else { d };
        let r = a.rem(b);
        if self.is_neg() { r.neg() } else { r }
    }

    /// Signed comparison.
    pub fn slt(self, o: U256) -> bool {
        if self.is_neg() != o.is_neg() { self.is_neg() } else { self < o }
    }

    pub fn add_mod(self, o: U256, m: U256) -> U256 {
        if m.is_zero() {
            return U256::ZERO;
        }
        let (s, over) = self.overflowing_add(o);
        let wide = [s.0[0], s.0[1], s.0[2], s.0[3], over as u64];
        let (_, r) = div_rem_limbs(&wide, &m.0);
        U256([r[0], r[1], r[2], r[3]])
    }

    pub fn mul_mod(self, o: U256, m: U256) -> U256 {
        if m.is_zero() {
            return U256::ZERO;
        }
        let (_, r) = div_rem_limbs(&self.full_mul(o), &m.0);
        U256([r[0], r[1], r[2], r[3]])
    }

    pub fn wpow(self, e: U256) -> U256 {
        let mut result = U256::ONE;
        let mut i = e.bits() as usize;
        while i > 0 {
            i -= 1;
            result = result.wmul(result);
            if e.bit(i) {
                result = result.wmul(self);
            }
        }
        result
    }

    pub fn shl(self, n: u64) -> U256 {
        if n >= 256 {
            return U256::ZERO;
        }
        let (words, bits) = ((n / 64) as usize, (n % 64) as u32);
        let mut out = [0u64; 4];
        for i in words..4 {
            out[i] = self.0[i - words] << bits;
            if bits > 0 && i > words {
                out[i] |= self.0[i - words - 1] >> (64 - bits);
            }
        }
        U256(out)
    }

    pub fn shr(self, n: u64) -> U256 {
        if n >= 256 {
            return U256::ZERO;
        }
        let (words, bits) = ((n / 64) as usize, (n % 64) as u32);
        let mut out = [0u64; 4];
        for i in 0..4 - words {
            out[i] = self.0[i + words] >> bits;
            if bits > 0 && i + words + 1 < 4 {
                out[i] |= self.0[i + words + 1] << (64 - bits);
            }
        }
        U256(out)
    }

    pub fn sar(self, n: u64) -> U256 {
        if !self.is_neg() {
            return self.shr(n);
        }
        if n >= 256 {
            return U256::MAX;
        }
        if n == 0 {
            return self;
        }
        self.shr(n).or(U256::MAX.shl(256 - n))
    }

    pub fn sign_extend(self, index: U256) -> U256 {
        match index.to_u64() {
            Some(i) if i < 31 => {
                let bit = (8 * i + 7) as usize;
                let mask = U256::MAX.shl(bit as u64 + 1);
                if self.bit(bit) { self.or(mask) } else { self.and(mask.not()) }
            }
            _ => self,
        }
    }

    pub fn from_dec(s: &str) -> Option<U256> {
        if s.is_empty() {
            return None;
        }
        let ten = U256::from_u64(10);
        let mut v = U256::ZERO;
        for c in s.bytes() {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v.checked_mul(ten)?.checked_add(U256::from_u64((c - b'0') as u64))?;
        }
        Some(v)
    }

    /// Parses "0x.." as hexadecimal and anything else as decimal.
    pub fn parse(s: &str) -> Option<U256> {
        match s.strip_prefix("0x") {
            Some(digits) => {
                if digits.is_empty() {
                    return Some(U256::ZERO);
                }
                let digits = digits.trim_start_matches('0');
                if digits.len() > 64 {
                    return None;
                }
                let mut v = U256::ZERO;
                for c in digits.chars() {
                    v = v.shl(4).or(U256::from_u64(c.to_digit(16)? as u64));
                }
                Some(v)
            }
            None => U256::from_dec(s),
        }
    }

    #[cfg(test)]
    pub fn to_dec(&self) -> String {
        if self.is_zero() {
            return String::from("0");
        }
        let chunk = U256::from_u64(10_000_000_000_000_000_000);
        let mut parts: Vec<u64> = Vec::new();
        let mut v = *self;
        while !v.is_zero() {
            let (q, r) = v.div_rem(chunk);
            parts.push(r.0[0]);
            v = q;
        }
        let mut out = String::new();
        let mut first = true;
        for p in parts.iter().rev() {
            if first {
                out.push_str(&format!("{}", p));
                first = false;
            } else {
                out.push_str(&format!("{:019}", p));
            }
        }
        out
    }

    /// Hexadecimal with no leading zeros, as JSON-RPC wants quantities.
    pub fn to_hex(&self) -> String {
        if self.is_zero() {
            return String::from("0x0");
        }
        let mut out = String::from("0x");
        let mut i = 4;
        let mut started = false;
        while i > 0 {
            i -= 1;
            if started {
                out.push_str(&format!("{:016x}", self.0[i]));
            } else if self.0[i] != 0 {
                out.push_str(&format!("{:x}", self.0[i]));
                started = true;
            }
        }
        out
    }
}
