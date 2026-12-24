//! leanSPHINCS, the stateless hash-based post-quantum signature scheme that
//! Ethereum proposes for transactions (EIP-8141).
//!
//! This is a port of go-ethereum's crypto/leansphincs at commit 1f7f30ac, which
//! follows ethereum/lean-sphincs at commit 27c690a4 (the 160-bit parameters).
//! Copyright 2026 The go-ethereum Authors, LGPL-3.0-or-later.
//!
//! It is SLH-DSA (FIPS 205) over Keccak-256 truncated to 20 bytes, with a
//! WOTS+C one-time signature, a FORS few-time signature of 17 trees of height
//! 10, and a hypertree of heights 5, 5 and 20.

use super::keccak::{keccak256_parts, permute, Sponge};

/// The length of a hash value, a Merkle node and the public seed.
pub const N: usize = 20;
pub type Node = [u8; N];

pub const SEED_SIZE: usize = 32;
pub const MESSAGE_SIZE: usize = 40;
pub const PUBLIC_KEY_SIZE: usize = 2 * N;
pub const SIGNATURE_SIZE: usize = N + FORS_SIG_SIZE + 3 * WOTS_SIG_SIZE + 30 * N;

const CHAINS: usize = 2 * N;
const CHAIN_END: u8 = 15;
const TARGET_SUM: u32 = 375;
const WOTS_SIG_SIZE: usize = 4 + CHAINS * N;
const FORS_TREES: usize = 17;
const FORS_HEIGHT: u32 = 10;
const FORS_OPENING: usize = 11 * N;
const FORS_SIG_SIZE: usize = FORS_TREES * FORS_OPENING;
const LAYERS: usize = 3;
const TOP: usize = LAYERS - 1;
const HEIGHTS: [u32; LAYERS] = [5, 5, 20];
const MAX_TRIES: u32 = u32::MAX;

/// FIPS 205's framing of a message: 0, the context's length and the context.
const FRAME: &[u8] = b"\x00\x12leanSPHINCS:160-v1";

const CHAIN: u8 = 0;
const WOTS_PK: u8 = 1;
const TREE: u8 = 2;
const FORS_TREE: u8 = 3;
const FORS_ROOTS: u8 = 4;
const WOTS_PRF: u8 = 5;
const FORS_PRF: u8 = 6;
const ENCODING: u8 = 7;
const SURROGATE: u8 = 8;
const KEYS: u8 = 9;

/// How many top leaves a key keeps, which sets how many messages it may sign.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    /// 2^10 leaves, for up to 130,687 signing requests.
    Standard,
    /// 2^20 leaves, for up to 33,981,680 signing requests.
    Automated,
}

impl Profile {
    pub fn height(self) -> u32 {
        match self {
            Profile::Standard => 10,
            Profile::Automated => 20,
        }
    }

    /// The most signing requests that a key may ever serve.
    pub fn limit(self) -> u64 {
        match self {
            Profile::Standard => 130_687,
            Profile::Automated => 33_981_680,
        }
    }
}

/// The 22-byte address that separates the domain of each hash.
#[derive(Clone, Copy)]
struct Address {
    layer: u8,
    tree: u64,
    kind: u8,
    pair: u32,
    word2: u32,
    word3: u32,
}

struct Hasher {
    seed: Node,
}

impl Hasher {
    fn header(&self, a: &Address) -> [u8; 42] {
        let mut out = [0u8; 42];
        out[..20].copy_from_slice(&self.seed);
        out[20] = a.layer;
        out[21..29].copy_from_slice(&a.tree.to_be_bytes());
        out[29] = a.kind;
        out[30..34].copy_from_slice(&a.pair.to_be_bytes());
        out[34..38].copy_from_slice(&a.word2.to_be_bytes());
        out[38..42].copy_from_slice(&a.word3.to_be_bytes());
        out
    }

    /// The first 20 bytes of Keccak-256(seed || address || payload).
    fn hash(&self, a: &Address, payload: &[u8]) -> Node {
        let mut out = [0u8; N];
        out.copy_from_slice(&keccak256_parts(&[&self.header(a), payload])[..N]);
        out
    }

