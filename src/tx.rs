//! Transactions. Yin has one type: the frame transactions of EIP-8141, signed
//! with leanSPHINCS. Ethereum's older types carry an ECDSA signature, so no
//! block can hold them. Their fields are here for eth_call, which runs calls
//! without a signature, and for Ethereum's state tests.
//!
//! A block commits to a transaction with only the hash of each proof. So once a
//! block is old, nodes can drop the proofs, which are most of its bytes, and
//! everybody can still check that nothing else has changed.

use crate::account::{Address, DEPLOY, EXPIRY_VERIFIER, H256, LEANSPHINCS_VERIFIER, MAX_TX_GAS};
use crate::crypto::keccak::{keccak256, shake256};
use crate::rlp::{self, Item};
use crate::meme;
use crate::u256::U256;

pub const FRAME_TYPE: u8 = 6;
const ECDSA_REFUSED: &str =
    "Yin only has post-quantum accounts: transactions must be of type 6 and signed with leanSPHINCS (see `yin send`)";

pub type AccessList = Vec<(Address, Vec<H256>)>;

/// An EIP-7702 authorization, which only Ethereum's state tests use.
#[cfg(feature = "ethereum")]
#[derive(Clone, Debug)]
pub struct Authorization {
    pub chain_id: U256,
    pub address: Address,
    pub nonce: u64,
    pub odd: u8,
    pub r: U256,
    pub s: U256,
}

/// Mode 0 is DEFAULT: a call from the entry point.
pub const MODE_VERIFY: u8 = 1;
pub const MODE_SENDER: u8 = 2;
pub const MODE_PROOF: u8 = 3;

pub const APPROVE_PAYMENT: u8 = 1;
pub const APPROVE_EXECUTION: u8 = 2;
pub const APPROVE_MASK: u8 = 3;
pub const ATOMIC_BATCH: u8 = 4;
/// approve(address,uint256)
const APPROVE: [u8; 4] = [0x09, 0x5e, 0xa7, 0xb3];
/// Marks a frame whose proof is left out.
const ELIDED: u8 = 0x40;
pub const MAX_FRAMES: usize = 64;

#[derive(Clone, Debug)]
pub struct Frame {
    pub mode: u8,
    pub flags: u8,
    pub target: Option<Address>,
    pub gas: u64,
    /// EIP-8037's state gas. Yin has not adopted that EIP, so this is zero.
    pub state_gas: u64,
    pub value: U256,
    pub data: Vec<u8>,
    /// The length and the hash of a proof that `data` no longer has.
    pub dropped: Option<(u32, H256)>,
}

/// How to write a proof.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proof {
    Whole,
    /// Only its length, for the hash that it signs.
    Length,
    /// Its length and its hash.
    Hash,
}

impl Frame {
    /// The length of its data, also of what was dropped.
    pub fn size(&self) -> usize {
        self.data.len() + self.dropped.map_or(0, |(n, _)| n as usize)
    }

    /// Whether this frame only checks a deadline.
    pub fn is_expiry(&self) -> bool {
        self.mode == MODE_VERIFY && self.target == Some(EXPIRY_VERIFIER)
    }
}

/// The length of the claim that starts a proof frame's data:
/// k (1 byte) || m (1 byte) || key (k bytes) || msg (m bytes).
pub fn claim_length(data: &[u8]) -> Option<usize> {
    if data.len() < 2 {
        return None;
    }
    let (k, m) = (data[0] as usize, data[1] as usize);
    if !(32..=64).contains(&k) || !(32..=64).contains(&m) || data.len() < 2 + k + m {
        return None;
    }
    if data[2..2 + k].iter().all(|b| *b == 0) { None } else { Some(2 + k + m) }
}

