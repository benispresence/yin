//! What a running node does by itself: mining, proposing and voting.

use crate::block::{Block, Vote};
use crate::chain::{now, Chain, Refused};
use crate::ethash::Full;
use crate::evm::THREAD_STACK;
use crate::images::{self, Images};
use crate::ipfs::{self, Ipfs};
use crate::router::Door;
use crate::keys::Signer;
use crate::p2p::{self, Known, Peer};
use crate::rpc::Filter;
use crate::stake::Set;
use crate::state::Address;
use crate::trie::H256;
use crate::tx::Tx;
use crate::{ethash, term};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How the program ends when its files have reached the limit of `--disk`. A
/// service that starts it again would only reach it again.
const DISK_FULL: i32 = 3;

pub struct Job {
    pub block: Block,
    pub work_hash: H256,
}

/// A key of this node's owner.
pub struct Owned {
    pub signer: Signer,
    /// What the owner calls it: the name of its file.
    pub name: String,
    /// Whether programs on this computer may spend from its account with
    /// eth_sendTransaction. The control pages can always.
    pub open: bool,
}

/// A validator that this node runs.
pub struct Running {
    pub signer: Signer,
    pub name: String,
    latest: Option<Vote>,
    /// The validators among which this one was last looked for, and its index.
    found: (Arc<Set>, Option<u32>),
}

impl Running {
    pub fn new(name: &str, signer: Signer) -> Running {
        Running { signer, name: String::from(name), latest: None, found: (Arc::new(Set::default()), None) }
    }
}

/// How this node was started, for its owner to see.
#[derive(Clone, Default)]
pub struct Setup {
    /// Where blocks and keys are. None keeps everything in memory.
    pub dir: Option<String>,
    pub rpc: String,
    pub p2p: String,
    /// The secret part of the control pages' address. None turns them off.
    pub control: Option<String>,
}

/// Locks are taken in this order: validators, accounts, chain, and then the
/// others, one at a time.
pub struct Node {
    pub chain: Mutex<Chain>,
    pub peers: Mutex<Vec<Arc<Peer>>>,
    pub peer_id: AtomicU64,
    /// Addresses of other nodes, to dial.
    pub addresses: Mutex<HashMap<String, Known>>,
    /// How many connections there can be, and how many others opened.
    pub max_peers: AtomicU64,
    pub callers: AtomicU64,
    /// The owner knows that others have another chain.
    pub is_astray: AtomicBool,
    /// Those that the owner named.
    pub named: Mutex<Vec<String>>,
    /// Where the rewards of mined blocks go. None stops mining.
    pub coinbase: Mutex<Option<Address>>,
    pub id: u64,
    pub p2p_port: u16,
    pub jobs: Mutex<Vec<Arc<Job>>>,
    job_id: AtomicU64,
    pub hashes: AtomicU64,
    pub hash_rate: AtomicU64,
    /// Its files have a limit. If they reach it, the node stops.
    pub stop_when_full: AtomicBool,
    /// How many threads should mine, and how many there are.
    pub threads: AtomicU64,
    miners: Mutex<u64>,
    /// Whether to mine with the full dataset.
    pub dag: AtomicBool,
    full: Mutex<Option<Arc<Full>>>,
    pub filters: Mutex<BTreeMap<u64, Filter>>,
    pub images: Mutex<Images>,
    pub ipfs: Mutex<Ipfs>,
    /// Whether the router lets others in.
    pub door: Mutex<Door>,
    pub quiet: bool,
    pub accounts: Mutex<Vec<Owned>>,
    pub validators: Mutex<Vec<Running>>,
    /// Where the rewards of proposed blocks go.
    pub fees: Mutex<Address>,
    pub setup: Setup,
    /// What the owner should know, latest last.
    pub notes: Mutex<VecDeque<(u64, String)>>,
}

