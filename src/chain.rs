//! The chain of blocks: checking them, choosing between forks, and making new
//! ones.
//!
//! The best chain is the one with the greatest total difficulty that holds the
//! highest justified checkpoint, and with it every finalized block. Starting
//! from the justified checkpoint, as Ethereum's fork choice does, is what lets
//! validators always vote again without breaking a slashing rule.
//!
//! A proof-of-stake block weighs as much as the proof of
//! work that it stands in for, halved for each round that went by without a
//! proposal. So a miner without stake can't outweigh the honest chain, because
//! its fork has to wait out the 64 rounds of every proof-of-stake height, and a
//! staker without hash power can't either, because it has no work.

use crate::block::{
    add_to_bloom, seal_message, Block, Checkpoint, Evidence, Header, Payload, Receipt, Vote, KIND_STAKE, KIND_WORK,
};
use crate::config::Config;
use crate::crypto::keccak::keccak256_parts;
use crate::ethash::Ethash;
use crate::evm::transaction::{execute, Checks, Executed};
use crate::evm::Env;
use crate::pool::Pool;
use crate::schedule;
use crate::stake::{self, Finality, Validator, EPOCH, LOOKBACK, MAX_EVIDENCE, MAX_ROUNDS, MAX_VOTES, STAKING};
use crate::state::{Account, Address, State, World};
use crate::trie::{list_root, H256};
use crate::tx::{Tx, FRAME_TYPE};
use crate::u256::U256;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::Arc;

/// The most bytes of a block.
pub const MAX_BLOCK_BYTES: usize = 8 << 20;
/// The most bytes of a transaction that the pool takes.
pub const MAX_TX_BYTES: usize = 128 << 10;
/// How far a block's time may be ahead of the clock, in seconds.
const MAX_DRIFT: u64 = 15;
/// How many recent states to keep, unless the node is an archive.
const KEPT_STATES: u64 = 1024;
const DIFFICULTY_QUOTIENT: u64 = 512;
const VOTE_DEPTH: u64 = 4;

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A block with what its chain has added up to.
pub struct Entry {
    pub block: Block,
    pub hash: H256,
    pub size: usize,
    pub total_difficulty: U256,
    /// The difficulty of the latest proof of work.
    pub work: U256,
    pub finality: Finality,
    pub validators: Arc<Vec<Validator>>,
    pub receipts: Vec<Receipt>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Known,
    UnknownParent,
    Invalid(&'static str),
}

/// Who may make the next block, and how.
pub enum Turn {
    Work { difficulty: U256 },
    Stake { round: u64, proposer: Validator, difficulty: U256 },
}

pub struct Chain {
    pub config: Config,
    pub ethash: Arc<Ethash>,
    entries: HashMap<H256, Arc<Entry>>,
    worlds: HashMap<H256, World>,
    canonical: Vec<H256>,
    tx_index: HashMap<H256, (H256, usize)>,
    pub finalized: Checkpoint,
    /// The highest justified checkpoint of any known block.
    pub justified: Checkpoint,
    pub pool: Pool,
    votes: Vec<Vote>,
    seen_votes: HashMap<(u32, u64), Vote>,
    seen_headers: HashMap<(H256, u64, u64), (Header, Vec<u8>)>,
    evidence: Vec<Evidence>,
    file: Option<File>,
    archive: bool,
}

struct Ran {
    header: Header,
    world: World,
    receipts: Vec<Receipt>,
    finality: Finality,
    validators: Vec<Validator>,
}

/// The difficulty after a block that took `elapsed` seconds. It moves in
/// proportion to how far that is from the aim, so on average blocks take
/// exactly the aim.
fn next_difficulty(work: U256, elapsed: u64, config: &Config) -> U256 {
    let aim = config.slot;
    let elapsed = elapsed.min(100 * aim);
    let step = |off: u64| work.wmul(U256::from_u64(off)).div(U256::from_u64(aim * DIFFICULTY_QUOTIENT));
    let next = if elapsed <= aim {
        work.checked_add(step(aim - elapsed).wadd(U256::from_u64((elapsed < aim) as u64))).unwrap_or(work)
    } else {
        work.wsub(step(elapsed - aim))
    };
    // Room for the products above and in the sum of all difficulties.
    next.max(U256::from_u64(config.min_difficulty)).min(U256::ONE.shl(192))
}

/// EIP-1559's base fee for the block after `parent`.
pub fn next_base_fee(parent: &Header) -> U256 {
    let target = parent.gas_limit / 2;
    let fee = parent.base_fee;
    let step = |off: u64| fee.wmul(U256::from_u64(off)).div(U256::from_u64(target)).div(U256::from_u64(8));
    if parent.gas_used == target {
        fee
    } else if parent.gas_used > target {
        fee.wadd(step(parent.gas_used - target).max(U256::ONE))
    } else {
        fee.wsub(step(target - parent.gas_used))
    }
}

fn randomness(parent: &H256) -> H256 {
    keccak256_parts(&[b"yin randomness v1", parent])
}

impl Chain {
    pub fn new(config: Config, archive: bool) -> Chain {
        let world = config.genesis_world();
        let header = Header {
            parent: [0; 32],
            coinbase: [0; 20],
            state_root: world.root(),
            tx_root: list_root(&[]),
            receipt_root: list_root(&[]),
            bloom: [0; 256],
            difficulty: U256::from_u64(config.difficulty),
            number: 0,
            gas_limit: config.gas_limit,
            gas_used: 0,
            timestamp: config.genesis_time,
            extra: format!("yin {}", config.name).into_bytes(),
            mix: U256::from_u64(config.transition).to_be(),
            nonce: config.slot,
            base_fee: U256::from_u64(config.base_fee),
            requests: Payload::default().hash(),
        };
        let hash = header.hash();
        let block = Block { header, txs: Vec::new(), payload: Payload::default(), seal: Vec::new() };
        let entry = Entry {
            size: block.encode().len(),
            block,
            hash,
            total_difficulty: U256::from_u64(config.difficulty),
            work: U256::from_u64(config.difficulty),
            finality: Finality::genesis(hash),
            validators: Arc::new(stake::read_validators(world.get(&STAKING))),
            receipts: Vec::new(),
        };
        let mut chain = Chain {
            config,
            ethash: Arc::new(Ethash::new()),
            entries: HashMap::new(),
            worlds: HashMap::new(),
            canonical: vec![hash],
            tx_index: HashMap::new(),
            finalized: Checkpoint { number: 0, hash },
            justified: Checkpoint { number: 0, hash },
            pool: Pool::default(),
            votes: Vec::new(),
            seen_votes: HashMap::new(),
            seen_headers: HashMap::new(),
            evidence: Vec::new(),
            file: None,
            archive,
        };
        chain.entries.insert(hash, Arc::new(entry));
        chain.worlds.insert(hash, world);
        chain
    }