/// The claim with a zero message replaced by the signature hash.
pub fn resolve_claim(data: &[u8], sig_hash: &[u8; 40]) -> Option<Vec<u8>> {
    let end = claim_length(data)?;
    let start = 2 + data[0] as usize;
    let m = data[1] as usize;
    let mut claim = data[..end].to_vec();
    if (m == 32 || m == 40) && claim[start..].iter().all(|b| *b == 0) {
        claim[start..].copy_from_slice(&sig_hash[..m]);
    }
    Some(claim)
}

#[derive(Clone, Debug, Default)]
pub struct Tx {
    pub kind: u8,
    pub chain_id: Option<u64>,
    pub nonce: u64,
    /// The most to tip per gas. For types 0 and 1 this is the gas price.
    pub tip: U256,
    /// The most to pay per gas. For a frame transaction, the most to pay.
    pub fee: U256,
    pub gas: u64,
    pub to: Option<Address>,
    pub value: U256,
    pub data: Vec<u8>,
    pub access: AccessList,
    #[cfg(feature = "ethereum")]
    pub auths: Vec<Authorization>,
    pub blob_hashes: Vec<H256>,
    pub blob_fee: U256,
    pub frames: Vec<Frame>,
    pub sender: Address,
    pub hash: H256,
    /// A frame transaction's 40-byte signature hash.
    pub sig_hash: Vec<u8>,
    /// The encoding that the transaction trie holds.
    pub raw: Vec<u8>,
}

fn to_address(item: &Item) -> Option<Option<Address>> {
    if item.bytes()?.is_empty() { Some(None) } else { Some(Some(item.array::<20>()?)) }
}

#[cfg(feature = "ethereum")]
impl Authorization {
    /// The account that signed this, if the signature is valid.
    pub fn authority(&self) -> Option<Address> {
        use crate::crypto::secp256k1;
        if self.odd > 1 || self.s > secp256k1::half_order() {
            return None;
        }
        let mut p = Vec::new();
        rlp::put_u256(&mut p, &self.chain_id);
        rlp::put_bytes(&mut p, &self.address);
        rlp::put_u64(&mut p, self.nonce);
        let mut msg = vec![5u8];
        msg.extend_from_slice(&rlp::list(&p));
        secp256k1::recover_address(&crate::crypto::keccak::keccak256(&msg), self.odd == 1, self.r, self.s)
    }
}

