//! ChaCha20-Poly1305 (RFC 8439), which IPFS nodes use between each other.

fn block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let word = |b: &[u8], i: usize| u32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
    let mut start = [0x61707865, 0x3320646e, 0x79622d32, 0x6b206574, 0, 0, 0, 0, 0, 0, 0, 0, counter, 0, 0, 0];
    for i in 0..8 {
        start[4 + i] = word(key, i);
    }
    for i in 0..3 {
        start[13 + i] = word(nonce, i);
    }
    let mut s = start;
    let mut quarter = |a: usize, b: usize, c: usize, d: usize| {
        s[a] = s[a].wrapping_add(s[b]);
        s[d] = (s[d] ^ s[a]).rotate_left(16);
        s[c] = s[c].wrapping_add(s[d]);
        s[b] = (s[b] ^ s[c]).rotate_left(12);
        s[a] = s[a].wrapping_add(s[b]);
        s[d] = (s[d] ^ s[a]).rotate_left(8);
        s[c] = s[c].wrapping_add(s[d]);
        s[b] = (s[b] ^ s[c]).rotate_left(7);
    };
    for _ in 0..10 {
        for i in 0..4 {
            quarter(i, 4 + i, 8 + i, 12 + i);
        }
        for i in 0..4 {
            quarter(i, 4 + (i + 1) % 4, 8 + (i + 2) % 4, 12 + (i + 3) % 4);
        }
    }
    let mut out = [0u8; 64];
    for i in 0..16 {
        out[4 * i..4 * i + 4].copy_from_slice(&s[i].wrapping_add(start[i]).to_le_bytes());
    }
    out
}

fn stream(key: &[u8; 32], nonce: &[u8; 12], data: &mut [u8]) {
    for (i, part) in data.chunks_mut(64).enumerate() {
        let pad = block(key, i as u32 + 1, nonce);
        for (d, p) in part.iter_mut().zip(pad) {
            *d ^= p;
        }
    }
}

/// Poly1305 over the bytes that the RFC says. The number has five limbs of 26
/// bits, so no product is larger than 64 bits.
fn tag(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &[u8]) -> [u8; 16] {
    let once = block(key, 0, nonce);
    let word = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as u64;
    let r = [
        word(&once, 0) & 0x3ffffff,
        word(&once, 3) >> 2 & 0x3ffff03,
        word(&once, 6) >> 4 & 0x3ffc0ff,
        word(&once, 9) >> 6 & 0x3f03fff,
        word(&once, 12) >> 8 & 0x00fffff,
    ];
    let mut h = [0u64; 5];
    let mut add = |part: &[u8]| {
        // Each part is filled up with zeros here, so every block is a whole one.
        for b in part.chunks(16) {
            let mut m = [0u8; 17];
            m[..b.len()].copy_from_slice(b);
            m[16] = 1;
            h[0] += word(&m, 0) & 0x3ffffff;
            h[1] += word(&m, 3) >> 2 & 0x3ffffff;
            h[2] += word(&m, 6) >> 4 & 0x3ffffff;
            h[3] += word(&m, 9) >> 6 & 0x3ffffff;
            h[4] += word(&m, 12) >> 8 | (m[16] as u64) << 24;
            let mut d = [0u64; 5];
            for i in 0..5 {
                for j in 0..5 {
                    // What passes 130 bits comes back five times.
                    let f = if i + j < 5 { 1 } else { 5 };
                    d[(i + j) % 5] += h[i] * r[j] * f;
                }
            }
            let mut carry = 0;
            for i in 0..5 {
                d[i] += carry;
                carry = d[i] >> 26;
                h[i] = d[i] & 0x3ffffff;
            }
            h[0] += carry * 5;
            h[1] += h[0] >> 26;
            h[0] &= 0x3ffffff;
        }
    };
    add(extra);
    add(data);
    let mut sizes = [0u8; 16];
    sizes[..8].copy_from_slice(&(extra.len() as u64).to_le_bytes());
    sizes[8..].copy_from_slice(&(data.len() as u64).to_le_bytes());
    add(&sizes);
    // Fully reduced: h, or h - (2^130 - 5) if that isn't negative
    for _ in 0..2 {
        let mut carry = 0;
        for x in h.iter_mut() {
            *x += carry;
            carry = *x >> 26;
            *x &= 0x3ffffff;
        }
        h[0] += carry * 5;
    }
    let mut g = h;
    let mut carry = 5;
    for x in g.iter_mut() {
        *x += carry;
        carry = *x >> 26;
        *x &= 0x3ffffff;
    }
    if carry == 1 {
        h = g;
    }
    let low = h[0] as u128 | (h[1] as u128) << 26 | (h[2] as u128) << 52 | (h[3] as u128) << 78 | (h[4] as u128) << 104;
    let mut s = [0u8; 16];
    s.copy_from_slice(&once[16..32]);
    low.wrapping_add(u128::from_le_bytes(s)).to_le_bytes()
}

/// Encrypts `data`, and puts the tag behind it.
pub fn seal(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    stream(key, nonce, &mut out);
    let t = tag(key, nonce, extra, &out);
    out.extend_from_slice(&t);
    out
}

/// Decrypts what `seal` made. None if anything was changed.
pub fn open(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let at = data.len().checked_sub(16)?;
    let wrong = tag(key, nonce, extra, &data[..at]).iter().zip(&data[at..]).fold(0, |w, (a, b)| w | (a ^ b));
    if wrong != 0 {
        return None;
    }
    let mut out = data[..at].to_vec();
    stream(key, nonce, &mut out);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hex;

    #[test]
    fn it_is_the_one_of_rfc_8439() {
        let key: [u8; 32] = std::array::from_fn(|i| 0x80 + i as u8);
        let nonce = [7, 0, 0, 0, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47];
        let extra = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
        let text = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let sealed = seal(&key, &nonce, &extra, text);
        assert_eq!(hex::encode0x(&sealed[..16]), "0xd31a8d34648e60db7b86afbc53ef7ec2");
        assert_eq!(hex::encode0x(&sealed[114..]), "0x1ae10b594f09e26a7e902ecbd0600691");
        assert_eq!(open(&key, &nonce, &extra, &sealed).unwrap(), text);
        for i in [0, 60, 113, 114, 129] {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert!(open(&key, &nonce, &extra, &bad).is_none());
        }
        assert!(open(&key, &nonce, &[], &sealed).is_none());
        assert!(open(&key, &nonce, &[], &[0; 15]).is_none());
        for n in [0, 1, 15, 16, 17, 63, 64, 65, 1000] {
            let data = vec![0xff; n];
            assert_eq!(open(&key, &nonce, &data, &seal(&key, &nonce, &data, &data)).unwrap(), data);
        }
    }
}