    /// Reads the blocks of a file and appends new ones to it. Each block is
    /// executed again. A block that was only half written is cut off.
    pub fn open(&mut self, path: &str) -> std::io::Result<u64> {
        let mut file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let mut good = 0u64;
        loop {
            let mut len = [0u8; 4];
            if file.read_exact(&mut len).is_err() {
                break;
            }
            let len = u32::from_be_bytes(len) as usize;
            if len > 2 * MAX_BLOCK_BYTES {
                break;
            }
            let mut data = vec![0u8; len];
            if file.read_exact(&mut data).is_err() {
                break;
            }
            let block = match Block::decode(&data) {
                Some(b) => b,
                None => break,
            };
            match self.import(block, true) {
                Ok(_) | Err(Refused::Known) => good += 4 + len as u64,
                Err(_) => break,
            }
        }
        file.set_len(good)?;
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(good))?;
        self.file = Some(file);
        Ok(self.head().block.header.number)
    }

    pub fn head(&self) -> Arc<Entry> {
        self.entries[&self.canonical[self.canonical.len() - 1]].clone()
    }

    pub fn genesis_hash(&self) -> H256 {
        self.canonical[0]
    }

    pub fn entry(&self, hash: &H256) -> Option<Arc<Entry>> {
        self.entries.get(hash).cloned()
    }

    pub fn at(&self, number: u64) -> Option<Arc<Entry>> {
        self.canonical.get(usize::try_from(number).ok()?).and_then(|h| self.entry(h))
    }

