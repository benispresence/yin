//! Blocks, headers and receipts. Headers keep Ethereum's fields and encoding,
//! so its tools can read and hash them. The payload of the hybrid consensus
//! travels beside the transactions, and the header's requestsHash commits to it.

use crate::crypto::keccak::{keccak256, shake256};
use crate::evm::FrameReceipt;
use crate::rlp::{self, Item};
use crate::state::{Address, Log};
use crate::trie::{list_root, EMPTY_ROOT, H256};
use crate::tx::{Tx, FRAME_TYPE};
use crate::u256::U256;
use std::sync::Arc;

/// keccak256(rlp([])), the hash of no uncles.
pub const NO_UNCLES: H256 = [
    0x1d, 0xcc, 0x4d, 0xe8, 0xde, 0xc7, 0x5d, 0x7a, 0xab, 0x85, 0xb5, 0x67, 0xb6, 0xcc, 0xd4, 0x1a, 0xd3, 0x12, 0x45,
    0x1b, 0x94, 0x8a, 0x74, 0x13, 0xf0, 0xa1, 0x42, 0xfd, 0x40, 0xd4, 0x93, 0x47,
];

/// The first byte of a header's extraData says how the block was made.
pub const KIND_WORK: u8 = 1;
pub const KIND_STAKE: u8 = 2;

pub type Bloom = [u8; 256];

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Header {
    pub parent: H256,
    pub coinbase: Address,
    pub state_root: H256,
    pub tx_root: H256,
    pub receipt_root: H256,
    pub bloom: Bloom,
    pub difficulty: U256,
    pub number: u64,
    pub gas_limit: u64,
    pub gas_used: u64,
    pub timestamp: u64,
    pub extra: Vec<u8>,
    /// Proof of work: Ethash's mix digest. Proof of stake: the proposer's
    /// index in the staking contract.
    pub mix: H256,
    /// Proof of work: Ethash's nonce. Proof of stake: the round.
    pub nonce: u64,
    pub base_fee: U256,
    /// The hash of the consensus payload.
    pub requests: H256,
}

impl Header {
    fn fields(&self, seal: bool) -> Vec<u8> {
        let mut p = Vec::with_capacity(700);
        rlp::put_bytes(&mut p, &self.parent);
        rlp::put_bytes(&mut p, &NO_UNCLES);
        rlp::put_bytes(&mut p, &self.coinbase);
        rlp::put_bytes(&mut p, &self.state_root);
        rlp::put_bytes(&mut p, &self.tx_root);
        rlp::put_bytes(&mut p, &self.receipt_root);
        rlp::put_bytes(&mut p, &self.bloom);
        rlp::put_u256(&mut p, &self.difficulty);
        rlp::put_u64(&mut p, self.number);
        rlp::put_u64(&mut p, self.gas_limit);
        rlp::put_u64(&mut p, self.gas_used);
        rlp::put_u64(&mut p, self.timestamp);
        rlp::put_bytes(&mut p, &self.extra);
        if seal {
            rlp::put_bytes(&mut p, &self.mix);
            rlp::put_bytes(&mut p, &self.nonce.to_be_bytes());
        }
        rlp::put_u256(&mut p, &self.base_fee);
        rlp::put_bytes(&mut p, &EMPTY_ROOT); // withdrawalsRoot
        rlp::put_u64(&mut p, 0); // blobGasUsed
        rlp::put_u64(&mut p, 0); // excessBlobGas
        rlp::put_bytes(&mut p, &[0; 32]); // parentBeaconBlockRoot
        rlp::put_bytes(&mut p, &self.requests);
        rlp::list(&p)
    }

    pub fn encode(&self) -> Vec<u8> {
        self.fields(true)
    }

    pub fn hash(&self) -> H256 {
        keccak256(&self.encode())
    }

    /// What proof of work covers: all but the mix digest and the nonce.
    pub fn work_hash(&self) -> H256 {
        keccak256(&self.fields(false))
    }

    fn decode(item: &Item) -> Option<Header> {
        let i = item.list()?;
        if i.len() != 21 || i[1].array::<32>()? != NO_UNCLES || i[16].array::<32>()? != EMPTY_ROOT {
            return None;
        }
        if i[17].u64()? != 0 || i[18].u64()? != 0 || i[19].array::<32>()? != [0; 32] {
            return None;
        }
        Some(Header {
            parent: i[0].array()?,
            coinbase: i[2].array()?,
            state_root: i[3].array()?,
            tx_root: i[4].array()?,
            receipt_root: i[5].array()?,
            bloom: i[6].array()?,
            difficulty: i[7].u256()?,
            number: i[8].u64()?,
            gas_limit: i[9].u64()?,
            gas_used: i[10].u64()?,
            timestamp: i[11].u64()?,
            extra: i[12].bytes()?.to_vec(),
            mix: i[13].array()?,
            nonce: u64::from_be_bytes(i[14].array()?),
            base_fee: i[15].u256()?,
            requests: i[20].array()?,
        })
    }

