//! Ethash, Ethereum's proof-of-work function. Existing miners can point at a
//! Yin node, since eth_getWork speaks of the same algorithm.

use crate::crypto::keccak::{keccak256, keccak256_parts, keccak512};
use crate::trie::H256;
use crate::u256::U256;
use std::sync::{Arc, Mutex};

const EPOCH: u64 = 30000;
const PRIME: u32 = 0x01000193;
const PARENTS: u32 = 256;
const ROUNDS: usize = 3;
const ACCESSES: u32 = 64;

type Item = [u32; 16];

fn is_prime(n: u64) -> bool {
    let mut i = 3;
    while i * i <= n {
        if n % i == 0 {
            return false;
        }
        i += 2;
    }
    n % 2 == 1
}

pub fn cache_size(epoch: u64) -> u64 {
    let mut size = (1 << 24) + (1 << 17) * epoch - 64;
    while !is_prime(size / 64) {
        size -= 128;
    }
    size
}

pub fn dataset_size(epoch: u64) -> u64 {
    let mut size = (1 << 30) + (1 << 23) * epoch - 128;
    while !is_prime(size / 128) {
        size -= 256;
    }
    size
}

pub fn seed_hash(height: u64) -> H256 {
    let mut seed = [0u8; 32];
    for _ in 0..height / EPOCH {
        seed = keccak256(&seed);
    }
    seed
}

fn words(bytes: &[u8; 64]) -> Item {
    let mut out = [0u32; 16];
    for i in 0..16 {
        out[i] = u32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]);
    }
    out
}

fn bytes(item: &Item) -> [u8; 64] {
    let mut out = [0u8; 64];
    for i in 0..16 {
        out[4 * i..4 * i + 4].copy_from_slice(&item[i].to_le_bytes());
    }
    out
}

fn fnv(a: u32, b: u32) -> u32 {
    a.wrapping_mul(PRIME) ^ b
}

pub struct Light {
    pub epoch: u64,
    cache: Vec<Item>,
    /// The size of the whole dataset in bytes.
    size: u64,
}

impl Light {
    pub fn new(epoch: u64) -> Light {
        Light::with_sizes(epoch, cache_size(epoch), dataset_size(epoch))
    }

    pub fn with_sizes(epoch: u64, cache_bytes: u64, size: u64) -> Light {
        let n = (cache_bytes / 64) as usize;
        let mut cache = Vec::with_capacity(n);
        let mut last = keccak512(&seed_hash(epoch * EPOCH));
        cache.push(words(&last));
        while cache.len() < n {
            last = keccak512(&last);
            cache.push(words(&last));
        }
        for _ in 0..ROUNDS {
            for i in 0..n {
                let other = cache[i][0] as usize % n;
                let mut mix = cache[(i + n - 1) % n];
                for (m, o) in mix.iter_mut().zip(cache[other].iter()) {
                    *m ^= *o;
                }
                cache[i] = words(&keccak512(&bytes(&mix)));
            }
        }
        Light { epoch, cache, size }
    }

    fn item(&self, index: u32) -> Item {
        let n = self.cache.len();
        let mut mix = self.cache[index as usize % n];
        mix[0] ^= index;
        mix = words(&keccak512(&bytes(&mix)));
        for i in 0..PARENTS {
            let parent = &self.cache[fnv(index ^ i, mix[(i % 16) as usize]) as usize % n];
            for (m, p) in mix.iter_mut().zip(parent.iter()) {
                *m = fnv(*m, *p);
            }
        }
        words(&keccak512(&bytes(&mix)))
    }

    /// The mix digest and the result for a nonce.
    pub fn hash(&self, header: &H256, nonce: u64) -> (H256, H256) {
        hashimoto(header, nonce, self.size, |i| self.item(i))
    }
}

/// The whole dataset, for fast mining. It takes over 1 GB.
pub struct Full {
    pub epoch: u64,
    items: Vec<Item>,
}

impl Full {
    pub fn new(light: Arc<Light>, threads: usize) -> Full {
        let count = (light.size / 64) as usize;
        let share = count.div_ceil(threads.max(1));
        let mut workers = Vec::new();
        let mut from = 0;
        while from < count {
            let to = (from + share).min(count);
            let light = light.clone();
            workers.push(std::thread::spawn(move || {
                let mut out = Vec::with_capacity(to - from);
                for i in from..to {
                    out.push(light.item(i as u32));
                }
                out
            }));
            from = to;
        }
        let mut items = Vec::with_capacity(count);
        for w in workers {
            items.extend(w.join().expect("a dataset thread failed"));
        }
        Full { epoch: light.epoch, items }
    }

    pub fn hash(&self, header: &H256, nonce: u64) -> (H256, H256) {
        hashimoto(header, nonce, self.items.len() as u64 * 64, |i| self.items[i as usize])
    }
}

fn hashimoto(header: &H256, nonce: u64, size: u64, item: impl Fn(u32) -> Item) -> (H256, H256) {
    let mut start = [0u8; 40];
    start[..32].copy_from_slice(header);
    start[32..].copy_from_slice(&nonce.to_le_bytes());
    let seed = keccak512(&start);
    let first = words(&seed);
    let mut mix = [0u32; 32];
    for i in 0..32 {
        mix[i] = first[i % 16];
    }
    let rows = (size / 128) as u32;
    for i in 0..ACCESSES {
        let row = fnv(i ^ first[0], mix[(i % 32) as usize]) % rows;
        let (a, b) = (item(2 * row), item(2 * row + 1));
        for j in 0..16 {
            mix[j] = fnv(mix[j], a[j]);
            mix[j + 16] = fnv(mix[j + 16], b[j]);
        }
    }
    let mut digest = [0u8; 32];
    for i in 0..8 {
        let v = fnv(fnv(fnv(mix[4 * i], mix[4 * i + 1]), mix[4 * i + 2]), mix[4 * i + 3]);
        digest[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    (digest, keccak256_parts(&[&seed, &digest]))
}

/// The highest result that meets a difficulty.
pub fn boundary(difficulty: U256) -> U256 {
    if difficulty <= U256::ONE {
        return U256::MAX;
    }
    // 2^256 / d, from (2^256 - 1) / d
    let (q, r) = U256::MAX.div_rem(difficulty);
    if r.wadd(U256::ONE) == difficulty { q.wadd(U256::ONE) } else { q }
}

/// Makes the caches as they are needed and keeps the latest two.
pub struct Ethash {
    caches: Mutex<Vec<Arc<Light>>>,
}

impl Ethash {
    pub fn new() -> Ethash {
        Ethash { caches: Mutex::new(Vec::new()) }
    }

    pub fn light(&self, height: u64) -> Arc<Light> {
        let epoch = height / EPOCH;
        let mut caches = self.caches.lock().unwrap();
        if let Some(c) = caches.iter().find(|c| c.epoch == epoch) {
            return c.clone();
        }
        let made = Arc::new(Light::new(epoch));
        if caches.len() >= 2 {
            caches.remove(0);
        }
        caches.push(made.clone());
        made
    }

    pub fn verify(&self, height: u64, header: &H256, nonce: u64, mix: &H256, difficulty: U256) -> bool {
        let (digest, result) = self.light(height).hash(header, nonce);
        digest == *mix && U256::from_be(&result) <= boundary(difficulty)
    }
}