    /// The same for at most 40 bytes of payload, which fit in one block. Nearly
    /// all of the scheme's time goes here.
    fn short(&self, a: &Address, payload: &[u8]) -> Node {
        let mut block = [0u8; 88];
        block[..42].copy_from_slice(&self.header(a));
        block[42..42 + payload.len()].copy_from_slice(payload);
        block[42 + payload.len()] = 1;
        let mut state = [0u64; 25];
        for i in 0..11 {
            let mut lane = [0u8; 8];
            lane.copy_from_slice(&block[8 * i..8 * i + 8]);
            state[i] = u64::from_le_bytes(lane);
        }
        state[16] = 0x80u64 << 56;
        permute(&mut state);
        let mut out = [0u8; N];
        out[..8].copy_from_slice(&state[0].to_le_bytes());
        out[8..16].copy_from_slice(&state[1].to_le_bytes());
        out[16..].copy_from_slice(&state[2].to_le_bytes()[..4]);
        out
    }

    fn pair(&self, a: &Address, left: &[u8], right: &[u8]) -> Node {
        let mut both = [0u8; 2 * N];
        both[..N].copy_from_slice(left);
        both[N..].copy_from_slice(right);
        self.short(a, &both)
    }

    /// Derives secrets from the master seed. Verification never needs this.
    fn secrets(&self, a: &Address, seed: &[u8; SEED_SIZE], out: &mut [u8]) {
        let mut s = Sponge::shake256();
        s.update(&self.header(a));
        s.update(seed);
        s.read(out);
    }

    /// Rebuilds a Merkle root from a leaf and its authentication path. `at`
    /// gives the address of the node at a height and an index.
    fn climb(&self, leaf: Node, index: u32, path: &[u8], at: &impl Fn(u32, u32) -> Address) -> Node {
        let mut node = leaf;
        for (i, sibling) in path.chunks(N).enumerate() {
            let height = i as u32 + 1;
            let a = at(height, index >> height);
            node = if (index >> i) & 1 == 0 { self.pair(&a, &node, sibling) } else { self.pair(&a, sibling, &node) };
        }
        node
    }

    fn merkleize(&self, leaves: Vec<Node>, at: &impl Fn(u32, u32) -> Address) -> Vec<Vec<Node>> {
        let mut levels = vec![leaves];
        let mut height = 1u32;
        loop {
            let below = &levels[levels.len() - 1];
            if below.len() <= 1 {
                return levels;
            }
            let mut above = Vec::with_capacity(below.len() / 2);
            for i in 0..below.len() / 2 {
                above.push(self.pair(&at(height, i as u32), &below[2 * i], &below[2 * i + 1]));
            }
            levels.push(above);
            height += 1;
        }
    }

    fn digits(&self, w: &Wots, msg: &Node, counter: &[u8]) -> ([u8; CHAINS], u32) {
        let mut payload = [0u8; N + 4];
        payload[..N].copy_from_slice(msg);
        payload[N..].copy_from_slice(counter);
        let h = self.short(&w.address(ENCODING, 0, 0), &payload);
        let mut digits = [0u8; CHAINS];
        let mut sum = 0u32;
        for i in 0..N {
            digits[2 * i] = h[i] >> 4;
            digits[2 * i + 1] = h[i] & 15;
            sum += (h[i] >> 4) as u32 + (h[i] & 15) as u32;
        }
        (digits, sum)
    }

    fn chain(&self, w: &Wots, index: usize, start: Node, from: u8, to: u8) -> Node {
        let mut node = start;
        for pos in from..to {
            node = self.short(&w.address(CHAIN, index as u32, pos as u32), &node);
        }
        node
    }

    fn wots_starts(&self, seed: &[u8; SEED_SIZE], w: &Wots) -> [u8; CHAINS * N] {
        let mut out = [0u8; CHAINS * N];
        self.secrets(&w.address(WOTS_PRF, 0, 0), seed, &mut out);
        out
    }

    fn wots_pk(&self, seed: &[u8; SEED_SIZE], w: &Wots) -> Node {
        let mut ends = self.wots_starts(seed, w);
        for i in 0..CHAINS {
            let end = self.chain(w, i, node(&ends[i * N..(i + 1) * N]), 0, CHAIN_END);
            ends[i * N..(i + 1) * N].copy_from_slice(&end);
        }
        self.hash(&w.address(WOTS_PK, 0, 0), &ends)
    }

    fn wots_sign(&self, out: &mut Vec<u8>, seed: &[u8; SEED_SIZE], w: &Wots, msg: &Node) -> Option<()> {
        // Search for a counter whose digits have the right sum.
        let mut tries = 0u32;
        let digits = loop {
            let (digits, sum) = self.digits(w, msg, &tries.to_be_bytes());
            if sum == TARGET_SUM {
                break digits;
            }
            if tries == MAX_TRIES {
                return None;
            }
            tries += 1;
        };
        let starts = self.wots_starts(seed, w);
        out.extend_from_slice(&tries.to_be_bytes());
        for i in 0..CHAINS {
            out.extend_from_slice(&self.chain(w, i, node(&starts[i * N..(i + 1) * N]), 0, digits[i]));
        }
        Some(())
    }