/// Starts a thread whose stack is large enough to execute transactions.
pub fn spawn(work: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().stack_size(THREAD_STACK).spawn(work).is_ok()
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

impl Node {
    pub fn new(chain: Chain, id: u64, p2p_port: u16, quiet: bool, setup: Setup) -> Node {
        Node {
            chain: Mutex::new(chain),
            peers: Mutex::new(Vec::new()),
            peer_id: AtomicU64::new(1),
            addresses: Mutex::new(HashMap::new()),
            max_peers: AtomicU64::new(p2p::MAX_PEERS),
            callers: AtomicU64::new(0),
            is_astray: AtomicBool::new(false),
            named: Mutex::new(Vec::new()),
            coinbase: Mutex::new(None),
            id,
            p2p_port,
            jobs: Mutex::new(Vec::new()),
            job_id: AtomicU64::new(0),
            hashes: AtomicU64::new(0),
            hash_rate: AtomicU64::new(0),
            stop_when_full: AtomicBool::new(false),
            threads: AtomicU64::new(0),
            miners: Mutex::new(0),
            dag: AtomicBool::new(false),
            full: Mutex::new(None),
            filters: Mutex::new(BTreeMap::new()),
            door: Mutex::new(Door::Unknown),
            ipfs: Mutex::new(Ipfs::new(&ipfs::seed(&setup.dir))),
            images: Mutex::new(Images::new(setup.dir.as_ref().map(|d| format!("{}/images", d)), images::ROOM)),
            quiet,
            accounts: Mutex::new(Vec::new()),
            validators: Mutex::new(Vec::new()),
            fees: Mutex::new([0; 20]),
            setup,
            notes: Mutex::new(VecDeque::new()),
        }
    }

    /// Connects to a node that the owner named, as IP:PORT or NAME:PORT. False if
    /// it isn't an address.
    pub fn name_peer(&self, address: &str) -> bool {
        let named = address.rsplit_once(':').is_some_and(|(host, port)| {
            let letters = host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
            !host.is_empty() && letters && port.parse::<u16>().is_ok_and(|p| p != 0)
        });
        if !named && address.parse::<std::net::SocketAddr>().is_err() {
            return false;
        }
        let at = address.to_ascii_lowercase();
        self.addresses.lock().unwrap().entry(at.clone()).or_default().kept = true;
        let mut named = self.named.lock().unwrap();
        if !named.contains(&at) {
            named.push(at);
        }
        true
    }

    /// Meets others through an address that is built in.
    pub fn add_seed(&self, address: &str) {
        let seed = Known { kept: true, seed: true, ..Known::default() };
        self.addresses.lock().unwrap().insert(String::from(address), seed);
    }

    /// Whether there should be other nodes: not on a practice network, unless the
    /// owner named some.
    pub fn expects_others(&self) -> bool {
        self.addresses.lock().unwrap().values().any(|k| k.kept)
    }

    /// Keeps the addresses that answered for the next start.
    pub fn save_addresses(&self, open: &[String]) {
        if let Some(d) = &self.setup.dir {
            if let Err(e) = std::fs::write(format!("{}/peers", d), open.join("\n")) {
                term::note(&format!("can't save the addresses of other nodes: {}", e));
            }
        }
    }

    /// Goes on with the addresses of the last time.
    pub fn load_addresses(&self) {
        let list = self.setup.dir.as_ref().and_then(|d| std::fs::read_to_string(format!("{}/peers", d)).ok());
        for a in list.iter().flat_map(|l| l.lines()).filter(|a| a.parse::<std::net::SocketAddr>().is_ok()).take(1000) {
            self.addresses.lock().unwrap().entry(String::from(a)).or_default().open = true;
        }
    }

    /// Tells the owner something, on the terminal and on the control pages.
    pub fn note(&self, what: String) {
        term::note(&what);
        let mut notes = self.notes.lock().unwrap();
        if notes.len() >= 50 {
            notes.pop_front();
        }
        notes.push_back((now(), what));
    }

    /// Adds a block and passes it on if it is new and valid.
    pub fn add_block(&self, block: Block, from: Option<u64>) -> Result<bool, Refused> {
        let (hash, number, stake) = (block.header.hash(), block.header.number, block.header.is_stake());
        let count = block.txs.len();
        let message = p2p::new_block(&block);
        let mut chain = self.chain.lock().unwrap();
        let before = chain.finalized.number;
        let is_head = chain.import(block, false)?;
        let after = chain.finalized.number;
        drop(chain);
        self.broadcast(&message, from);
        if !self.quiet {
            let last = if after > before { Some(after) } else { None };
            term::block(&term::Line { number, stake, hash, txs: count, side: !is_head, last });
        }
        Ok(is_head)
    }

    pub fn add_tx(&self, tx: Tx, from: Option<u64>) -> Result<H256, &'static str> {
        let tx = self.chain.lock().unwrap().submit(tx)?;
        self.broadcast(&p2p::transactions(&[tx.clone()]), from);
        Ok(tx.hash)
    }

    pub fn broadcast(&self, message: &[u8], except: Option<u64>) {
        let peers = self.peers.lock().unwrap().clone();
        for p in peers {
            if Some(p.id) != except {
                p.send(message.to_vec());
            }
        }
    }

    /// Finishes a mined block. Returns whether the seal was right.
    pub fn submit_work(&self, work_hash: &H256, nonce: u64, mix: H256) -> bool {
        let job = self.jobs.lock().unwrap().iter().find(|j| j.work_hash == *work_hash).cloned();
        match job {
            None => false,
            Some(job) => {
                let mut block = job.block.clone();
                block.header.nonce = nonce;
                block.header.mix = mix;
                self.add_block(block, None).is_ok()
            }
        }
    }
}

