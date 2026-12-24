//! Keccak-f[1600] and the sponges that Ethereum builds on it: Keccak-256,
//! Keccak-512 (Ethash) and SHAKE256 (leanSPHINCS and EIP-8141).

const ROUND: [u64; 24] = [
    0x0000000000000001, 0x0000000000008082, 0x800000000000808a, 0x8000000080008000,
    0x000000000000808b, 0x0000000080000001, 0x8000000080008081, 0x8000000000008009,
    0x000000000000008a, 0x0000000000000088, 0x0000000080008009, 0x000000008000000a,
    0x000000008000808b, 0x800000000000008b, 0x8000000000008089, 0x8000000000008003,
    0x8000000000008002, 0x8000000000000080, 0x000000000000800a, 0x800000008000000a,
    0x8000000080008081, 0x8000000000008080, 0x0000000080000001, 0x8000000080008008,
];

const ROTATE: [u32; 24] = [1, 3, 6, 10, 15, 21, 28, 36, 45, 55, 2, 14, 27, 41, 56, 8, 25, 43, 62, 18, 39, 61, 20, 44];
const LANE: [usize; 24] = [10, 7, 11, 17, 18, 3, 5, 16, 8, 21, 24, 4, 15, 23, 19, 13, 12, 2, 20, 14, 22, 9, 6, 1];

pub fn permute(a: &mut [u64; 25]) {
    for round in 0..24 {
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20];
        }
        for x in 0..5 {
            let d = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
            a[x] ^= d;
            a[x + 5] ^= d;
            a[x + 10] ^= d;
            a[x + 15] ^= d;
            a[x + 20] ^= d;
        }
        let mut last = a[1];
        for i in 0..24 {
            let lane = LANE[i];
            let kept = a[lane];
            a[lane] = last.rotate_left(ROTATE[i]);
            last = kept;
        }
        let mut y = 0;
        while y < 25 {
            let row = [a[y], a[y + 1], a[y + 2], a[y + 3], a[y + 4]];
            a[y] = row[0] ^ (!row[1] & row[2]);
            a[y + 1] = row[1] ^ (!row[2] & row[3]);
            a[y + 2] = row[2] ^ (!row[3] & row[4]);
            a[y + 3] = row[3] ^ (!row[4] & row[0]);
            a[y + 4] = row[4] ^ (!row[0] & row[1]);
            y += 5;
        }
        a[0] ^= ROUND[round];
    }
}

#[derive(Clone)]
pub struct Sponge {
    state: [u64; 25],
    rate: usize,
    at: usize,
    pad: u8,
    squeezing: bool,
}

impl Sponge {
    fn new(rate: usize, pad: u8) -> Sponge {
        Sponge { state: [0; 25], rate, at: 0, pad, squeezing: false }
    }

    pub fn keccak256() -> Sponge {
        Sponge::new(136, 0x01)
    }

    pub fn keccak512() -> Sponge {
        Sponge::new(72, 0x01)
    }

    pub fn shake256() -> Sponge {
        Sponge::new(136, 0x1f)
    }

    pub fn update(&mut self, data: &[u8]) {
        let mut data = data;
        while !data.is_empty() {
            if self.at % 8 == 0 && data.len() >= 8 {
                let mut lane = [0u8; 8];
                lane.copy_from_slice(&data[..8]);
                self.state[self.at / 8] ^= u64::from_le_bytes(lane);
                self.at += 8;
                data = &data[8..];
            } else {
                self.state[self.at / 8] ^= (data[0] as u64) << (8 * (self.at % 8));
                self.at += 1;
                data = &data[1..];
            }
            if self.at == self.rate {
                permute(&mut self.state);
                self.at = 0;
            }
        }
    }

    pub fn read(&mut self, out: &mut [u8]) {
        if !self.squeezing {
            self.state[self.at / 8] ^= (self.pad as u64) << (8 * (self.at % 8));
            self.state[self.rate / 8 - 1] ^= 0x80u64 << 56;
            permute(&mut self.state);
            self.at = 0;
            self.squeezing = true;
        }
        for b in out.iter_mut() {
            if self.at == self.rate {
                permute(&mut self.state);
                self.at = 0;
            }
            *b = (self.state[self.at / 8] >> (8 * (self.at % 8))) as u8;
            self.at += 1;
        }
    }
}

pub fn keccak256(data: &[u8]) -> [u8; 32] {
    let mut s = Sponge::keccak256();
    s.update(data);
    let mut out = [0u8; 32];
    s.read(&mut out);
    out
}

/// Keccak-256 of the concatenation of `parts`.
pub fn keccak256_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut s = Sponge::keccak256();
    for p in parts {
        s.update(p);
    }
    let mut out = [0u8; 32];
    s.read(&mut out);
    out
}

pub fn keccak512(data: &[u8]) -> [u8; 64] {
    let mut s = Sponge::keccak512();
    s.update(data);
    let mut out = [0u8; 64];
    s.read(&mut out);
    out
}

pub fn shake256(data: &[u8], out: &mut [u8]) {
    let mut s = Sponge::shake256();
    s.update(data);
    s.read(out);
}