    fn wots_recover(&self, w: &Wots, msg: &Node, sig: &[u8]) -> Option<Node> {
        let (digits, sum) = self.digits(w, msg, &sig[..4]);
        if sum != TARGET_SUM {
            return None;
        }
        let mut ends = [0u8; CHAINS * N];
        for i in 0..CHAINS {
            let at = 4 + i * N;
            let end = self.chain(w, i, node(&sig[at..at + N]), digits[i], CHAIN_END);
            ends[i * N..(i + 1) * N].copy_from_slice(&end);
        }
        Some(self.hash(&w.address(WOTS_PK, 0, 0), &ends))
    }

    fn fors_pk(&self, tree: u64, leaf: u32, roots: &[u8]) -> Node {
        self.hash(&Address { layer: 0, tree, kind: FORS_ROOTS, pair: leaf, word2: 0, word3: 0 }, roots)
    }

    fn fors_recover(&self, tree: u64, leaf: u32, indices: &[u32; FORS_TREES], sig: &[u8]) -> Node {
        let mut roots = [0u8; FORS_TREES * N];
        for t in 0..FORS_TREES {
            let opening = &sig[t * FORS_OPENING..(t + 1) * FORS_OPENING];
            let at = |height: u32, index: u32| fors_address(tree, leaf, t as u32, height, index);
            let start = self.short(&at(0, indices[t]), &opening[..N]);
            let root = self.climb(start, indices[t], &opening[N..], &at);
            roots[t * N..(t + 1) * N].copy_from_slice(&root);
        }
        self.fors_pk(tree, leaf, &roots)
    }

    fn fors_sign(
        &self,
        out: &mut Vec<u8>,
        seed: &[u8; SEED_SIZE],
        tree: u64,
        leaf: u32,
        indices: &[u32; FORS_TREES],
    ) -> Node {
        let mut roots = [0u8; FORS_TREES * N];
        for t in 0..FORS_TREES {
            let first = (t as u32) << FORS_HEIGHT;
            let mut secrets = vec![0u8; N << FORS_HEIGHT];
            let prf = Address { layer: 0, tree, kind: FORS_PRF, pair: leaf, word2: 0, word3: first };
            self.secrets(&prf, seed, &mut secrets);
            let at = |height: u32, index: u32| fors_address(tree, leaf, t as u32, height, index);
            let mut leaves = Vec::with_capacity(1 << FORS_HEIGHT);
            for (i, secret) in secrets.chunks(N).enumerate() {
                leaves.push(self.short(&at(0, i as u32), secret));
            }
            let levels = self.merkleize(leaves, &at);
            roots[t * N..(t + 1) * N].copy_from_slice(&levels[FORS_HEIGHT as usize][0]);
            let chosen = indices[t] as usize;
            out.extend_from_slice(&secrets[chosen * N..(chosen + 1) * N]);
            put_path(out, &levels, indices[t]);
        }
        self.fors_pk(tree, leaf, &roots)
    }
}

/// The position of a one-time key in the hypertree.
struct Wots {
    layer: u8,
    tree: u64,
    leaf: u32,
}

impl Wots {
    fn address(&self, kind: u8, word2: u32, word3: u32) -> Address {
        Address { layer: self.layer, tree: self.tree, kind, pair: self.leaf, word2, word3 }
    }
}

fn node(bytes: &[u8]) -> Node {
    let mut out = [0u8; N];
    out.copy_from_slice(bytes);
    out
}

/// Nodes at one height are numbered across all 17 trees.
fn fors_address(tree: u64, leaf: u32, fors: u32, height: u32, index: u32) -> Address {
    let flat = (fors << (FORS_HEIGHT - height)) + index;
    Address { layer: 0, tree, kind: FORS_TREE, pair: leaf, word2: height, word3: flat }
}

fn tree_address(layer: usize, tree: u64, height: u32, index: u32) -> Address {
    Address { layer: layer as u8, tree, kind: TREE, pair: 0, word2: height, word3: index }
}

fn put_path(out: &mut Vec<u8>, levels: &[Vec<Node>], leaf: u32) {
    for height in 0..levels.len() - 1 {
        out.extend_from_slice(&levels[height][((leaf >> height) ^ 1) as usize]);
    }
}

