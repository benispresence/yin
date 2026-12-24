//! Transactions: every type that Ethereum's wallets make, except for blobs,
//! and the post-quantum frame transactions of EIP-8141.

use crate::crypto::keccak::{keccak256, shake256};
use crate::crypto::secp256k1;
use crate::rlp::{self, Item};
use crate::state::Address;
use crate::trie::H256;
use crate::u256::U256;

pub const FRAME_TYPE: u8 = 6;

pub type AccessList = Vec<(Address, Vec<H256>)>;

/// An EIP-7702 authorization.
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
}

impl Frame {
    /// Whether this frame only checks a deadline.
    pub fn is_expiry(&self) -> bool {
        self.mode == MODE_VERIFY && self.target == Some(crate::evm::EXPIRY_VERIFIER)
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
    /// None for a transaction from before EIP-155.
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
    pub auths: Vec<Authorization>,
    pub blob_hashes: Vec<H256>,
    pub blob_fee: U256,
    pub frames: Vec<Frame>,
    pub v: u64,
    pub r: U256,
    pub s: U256,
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

fn access_list(item: &Item) -> Option<AccessList> {
    let mut out = Vec::new();
    for entry in item.list()? {
        let entry = entry.list()?;
        if entry.len() != 2 {
            return None;
        }
        let mut keys = Vec::new();
        for k in entry[1].list()? {
            keys.push(k.array::<32>()?);
        }
        out.push((entry[0].array::<20>()?, keys));
    }
    Some(out)
}

fn authorizations(item: &Item) -> Option<Vec<Authorization>> {
    let mut out = Vec::new();
    for entry in item.list()? {
        let e = entry.list()?;
        if e.len() != 6 {
            return None;
        }
        out.push(Authorization {
            chain_id: e[0].u256()?,
            address: e[1].array::<20>()?,
            nonce: e[2].u64()?,
            odd: u8::try_from(e[3].u64()?).ok()?,
            r: e[4].u256()?,
            s: e[5].u256()?,
        });
    }
    Some(out)
}

impl Authorization {
    /// The account that signed this, if the signature is valid.
    pub fn authority(&self) -> Option<Address> {
        if self.odd > 1 || self.s > secp256k1::half_order() {
            return None;
        }
        let mut p = Vec::new();
        rlp::put_u256(&mut p, &self.chain_id);
        rlp::put_bytes(&mut p, &self.address);
        rlp::put_u64(&mut p, self.nonce);
        let mut msg = vec![5u8];
        msg.extend_from_slice(&rlp::list(&p));
        secp256k1::recover_address(&keccak256(&msg), self.odd == 1, self.r, self.s)
    }
}

/// The hash of a typed envelope's first `count` fields.
fn signing_hash(kind: u8, items: &[Item], count: usize) -> H256 {
    let mut p = Vec::new();
    for i in &items[..count] {
        rlp::put_item(&mut p, i);
    }
    let mut msg = Vec::new();
    if kind != 0 {
        msg.push(kind);
    }
    msg.extend_from_slice(&rlp::list(&p));
    keccak256(&msg)
}

impl Tx {
    /// Decodes a signed transaction and recovers its sender. The error says
    /// what is wrong, in the words that wallets know from Ethereum's clients.
    pub fn decode(raw: &[u8]) -> Result<Tx, &'static str> {
        let first = *raw.first().ok_or("empty transaction")?;
        let bad = "rlp: malformed transaction";
        let mut tx = Tx { raw: raw.to_vec(), hash: keccak256(raw), ..Tx::default() };
        let body = if first >= 0xc0 {
            raw
        } else {
            tx.kind = first;
            &raw[1..]
        };
        let decoded = rlp::decode(body).ok_or(bad)?;
        let items = decoded.list().ok_or(bad)?;
        let digest = match tx.kind {
            0 => tx.read_legacy(items).ok_or(bad)?,
            1 | 2 | 4 => tx.read_typed(items).ok_or(bad)?,
            3 => return Err("blob transactions are not supported on Yin"),
            FRAME_TYPE => {
                tx.read_frames(items)?;
                return Ok(tx);
            }
            _ => return Err("transaction type not supported"),
        };
        if tx.s > secp256k1::half_order() {
            return Err("invalid sender: signature has a high s value");
        }
        tx.sender = secp256k1::recover_address(&digest, tx.v == 1, tx.r, tx.s).ok_or("invalid sender")?;
        Ok(tx)
    }

    fn read_legacy(&mut self, i: &[Item]) -> Option<H256> {
        if i.len() != 9 {
            return None;
        }
        self.nonce = i[0].u64()?;
        self.fee = i[1].u256()?;
        self.tip = self.fee;
        self.gas = i[2].u64()?;
        self.to = to_address(&i[3])?;
        self.value = i[4].u256()?;
        self.data = i[5].bytes()?.to_vec();
        let v = i[6].u64()?;
        self.r = i[7].u256()?;
        self.s = i[8].u256()?;
        if v == 27 || v == 28 {
            self.v = v - 27;
            return Some(signing_hash(0, i, 6));
        }
        if v < 35 {
            return None;
        }
        self.v = (v - 35) % 2;
        let chain = (v - 35) / 2;
        self.chain_id = Some(chain);
        let mut p = Vec::new();
        for item in &i[..6] {
            rlp::put_item(&mut p, item);
        }
        rlp::put_u64(&mut p, chain);
        p.extend_from_slice(&[0x80, 0x80]);
        Some(keccak256(&rlp::list(&p)))
    }

    fn read_typed(&mut self, i: &[Item]) -> Option<H256> {
        let count = match self.kind {
            1 => 8,
            2 => 9,
            _ => 10,
        };
        if i.len() != count + 3 {
            return None;
        }
        self.chain_id = Some(i[0].u64()?);
        self.nonce = i[1].u64()?;
        self.tip = i[2].u256()?;
        // Type 1 has one price, and the others have a tip and a cap.
        let at = if self.kind == 1 { 2 } else { 3 };
        self.fee = i[at].u256()?;
        self.gas = i[at + 1].u64()?;
        self.to = to_address(&i[at + 2])?;
        self.value = i[at + 3].u256()?;
        self.data = i[at + 4].bytes()?.to_vec();
        self.access = access_list(&i[at + 5])?;
        if self.kind == 4 {
            self.auths = authorizations(&i[at + 6])?;
            if self.to.is_none() || self.auths.is_empty() {
                return None;
            }
        }
        self.v = i[count].u64()?;
        if self.v > 1 {
            return None;
        }
        self.r = i[count + 1].u256()?;
        self.s = i[count + 2].u256()?;
        Some(signing_hash(self.kind, i, count))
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
        if total > 1 << 32 || self.frame_gas().2 > crate::evm::MAX_TX_GAS {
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
            let proof = (f.data.len() - claim) as u64;
            let zeros = f.data[..claim].iter().filter(|b| **b == 0).count() as u64;
            intrinsic += 4 * (zeros + 4 * (claim as u64 - zeros) + 4 * proof);
            if !f.value.is_zero() && f.target.is_some_and(|t| t != self.sender) {
                intrinsic += 6000;
            }
            let native = f.target == Some(crate::evm::SECP256K1_VERIFIER) || f.target == Some(crate::evm::LEANSPHINCS_VERIFIER);
            let cheap = if f.mode == MODE_PROOF && native { proof } else { 0 };
            floor += 64 * (encode_frame(f, false).len() as u64 - cheap) + 48 * cheap;
            limits = limits.saturating_add(f.gas);
        }
        (intrinsic, floor, intrinsic.saturating_add(limits).max(floor))
    }

    fn encode_frames(&self, elide: bool) -> Vec<u8> {
        let mut p = Vec::new();
        rlp::put_u64(&mut p, self.chain_id.unwrap_or(0));
        p.push(0xc0);
        rlp::put_u64(&mut p, self.nonce);
        rlp::put_bytes(&mut p, &self.sender);
        let mut frames = Vec::new();
        for f in &self.frames {
            frames.extend_from_slice(&encode_frame(f, elide));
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
        shake256(&self.encode_frames(true), &mut out);
        out
    }

    /// Encodes a frame transaction in full.
    pub fn encode_frame_tx(&self) -> Vec<u8> {
        self.encode_frames(false)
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
    Some(Frame {
        mode: u8::try_from(f[0].u64()?).ok()?,
        flags: u8::try_from(f[1].u64()?).ok()?,
        target: to_address(&f[2])?,
        gas: limits[0].u64()?,
        state_gas: limits[1].u64()?,
        value: f[4].u256()?,
        data: f[5].bytes()?.to_vec(),
    })
}

fn encode_frame(f: &Frame, elide: bool) -> Vec<u8> {
    let mut p = Vec::new();
    let mut flags = f.flags;
    let mut short = Vec::new();
    let mut data = &f.data;
    if elide && f.mode == MODE_PROOF {
        let end = claim_length(&f.data).unwrap_or(0);
        flags |= ELIDED;
        short.extend_from_slice(&f.data[..end]);
        short.extend_from_slice(&((f.data.len() - end) as u32).to_be_bytes());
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