    pub fn is_stake(&self) -> bool {
        self.extra.first() == Some(&KIND_STAKE)
    }

    /// The proposer of a proof-of-stake block.
    pub fn proposer(&self) -> Option<u32> {
        U256::from_be(&self.mix).to_u64().and_then(|v| u32::try_from(v).ok())
    }
}

/// A block that validators vote about. Its epoch says how many checkpoints its
/// chain had before it. How many blocks are between two of them depends on the
/// number of validators, so it can differ between forks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub struct Checkpoint {
    pub epoch: u64,
    pub number: u64,
    pub hash: H256,
}

/// A validator's vote to finalize, signed with leanSPHINCS.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Vote {
    pub validator: u32,
    pub source: Checkpoint,
    pub target: Checkpoint,
    /// The 40-byte public key and the signature. In an old block, it can be only
    /// the hash of the two.
    pub signature: Vec<u8>,
}

impl Vote {
    /// The 40-byte message that the signature covers.
    pub fn message(&self, chain_id: u64) -> [u8; 40] {
        let mut p = b"yin vote v2".to_vec();
        p.extend_from_slice(&chain_id.to_be_bytes());
        p.extend_from_slice(&self.validator.to_be_bytes());
        for c in [&self.source, &self.target] {
            p.extend_from_slice(&c.epoch.to_be_bytes());
            p.extend_from_slice(&c.number.to_be_bytes());
            p.extend_from_slice(&c.hash);
        }
        let mut out = [0u8; 40];
        shake256(&p, &mut out);
        out
    }

    pub fn is_whole(&self) -> bool {
        self.signature.len() != 32
    }

    pub fn encode(&self) -> Vec<u8> {
        self.encode_with(&self.signature)
    }

    fn encode_stripped(&self) -> Vec<u8> {
        if self.is_whole() { self.encode_with(&keccak256(&self.signature)) } else { self.encode() }
    }

    fn encode_with(&self, signature: &[u8]) -> Vec<u8> {
        let mut p = Vec::new();
        rlp::put_u64(&mut p, self.validator as u64);
        for c in [&self.source, &self.target] {
            rlp::put_u64(&mut p, c.epoch);
            rlp::put_u64(&mut p, c.number);
            rlp::put_bytes(&mut p, &c.hash);
        }
        rlp::put_bytes(&mut p, signature);
        rlp::list(&p)
    }

    pub fn decode(item: &Item) -> Option<Vote> {
        let i = item.list()?;
        if i.len() != 8 {
            return None;
        }
        Some(Vote {
            validator: u32::try_from(i[0].u64()?).ok()?,
            source: Checkpoint { epoch: i[1].u64()?, number: i[2].u64()?, hash: i[3].array()? },
            target: Checkpoint { epoch: i[4].u64()?, number: i[5].u64()?, hash: i[6].array()? },
            signature: i[7].bytes()?.to_vec(),
        })
    }
}

/// The message that a proposer signs for a header.
pub fn seal_message(chain_id: u64, header: &H256) -> [u8; 40] {
    let mut p = b"yin seal v1".to_vec();
    p.extend_from_slice(&chain_id.to_be_bytes());
    p.extend_from_slice(header);
    let mut out = [0u8; 40];
    shake256(&p, &mut out);
    out
}

/// Proof that a validator broke a rule, which costs it its stake.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Evidence {
    /// Two votes for different targets of one epoch, or one around the other.
    Votes(Box<Vote>, Box<Vote>),
    /// Two headers for one height and round, with the seal of each.
    Headers(Box<Header>, Vec<u8>, Box<Header>, Vec<u8>),
}

impl Evidence {
    pub fn encode(&self) -> Vec<u8> {
        let mut p = Vec::new();
        match self {
            Evidence::Votes(a, b) => {
                rlp::put_u64(&mut p, 1);
                p.extend_from_slice(&a.encode());
                p.extend_from_slice(&b.encode());
            }
            Evidence::Headers(a, x, b, y) => {
                rlp::put_u64(&mut p, 2);
                p.extend_from_slice(&a.encode());
                rlp::put_bytes(&mut p, x);
                p.extend_from_slice(&b.encode());
                rlp::put_bytes(&mut p, y);
            }
        }
        rlp::list(&p)
    }