/// Splits a 30-bit slot into the tree and the leaf at a layer.
fn position(slot: u32, layer: usize) -> (u64, u32) {
    let mut shifted = slot;
    for h in &HEIGHTS[..layer] {
        shifted >>= *h;
    }
    ((shifted >> HEIGHTS[layer]) as u64, shifted & ((1 << HEIGHTS[layer]) - 1))
}

/// Hashes a message to its slot and its 17 FORS leaves.
fn digest(randomizer: &[u8], public: &[u8], msg: &[u8]) -> (u32, [u32; FORS_TREES]) {
    let h = keccak256_parts(&[randomizer, public, FRAME, msg]);
    let mut indices = [0u32; FORS_TREES];
    for (i, index) in indices.iter_mut().enumerate() {
        let bit = i * FORS_HEIGHT as usize;
        let byte = bit / 8;
        let window = ((h[byte] as u32) << 16) | ((h[byte + 1] as u32) << 8) | h[byte + 2] as u32;
        *index = (window >> (14 - bit % 8)) & 0x3ff;
    }
    let tree = u32::from_be_bytes([h[22], h[23], h[24], h[25]]) & ((1 << 25) - 1);
    ((tree << 5) | (h[26] & 31) as u32, indices)
}

/// Whether `sig` is a signature of `msg` under `public`. Input of any other
/// length is refused.
pub fn verify(public: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    if public.len() != PUBLIC_KEY_SIZE || msg.len() != MESSAGE_SIZE || sig.len() != SIGNATURE_SIZE {
        return false;
    }
    let h = Hasher { seed: node(&public[..N]) };
    let (slot, indices) = digest(&sig[..N], public, msg);
    let (tree, leaf) = position(slot, 0);
    let mut root = h.fors_recover(tree, leaf, &indices, &sig[N..N + FORS_SIG_SIZE]);
    let mut at = N + FORS_SIG_SIZE;
    for layer in 0..LAYERS {
        let (tree, leaf) = position(slot, layer);
        let w = Wots { layer: layer as u8, tree, leaf };
        let start = match h.wots_recover(&w, &root, &sig[at..at + WOTS_SIG_SIZE]) {
            Some(n) => n,
            None => return false,
        };
        at += WOTS_SIG_SIZE;
        let size = HEIGHTS[layer] as usize * N;
        root = h.climb(start, leaf, &sig[at..at + size], &|height, index| tree_address(layer, tree, height, index));
        at += size;
    }
    root[..] == public[N..]
}

/// Computes the kept leaves of the top tree.
fn top_leaves(seed: &[u8; SEED_SIZE], public_seed: Node, profile: Profile, threads: usize) -> Vec<Node> {
    let count = 1u32 << profile.height();
    if threads <= 1 {
        // The wallet runs where there are no threads.
        let h = Hasher { seed: public_seed };
        return (0..count).map(|leaf| h.wots_pk(seed, &Wots { layer: TOP as u8, tree: 0, leaf })).collect();
    }
    let share = count.div_ceil(threads as u32);
    let mut workers = Vec::new();
    let mut from = 0u32;
    while from < count {
        let to = (from + share).min(count);
        let seed = *seed;
        workers.push(std::thread::spawn(move || {
            let h = Hasher { seed: public_seed };
            let mut out = Vec::with_capacity((to - from) as usize);
            for leaf in from..to {
                out.push(h.wots_pk(&seed, &Wots { layer: TOP as u8, tree: 0, leaf }));
            }
            out
        }));
        from = to;
    }
    let mut leaves: Vec<Node> = Vec::with_capacity(count as usize);
    for w in workers {
        leaves.extend_from_slice(&w.join().expect("a key generation thread failed"));
    }
    leaves
}

pub struct PrivateKey {
    seed: [u8; SEED_SIZE],
    public: [u8; PUBLIC_KEY_SIZE],
    prf: [u8; 32],
    profile: Profile,
    kept: Vec<Vec<Node>>,
    surrogates: Vec<Node>,
}

impl PrivateKey {
    /// Derives the key of a seed, computing leaves on `threads` threads.
    pub fn generate(seed: &[u8; SEED_SIZE], profile: Profile, threads: usize) -> PrivateKey {
        PrivateKey::derive(seed, profile, threads, None)
    }

    /// Restores a key from its seed and the bytes that `leaves` gave. The
    /// caller has to compare the public key, which wrong leaves change.
    pub fn restore(seed: &[u8; SEED_SIZE], profile: Profile, leaves: &[u8]) -> Option<PrivateKey> {
        if leaves.len() != N << profile.height() {
            return None;
        }
        Some(PrivateKey::derive(seed, profile, 1, Some(leaves.chunks(N).map(node).collect())))
    }