impl Tx {
    /// Decodes a transaction and checks its form. Its signature is checked when
    /// its frames run.
    pub fn decode(raw: &[u8]) -> Result<Tx, &'static str> {
        let tx = Tx::decode_old(raw)?;
        if tx.is_whole() { Ok(tx) } else { Err("the transaction has no signature") }
    }

    /// Also decodes one of an old block, which may have lost its proofs.
    pub fn decode_old(raw: &[u8]) -> Result<Tx, &'static str> {
        let bad = "rlp: malformed transaction";
        let kind = *raw.first().ok_or("empty transaction")?;
        if kind != FRAME_TYPE {
            return Err(match kind {
                0..=4 | 0xc0..=0xff => ECDSA_REFUSED,
                _ => "transaction type not supported",
            });
        }
        let mut tx = Tx { raw: raw.to_vec(), kind, ..Tx::default() };
        let decoded = rlp::decode(&raw[1..]).ok_or(bad)?;
        tx.read_frames(decoded.list().ok_or(bad)?)?;
        Ok(tx)
    }

    fn read_frames(&mut self, i: &[Item]) -> Result<(), &'static str> {
        let bad = "invalid frame tx format";
        if i.len() != 7 {
            return Err(bad);
        }
        self.chain_id = Some(i[0].u64().ok_or(bad)?);
        if !i[1].list().ok_or(bad)?.is_empty() {
            return Err("invalid frame tx format: nonce keys must be empty");
        }
        self.nonce = i[2].u64().ok_or(bad)?;
        self.sender = i[3].array::<20>().ok_or(bad)?;
        for f in i[4].list().ok_or(bad)? {
            self.frames.push(read_frame(f).ok_or(bad)?);
        }
        let fees = i[5].list().ok_or(bad)?;
        if fees.len() != 2 {
            return Err(bad);
        }
        self.fee = fees[0].u256().ok_or(bad)?;
        self.tip = fees[1].u256().ok_or(bad)?;
        if !i[6].list().ok_or(bad)?.is_empty() {
            return Err("blob transactions are not supported on Yin");
        }
        self.check_frames()?;
        let hash = self.frame_sig_hash();
        self.hash.copy_from_slice(&hash[..32]);
        self.sig_hash = hash.to_vec();
        self.gas = self.frame_gas().2;
        Ok(())
    }

    /// Whether it has all of its proofs.
    pub fn is_whole(&self) -> bool {
        self.frames.iter().all(|f| f.dropped.is_none())
    }

    /// The transaction with only the hash of each proof. That is what a block
    /// commits to, and what stays of it when it is old.
    pub fn stripped(&self) -> Vec<u8> {
        if self.kind == FRAME_TYPE && self.frames.iter().any(|f| f.mode == MODE_PROOF && f.dropped.is_none()) {
            self.encode_frames(Proof::Hash)
        } else {
            self.raw.clone()
        }
    }

    /// EIP-8141's static constraints.
    fn check_frames(&self) -> Result<(), &'static str> {
        let frames = &self.frames;
        if self.nonce == u64::MAX || self.fee.to_u128().is_none() || self.tip.to_u128().is_none() {
            return Err("invalid frame tx format: a number is too large");
        }
        if frames.is_empty() || frames.len() > MAX_FRAMES {
            return Err("invalid frame tx format: there must be 1 to 64 frames");
        }
        let batched = |i: usize| frames[i].flags & ATOMIC_BATCH != 0;
        if frames.iter().filter(|f| f.is_expiry()).count() > 1 {
            return Err("invalid frame tx format: more than one expiry frame");
        }
        let mut total = 0u64;
        for (i, f) in frames.iter().enumerate() {
            if f.is_expiry() && (f.flags != 0 || f.data.len() != 8) {
                return Err("invalid frame tx format: an expiry frame has no flags and 8 bytes of data");
            }
            if f.mode > MODE_PROOF {
                return Err("invalid frame tx format: unknown frame mode");
            }
            if f.mode != MODE_SENDER && !f.value.is_zero() {
                return Err("invalid frame tx format: non-zero value outside SENDER mode");
            }
            if f.state_gas != 0 {
                return Err("invalid frame tx format: Yin has no state gas, so its limit must be zero");
            }
            total = total.checked_add(f.gas).ok_or("invalid frame tx format: total frame gas too high")?;
            if f.mode == MODE_PROOF {
                if i > 0 && frames[i - 1].mode != MODE_PROOF {
                    return Err("invalid frame tx format: proof frames must lead the frame list");
                }
                if f.flags != 0 {
                    return Err("invalid frame tx format: proof frame flags must be zero");
                }
                if claim_length(&f.data).is_none() {
                    return Err("invalid frame tx format: a proof frame must hold a claim");
                }
            } else if f.flags & !(APPROVE_MASK | ATOMIC_BATCH) != 0 {
                return Err("invalid frame tx format: reserved frame flags set");
            }
            if f.flags & APPROVE_EXECUTION != 0 && self.target(i) != self.sender {
                return Err("invalid frame tx format: execution approval flag outside sender target");
            }
            if batched(i) && (f.mode == MODE_VERIFY || i + 1 == frames.len() || frames[i + 1].mode == MODE_VERIFY) {
                return Err("invalid frame tx format: a batch needs a next frame, and no VERIFY frame");
            }
            if (batched(i) || (i > 0 && batched(i - 1))) && f.flags & APPROVE_MASK != 0 {
                return Err("invalid frame tx format: atomic batch frames cannot carry approval scope");
            }
        }
        if total > 1 << 32 || self.frame_gas().2 > MAX_TX_GAS {
            return Err("invalid frame tx format: transaction gas limit too high");
        }
        Ok(())
    }

    /// A frame's target, which defaults to the sender.
    pub fn target(&self, frame: usize) -> Address {
        self.frames[frame].target.unwrap_or(self.sender)
    }

    /// EIP-8141's intrinsic gas, calldata floor and total gas limit.
    pub fn frame_gas(&self) -> (u64, u64, u64) {
        let mut intrinsic = 9000 + 475 * self.frames.len() as u64;
        let mut floor = 9000u64;
        let mut limits = 0u64;
        for f in &self.frames {
            let claim = if f.mode == MODE_PROOF { claim_length(&f.data).unwrap_or(0) } else { f.data.len() };
            let proof = (f.size() - claim) as u64;
            let zeros = f.data[..claim].iter().filter(|b| **b == 0).count() as u64;
            intrinsic += 4 * (zeros + 4 * (claim as u64 - zeros) + 4 * proof);
            if !f.value.is_zero() && f.target.is_some_and(|t| t != self.sender) {
                intrinsic += 6000;
            }
            let native = f.target == Some(LEANSPHINCS_VERIFIER);
            let cheap = if f.mode == MODE_PROOF && native { proof } else { 0 };
            floor += 64 * (frame_length(f) - cheap) + 48 * cheap;
            limits = limits.saturating_add(f.gas);
        }
        (intrinsic, floor, intrinsic.saturating_add(limits).max(floor))
    }

    fn encode_frames(&self, proof: Proof) -> Vec<u8> {
        let mut p = Vec::new();
        rlp::put_u64(&mut p, self.chain_id.unwrap_or(0));
        p.push(0xc0);
        rlp::put_u64(&mut p, self.nonce);
        rlp::put_bytes(&mut p, &self.sender);
        let mut frames = Vec::new();
        for f in &self.frames {
            frames.extend_from_slice(&encode_frame(f, proof));
        }
        p.extend_from_slice(&rlp::list(&frames));
        let mut fees = Vec::new();
        rlp::put_u256(&mut fees, &self.fee);
        rlp::put_u256(&mut fees, &self.tip);
        p.extend_from_slice(&rlp::list(&fees));
        p.push(0xc0);
        let mut out = vec![FRAME_TYPE];
        out.extend_from_slice(&rlp::list(&p));
        out
    }

    /// The 40-byte hash that a frame transaction's signatures cover. It
    /// replaces each proof by its length.
    pub fn frame_sig_hash(&self) -> [u8; 40] {
        let mut out = [0u8; 40];
        shake256(&self.encode_frames(Proof::Length), &mut out);
        out
    }

    /// Encodes a frame transaction in full.
    pub fn encode_frame_tx(&self) -> Vec<u8> {
        self.encode_frames(Proof::Whole)
    }

    /// The recipient, the value and the input, for tools that know only
    /// transactions with one call. Approvals before it belong to it, and so does
    /// putting the contract for new pictures of memes there. No recipient means a
    /// deployment, or that there is more than that.
    pub fn main_call(&self) -> (Option<Address>, U256, &[u8]) {
        let calls: Vec<&Frame> = self.frames.iter().filter(|f| f.mode == MODE_SENDER).collect();
        let approves = |f: &Frame| f.data.starts_with(&APPROVE) && f.data.len() == 68 && f.value.is_zero();
        let prepares = |f: &Frame| f.target.is_some_and(|to| meme::is_preparation(&to, &f.value, &f.data));
        match calls.split_last() {
            Some((f, before)) if before.iter().all(|b| approves(b) || prepares(b)) => match (f.target, f.data.first()) {
                (None, Some(&DEPLOY)) => (None, f.value, &f.data[1..]),
                (target, _) => (Some(target.unwrap_or(self.sender)), f.value, &f.data),
            },
            _ => (None, U256::ZERO, &[]),
        }
    }

    /// The last time, in seconds, at which a frame transaction is valid.
    pub fn deadline(&self) -> Option<u64> {
        self.frames.iter().find(|f| f.is_expiry()).map(|f| U256::from_be(&f.data).sat_u64())
    }

    /// The price per gas at a base fee. None if the cap is below the base fee.
    pub fn price(&self, base_fee: U256) -> Option<U256> {
        if self.kind == FRAME_TYPE {
            let gas = U256::from_u64(self.gas);
            let spare = self.fee.checked_sub(base_fee.checked_mul(gas)?)?;
            return Some(base_fee.wadd(self.tip.min(spare.div(gas))));
        }
        let room = self.fee.checked_sub(base_fee)?;
        Some(base_fee.wadd(self.tip.min(room)))
    }
}

