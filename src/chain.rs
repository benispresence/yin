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
//! proposal. What miners make in the place of missing validators weighs next to
//! nothing. So a miner without stake needs far more hash power than all others to
//! outweigh the honest chain, and a staker without any can't do it at all.

use crate::block::{
    add_to_bloom, seal_message, Block, Checkpoint, Evidence, Header, Payload, Receipt, Vote, KIND_STAKE, KIND_WORK,
};
use crate::config::Config;
use crate::crypto::keccak::keccak256_parts;
use crate::ethash::Ethash;
use crate::evm::transaction::{execute, Checks, Executed};
use crate::evm::Env;
use crate::exchange;
use crate::battle::{self, Launch};
use crate::ledger::Ledger;
use crate::market::Market;
use crate::pool::Pool;
use crate::schedule;
use crate::stake::{self, Finality, Set, Validator, LOOKBACK, MAX_EVIDENCE, MAX_ROUNDS, MAX_VOTES, STAKING};
use crate::state::{Account, Address, State, World};
use crate::store::Store;
use crate::timestake::{self, TIME};
use crate::trie::{list_root, H256};
use crate::tx::Tx;
use crate::u256::U256;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::sync::Arc;

/// The most bytes of a block.
pub const MAX_BLOCK_BYTES: usize = 8 << 20;
/// The most bytes of a transaction that the pool takes.
pub const MAX_TX_BYTES: usize = 128 << 10;
/// How far a block's time may be ahead of the clock, in seconds.
const MAX_DRIFT: u64 = 15;
/// How many recent states to keep, unless the node is an archive.
const KEPT_STATES: u64 = 1024;
/// How many recent blocks to keep in memory, if there is a disk for the others.
/// New blocks need the 256 before the oldest state.
const KEPT_BLOCKS: u64 = KEPT_STATES + 384;
const DIFFICULTY_QUOTIENT: u64 = 512;
/// Why a block is refused whose fork began before the oldest state.
pub const TOO_OLD: &str = "it leaves the chain too far back";
const VOTE_DEPTH: u64 = 4;
/// For how long a block needs its signatures, in seconds: two weeks. A node that
/// is new, or was away for longer, takes older blocks without them.
pub const SIGNATURES_KEPT: u64 = 14 * 86_400;
/// Nodes drop them a day later, as clocks differ.
const SPARE_DAY: u64 = 86_400;
/// How many slots miners leave a staked height to the validators. Each staked
/// height that nobody staked takes one off, and each that somebody did puts one
/// back. At zero, miners make every block without a wait.
pub const PATIENCE: u64 = 5;

pub fn now() -> u64 {
    now_ms() / 1000
}

/// The time in milliseconds.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A block with what its chain has added up to.
pub struct Entry {
    pub block: Block,
    pub hash: H256,
    pub size: usize,
    pub total_difficulty: U256,
    /// The difficulty of the latest proof of work.
    pub work: U256,
    /// How much of `PATIENCE` the validators have used up by missing turns.
    pub silence: u64,
    pub finality: Finality,
    /// The validators after it.
    pub set: Arc<Set>,
    /// The new coins that it made for its miner, or for all validators.
    pub reward: U256,
    /// The coins that the exchange burned with it.
    pub burned: U256,
    /// The meme that it launched before its transactions.
    pub launch: Option<Launch>,
    pub receipts: Vec<Receipt>,
    /// Where it is in the file of blocks.
    pub place: Option<u64>,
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
    /// Votes that no block has yet, by their epochs and validators.
    votes: BTreeMap<(u64, u32), Vote>,
    /// The latest votes of each validator, to notice when two break a rule.
    seen_votes: HashMap<u32, Vec<Vote>>,
    seen_headers: HashMap<(H256, u64, u64), (Header, Vec<u8>)>,
    evidence: Vec<Evidence>,
    /// Every stake, also those that are over.
    pub stakes: Ledger,
    /// The exchange's pools. Whoever reads them keeps a copy of this pointer.
    pub market: Arc<Market>,
    store: Option<Store>,
    /// The next block comes from the node's own disk.
    loading: bool,
    archive: bool,
}