/// Keeps a block ready to be mined, for the threads below and for eth_getWork.
pub fn prepare_work(node: Arc<Node>, extra: Vec<u8>) {
    let mut last = (([0u8; 32], 0usize), 0u64);
    let mut paid = None;
    loop {
        let time = now();
        let coinbase = *node.coinbase.lock().unwrap();
        if coinbase != paid {
            // Someone else gets the reward from here on.
            last = (([0; 32], 0), 0);
            paid = coinbase;
            node.jobs.lock().unwrap().clear();
            node.job_id.fetch_add(1, Ordering::SeqCst);
        }
        let coinbase = match coinbase {
            Some(a) => a,
            None => {
                pause(200);
                continue;
            }
        };
        let chain = node.chain.lock().unwrap();
        let head = chain.head();
        let state = (head.hash, chain.pool.len());
        if state == last.0 && time < last.1 + 2 {
            drop(chain);
            pause(20);
            continue;
        }
        let built = chain.build(coinbase, time, &extra, false);
        drop(chain);
        match built {
            Some(block) => {
                last = (state, time);
                let work_hash = block.header.work_hash();
                let id = node.job_id.load(Ordering::SeqCst) + 1;
                let mut jobs = node.jobs.lock().unwrap();
                jobs.retain(|j| j.block.header.parent == block.header.parent);
                if jobs.len() >= 16 {
                    jobs.remove(0);
                }
                jobs.push(Arc::new(Job { block, work_hash }));
                node.job_id.store(id, Ordering::SeqCst);
            }
            None => {
                node.jobs.lock().unwrap().clear();
                node.job_id.fetch_add(1, Ordering::SeqCst);
                pause(50);
            }
        }
    }
}

/// Makes the full dataset of the current epoch, which speeds up mining.
pub fn keep_dataset(node: Arc<Node>) {
    loop {
        let threads = node.threads.load(Ordering::SeqCst) as usize;
        if !node.dag.load(Ordering::SeqCst) || threads == 0 {
            *node.full.lock().unwrap() = None;
            pause(1000);
            continue;
        }
        let (light, epoch) = {
            let chain = node.chain.lock().unwrap();
            let height = chain.head().block.header.number + 1;
            let ethash = chain.ethash.clone();
            drop(chain);
            let light = ethash.light(height);
            let epoch = light.epoch;
            (light, epoch)
        };
        let ready = node.full.lock().unwrap().as_ref().is_some_and(|f| f.epoch == epoch);
        if !ready {
            *node.full.lock().unwrap() = None;
            node.note(format!("making the mining dataset of epoch {}", epoch));
            let full = Arc::new(Full::new(light, threads));
            node.note(String::from("the mining dataset is ready"));
            *node.full.lock().unwrap() = Some(full);
        }
        pause(2000);
    }
}

/// Mines with this many threads from now on.
pub fn set_threads(node: &Arc<Node>, count: u64) {
    let mut running = node.miners.lock().unwrap();
    node.threads.store(count, Ordering::SeqCst);
    while *running < count {
        let (n, thread) = (node.clone(), *running);
        if !spawn(move || mine(n, thread)) {
            break;
        }
        *running += 1;
    }
}

