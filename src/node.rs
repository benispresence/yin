//! What a running node does by itself: mining, proposing and voting.

use crate::block::Block;
use crate::chain::{now, Chain, Refused};
use crate::ethash::Full;
use crate::evm::THREAD_STACK;
use crate::keys::Signer;
use crate::p2p::{self, Peer};
use crate::rpc::Filter;
use crate::state::Address;
use crate::trie::H256;
use crate::tx::Tx;
use crate::{ethash, hex};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Job {
    pub block: Block,
    pub work_hash: H256,
}

pub struct Node {
    pub chain: Mutex<Chain>,
    pub peers: Mutex<Vec<Arc<Peer>>>,
    pub peer_id: AtomicU64,
    /// Addresses of other nodes, to dial.
    pub addresses: Mutex<HashSet<String>>,
    pub coinbase: Option<Address>,
    pub id: u64,
    pub p2p_port: u16,
    pub jobs: Mutex<Vec<Arc<Job>>>,
    job_id: AtomicU64,
    pub hashes: AtomicU64,
    pub hash_rate: AtomicU64,
    full: Mutex<Option<Arc<Full>>>,
    pub filters: Mutex<BTreeMap<u64, Filter>>,
    pub quiet: bool,
    /// Keys whose accounts eth_sendTransaction may spend from.
    pub accounts: Mutex<Vec<Signer>>,
}

/// Starts a thread whose stack is large enough to execute transactions.
pub fn spawn(work: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().stack_size(THREAD_STACK).spawn(work).is_ok()
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

impl Node {
    pub fn new(
        chain: Chain,
        coinbase: Option<Address>,
        id: u64,
        p2p_port: u16,
        quiet: bool,
        accounts: Vec<Signer>,
    ) -> Node {
        Node {
            chain: Mutex::new(chain),
            peers: Mutex::new(Vec::new()),
            peer_id: AtomicU64::new(1),
            addresses: Mutex::new(HashSet::new()),
            coinbase,
            id,
            p2p_port,
            jobs: Mutex::new(Vec::new()),
            job_id: AtomicU64::new(0),
            hashes: AtomicU64::new(0),
            hash_rate: AtomicU64::new(0),
            full: Mutex::new(None),
            filters: Mutex::new(BTreeMap::new()),
            quiet,
            accounts: Mutex::new(accounts),
        }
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
            let kind = if stake { "stake" } else { "work " };
            let note = if is_head { "" } else { " (side)" };
            println!("block {} {} {} {} txs{}", number, kind, hex::encode0x(&hash[..8]), count, note);
            if after > before {
                println!("final {}", after);
            }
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
    let coinbase = match node.coinbase {
        Some(a) => a,
        None => return,
    };
    let mut last = (([0u8; 32], 0usize), 0u64);
    loop {
        let time = now();
        let chain = node.chain.lock().unwrap();
        let head = chain.head();
        let state = (head.hash, chain.pool.len());
        if state == last.0 && time < last.1 + 2 {
            drop(chain);
            pause(20);
            continue;
        }
        let built = if chain.is_stake_height(&head) && time < head.block.header.timestamp + chain.config.slot * 65 {
            None
        } else {
            chain.build(coinbase, time, &extra)
        };
        drop(chain);
        match built {
            Some(block) if !block.header.is_stake() => {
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
            _ => {
                node.jobs.lock().unwrap().clear();
                node.job_id.fetch_add(1, Ordering::SeqCst);
                pause(50);
            }
        }
    }
}

/// Makes the full dataset of the current epoch, which speeds up mining.
pub fn keep_dataset(node: Arc<Node>, threads: usize) {
    loop {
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
            println!("making the mining dataset of epoch {}", epoch);
            let full = Arc::new(Full::new(light, threads));
            println!("the mining dataset is ready");
            *node.full.lock().unwrap() = Some(full);
        }
        pause(2000);
    }
}

pub fn mine(node: Arc<Node>, thread: u64) {
    let ethash = node.chain.lock().unwrap().ethash.clone();
    let mut nonce = node.id.rotate_left(17) ^ (thread << 56);
    loop {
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
        while node.job_id.load(Ordering::SeqCst) == id {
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

pub fn measure(node: Arc<Node>) {
    loop {
        let before = node.hashes.load(Ordering::Relaxed);
        pause(10_000);
        let after = node.hashes.load(Ordering::Relaxed);
        node.hash_rate.store(after.saturating_sub(before) / 10, Ordering::Relaxed);
    }
}

/// Proposes and votes with the given keys.
pub fn validate(node: Arc<Node>, mut signers: Vec<Signer>, coinbase: Address, extra: Vec<u8>) {
    let mut latest: Vec<Option<crate::block::Vote>> = signers.iter().map(|_| None).collect();
    let mut repeat_at = 0;
    loop {
        let time = now();
        let repeat = time >= repeat_at;
        for (i, signer) in signers.iter_mut().enumerate() {
            let chain = node.chain.lock().unwrap();
            let chain_id = chain.config.chain_id;
            let head = chain.head();
            let height = head.block.header.number + 1;
            let index = match signer.index(&head.validators, height) {
                Some(x) => x,
                None => continue,
            };
            let mut proposal = None;
            if let Some(crate::chain::Turn::Stake { round, proposer, .. }) = chain.turn(&head, time) {
                if proposer.index == index {
                    proposal = chain.build(coinbase, time, &extra).map(|b| (round, chain.seal_message(&b), b));
                }
            }
            let ballot = chain.ballot(index);
            let again = latest[i].clone().filter(|v| repeat && head.finality.accepts(v));
            drop(chain);

            if let Some((round, message, mut block)) = proposal {
                match signer.sign_proposal(height, round, &message) {
                    Some(Ok(seal)) => {
                        block.seal = seal;
                        if let Err(e) = node.add_block(block, None) {
                            println!("the proposed block was refused: {:?}", e);
                        }
                    }
                    Some(Err(e)) => println!("can't propose: {}", e),
                    None => {}
                }
            }
            match ballot.and_then(|b| signer.sign_vote(b, chain_id)) {
                Some(Ok(vote)) => {
                    latest[i] = Some(vote.clone());
                    node.chain.lock().unwrap().add_vote(vote.clone());
                    node.broadcast(&p2p::votes(&[vote]), None);
                }
                Some(Err(e)) => println!("can't vote: {}", e),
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