struct Ran {
    header: Header,
    world: World,
    receipts: Vec<Receipt>,
    finality: Finality,
    set: Arc<Set>,
    reward: U256,
    burned: U256,
    /// If the block is a checkpoint, what the votes for it can earn.
    pot: Option<U256>,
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
        let set = Arc::new(Set::read(world.get(&STAKING)));
        let block = Block { header, txs: Vec::new(), payload: Payload::default(), seal: Vec::new() };
        let entry = Entry {
            size: block.encode().len(),
            block,
            hash,
            total_difficulty: U256::from_u64(config.difficulty),
            work: U256::from_u64(config.difficulty),
            silence: 0,
            finality: Finality::genesis(hash, set.clone()),
            set,
            reward: U256::ZERO,
            burned: U256::ZERO,
            launch: None,
            receipts: Vec::new(),
            place: None,
        };
        let mut chain = Chain {
            config,
            ethash: Arc::new(Ethash::new()),
            entries: HashMap::new(),
            worlds: HashMap::new(),
            canonical: vec![hash],
            tx_index: HashMap::new(),
            finalized: Checkpoint { epoch: 0, number: 0, hash },
            justified: Checkpoint { epoch: 0, number: 0, hash },
            pool: Pool::default(),
            votes: BTreeMap::new(),
            seen_votes: HashMap::new(),
            seen_headers: HashMap::new(),
            evidence: Vec::new(),
            stakes: Ledger::new(world.get(&TIME)),
            market: Arc::new(Market::new()),
            store: None,
            loading: false,
            archive,
        };
        chain.entries.insert(hash, Arc::new(entry));
        chain.worlds.insert(hash, world);
        chain
    }

    /// Reads the blocks of a file and appends new ones to it. Each block is
    /// executed again. A block that was only half written is cut off.
    pub fn open(&mut self, path: &str) -> std::io::Result<u64> {
        self.open_with(path, u64::MAX)
    }

    /// As `open`, with a limit for all files together, in bytes.
    pub fn open_with(&mut self, path: &str, most: u64) -> std::io::Result<u64> {
        let store = Store::new(path, most)?;
        let files = store.files()?;
        self.store = Some(store);
        for number in files {
            self.load(number)?;
        }
        Ok(self.head().block.header.number)
    }

    /// Reads one of the files. What it moved to the long file just before it
    /// stopped can be there twice.
    fn load(&mut self, number: u64) -> std::io::Result<()> {
        let name = match &mut self.store {
            Some(s) => {
                s.begin(number);
                s.name(number)
            }
            None => return Ok(()),
        };
        let mut file = std::io::BufReader::new(std::fs::File::open(name)?);
        // The blocks of another network stay as they are.
        let foreign = "it has the blocks of another network, or of an older Yin: move it away, or name another folder with --data";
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
            if self.canonical.len() == 1 && block.header.parent != self.genesis_hash() {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, foreign));
            }
            let time = block.header.timestamp;
            self.loading = true;
            let done = self.import(block, true);
            self.loading = false;
            match (&done, &mut self.store) {
                (Err(Refused::Known), Some(s)) => {
                    s.found(len, time);
                }
                (Err(_), _) => break,
                _ => {}
            }
        }
        match &mut self.store {
            Some(s) => s.trim(),
            None => Ok(()),
        }
    }

    pub fn head(&self) -> Arc<Entry> {
        self.entries[&self.canonical[self.canonical.len() - 1]].clone()
    }

    pub fn genesis_hash(&self) -> H256 {
        self.canonical[0]
    }

    pub fn entry(&self, hash: &H256) -> Option<Arc<Entry>> {
        if let Some(e) = self.entries.get(hash) {
            return Some(e.clone());
        }
        let store = self.store.as_ref()?;
        store.get(store.number(hash)?).map(Arc::new)
    }

    fn knows(&self, hash: &H256) -> bool {
        self.entries.contains_key(hash) || self.old_number(hash).is_some()
    }

    /// How many blocks are in memory.
    #[cfg(test)]
    pub fn kept(&self) -> usize {
        self.entries.len()
    }

    /// Whether new blocks no longer fit on the disk, or under its limit.
    pub fn is_disk_full(&self) -> bool {
        self.store.as_ref().is_some_and(|s| s.is_full())
    }

    /// Makes the files of blocks shorter.
    #[cfg(test)]
    pub fn set_part(&mut self, blocks: u64) {
        if let Some(s) = &mut self.store {
            s.part = blocks;
        }
    }

    /// Whether a search for transactions can skip this height. It may say no for
    /// others that have none.
    pub fn is_bare(&self, number: u64) -> bool {
        self.store.as_ref().is_some_and(|s| s.is_bare(number))
    }

    /// The height of a block that is only on disk.
    fn old_number(&self, hash: &H256) -> Option<u64> {
        self.store.as_ref().and_then(|s| s.number(hash))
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
        let mut from = *from;
        loop {
            let e = match self.entries.get(&from) {
                Some(e) => e,
                // Only blocks of the chain leave the memory.
                None => {
                    let at = self.old_number(&from)?;
                    return if number <= at { self.canonical.get(number as usize).copied() } else { None };
                }
            };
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
            from = e.block.header.parent;
        }
    }

    pub fn env(&self, parent: &Entry, coinbase: Address, timestamp: u64, gas_limit: u64) -> Env {
        let mut hashes = vec![parent.hash];
        let mut next = Some((parent.block.header.parent, parent.block.header.number));
        while let Some((hash, above)) = next.filter(|n| n.1 > 0 && hashes.len() < 256) {
            if self.canonical.get(above as usize - 1) == Some(&hash) {
                let room = 256 - hashes.len();
                hashes.extend(self.canonical[..above as usize].iter().rev().take(room));
                break;
            }
            hashes.push(hash);
            next = self.entries.get(&hash).map(|e| (e.block.header.parent, e.block.header.number));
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
        schedule::is_stake(height, self.config.transition) && !parent.set.is_empty()
    }

    /// How long after `parent` miners may make the next block, in seconds. At a
    /// staked height, validators go first, unless they have been silent.
    pub fn miners_wait(&self, parent: &Entry) -> u64 {
        if self.is_stake_height(parent) { self.config.slot * PATIENCE.saturating_sub(parent.silence) } else { 0 }
    }

    /// Who may stake, or how hard it is to mine, a block after `parent` at a
    /// given time. At a staked height there can be both.
    pub fn turn(&self, parent: &Entry, time: u64, stake: bool) -> Option<Turn> {
        let height = parent.block.header.number + 1;
        let since = time.checked_sub(parent.block.header.timestamp)?;
        if stake {
            if !self.is_stake_height(parent) {
                return None;
            }
            // Round r starts r + 1 slots after the parent.
            let round = (since / self.config.slot).checked_sub(1).filter(|r| *r < MAX_ROUNDS)?;
            let seed = self.ancestor(&parent.hash, height.saturating_sub(LOOKBACK))?;
            let proposer = parent.set.proposer(&seed, height, round)?.clone();
            return Some(Turn::Stake { round, proposer, difficulty: parent.work.shr(round).max(U256::ONE) });
        }
        if since == 0 {
            return None;
        }
        // Waiting for validators says nothing about how fast miners are.
        let mined = since.checked_sub(self.miners_wait(parent))?;
        Some(Turn::Work { difficulty: next_difficulty(parent.work, mined, &self.config) })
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
        if h.tx_root != Block::tx_root(&b.txs) {
            return Err("invalid transaction root");
        }
        // With so much work on top, a block that is old needs no signatures.
        if !trusted && !b.is_whole() && h.timestamp + SIGNATURES_KEPT > now() {
            return Err("signatures are missing");
        }
        if h.is_stake() && !self.is_stake_height(parent) {
            return Err("this height needs proof of work");
        }
        if !h.is_stake() && h.timestamp < p.timestamp + self.miners_wait(parent) {
            return Err("validators go first at this height");
        }
        match self.turn(parent, h.timestamp, h.is_stake()).ok_or("invalid timestamp")? {
            Turn::Work { difficulty } => {
                if !b.seal.is_empty() {
                    return Err("proof of work has no signature");
                }
                if h.difficulty != difficulty {
                    return Err("invalid difficulty");
                }
                if !trusted && !self.ethash.verify(h.number, &h.work_hash(), h.nonce, &h.mix, difficulty) {
                    return Err("invalid proof of work");
                }
            }
            Turn::Stake { round, proposer, difficulty } => {
                if h.nonce != round || h.timestamp != p.timestamp + self.config.slot * (round + 1) {
                    return Err("invalid round");
                }
                if h.difficulty != difficulty {
                    return Err("invalid difficulty");
                }
                if h.proposer() != Some(proposer.index) {
                    return Err("wrong proposer");
                }
                let checked = trusted || b.seal.is_empty();
                if !checked && !stake::verify_seal(b, &proposer, self.config.chain_id) {
                    return Err("invalid proposer signature");
                }
            }
        }
        Ok(())
    }

    /// The contract of the validators after a block.
    fn staking(&self, e: &Entry) -> Option<&Account> {
        self.worlds.get(&e.hash)?.get(&STAKING)
    }

    /// Whether a vote may go in the block after `parent`.
    fn check_vote(&self, v: &Vote, parent: &Entry, finality: &Finality, trusted: bool) -> bool {
        let voter = match finality.voter(v) {
            Some(x) => x,
            None => return false,
        };
        // It may have been slashed since the checkpoint.
        let free = || self.staking(parent).and_then(|s| stake::validator(s, v.validator)).is_some_and(|x| x.slashed == 0);
        finality.accepts(v)
            && free()
            && (trusted || !v.is_whole() || stake::verify_signature(voter, &v.message(self.config.chain_id), &v.signature))
    }

    /// The validator that a block after `parent` can slash for some evidence.
    /// The block may have ended the time in which that was possible.
    fn guilty(&self, e: &Evidence, parent: &Entry, state: &mut State) -> Option<Validator> {
        let v = stake::convict(e, self.staking(parent), self.config.chain_id)?;
        stake::current(state, v.index).filter(|v| v.slashed == 0 && v.risk > 0)
    }

    /// Applies what comes after the transactions, and fills in the header.
    /// `changed` are the validators whose part began or ended with this block.
    fn finish(
        &self,
        mut header: Header,
        payload: &Payload,
        parent: &Entry,
        ran: (State, Vec<Receipt>, Vec<u32>),
        env: &Env,
        trusted: bool,
    ) -> Result<Ran, &'static str> {
        let (mut state, receipts, mut changed) = ran;
        let from_exchange = exchange::burn(&mut state, env);
        let mut finality = parent.finality.clone();
        for v in &payload.votes {
            if !self.check_vote(v, parent, &finality, trusted) {
                return Err("invalid vote");
            }
            let earned = finality.count(v);
            stake::pay_vote(&mut state, v, earned, &header.coinbase);
        }
        let used = receipts.last().map_or(0, |r| r.cumulative_gas);
        let mut burned = header.base_fee.wmul(U256::from_u64(used)).wadd(from_exchange);
        let today = timestake::today(&mut state);
        for e in &payload.evidence {
            let v = self.guilty(e, parent, &mut state).ok_or("invalid evidence")?;
            burned = burned.wadd(stake::slash(&mut state, &v, today));
            changed.push(v.index);
        }
        let set = if changed.is_empty() {
            parent.set.clone()
        } else {
            Arc::new(parent.set.updated(&changed, &mut state))
        };
        let mut reward = timestake::block_reward(&mut state, &self.config, header.number, header.timestamp);
        if header.is_stake() {
            // All validators share it, once they have voted.
            reward = timestake::stakers_part(&mut state, reward, set.units);
            stake::earn(&mut state, reward);
        } else {
            state.credit(&header.coinbase, reward);
        }
        let mut pot = None;
        if header.number == finality.next {
            let (amount, left) = stake::close_epoch(&mut state, finality.latest().epoch + 1);
            burned = burned.wadd(left);
            pot = Some(amount);
        }
        timestake::count_supply(&mut state, reward, burned);
        let world = state.commit();
        header.state_root = world.root();
        header.gas_used = used;
        header.bloom = [0; 256];
        for r in &receipts {
            add_to_bloom(&mut header.bloom, &r.logs);
        }
        let encoded: Vec<Vec<u8>> = receipts.iter().map(|r| r.encode()).collect();
        header.receipt_root = list_root(&encoded);
        Ok(Ran { header, world, receipts, finality, set, reward, burned: from_exchange, pot })
    }

    /// Checks a block and adds it. Returns whether it is the new head.
    /// `trusted` skips the seals, for blocks from the node's own disk.
    pub fn import(&mut self, block: Block, trusted: bool) -> Result<bool, Refused> {
        let hash = block.header.hash();
        if self.knows(&hash) {
            return Err(Refused::Known);
        }
        let parent = match self.entries.get(&block.header.parent) {
            Some(e) => e.clone(),
            None if self.knows(&block.header.parent) => return Err(Refused::Invalid(TOO_OLD)),
            None => return Err(Refused::UnknownParent),
        };
        // An archive would have the state for it, but has to agree with the others.
        if !trusted && parent.block.header.number + KEPT_STATES + 64 < self.head().block.header.number {
            return Err(Refused::Invalid(TOO_OLD));
        }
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
        let world = self.worlds.get(&parent.hash).ok_or(Refused::Invalid(TOO_OLD))?.clone();
        let h = &block.header;
        let env = self.env(&parent, h.coinbase, h.timestamp, h.gas_limit);
        let mut state = State::new(world);
        let changed = timestake::open_day(&mut state, h.timestamp);
        let launch = battle::end_round(&mut state, &env);
        let mut receipts: Vec<Receipt> = Vec::new();
        let mut used = 0;
        for tx in &block.txs {
            check_tx(tx, &self.config, h.gas_limit - used).map_err(Refused::Invalid)?;
            let done = execute(&mut state, &env, tx, Checks::Full).map_err(Refused::Invalid)?;
            used += done.gas_used;
            receipts.push(receipt(tx, done, used));
        }
        let ran = self
            .finish(h.clone(), &block.payload, &parent, (state, receipts, changed), &env, trusted)
            .map_err(Refused::Invalid)?;
        if ran.header != *h {
            return Err(Refused::Invalid(if ran.header.state_root != h.state_root {
                "invalid state root"
            } else {
                "invalid gas used, receipt root or bloom"
            }));
        }
        let mut finality = ran.finality;
        if let Some(pot) = ran.pot {
            finality.close(h.number, hash, ran.set.clone(), pot);
        }
        // What miners make in the validators' place counts next to nothing, so
        // that a fork without validators is no shortcut.
        let filled = !h.is_stake() && self.is_stake_height(&parent);
        let total_difficulty = parent.total_difficulty.wadd(if filled { U256::ONE } else { h.difficulty });
        let place = match &mut self.store {
            Some(s) if self.loading => Some(s.found(encoded.len(), h.timestamp)),
            Some(s) => s.append(&encoded, h.timestamp),
            None => None,
        };
        let entry = Arc::new(Entry {
            place,
            work: if h.is_stake() { parent.work } else { h.difficulty },
            silence: if filled {
                (parent.silence + 1).min(PATIENCE)
            } else {
                parent.silence.saturating_sub(h.is_stake() as u64)
            },
            size: encoded.len(),
            hash,
            total_difficulty,
            finality,
            set: ran.set,
            reward: ran.reward,
            burned: ran.burned,
            launch,
            receipts: ran.receipts,
            block,
        });
        self.entries.insert(hash, entry.clone());
        self.worlds.insert(hash, ran.world);
        if entry.finality.justified.epoch > self.justified.epoch {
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
        let mut fresh = vec![entry.clone()];
        let keep = loop {
            let h = &fresh[fresh.len() - 1].block.header;
            if self.canonical.get(h.number as usize - 1) == Some(&h.parent) {
                break h.number as usize;
            }
            let e = self.entries[&h.parent].clone();
            fresh.push(e);
        };
        let mut returned = Vec::new();
        for hash in self.canonical[keep..].iter().rev().copied().collect::<Vec<H256>>() {
            let old = self.entry(&hash).expect("a block of the chain");
            for tx in &old.block.txs {
                self.tx_index.remove(&tx.hash);
                returned.push(tx.clone());
            }
            self.stakes.remove(&old.receipts);
            // It is on a side chain now, and those stay in memory.
            self.entries.insert(hash, old);
        }
        if self.canonical.len() > keep {
            Arc::make_mut(&mut self.market).cut(keep as u64);
        }
        self.canonical.truncate(keep);
        if let Some(s) = self.store.as_mut().filter(|s| s.next() > keep as u64) {
            s.cut(keep as u64);
        }
        for e in fresh.iter().rev() {
            self.canonical.push(e.hash);
            let h = &e.block.header;
            self.stakes.add(&e.receipts, h.timestamp);
            if !e.receipts.is_empty() || !e.burned.is_zero() || e.launch.is_some() {
                Arc::make_mut(&mut self.market).add(e.launch.as_ref(), &e.receipts, e.burned, h.number, h.timestamp);
            }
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
        if entry.finality.finalized.epoch > self.finalized.epoch {
            self.finalized = entry.finality.finalized;
        }
        let world = self.worlds[&entry.hash].clone();
        let time = entry.block.header.timestamp;
        self.pool.retain(|tx| {
            let account = world.get(&tx.sender).cloned().unwrap_or_else(Account::empty);
            crate::evm::frames::check_sender(tx, &account, time).is_ok()
        });
        self.votes.retain(|_, v| entry.finality.accepts(v));
        let floor = self.finalized.epoch;
        for list in self.seen_votes.values_mut() {
            list.retain(|v| v.target.epoch + 8 > floor);
        }
        self.seen_votes.retain(|_, list| !list.is_empty());
        self.seen_headers.retain(|(_, number, _), _| *number + 1024 > height);
        let chain_id = self.config.chain_id;
        self.evidence.retain(|e| stake::convict(e, world.get(&STAKING), chain_id).is_some());
        if !self.archive && height > KEPT_STATES && height % 64 == 0 {
            let entries = &self.entries;
            self.worlds.retain(|h, _| entries.get(h).is_some_and(|e| e.block.header.number + KEPT_STATES > height));
        }
        // What is too old for new blocks to build on leaves the memory.
        if let Some(store) = &mut self.store {
            while store.next() + KEPT_BLOCKS <= height {
                let hash = self.canonical[store.next() as usize];
                if !self.entries.get(&hash).is_some_and(|e| store.put(e)) {
                    break;
                }
                self.entries.remove(&hash);
            }
            if !self.archive && height % 64 == 0 {
                let next = self.canonical.get(store.next() as usize).and_then(|h| self.entries.get(h));
                let (before, next) = (now().saturating_sub(SIGNATURES_KEPT + SPARE_DAY), next.and_then(|e| e.place));
                // A few at a time, as nothing else happens meanwhile.
                for _ in 0..4 {
                    if !store.settle(before, next) {
                        break;
                    }
                }
            }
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
        crate::evm::frames::check_public(&tx)?;
        crate::evm::frames::check_sender(&tx, &account, head.block.header.timestamp)?;
        let tx = Arc::new(tx);
        self.pool.add(tx.clone())?;
        Ok(tx)
    }

    /// Notes a proof-of-stake header, and keeps evidence if its proposer has
    /// signed another one for the same turn.
    fn watch_header(&mut self, block: &Block) {
        let h = &block.header;
        if !h.is_stake() || block.seal.is_empty() {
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
            && stake::convict(&e, self.head_world().get(&STAKING), self.config.chain_id).is_some()
        {
            self.evidence.push(e);
        }
    }

    /// Checks a vote and keeps it for the next blocks. Returns whether it was
    /// new, in which case it is worth passing on.
    pub fn add_vote(&mut self, vote: Vote) -> bool {
        let head = self.head();
        let key = (vote.target.epoch, vote.validator);
        if self.votes.get(&key) == Some(&vote) {
            return false;
        }
        // A vote can come before the block that lets it count. When it comes
        // again, there is no need to check the signature again.
        if !self.seen_votes.get(&vote.validator).is_some_and(|list| list.contains(&vote)) {
            let voter = match head.finality.voter(&vote).or_else(|| head.set.get(vote.validator)) {
                Some(v) => v,
                None => return false,
            };
            let far = vote.target.epoch > head.finality.latest().epoch + 2;
            if far || !stake::verify_signature(voter, &vote.message(self.config.chain_id), &vote.signature) {
                return false;
            }
            let earlier = self.seen_votes.entry(vote.validator).or_default();
            let rivals: Vec<Vote> = earlier.iter().filter(|other| stake::conflict(other, &vote)).cloned().collect();
            if earlier.len() < 64 {
                earlier.push(vote.clone());
            }
            for other in rivals {
                self.note_evidence(Evidence::Votes(Box::new(other), Box::new(vote.clone())));
            }
        }
        let room = self.votes.len() < 1024 + 2 * head.set.len() && !self.votes.contains_key(&key);
        let useful = room && head.finality.accepts(&vote);
        if useful {
            self.votes.insert(key, vote);
        }
        useful
    }

    pub fn pending_votes(&self) -> Vec<Vote> {
        self.votes.values().cloned().collect()
    }

    pub fn evidence_count(&self) -> usize {
        self.evidence.len()
    }

    /// The vote that a validator should sign now. A few blocks on top of the
    /// checkpoint make it unlikely that a fork replaces it.
    pub fn ballot(&self, validator: u32) -> Option<Vote> {
        let head = self.head();
        head.finality.ballot(validator, head.block.header.number, VOTE_DEPTH)
    }

    /// Makes a block after the head, without its seal, from the pool: a staked
    /// one, or one to be mined. None if it isn't the time for that.
    pub fn build(&self, coinbase: Address, time: u64, extra: &[u8], stake: bool) -> Option<Block> {
        let parent = self.head();
        let p = &parent.block.header;
        let turn = self.turn(&parent, time, stake)?;
        let (kind, timestamp, difficulty, mix, nonce) = match turn {
            Turn::Work { difficulty } => (KIND_WORK, time, difficulty, [0; 32], 0),
            Turn::Stake { round, proposer, difficulty } => {
                let timestamp = p.timestamp + self.config.slot * (round + 1);
                (KIND_STAKE, timestamp, difficulty, U256::from_u64(proposer.index as u64).to_be(), round)
            }
        };
        let env = self.env(&parent, coinbase, timestamp, p.gas_limit);
        let mut state = State::new(self.worlds.get(&parent.hash)?.clone());
        let changed = timestake::open_day(&mut state, timestamp);
        battle::end_round(&mut state, &env);
        let (txs, receipts) = self.pick(&mut state, &env);

        let mut finality = parent.finality.clone();
        let mut payload = Payload::default();
        // The latest checkpoint matters most.
        for v in self.votes.values().rev() {
            if payload.votes.len() < MAX_VOTES && self.check_vote(v, &parent, &finality, true) {
                finality.count(v);
                payload.votes.push(v.clone());
            }
        }
        let mut guilty = Vec::new();
        for e in &self.evidence {
            if let Some(v) = self.guilty(e, &parent, &mut state) {
                if payload.evidence.len() < MAX_EVIDENCE && !guilty.contains(&v.index) {
                    guilty.push(v.index);
                    payload.evidence.push(e.clone());
                }
            }
        }
        let mut full_extra = vec![kind];
        full_extra.extend_from_slice(&extra[..extra.len().min(31)]);
        let header = Header {
            parent: parent.hash,
            coinbase,
            state_root: [0; 32],
            tx_root: Block::tx_root(&txs),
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
        let ran = self.finish(header, &payload, &parent, (state, receipts, changed), &env, true).ok()?;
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
            let known = self.entries.get(h).map(|e| e.block.header.number).or_else(|| self.old_number(h));
            if let Some(n) = known.filter(|n| self.canonical.get(*n as usize) == Some(h)) {
                from = n;
                break;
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
        None => return Err("the transaction names no chain"),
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