    pub fn decode(item: &Item) -> Option<Evidence> {
        let i = item.list()?;
        match (i.first()?.u64()?, i.len()) {
            (1, 3) => Some(Evidence::Votes(Box::new(Vote::decode(&i[1])?), Box::new(Vote::decode(&i[2])?))),
            (2, 5) => Some(Evidence::Headers(
                Box::new(Header::decode(&i[1])?),
                i[2].bytes()?.to_vec(),
                Box::new(Header::decode(&i[3])?),
                i[4].bytes()?.to_vec(),
            )),
            _ => None,
        }
    }
}

/// What the consensus adds to a block. The header commits to all of it, but only
/// to the hash of each vote's signature, so that nodes can drop old signatures.
/// It can't commit to the seal, which signs the header.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Payload {
    pub votes: Vec<Vote>,
    pub evidence: Vec<Evidence>,
}

impl Payload {
    pub fn encode(&self) -> Vec<u8> {
        self.encode_with(Vote::encode)
    }

    fn encode_with(&self, vote: fn(&Vote) -> Vec<u8>) -> Vec<u8> {
        let (mut votes, mut evidence) = (Vec::new(), Vec::new());
        for v in &self.votes {
            votes.extend_from_slice(&vote(v));
        }
        for e in &self.evidence {
            evidence.extend_from_slice(&e.encode());
        }
        let mut p = rlp::list(&votes);
        p.extend_from_slice(&rlp::list(&evidence));
        rlp::list(&p)
    }

    pub fn hash(&self) -> H256 {
        keccak256(&self.encode_with(Vote::encode_stripped))
    }

    fn decode(item: &Item) -> Option<Payload> {
        let i = item.list()?;
        if i.len() != 2 {
            return None;
        }
        let mut out = Payload::default();
        for v in i[0].list()? {
            out.votes.push(Vote::decode(v)?);
        }
        for e in i[1].list()? {
            out.evidence.push(Evidence::decode(e)?);
        }
        Some(out)
    }
}

#[derive(Clone)]
pub struct Block {
    pub header: Header,
    pub txs: Vec<Arc<Tx>>,
    pub payload: Payload,
    /// A proof-of-stake proposer's public key and signature. An old block can do
    /// without it.
    pub seal: Vec<u8>,
}

impl Block {
    pub fn encode(&self) -> Vec<u8> {
        let mut txs = Vec::new();
        for t in &self.txs {
            rlp::put_bytes(&mut txs, &t.raw);
        }
        self.encode_with(&txs, &self.payload.encode(), &self.seal)
    }

    /// The block without its signatures. They are most of its bytes, and once it
    /// is old, nobody needs them. Its hash stays the same.
    pub fn encode_stripped(&self) -> Vec<u8> {
        let mut txs = Vec::new();
        for t in &self.txs {
            rlp::put_bytes(&mut txs, &t.stripped());
        }
        self.encode_with(&txs, &self.payload.encode_with(Vote::encode_stripped), &[])
    }

    fn encode_with(&self, txs: &[u8], payload: &[u8], seal: &[u8]) -> Vec<u8> {
        let mut p = self.header.encode();
        p.extend_from_slice(&rlp::list(txs));
        p.extend_from_slice(payload);
        rlp::put_bytes(&mut p, seal);
        rlp::list(&p)
    }

    /// Whether it has all of its signatures.
    pub fn is_whole(&self) -> bool {
        !(self.header.is_stake() && self.seal.is_empty())
            && self.payload.votes.iter().all(|v| v.is_whole())
            && self.txs.iter().all(|t| t.is_whole())
    }

    /// The root of its transactions, without their proofs.
    pub fn tx_root(txs: &[Arc<Tx>]) -> H256 {
        let list: Vec<Vec<u8>> = txs.iter().map(|t| t.stripped()).collect();
        list_root(&list)
    }

    pub fn decode(data: &[u8]) -> Option<Block> {
        Block::from_item(&rlp::decode(data)?)
    }

    pub fn from_item(item: &Item) -> Option<Block> {
        let i = item.list()?;
        if i.len() != 4 {
            return None;
        }
        let mut txs = Vec::new();
        for t in i[1].list()? {
            txs.push(Arc::new(Tx::decode_old(t.bytes()?).ok()?));
        }
        Some(Block {
            header: Header::decode(&i[0])?,
            txs,
            payload: Payload::decode(&i[2])?,
            seal: i[3].bytes()?.to_vec(),
        })
    }
}

#[derive(Clone)]
pub struct Receipt {
    pub kind: u8,
    pub success: bool,
    pub cumulative_gas: u64,
    pub gas_used: u64,
    pub gas_price: U256,
    pub logs: Vec<Log>,
    pub bloom: Bloom,
    pub created: Option<Address>,
    pub payer: Address,
    pub frames: Vec<FrameReceipt>,
}