    pub fn is_canonical(&self, e: &Entry) -> bool {
        self.canonical.get(e.block.header.number as usize) == Some(&e.hash)
    }

    pub fn world(&self, hash: &H256) -> Option<&World> {
        self.worlds.get(hash)
    }

    pub fn head_world(&self) -> &World {
        &self.worlds[&self.head().hash]
    }

    pub fn find_tx(&self, hash: &H256) -> Option<(Arc<Entry>, usize)> {
        let (block, index) = self.tx_index.get(hash)?;
        Some((self.entry(block)?, *index))
    }

    /// The block at `number` on the chain that ends in `from`.
    pub fn ancestor(&self, from: &H256, number: u64) -> Option<H256> {
        let mut e = self.entries.get(from)?;
        loop {
            let at = e.block.header.number;
            if at == number {
                return Some(e.hash);
            }
            if at < number {
                return None;
            }
            if self.canonical.get(at as usize) == Some(&e.hash) {
                return self.canonical.get(number as usize).copied();
            }
            e = self.entries.get(&e.block.header.parent)?;
        }
    }

    pub fn env(&self, parent: &Entry, coinbase: Address, timestamp: u64, gas_limit: u64) -> Env {
        let mut hashes = vec![parent.hash];
        let mut e = parent;
        while hashes.len() < 256 && e.block.header.number > 0 {
            hashes.push(e.block.header.parent);
            e = &self.entries[&e.block.header.parent];
        }
        Env {
            chain_id: self.config.chain_id,
            number: parent.block.header.number + 1,
            timestamp,
            coinbase,
            gas_limit,
            base_fee: next_base_fee(&parent.block.header),
            randomness: randomness(&parent.hash),
            blob_base_fee: U256::ONE,
            hashes: Arc::new(hashes),
            ethereum: false,
        }
    }

    /// Whether the block after `parent` is for stakers. If nobody stakes, or
    /// for as long as nobody has, miners make every block.
    pub fn is_stake_height(&self, parent: &Entry) -> bool {
        let height = parent.block.header.number + 1;
        schedule::is_stake(height, self.config.transition) && !stake::active(&parent.validators, height).is_empty()
    }

    /// Who may make a block after `parent` at a given time.
    pub fn turn(&self, parent: &Entry, time: u64) -> Option<Turn> {
        let height = parent.block.header.number + 1;
        let since = time.checked_sub(parent.block.header.timestamp)?;
        if self.is_stake_height(parent) && since < self.config.slot * (MAX_ROUNDS + 1) {
            // Round r starts r + 1 slots after the parent.
            let round = (since / self.config.slot).checked_sub(1)?;
            let seed = self.ancestor(&parent.hash, height.saturating_sub(LOOKBACK))?;
            let set = stake::active(&parent.validators, height);
            let proposer = stake::proposer(&set, &seed, height, round)?.clone();
            return Some(Turn::Stake { round, proposer, difficulty: parent.work.shr(round).max(U256::ONE) });
        }
        if since == 0 {
            return None;
        }
        Some(Turn::Work { difficulty: next_difficulty(parent.work, since, &self.config) })
    }