fn mine(node: Arc<Node>, thread: u64) {
    let ethash = node.chain.lock().unwrap().ethash.clone();
    let mut nonce = node.id.rotate_left(17) ^ (thread << 56);
    loop {
        if node.threads.load(Ordering::SeqCst) <= thread {
            // The last thread leaves first, so that no two have one number.
            let mut running = node.miners.lock().unwrap();
            if node.threads.load(Ordering::SeqCst) <= thread && *running == thread + 1 {
                *running -= 1;
                return;
            }
            drop(running);
            pause(20);
            continue;
        }
        let id = node.job_id.load(Ordering::SeqCst);
        let job = node.jobs.lock().unwrap().last().cloned();
        let job = match job {
            Some(j) => j,
            None => {
                pause(20);
                continue;
            }
        };
        let h = &job.block.header;
        let bound = ethash::boundary(h.difficulty).to_be();
        let light = ethash.light(h.number);
        let full = node.full.lock().unwrap().clone().filter(|f| f.epoch == light.epoch);
        while node.job_id.load(Ordering::SeqCst) == id && node.threads.load(Ordering::SeqCst) > thread {
            let mut found = None;
            for _ in 0..64 {
                nonce = nonce.wrapping_add(1);
                let (mix, result) = match &full {
                    Some(f) => f.hash(&job.work_hash, nonce),
                    None => light.hash(&job.work_hash, nonce),
                };
                if result <= bound {
                    found = Some(mix);
                    break;
                }
            }
            node.hashes.fetch_add(64, Ordering::Relaxed);
            if let Some(mix) = found {
                node.submit_work(&job.work_hash, nonce, mix);
                break;
            }
        }
        // Wait until the solved or outdated job is replaced.
        let mut waited = 0;
        while node.job_id.load(Ordering::SeqCst) == id && waited < 3000 {
            pause(5);
            waited += 5;
        }
    }
}

/// Measures how fast it mines, and stops the node if its files reach their limit.
pub fn measure(node: Arc<Node>) {
    loop {
        let before = node.hashes.load(Ordering::Relaxed);
        pause(10_000);
        let after = node.hashes.load(Ordering::Relaxed);
        node.hash_rate.store(after.saturating_sub(before) / 10, Ordering::Relaxed);
        if node.stop_when_full.load(Ordering::Relaxed) && node.chain.lock().unwrap().is_disk_full() {
            crate::term::note("the blocks have reached the limit of --disk, so this node stops");
            std::process::exit(DISK_FULL);
        }
    }
}

/// Proposes and votes with the node's validator keys.
pub fn validate(node: Arc<Node>, extra: Vec<u8>) {
    let mut repeat_at = 0;
    loop {
        let time = now();
        let repeat = time >= repeat_at;
        let coinbase = *node.fees.lock().unwrap();
        for Running { signer, latest, found, .. } in node.validators.lock().unwrap().iter_mut() {
            let chain = node.chain.lock().unwrap();
            let chain_id = chain.config.chain_id;
            let head = chain.head();
            let height = head.block.header.number + 1;
            if !Arc::ptr_eq(&found.0, &head.set) {
                *found = (head.set.clone(), signer.index(&head.set));
            }
            let index = match found.1 {
                Some(x) => x,
                None => continue,
            };
            let mut proposal = None;
            if let Some(crate::chain::Turn::Stake { round, proposer, .. }) = chain.turn(&head, time, true) {
                if proposer.index == index {
                    proposal = chain.build(coinbase, time, &extra, true).map(|b| (round, chain.seal_message(&b), b));
                }
            }
            let ballot = chain.ballot(index);
            let again = latest.clone().filter(|v| repeat && head.finality.accepts(v));
            drop(chain);

            if let Some((round, message, mut block)) = proposal {
                match signer.sign_proposal(height, round, &message) {
                    Some(Ok(seal)) => {
                        block.seal = seal;
                        if let Err(e) = node.add_block(block, None) {
                            node.note(format!("the proposed block was refused: {:?}", e));
                        }
                    }
                    Some(Err(e)) => node.note(format!("can't propose: {}", e)),
                    None => {}
                }
            }
            match ballot.and_then(|b| signer.sign_vote(b, chain_id)) {
                Some(Ok(vote)) => {
                    *latest = Some(vote.clone());
                    node.chain.lock().unwrap().add_vote(vote.clone());
                    node.broadcast(&p2p::votes(&[vote]), None);
                }
                Some(Err(e)) => node.note(format!("can't vote: {}", e)),
                None => {}
            }
            if let Some(vote) = again {
                node.chain.lock().unwrap().add_vote(vote.clone());
                node.broadcast(&p2p::votes(&[vote]), None);
            }
        }
        if repeat {
            repeat_at = time + 15;
        }
        pause(100);
    }
}