fn read_frame(item: &Item) -> Option<Frame> {
    let f = item.list()?;
    if f.len() != 6 {
        return None;
    }
    let limits = f[3].list()?;
    if limits.len() != 2 {
        return None;
    }
    let mode = u8::try_from(f[0].u64()?).ok()?;
    let mut flags = u8::try_from(f[1].u64()?).ok()?;
    let mut data = f[5].bytes()?.to_vec();
    let mut dropped = None;
    if mode == MODE_PROOF && flags == ELIDED {
        let end = claim_length(&data)?;
        let rest = data.split_off(end);
        if rest.len() != 36 {
            return None;
        }
        let mut hash = [0u8; 32];
        hash.copy_from_slice(&rest[4..]);
        dropped = Some((u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]), hash));
        flags = 0;
    }
    Some(Frame {
        mode,
        flags,
        target: to_address(&f[2])?,
        gas: limits[0].u64()?,
        state_gas: limits[1].u64()?,
        value: f[4].u256()?,
        data,
        dropped,
    })
}

/// How long the whole frame is, also if its proof was dropped.
fn frame_length(f: &Frame) -> u64 {
    let (n, _) = match f.dropped {
        None => return encode_frame(f, Proof::Whole).len() as u64,
        Some(d) => d,
    };
    // The start of a string or a list, which holds its length.
    let start = |n: u64| if n < 56 { 1 } else { 1 + (64 - n.leading_zeros() as u64).div_ceil(8) };
    let bare = Frame { data: Vec::new(), dropped: None, ..f.clone() };
    // One byte for the list and one for the empty data go.
    let others = encode_frame(&bare, Proof::Whole).len() as u64 - 2;
    let data = f.data.len() as u64 + n as u64;
    let inside = others + start(data) + data;
    start(inside) + inside
}

fn encode_frame(f: &Frame, proof: Proof) -> Vec<u8> {
    let mut p = Vec::new();
    let mut flags = f.flags;
    let mut short = Vec::new();
    let mut data = &f.data;
    if proof != Proof::Whole && f.mode == MODE_PROOF {
        let end = claim_length(&f.data).unwrap_or(0);
        flags |= ELIDED;
        short.extend_from_slice(&f.data[..end]);
        short.extend_from_slice(&((f.size() - end) as u32).to_be_bytes());
        if proof == Proof::Hash {
            short.extend_from_slice(&f.dropped.map_or_else(|| keccak256(&f.data[end..]), |(_, hash)| hash));
        }
        data = &short;
    }
    rlp::put_u64(&mut p, f.mode as u64);
    rlp::put_u64(&mut p, flags as u64);
    match &f.target {
        Some(t) => rlp::put_bytes(&mut p, t),
        None => p.push(0x80),
    }
    let mut limits = Vec::new();
    rlp::put_u64(&mut limits, f.gas);
    rlp::put_u64(&mut limits, f.state_gas);
    p.extend_from_slice(&rlp::list(&limits));
    rlp::put_u256(&mut p, &f.value);
    rlp::put_bytes(&mut p, data);
    rlp::list(&p)
}