    /// The kept leaves of the top tree. They are public, but slow to compute.
    pub fn leaves(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.kept[0].len() * N);
        for l in &self.kept[0] {
            out.extend_from_slice(l);
        }
        out
    }

    fn derive(seed: &[u8; SEED_SIZE], profile: Profile, threads: usize, leaves: Option<Vec<Node>>) -> PrivateKey {
        let mut tag = [0u8; N];
        tag[..11].copy_from_slice(b"leanSPHINCS");
        tag[N - 1] = profile.height() as u8;
        let zero = Address { layer: 0, tree: 0, kind: KEYS, pair: 0, word2: 0, word3: 0 };
        let mut derived = [0u8; N + 32];
        Hasher { seed: tag }.secrets(&zero, seed, &mut derived);
        let mut prf = [0u8; 32];
        prf.copy_from_slice(&derived[N..]);
        let public_seed = node(&derived[..N]);
        let h = Hasher { seed: public_seed };

        let leaves = match leaves {
            Some(l) => l,
            None => top_leaves(seed, public_seed, profile, threads),
        };
        let top = |height: u32, index: u32| tree_address(TOP, 0, height, index);
        let kept = h.merkleize(leaves, &top);
        let mut root = kept[profile.height() as usize][0];

        // The rest of the top tree is replaced by pseudorandom siblings.
        let missing = (HEIGHTS[TOP] - profile.height()) as usize;
        let mut bytes = vec![0u8; missing * N];
        let mut surrogates = Vec::new();
        if missing > 0 {
            let a = Address { layer: TOP as u8, tree: 0, kind: SURROGATE, pair: 0, word2: 0, word3: 0 };
            h.secrets(&a, seed, &mut bytes);
        }
        for (i, s) in bytes.chunks(N).enumerate() {
            root = h.pair(&top(profile.height() + 1 + i as u32, 0), &root, s);
            surrogates.push(node(s));
        }
        let mut public = [0u8; PUBLIC_KEY_SIZE];
        public[..N].copy_from_slice(&public_seed);
        public[N..].copy_from_slice(&root);
        PrivateKey { seed: *seed, public, prf, profile, kept, surrogates }
    }

    pub fn public(&self) -> [u8; PUBLIC_KEY_SIZE] {
        self.public
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// Signs a message, deterministically. The caller has to count requests
    /// and stop at the profile's limit.
    pub fn sign(&self, msg: &[u8; MESSAGE_SIZE]) -> Option<Vec<u8>> {
        let h = Hasher { seed: node(&self.public[..N]) };
        let first = keccak256_parts(&[&self.prf, &self.public[..N], FRAME, msg]);
        let mut randomizer = node(&first[..N]);
        // Search for a randomizer that selects one of the kept leaves.
        let mut tries = 0u32;
        let (slot, indices) = loop {
            let (slot, indices) = digest(&randomizer, &self.public, msg);
            if position(slot, TOP).1 < 1 << self.profile.height() {
                break (slot, indices);
            }
            if tries == MAX_TRIES {
                return None;
            }
            tries += 1;
            for b in randomizer.iter_mut().rev() {
                *b = b.wrapping_add(1);
                if *b != 0 {
                    break;
                }
            }
        };
        let mut sig = Vec::with_capacity(SIGNATURE_SIZE);
        sig.extend_from_slice(&randomizer);
        let (tree, leaf) = position(slot, 0);
        let mut signed = h.fors_sign(&mut sig, &self.seed, tree, leaf, &indices);
        for layer in 0..LAYERS {
            let (tree, leaf) = position(slot, layer);
            h.wots_sign(&mut sig, &self.seed, &Wots { layer: layer as u8, tree, leaf }, &signed)?;
            if layer == TOP {
                put_path(&mut sig, &self.kept, leaf);
                for s in &self.surrogates {
                    sig.extend_from_slice(s);
                }
            } else {
                let mut leaves = Vec::new();
                for i in 0..1u32 << HEIGHTS[layer] {
                    leaves.push(h.wots_pk(&self.seed, &Wots { layer: layer as u8, tree, leaf: i }));
                }
                let levels = h.merkleize(leaves, &|height, index| tree_address(layer, tree, height, index));
                put_path(&mut sig, &levels, leaf);
                signed = levels[HEIGHTS[layer] as usize][0];
            }
        }
        Some(sig)
    }
}