    fn check_header(&self, b: &Block, parent: &Entry, trusted: bool) -> Result<(), &'static str> {
        let h = &b.header;
        let p = &parent.block.header;
        if h.number != p.number + 1 {
            return Err("wrong number");
        }
        if h.extra.is_empty() || h.extra.len() > 32 || !matches!(h.extra[0], KIND_WORK | KIND_STAKE) {
            return Err("invalid extra data");
        }
        if h.gas_limit.abs_diff(p.gas_limit) >= p.gas_limit / 1024 || h.gas_limit < 5000 || h.gas_limit > 1 << 40 {
            return Err("invalid gas limit");
        }
        if h.gas_used > h.gas_limit {
            return Err("invalid gas used");
        }
        if h.base_fee != next_base_fee(p) {
            return Err("invalid base fee");
        }
        if h.timestamp > now() + MAX_DRIFT {
            return Err("block in the future");
        }
        if b.payload.votes.len() > MAX_VOTES || b.payload.evidence.len() > MAX_EVIDENCE {
            return Err("too many votes or too much evidence");
        }
        if h.requests != b.payload.hash() {
            return Err("invalid consensus payload hash");
        }
        let raw: Vec<Vec<u8>> = b.txs.iter().map(|t| t.raw.clone()).collect();
        if h.tx_root != list_root(&raw) {
            return Err("invalid transaction root");
        }
        match self.turn(parent, h.timestamp).ok_or("invalid timestamp")? {
            Turn::Work { difficulty } => {
                if h.is_stake() || !b.seal.is_empty() {
                    return Err("this height needs proof of work");
                }
                if h.difficulty != difficulty {
                    return Err("invalid difficulty");
                }
                if !trusted && !self.ethash.verify(h.number, &h.work_hash(), h.nonce, &h.mix, difficulty) {
                    return Err("invalid proof of work");
                }
            }
            Turn::Stake { round, proposer, difficulty } => {
                if !h.is_stake() {
                    return Err("this height needs proof of stake");
                }
                if h.nonce != round || h.timestamp != p.timestamp + self.config.slot * (round + 1) {
                    return Err("invalid round");
                }
                if h.difficulty != difficulty {
                    return Err("invalid difficulty");
                }
                if h.proposer() != Some(proposer.index) {
                    return Err("wrong proposer");
                }
                if !trusted && !stake::verify_seal(b, &proposer, self.config.chain_id) {
                    return Err("invalid proposer signature");
                }
            }
        }
        Ok(())
    }

    /// Whether a vote may go in the block after `parent`.
    fn check_vote(&self, v: &Vote, parent: &Entry, finality: &Finality, set: &[Validator], trusted: bool) -> bool {
        let voter = match set.iter().find(|x| x.index == v.validator) {
            Some(x) => x,
            None => return false,
        };
        finality.accepts(v)
            && self.ancestor(&parent.hash, v.target.number) == Some(v.target.hash)
            && (trusted || stake::verify_signature(&voter.key_hash, &v.message(self.config.chain_id), &v.signature))
    }

    /// Applies what comes after the transactions, and fills in the header.
    fn finish(
        &self,
        mut header: Header,
        payload: &Payload,
        parent: &Entry,
        mut state: State,
        receipts: Vec<Receipt>,
        trusted: bool,
    ) -> Result<Ran, &'static str> {
        let mut finality = parent.finality.clone();
        let set = stake::active(&parent.validators, header.number);
        for v in &payload.votes {
            if !self.check_vote(v, parent, &finality, &set, trusted) {
                return Err("invalid vote");
            }
            finality.count(v, &set);
        }
        let mut slashed: Vec<u32> = Vec::new();
        for e in &payload.evidence {
            let v = stake::convict(e, &parent.validators, self.config.chain_id).ok_or("invalid evidence")?;
            // A block may also hold the exit or the end of this validator.
            let now = state.sload(&STAKING, &stake::validator_slot(v.index, 1));
            if slashed.contains(&v.index) || now != v.stake {
                return Err("evidence against a validator with no stake");
            }
            stake::slash(&mut state, &v);
            slashed.push(v.index);
        }
        state.credit(&header.coinbase, self.config.reward);
        let world = state.commit();
        header.state_root = world.root();
        header.gas_used = receipts.last().map_or(0, |r| r.cumulative_gas);
        header.bloom = [0; 256];
        for r in &receipts {
            add_to_bloom(&mut header.bloom, &r.logs);
        }
        let encoded: Vec<Vec<u8>> = receipts.iter().map(|r| r.encode()).collect();
        header.receipt_root = list_root(&encoded);
        let validators = stake::read_validators(world.get(&STAKING));
        Ok(Ran { header, world, receipts, finality, validators })
    }

    /// Checks a block and adds it. Returns whether it is the new head.
    /// `trusted` skips the seals, for blocks from the node's own disk.
    pub fn import(&mut self, block: Block, trusted: bool) -> Result<bool, Refused> {
        let hash = block.header.hash();
        if self.entries.contains_key(&hash) {
            return Err(Refused::Known);
        }
        let parent = self.entry(&block.header.parent).ok_or(Refused::UnknownParent)?;
        let encoded = block.encode();
        if encoded.len() > MAX_BLOCK_BYTES {
            return Err(Refused::Invalid("block too large"));
        }
        if self.ancestor(&parent.hash, self.finalized.number) != Some(self.finalized.hash) {
            return Err(Refused::Invalid("block conflicts with a finalized block"));
        }
        self.check_header(&block, &parent, trusted).map_err(Refused::Invalid)?;
        if !trusted {
            self.watch_header(&block);
        }
        let world = self.worlds.get(&parent.hash).ok_or(Refused::Invalid("the parent's state is pruned"))?.clone();
        let h = &block.header;
        let env = self.env(&parent, h.coinbase, h.timestamp, h.gas_limit);
        let mut state = State::new(world);
        let mut receipts: Vec<Receipt> = Vec::new();
        let mut used = 0;
        for tx in &block.txs {
            check_tx(tx, &self.config, h.gas_limit - used).map_err(Refused::Invalid)?;
            let done = execute(&mut state, &env, tx, Checks::Full).map_err(Refused::Invalid)?;
            used += done.gas_used;
            receipts.push(receipt(tx, done, used));
        }
        let ran = self
            .finish(h.clone(), &block.payload, &parent, state, receipts, trusted)
            .map_err(Refused::Invalid)?;
        if ran.header != *h {
            return Err(Refused::Invalid(if ran.header.state_root != h.state_root {
                "invalid state root"
            } else {
                "invalid gas used, receipt root or bloom"
            }));
        }
        let total_difficulty = parent.total_difficulty.wadd(h.difficulty);
        let entry = Arc::new(Entry {
            work: if h.is_stake() { parent.work } else { h.difficulty },
            size: encoded.len(),
            hash,
            total_difficulty,
            finality: ran.finality,
            validators: Arc::new(ran.validators),
            receipts: ran.receipts,
            block,
        });
        if let Some(file) = &mut self.file {
            let mut record = (encoded.len() as u32).to_be_bytes().to_vec();
            record.extend_from_slice(&encoded);
            if file.write_all(&record).is_err() {
                eprintln!("yin: can't write the block to disk");
            }
        }
        self.entries.insert(hash, entry.clone());
        self.worlds.insert(hash, ran.world);
        if entry.finality.justified.number > self.justified.number {
            self.justified = entry.finality.justified;
        }
        let head = self.head();
        if self.holds_justified(&head) {
            if total_difficulty <= head.total_difficulty || !self.holds_justified(&entry) {
                return Ok(false);
            }
            self.set_head(&entry);
            return Ok(true);
        }
        // The head's chain has lost to a checkpoint that this block justified.
        let mut best = entry;
        for e in self.entries.values() {
            if e.total_difficulty > best.total_difficulty && self.holds_justified(e) {
                best = e.clone();
            }
        }
        self.set_head(&best);
        Ok(true)
    }

    fn holds_justified(&self, e: &Entry) -> bool {
        self.ancestor(&e.hash, self.justified.number) == Some(self.justified.hash)
    }

    fn set_head(&mut self, entry: &Arc<Entry>) {
        // Find where the new chain leaves the old one.
        let mut fresh = Vec::new();
        let mut e = entry.clone();
        while self.canonical.get(e.block.header.number as usize) != Some(&e.hash) {
            fresh.push(e.clone());
            e = self.entries[&e.block.header.parent].clone();
        }
        let keep = e.block.header.number as usize + 1;
        let mut returned = Vec::new();
        for hash in self.canonical.split_off(keep) {
            let old = self.entries[&hash].clone();
            for tx in &old.block.txs {
                self.tx_index.remove(&tx.hash);
                returned.push(tx.clone());
            }
        }
        for e in fresh.iter().rev() {
            self.canonical.push(e.hash);
            for (i, tx) in e.block.txs.iter().enumerate() {
                self.tx_index.insert(tx.hash, (e.hash, i));
                self.pool.remove(tx);
            }
        }
        for tx in returned {
            if !self.tx_index.contains_key(&tx.hash) {
                let _ = self.pool.add(tx);
            }
        }
        let height = entry.block.header.number;
        if entry.finality.finalized.number > self.finalized.number {
            self.finalized = entry.finality.finalized;
        }
        let world = self.worlds[&entry.hash].clone();
        let time = entry.block.header.timestamp;
        self.pool.retain(|tx| {
            let account = world.get(&tx.sender).cloned().unwrap_or_else(Account::empty);
            if tx.kind == FRAME_TYPE {
                crate::evm::frames::check_sender(tx, &account, time).is_ok()
            } else {
                tx.nonce >= account.nonce && !crate::evm::ecdsa_disabled(&account.code)
            }
        });
        self.votes.retain(|v| entry.finality.accepts(v));
        let floor = self.finalized.number;
        self.seen_votes.retain(|(_, target), _| *target + 8 * EPOCH > floor);
        self.seen_headers.retain(|(_, number, _), _| *number + 1024 > height);
        let validators = entry.validators.clone();
        let chain_id = self.config.chain_id;
        self.evidence.retain(|e| stake::convict(e, &validators, chain_id).is_some());
        if !self.archive && height > KEPT_STATES && height % 64 == 0 {
            let entries = &self.entries;
            self.worlds.retain(|h, _| entries[h].block.header.number + KEPT_STATES > height);
        }
    }

    /// Checks a transaction against the head and adds it to the pool.
    pub fn submit(&mut self, tx: Tx) -> Result<Arc<Tx>, &'static str> {
        let head = self.head();
        if self.tx_index.contains_key(&tx.hash) || self.pool.get(&tx.hash).is_some() {
            return Err("already known");
        }
        if tx.raw.len() > MAX_TX_BYTES {
            return Err("oversized data");
        }
        check_tx(&tx, &self.config, head.block.header.gas_limit)?;
        let account = self.head_world().get(&tx.sender).cloned().unwrap_or_else(Account::empty);
        let (nonce, balance, code) = (account.nonce, account.balance, account.code.clone());
        if tx.nonce < nonce {
            return Err("nonce too low");
        }
        if tx.kind == FRAME_TYPE {
            crate::evm::frames::check_public(&tx)?;
            crate::evm::frames::check_sender(&tx, &account, head.block.header.timestamp)?;
        } else {
            let (intrinsic, floor) = crate::evm::transaction::intrinsic_gas(&tx);
            if tx.gas < intrinsic.max(floor) {
                return Err("intrinsic gas too low");
            }
            if tx.tip > tx.fee {
                return Err("max priority fee per gas higher than max fee per gas");
            }
            if tx.nonce > nonce + 64 {
                return Err("nonce too high");
            }
            if crate::evm::ecdsa_disabled(&code) {
                return Err("sender's ECDSA key is off: it is controlled by a post-quantum key");
            }
            if !code.is_empty() && crate::evm::delegate(&code).is_none() {
                return Err("sender not an eoa");
            }
            let cost = tx.fee.checked_mul(U256::from_u64(tx.gas)).and_then(|c| c.checked_add(tx.value));
            if cost.is_none_or(|c| c > balance) {
                return Err("insufficient funds for gas * price + value");
            }
        }
        let tx = Arc::new(tx);
        self.pool.add(tx.clone())?;
        Ok(tx)
    }

    /// Notes a proof-of-stake header, and keeps evidence if its proposer has
    /// signed another one for the same turn.
    fn watch_header(&mut self, block: &Block) {
        let h = &block.header;
        if !h.is_stake() {
            return;
        }
        let key = (h.mix, h.number, h.nonce);
        match self.seen_headers.get(&key) {
            None => {
                self.seen_headers.insert(key, (h.clone(), block.seal.clone()));
            }
            Some((other, seal)) => {
                if stake::double_proposal(other, h) {
                    let e = Evidence::Headers(
                        Box::new(other.clone()),
                        seal.clone(),
                        Box::new(h.clone()),
                        block.seal.clone(),
                    );
                    self.note_evidence(e);
                }
            }
        }
    }

    fn note_evidence(&mut self, e: Evidence) {
        if self.evidence.len() < 64
            && !self.evidence.contains(&e)
            && stake::convict(&e, &self.head().validators, self.config.chain_id).is_some()
        {
            self.evidence.push(e);
        }
    }

    /// Checks a vote and keeps it for the next blocks. Returns whether it was
    /// new, in which case it is worth passing on.
    pub fn add_vote(&mut self, vote: Vote) -> bool {
        let head = self.head();
        if self.votes.contains(&vote) {
            return false;
        }
        if self.seen_votes.get(&(vote.validator, vote.target.number)) == Some(&vote) {
            // It came before the block that lets it count. No need to check
            // the signature again.
            let useful = self.votes.len() < 1024 && head.finality.accepts(&vote);
            if useful {
                self.votes.push(vote);
            }
            return useful;
        }
        let set = stake::active(&head.validators, head.block.header.number + 1);
        let voter = match set.iter().find(|v| v.index == vote.validator) {
            Some(v) => v,
            None => return false,
        };
        let far = vote.target.number > head.block.header.number + EPOCH;
        if far || !stake::verify_signature(&voter.key_hash, &vote.message(self.config.chain_id), &vote.signature) {
            return false;
        }
        let mut rivals = Vec::new();
        for (key, other) in &self.seen_votes {
            if key.0 == vote.validator && stake::conflict(other, &vote) {
                rivals.push(other.clone());
            }
        }
        for other in rivals {
            self.note_evidence(Evidence::Votes(Box::new(other), Box::new(vote.clone())));
        }
        self.seen_votes.insert((vote.validator, vote.target.number), vote.clone());
        if self.votes.len() < 1024 && head.finality.accepts(&vote) {
            self.votes.push(vote);
            return true;
        }
        false
    }

    pub fn pending_votes(&self) -> Vec<Vote> {
        self.votes.clone()
    }

    pub fn evidence_count(&self) -> usize {
        self.evidence.len()
    }

    /// The vote that a validator should sign now: from the justified
    /// checkpoint to the latest one that can be justified.
    pub fn ballot(&self, validator: u32) -> Option<Vote> {
        let head = self.head();
        let f = &head.finality;
        // A few blocks on top make it unlikely that a fork replaces the target.
        let mut number = head.block.header.number.saturating_sub(VOTE_DEPTH) / EPOCH * EPOCH;
        while number > f.justified.number {
            if stake::is_justifiable((number - f.finalized.number) / EPOCH) {
                let target = Checkpoint { number, hash: self.ancestor(&head.hash, number)? };
                return Some(Vote { validator, source: f.justified, target, signature: Vec::new() });
            }
            number -= EPOCH;
        }
        None
    }

    /// Makes a block after the head, without its seal, from the pool.
    pub fn build(&self, coinbase: Address, time: u64, extra: &[u8]) -> Option<Block> {
        let parent = self.head();
        let p = &parent.block.header;
        let turn = self.turn(&parent, time)?;
        let (kind, timestamp, difficulty, mix, nonce) = match turn {
            Turn::Work { difficulty } => (KIND_WORK, time, difficulty, [0; 32], 0),
            Turn::Stake { round, proposer, difficulty } => {
                let timestamp = p.timestamp + self.config.slot * (round + 1);
                (KIND_STAKE, timestamp, difficulty, U256::from_u64(proposer.index as u64).to_be(), round)
            }
        };
        let env = self.env(&parent, coinbase, timestamp, p.gas_limit);
        let mut state = State::new(self.worlds.get(&parent.hash)?.clone());
        let (txs, receipts) = self.pick(&mut state, &env);

        let set = stake::active(&parent.validators, env.number);
        let mut finality = parent.finality.clone();
        let mut payload = Payload::default();
        for v in &self.votes {
            if payload.votes.len() < MAX_VOTES && self.check_vote(v, &parent, &finality, &set, true) {
                finality.count(v, &set);
                payload.votes.push(v.clone());
            }
        }
        let mut guilty = Vec::new();
        for e in &self.evidence {
            if let Some(v) = stake::convict(e, &parent.validators, self.config.chain_id) {
                let now = state.sload(&STAKING, &stake::validator_slot(v.index, 1));
                if payload.evidence.len() < MAX_EVIDENCE && !guilty.contains(&v.index) && now == v.stake {
                    guilty.push(v.index);
                    payload.evidence.push(e.clone());
                }
            }
        }
        let mut full_extra = vec![kind];
        full_extra.extend_from_slice(&extra[..extra.len().min(31)]);
        let raw: Vec<Vec<u8>> = txs.iter().map(|t| t.raw.clone()).collect();
        let header = Header {
            parent: parent.hash,
            coinbase,
            state_root: [0; 32],
            tx_root: list_root(&raw),
            receipt_root: [0; 32],
            bloom: [0; 256],
            difficulty,
            number: env.number,
            gas_limit: p.gas_limit,
            gas_used: 0,
            timestamp,
            extra: full_extra,
            mix,
            nonce,
            base_fee: env.base_fee,
            requests: payload.hash(),
        };
        let ran = self.finish(header, &payload, &parent, state, receipts, true).ok()?;
        Some(Block { header: ran.header, txs, payload, seal: Vec::new() })
    }

    /// Runs the best-paying transactions of the pool.
    fn pick(&self, state: &mut State, env: &Env) -> (Vec<Arc<Tx>>, Vec<Receipt>) {
        let mut queues: Vec<Vec<Arc<Tx>>> = self.pool.queues();
        for q in &mut queues {
            q.reverse();
        }
        let (mut txs, mut receipts) = (Vec::new(), Vec::new());
        let (mut used, mut bytes) = (0, 0);
        loop {
            let mut best: Option<(U256, usize)> = None;
            for (i, q) in queues.iter().enumerate() {
                if let Some(price) = q.last().and_then(|t| t.price(env.base_fee)) {
                    if best.is_none_or(|(b, _)| price > b) {
                        best = Some((price, i));
                    }
                }
            }
            let at = match best {
                Some((_, i)) => i,
                None => break,
            };
            let tx = match queues[at].pop() {
                Some(t) => t,
                None => break,
            };
            let fits = bytes + tx.raw.len() < MAX_BLOCK_BYTES / 2;
            let ok = fits && check_tx(&tx, &self.config, env.gas_limit - used).is_ok();
            match if ok { execute(state, env, &tx, Checks::Full).ok() } else { None } {
                Some(done) => {
                    used += done.gas_used;
                    bytes += tx.raw.len();
                    receipts.push(receipt(&tx, done, used));
                    txs.push(tx);
                }
                // Whatever this sender has after it can't run either.
                None => queues[at].clear(),
            }
        }
        (txs, receipts)
    }

    /// The message that the proposer of a built block signs.
    pub fn seal_message(&self, block: &Block) -> [u8; 40] {
        seal_message(self.config.chain_id, &block.header.hash())
    }

    /// Blocks after the first of `locator` that is on this chain.
    pub fn after(&self, locator: &[H256], most: usize) -> Vec<Arc<Entry>> {
        let mut from = 0;
        for h in locator {
            if let Some(e) = self.entries.get(h) {
                if self.is_canonical(e) {
                    from = e.block.header.number;
                    break;
                }
            }
        }
        let mut out = Vec::new();
        let mut bytes = 0;
        for n in from + 1..self.canonical.len() as u64 {
            match self.at(n) {
                Some(e) if out.len() < most && bytes < MAX_BLOCK_BYTES => {
                    bytes += e.size;
                    out.push(e);
                }
                _ => break,
            }
        }
        out
    }

    /// Hashes of the head's ancestors, dense near the head and sparse after.
    pub fn locator(&self) -> Vec<H256> {
        let mut out = Vec::new();
        let mut at = self.canonical.len() - 1;
        let mut step = 1;
        loop {
            out.push(self.canonical[at]);
            if at == 0 {
                return out;
            }
            if out.len() > 10 {
                step *= 2;
            }
            at = at.saturating_sub(step);
        }
    }
}

/// The rules for a transaction that need no state.
fn check_tx(tx: &Tx, config: &Config, gas_left: u64) -> Result<(), &'static str> {
    match tx.chain_id {
        None => return Err("only replay-protected (EIP-155) transactions allowed"),
        Some(id) if id != config.chain_id => return Err("invalid chain id for signer"),
        Some(_) => {}
    }
    if tx.gas > gas_left {
        return Err("exceeds block gas limit");
    }
    Ok(())
}

fn receipt(tx: &Tx, done: Executed, cumulative_gas: u64) -> Receipt {
    let mut bloom = [0; 256];
    add_to_bloom(&mut bloom, &done.logs);
    Receipt {
        kind: tx.kind,
        success: done.success,
        cumulative_gas,
        gas_used: done.gas_used,
        gas_price: done.gas_price,
        logs: done.logs,
        bloom,
        created: done.created,
        payer: done.payer,
        frames: done.frames,
    }
}