pub fn add_to_bloom(bloom: &mut Bloom, logs: &[Log]) {
    let mut add = |data: &[u8]| {
        let h = keccak256(data);
        for i in 0..3 {
            let bit = (((h[2 * i] as usize) << 8) | h[2 * i + 1] as usize) & 2047;
            bloom[255 - bit / 8] |= 1 << (bit % 8);
        }
    };
    for l in logs {
        add(&l.address);
        for t in &l.topics {
            add(t);
        }
    }
}

fn encode_logs(logs: &[Log]) -> Vec<u8> {
    let mut all = Vec::new();
    for l in logs {
        all.extend_from_slice(&encode_log(l));
    }
    rlp::list(&all)
}

fn load_logs(item: &Item) -> Option<Vec<Log>> {
    let mut out = Vec::new();
    for l in item.list()? {
        let i = l.list()?;
        if i.len() != 3 {
            return None;
        }
        let mut topics = Vec::new();
        for t in i[1].list()? {
            topics.push(t.array()?);
        }
        out.push(Log { address: i[0].array()?, topics, data: i[2].bytes()?.to_vec() });
    }
    Some(out)
}

impl Receipt {
    /// All of it for the node's own disk, unlike what the header commits to.
    pub fn save(&self) -> Vec<u8> {
        let mut p = Vec::new();
        for v in [self.kind as u64, self.success as u64, self.cumulative_gas, self.gas_used] {
            rlp::put_u64(&mut p, v);
        }
        rlp::put_u256(&mut p, &self.gas_price);
        p.extend_from_slice(&encode_logs(&self.logs));
        rlp::put_bytes(&mut p, self.created.as_ref().map_or(&[], |a| &a[..]));
        rlp::put_bytes(&mut p, &self.payer);
        let mut frames = Vec::new();
        for f in &self.frames {
            let mut one = Vec::new();
            rlp::put_u64(&mut one, f.status as u64);
            rlp::put_u64(&mut one, f.gas_used);
            one.extend_from_slice(&encode_logs(&f.logs));
            frames.extend_from_slice(&rlp::list(&one));
        }
        p.extend_from_slice(&rlp::list(&frames));
        rlp::list(&p)
    }

    pub fn load(item: &Item) -> Option<Receipt> {
        let i = item.list()?;
        if i.len() != 9 {
            return None;
        }
        let logs = load_logs(&i[5])?;
        let mut bloom = [0; 256];
        add_to_bloom(&mut bloom, &logs);
        let mut frames = Vec::new();
        for f in i[8].list()? {
            let f = f.list()?;
            if f.len() != 3 {
                return None;
            }
            frames.push(FrameReceipt { status: f[0].u64()? as u8, gas_used: f[1].u64()?, logs: load_logs(&f[2])? });
        }
        Some(Receipt {
            kind: i[0].u64()? as u8,
            success: i[1].u64()? != 0,
            cumulative_gas: i[2].u64()?,
            gas_used: i[3].u64()?,
            gas_price: i[4].u256()?,
            logs,
            bloom,
            created: if i[6].bytes()?.is_empty() { None } else { Some(i[6].array()?) },
            payer: i[7].array()?,
            frames,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut p = Vec::new();
        if self.kind == FRAME_TYPE {
            rlp::put_u64(&mut p, self.cumulative_gas);
            rlp::put_bytes(&mut p, &self.payer);
            let mut frames = Vec::new();
            for f in &self.frames {
                let mut one = Vec::new();
                rlp::put_u64(&mut one, f.status as u64);
                let mut gas = Vec::new();
                rlp::put_u64(&mut gas, f.gas_used);
                rlp::put_u64(&mut gas, 0);
                one.extend_from_slice(&rlp::list(&gas));
                one.extend_from_slice(&encode_logs(&f.logs));
                frames.extend_from_slice(&rlp::list(&one));
            }
            p.extend_from_slice(&rlp::list(&frames));
        } else {
            rlp::put_u64(&mut p, self.success as u64);
            rlp::put_u64(&mut p, self.cumulative_gas);
            rlp::put_bytes(&mut p, &self.bloom);
            p.extend_from_slice(&encode_logs(&self.logs));
        }
        let mut out = Vec::new();
        if self.kind != 0 {
            out.push(self.kind);
        }
        out.extend_from_slice(&rlp::list(&p));
        out
    }
}

pub fn encode_log(l: &Log) -> Vec<u8> {
    let mut p = Vec::new();
    rlp::put_bytes(&mut p, &l.address);
    let mut topics = Vec::new();
    for t in &l.topics {
        rlp::put_bytes(&mut topics, t);
    }
    p.extend_from_slice(&rlp::list(&topics));
    rlp::put_bytes(&mut p, &l.data);
    rlp::list(&p)
}
