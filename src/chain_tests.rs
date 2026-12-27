//! Tests of the consensus and of transactions.

use crate::block::{Block, Checkpoint, Evidence, Vote};
use crate::chain::{Chain, Entry, Refused, Turn};
use crate::config::{dev_account_seed, dev_seed, Config, COIN, YEAR};
use crate::crypto::keccak::keccak256;
use crate::crypto::leansphincs::{PrivateKey, Profile, SIGNATURE_SIZE};
use crate::evm::frames::{check_public, check_sender};
use crate::evm::interpreter::create_address;
use crate::evm::transaction::{execute, Checks, Executed};
use crate::evm::{Env, EXPIRY_VERIFIER, LEANSPHINCS_VERIFIER};
use crate::keys::{sign_tx, Signer};
use crate::rlp;
use crate::stake::{self, Finality, Set, Validator, STAKING};
use crate::state::{Account, Address, State, World};
use crate::timestake::{self, Totals, TIME};
use crate::tx::{Frame, Tx, FRAME_TYPE, MODE_PROOF, MODE_SENDER, MODE_VERIFY};
use crate::u256::U256;
use crate::{ethash, hex, rules, schedule, shares, wallet};
use std::sync::Arc;

pub fn big(v: u64) -> U256 {
    U256::from_u64(v)
}

/// Runs a test with the stack that the node's threads have.
pub fn deep(test: fn()) {
    let t = std::thread::Builder::new().stack_size(crate::evm::THREAD_STACK).spawn(test).unwrap();
    assert!(t.join().is_ok());
}

#[test]
fn schedule_reaches_one_half() {
    let t = YEAR;
    assert_eq!(schedule::stake_share_ppm(0, t), 0);
    assert_eq!(schedule::stake_share_ppm(t / 2, t), 250_000);
    assert_eq!(schedule::stake_share_ppm(t, t), 500_000);
    // One quarter of the first year's blocks, on average, and every second
    // block after it.
    assert_eq!(schedule::stake_blocks(t, t), (t + 1) / 4);
    let mut seen = 0;
    for n in 1..=t {
        seen += schedule::is_stake(n, t) as u64;
        // The running count is the sum of the shares, rounded down.
        assert_eq!(seen, ((n as u128 * (n as u128 + 1)) / (4 * t as u128)) as u64);
    }
    for n in t + 1..t + 10_000 {
        assert_ne!(schedule::is_stake(n, t), schedule::is_stake(n + 1, t));
    }
}

/// Ethereum's block 1, mined in 2015.
#[test]
fn ethash_accepts_ethereums_first_block() {
    let h = |s: &str| hex::hash(s).unwrap();
    let mut p = Vec::new();
    rlp::put_bytes(&mut p, &h("d4e56740f876aef8c010b86a40d5f56745a118d0906a34e69aec8c0db1cb8fa3"));
    rlp::put_bytes(&mut p, &crate::block::NO_UNCLES);
    rlp::put_bytes(&mut p, &hex::address("05a56e2d52c817161883f50c441c3228cfe54d9f").unwrap());
    rlp::put_bytes(&mut p, &h("d67e4d450343046425ae4271474353857ab860dbc0a1dde64b41b5cd3a532bf3"));
    rlp::put_bytes(&mut p, &crate::trie::EMPTY_ROOT);
    rlp::put_bytes(&mut p, &crate::trie::EMPTY_ROOT);
    rlp::put_bytes(&mut p, &[0; 256]);
    for v in [0x3ff800000u64, 1, 0x1388, 0, 0x55ba4224] {
        rlp::put_u64(&mut p, v);
    }
    rlp::put_bytes(&mut p, &hex::decode("476574682f76312e302e302f6c696e75782f676f312e342e32").unwrap());
    let work_hash = crate::crypto::keccak::keccak256(&rlp::list(&p));
    let mix = h("969b900de27b6ac6a67742365dd65f55a0526c41fd18e1b16f1a1215c2e66f59");
    let nonce = 0x539bd4979fef1ec4;
    rlp::put_bytes(&mut p, &mix);
    rlp::put_bytes(&mut p, &u64::to_be_bytes(nonce));
    let hash = crate::crypto::keccak::keccak256(&rlp::list(&p));
    assert_eq!(hash, h("88e96d4537bea4d9c05d12549907b32561d3bf31f45aae734cdc119f13406cb6"));

    let e = ethash::Ethash::new();
    assert!(e.verify(1, &work_hash, nonce, &mix, big(0x3ff800000)));
    assert!(!e.verify(1, &work_hash, nonce + 1, &mix, big(1)));
    assert!(!e.verify(1, &work_hash, nonce, &work_hash, big(1)));
    assert_eq!(ethash::boundary(big(1 << 32)), U256::ONE.shl(224));
}

/// A chain with four validators whose clock the test moves.
pub struct Net {
    pub chain: Chain,
    pub signers: Vec<Signer>,
}

impl Net {
    pub fn new(transition: u64) -> Net {
        let chain = Chain::new(Config::dev(transition, 12, 4), true);
        let signers = (0..4).map(|i| Signer::from_seed(dev_seed(i), Profile::Standard)).collect();
        Net { chain, signers }
    }

    /// Whether the next block should be staked.
    pub fn staked_next(&self) -> bool {
        self.chain.is_stake_height(&self.chain.head())
    }

    /// Mines the next block. The proof of work is left out: such blocks go in as
    /// trusted.
    pub fn mine(&mut self, coinbase: u8, after: u64) -> Option<Block> {
        let time = self.chain.head().block.header.timestamp + after;
        self.chain.build([coinbase; 20], time, b"test", false)
    }

    /// Makes the next block, sealed if it is proof of stake.
    pub fn make(&mut self, coinbase: u8, after: u64) -> Block {
        let time = self.chain.head().block.header.timestamp + after;
        let mut block = self.chain.build([coinbase; 20], time, b"test", self.staked_next()).unwrap();
        if block.header.is_stake() {
            let message = self.chain.seal_message(&block);
            let at = block.header.proposer().unwrap() as usize;
            let (height, round) = (block.header.number, block.header.nonce);
            block.seal = self.signers[at].sign_proposal(height, round, &message).unwrap().unwrap();
        }
        block
    }

    pub fn add(&mut self, block: Block) -> Result<bool, Refused> {
        let trusted = !block.header.is_stake();
        let done = self.chain.import(block, trusted);
        // No block makes or loses a coin that the chain doesn't count.
        let mut coins = U256::ZERO;
        self.chain.head_world().accounts.each(|a| coins = coins.wadd(a.balance));
        let n = self.chain.head().block.header.number;
        assert_eq!(self.time().supply, coins, "at block {}", n);
        // Nor makes the chain more than 99 millionths a day, but for its launch.
        let t = self.chain.config.transition;
        let launch = (1..=n.min(t)).fold(0, |sum, h| sum + rules::launch(h, t, self.chain.config.launch));
        let first = Totals::read(self.chain.config.genesis_world().get(&TIME)).unwrap().supply;
        let made = coins.wsub(first).to_u128().filter(|m| *m < 1 << 100).unwrap_or(0).saturating_sub(launch);
        let all = first.to_u128().unwrap() as f64 + launch as f64;
        assert!(made as f64 <= all * (1.000_099f64.powi(self.time().today as i32) - 1.0), "at block {}", n);
        done
    }

    pub fn time(&self) -> Totals {
        Totals::read(self.chain.head_world().get(&TIME)).unwrap()
    }

    pub fn vote(&mut self) {
        for i in 0..self.signers.len() {
            let ballot = self.chain.ballot(i as u32);
            let id = self.chain.config.chain_id;
            if let Some(v) = ballot.and_then(|b| self.signers[i].sign_vote(b, id)) {
                self.chain.add_vote(v.unwrap());
            }
        }
    }

    pub fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            let block = self.make(1, 12);
            assert_eq!(self.add(block), Ok(true));
            self.vote();
        }
    }

    pub fn staked(&self) -> U256 {
        self.chain.head_world().get(&STAKING).unwrap().balance
    }
}

#[test]
fn hybrid_chain_finalizes() {
    deep(|| {
        let mut net = Net::new(40);
        net.run(170);
        let mut stake = 0;
        for n in 1..=170 {
            let e = net.chain.at(n).unwrap();
            assert_eq!(e.block.header.is_stake(), schedule::is_stake(n, 40), "block {}", n);
            stake += e.block.header.is_stake() as u64;
            // What a node sends is what another one reads.
            let again = Block::decode(&e.block.encode()).unwrap();
            assert_eq!(again.header.hash(), e.hash);
            assert!(again.payload == e.block.payload);
        }
        assert_eq!(stake, schedule::stake_blocks(170, 40));
        assert!(net.chain.finalized.number >= 96, "only {} is final", net.chain.finalized.number);

        // Without a third of the validators, nothing more becomes final.
        let before = net.chain.finalized.number;
        net.signers.truncate(2);
        for _ in 0..80 {
            let time = net.chain.head().block.header.timestamp;
            let round = (0..60).find(|r| match net.chain.turn(&net.chain.head(), time + 12 * (r + 1), net.staked_next()) {
                Some(Turn::Stake { proposer, .. }) => proposer.index < 2,
                _ => true,
            });
            let block = net.make(1, 12 * (round.unwrap() + 1));
            assert_eq!(net.add(block), Ok(true));
            net.vote();
        }
        assert!(net.chain.finalized.number <= before + 64);
    });
}

#[test]
fn seals_and_turns_are_enforced() {
    deep(|| {
        let mut net = Net::new(1);
        net.run(1);
        // With a transition of one block, every second block is proof of stake.
        while !net.chain.is_stake_height(&net.chain.head()) {
            net.run(1);
        }
        let good = net.make(1, 12);
        let refused = |net: &mut Net, b: Block, why: &'static str| {
            assert_eq!(net.chain.import(b, false), Err(Refused::Invalid(why)));
        };
        let mut b = good.clone();
        b.seal[100] ^= 1;
        refused(&mut net, b, "invalid proposer signature");
        let mut b = good.clone();
        b.header.mix = big((good.header.proposer().unwrap() as u64 + 1) % 4).to_be();
        refused(&mut net, b, "wrong proposer");
        let mut b = good.clone();
        b.header.timestamp += 1;
        refused(&mut net, b, "invalid round");
        let mut b = good.clone();
        b.header.timestamp -= 1;
        refused(&mut net, b, "invalid timestamp");
        let mut b = good.clone();
        b.header.extra[0] = crate::block::KIND_WORK;
        b.seal.clear();
        refused(&mut net, b, "validators go first at this height");
        let mut b = good.clone();
        b.header.difficulty = b.header.difficulty.wadd(U256::ONE);
        refused(&mut net, b, "invalid difficulty");
        assert_eq!(net.add(good.clone()), Ok(true));
        assert_eq!(net.add(good), Err(Refused::Known));

        // A block without its proof of work.
        let b = net.make(1, 12);
        assert!(!b.header.is_stake());
        refused(&mut net, b.clone(), "invalid proof of work");
        let mut wrong = b;
        wrong.header.state_root[0] ^= 1;
        assert_eq!(net.chain.import(wrong, true), Err(Refused::Invalid("invalid state root")));
        assert!(net.chain.turn(&net.chain.head(), u64::MAX, true).is_none(), "nobody stakes a mined height");
        // Validators have 64 rounds, and miners may step in after five slots.
        net.run(1);
        let head = net.chain.head();
        assert!(net.chain.is_stake_height(&head));
        let at = |s: u64, stake: bool| net.chain.turn(&head, head.block.header.timestamp + s, stake);
        assert!(at(11, true).is_none());
        assert!(matches!(at(12, true), Some(Turn::Stake { round: 0, .. })));
        assert!(matches!(at(12 * 65 - 1, true), Some(Turn::Stake { round: 63, .. })));
        assert!(at(12 * 65, true).is_none());
        assert!(at(12 * 5 - 1, false).is_none());
        assert!(matches!(at(12 * 5, false), Some(Turn::Work { .. })));
    });
}

/// When all validators are gone, miners soon make every block without a wait.
/// Once validators are back, staked blocks and finality are back too.
#[test]
fn miners_take_over_from_silent_validators() {
    deep(|| {
        let mut net = Net::new(1);
        net.run(120);
        let last_final = net.chain.finalized.number;
        assert!(last_final >= 32);
        let mut waits = Vec::new();
        for _ in 0..100 {
            let head = net.chain.head();
            let wait = net.chain.miners_wait(&head);
            let filled = net.staked_next();
            if filled {
                waits.push(wait);
                assert!(wait == 0 || net.mine(1, wait - 1).is_none());
            }
            // Twelve seconds of mining, once it may begin.
            let block = net.mine(1, wait + 12).unwrap();
            assert_eq!(net.add(block), Ok(true));
            let now = net.chain.head();
            assert_eq!(now.work, head.work, "the wait must not change the difficulty");
            let gain = now.total_difficulty.wsub(head.total_difficulty);
            assert_eq!(gain, if filled { U256::ONE } else { now.work });
        }
        assert_eq!(waits[..7], [60, 48, 36, 24, 12, 0, 0]);
        assert_eq!(waits.len(), 50);
        assert!(waits[5..].iter().all(|w| *w == 0));
        // Without votes, nothing more is final.
        assert_eq!(net.chain.finalized.number, last_final);

        // Validators may stake at any time, and each block gives a slot back.
        let mut waits = Vec::new();
        while waits.len() < 7 {
            if net.staked_next() {
                waits.push(net.chain.miners_wait(&net.chain.head()));
            }
            net.run(1);
        }
        assert_eq!(waits, [0, 12, 24, 36, 48, 60, 60]);
        let back = net.chain.head().block.header.number;
        net.run(130);
        assert!(net.chain.finalized.number > back, "only {} is final after {}", net.chain.finalized.number, back);
        audit_bonds(&net);
    });
}

/// A staked block beats what a miner made in its place, even if it comes later.
/// So a fork that leaves the validators out falls behind.
#[test]
fn a_fork_without_validators_is_no_shortcut() {
    deep(|| {
        let mut net = Net::new(1);
        net.run(1);
        while !net.staked_next() {
            net.run(1);
        }
        let staked = net.make(1, 12);
        let fork = net.mine(2, 60).unwrap();
        assert_eq!(net.add(fork.clone()), Ok(true));
        assert_eq!(net.add(staked.clone()), Ok(true));
        assert_eq!(net.chain.head().hash, staked.header.hash());

        // Ten more blocks on each side: half of the fork's count for nothing.
        let mut other = Net::new(1);
        while other.chain.head().block.header.number + 1 < fork.header.number {
            other.run(1);
        }
        assert_eq!(other.add(fork.clone()), Ok(true));
        for _ in 0..10 {
            net.run(1);
            let wait = other.chain.miners_wait(&other.chain.head());
            let block = other.mine(2, wait + 1).unwrap();
            assert_eq!(other.add(block.clone()), Ok(true));
            assert_eq!(net.chain.import(block, true), Ok(false));
        }
        assert_eq!(net.chain.at(staked.header.number).unwrap().hash, staked.header.hash());
    });
}

#[test]
fn a_double_vote_burns_the_stake() {
    deep(|| {
        let mut net = Net::new(40);
        net.run(40);
        let id = net.chain.config.chain_id;
        let zero = net.chain.at(0).unwrap().hash;
        let mut rogue = Signer::from_seed(dev_seed(2), Profile::Standard);
        let vote = Vote {
            validator: 2,
            source: Checkpoint { epoch: 0, number: 0, hash: zero },
            target: Checkpoint { epoch: 1, number: 32, hash: [7; 32] },
            signature: Vec::new(),
        };
        assert_eq!(net.chain.head().set.bond, COIN.wmul(big(4000)).to_u128().unwrap());
        assert_eq!(net.chain.evidence_count(), 0);
        net.chain.add_vote(rogue.sign_vote(vote, id).unwrap().unwrap());
        assert_eq!(net.chain.evidence_count(), 1);
        let before = net.staked();
        net.run(1);
        let head = net.chain.head();
        assert_eq!(head.block.payload.evidence.len(), 1);
        assert_eq!(net.staked(), before.wadd(if head.block.header.is_stake() { head.reward } else { U256::ZERO }).wsub(COIN.wmul(big(1000))));
        assert_eq!(head.set.bond, COIN.wmul(big(3000)).to_u128().unwrap());
        assert!(head.set.get(2).is_none() && head.set.len() == 3);
        let v = stake::validator(net.chain.head_world().get(&STAKING).unwrap(), 2).unwrap();
        assert_eq!((v.bond, v.risk, v.slashed), (0, 0, net.time().today));
        // Its stake isn't touched.
        let s = timestake::stake(net.chain.head_world().get(&TIME).unwrap(), 3).unwrap();
        assert_eq!(s.amount, COIN.wmul(big(4000)));
        assert_eq!(net.chain.evidence_count(), 0);
        // The three that are left still finalize.
        net.signers[2] = Signer::from_seed(dev_seed(9), Profile::Standard);
        net.run(100);
        assert!(net.chain.finalized.number >= 64);
    });
}

#[test]
fn a_double_proposal_burns_the_stake() {
    deep(|| {
        let mut net = Net::new(1);
        net.run(1);
        while !net.chain.is_stake_height(&net.chain.head()) {
            net.run(1);
        }
        let first = net.make(1, 12);
        let mut second = net.chain.build([2; 20], first.header.timestamp, b"test", true).unwrap();
        let at = first.header.proposer().unwrap() as usize;
        let message = net.chain.seal_message(&second);
        second.seal = Signer::from_seed(dev_seed(at), Profile::Standard).sign_proposal(99, 0, &message).unwrap().unwrap();
        assert_eq!(net.add(first.clone()), Ok(true));
        assert_eq!(net.add(second.clone()), Ok(false));
        assert_eq!(net.chain.evidence_count(), 1);
        let bond = net.chain.head().set.bond;
        net.run(1);
        assert_eq!(net.chain.head().set.bond, bond / 4 * 3);
        // The same block twice proves nothing.
        let e = Evidence::Headers(
            Box::new(first.header.clone()),
            first.seal.clone(),
            Box::new(first.header.clone()),
            first.seal,
        );
        let hash = net.chain.at(1).unwrap().hash;
        let staking = net.chain.world(&hash).unwrap().get(&STAKING);
        assert!(stake::convict(&e, staking, net.chain.config.chain_id).is_none());
    });
}

#[test]
fn which_votes_conflict() {
    let vote = |s: u64, t: u64, h: u8| Vote {
        validator: 1,
        // Their heights say nothing: checkpoints can be further apart elsewhere.
        source: Checkpoint { epoch: s, number: 900 - s, hash: [0; 32] },
        target: Checkpoint { epoch: t, number: 700 - t, hash: [h; 32] },
        signature: Vec::new(),
    };
    assert!(stake::conflict(&vote(0, 2, 1), &vote(0, 2, 2)));
    assert!(stake::conflict(&vote(0, 4, 1), &vote(1, 3, 1)));
    assert!(stake::conflict(&vote(1, 3, 1), &vote(0, 4, 1)));
    assert!(!stake::conflict(&vote(0, 2, 1), &vote(0, 2, 1)));
    assert!(!stake::conflict(&vote(0, 1, 1), &vote(1, 2, 1)));
    assert!(!stake::conflict(&vote(0, 2, 1), &vote(0, 3, 1)));
}

#[test]
fn the_heavier_fork_wins_until_it_is_final() {
    deep(|| {
        let mut net = Net::new(40);
        net.run(3);
        let slow = net.make(1, 30);
        let fast = net.make(2, 2);
        assert!(fast.header.difficulty > slow.header.difficulty);
        assert_eq!(net.add(slow.clone()), Ok(true));
        assert_eq!(net.add(fast.clone()), Ok(true));
        assert_eq!(net.chain.head().hash, fast.header.hash());
        assert_eq!(net.add(slow.clone()), Err(Refused::Known));

        let mut late = Net::new(40);
        for n in 1..=3 {
            late.add(net.chain.at(n).unwrap().block.clone()).unwrap();
        }
        late.add(slow).unwrap();
        let orphan = late.make(3, 12);
        net.run(120);
        assert!(net.chain.finalized.number >= 32);
        assert_eq!(net.add(orphan), Err(Refused::Invalid("block conflicts with a finalized block")));
    });
}

#[test]
fn blocks_come_back_from_disk() {
    deep(|| {
        let path = format!("{}/yin-test-{}.rlp", std::env::temp_dir().display(), std::process::id());
        let mut net = Net::new(10);
        net.chain.open(&path).unwrap();
        net.run(50);
        let (head, finalized) = (net.chain.head().hash, net.chain.finalized);
        drop(net);
        // A crash in the middle of a write leaves half a record.
        let mut data = std::fs::read(&path).unwrap();
        let whole = data.len();
        data.extend_from_slice(&[0, 0, 9, 9, 1, 2, 3]);
        std::fs::write(&path, &data).unwrap();
        let mut again = Net::new(10);
        assert_eq!(again.chain.open(&path).unwrap(), 50);
        assert_eq!(again.chain.head().hash, head);
        assert_eq!(again.chain.finalized, finalized);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), whole as u64);
        // Another network doesn't touch the file.
        assert!(Net::new(11).chain.open(&path).is_err());
        assert_eq!(std::fs::metadata(&path).unwrap().len(), whole as u64);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(format!("{}.receipts", path)).unwrap();
    });
}

/// Old blocks lose their signatures, on disk and for others, and keep their
/// hashes. Nothing else about them can change, and recent ones need theirs.
/// Whoever made up a past of their own can't show it to a node that runs, also if
/// that node is an archive, which has the state of every block.
#[test]
fn forks_from_far_back_are_refused() {
    deep(|| {
        for archive in [false, true] {
            let new = || Chain::new(Config::dev(4, 12, 0), archive);
            let (mut chain, mut other) = (new(), new());
            let add = |chain: &mut Chain, who: u8| {
                let time = chain.head().block.header.timestamp + 72;
                let block = chain.build([who; 20], time, b"test", false).unwrap();
                assert_eq!(chain.import(block.clone(), true), Ok(true));
                block
            };
            let fork = add(&mut other, 2);
            for _ in 0..1000 {
                add(&mut chain, 1);
            }
            let refused = |chain: &mut Chain| chain.import(fork.clone(), false);
            assert!(!matches!(refused(&mut chain), Ok(_) | Err(Refused::Invalid(crate::chain::TOO_OLD))));
            for _ in 0..100 {
                add(&mut chain, 1);
            }
            assert_eq!(refused(&mut chain), Err(Refused::Invalid(crate::chain::TOO_OLD)));
        }
    });
}

/// What docs/NETWORK.md says about disk space comes from here:
/// cargo test --release sizes_on_disk -- --ignored --nocapture
#[test]
#[ignore]
fn sizes_on_disk() {
    deep(|| {
        let mut net = Net::new(4);
        net.chain = Chain::new(Config::dev(4, 12, 4), false);
        let mut me = key(4);
        for i in 0..20 {
            net.chain.submit(call(&mut me, net.chain.config.chain_id, i, [7; 20], big(5), Vec::new())).unwrap();
        }
        net.run(150);
        let blocks: Vec<Block> = (1..=150).map(|n| net.chain.at(n).unwrap().block.clone()).collect();
        let mean = |what: &str, stake: bool, f: &dyn Fn(&Block) -> usize| {
            let list: Vec<usize> = blocks.iter().filter(|b| b.header.is_stake() == stake && b.txs.is_empty()).map(f).collect();
            println!("{} {}: {} bytes", if stake { "staked" } else { "mined" }, what, list.iter().sum::<usize>() / list.len());
        };
        for stake in [false, true] {
            mean("block without votes and transactions, short", stake, &|b| b.encode_stripped().len() - b.payload.votes.iter().map(|_| 0).sum::<usize>());
            mean("block, whole", stake, &|b| b.encode().len());
        }
        let votes: usize = blocks.iter().map(|b| b.payload.votes.len()).sum();
        let without = |b: &Block| {
            let mut c = b.clone();
            c.payload.votes.clear();
            (c.encode().len(), c.encode_stripped().len())
        };
        let (mut whole, mut short) = (0, 0);
        for b in &blocks {
            let (w, s) = without(b);
            whole += b.encode().len() - w;
            short += b.encode_stripped().len() - s;
        }
        println!("{} votes: {} bytes each, short {}", votes, whole / votes, short / votes);
        for b in blocks.iter().filter(|b| !b.txs.is_empty()).take(1) {
            let mut c = b.clone();
            c.txs.clear();
            let n = b.txs.len();
            println!("{} transfers: {} bytes each, short {}", n, (b.encode().len() - c.encode().len()) / n, (b.encode_stripped().len() - c.encode_stripped().len()) / n);
        }
    });
}

#[test]
fn old_blocks_lose_their_signatures() {
    deep(|| {
        let path = format!("{}/yin-short-{}.rlp", std::env::temp_dir().display(), std::process::id());
        let new = || Chain::new(Config::dev(4, 12, 4), false);
        let mut net = Net::new(4);
        net.chain = new();
        net.chain.open(&path).unwrap();
        net.chain.set_part(16);
        let mut me = key(4);
        net.chain.submit(call(&mut me, net.chain.config.chain_id, 0, [7; 20], big(5), Vec::new())).unwrap();
        // With them, for now. What follows is as cheap as it can be.
        net.run(150);
        let whole: Vec<Block> = (0..=150).map(|n| net.chain.at(n).unwrap().block.clone()).collect();
        assert!(whole.iter().all(|b| b.is_whole()));
        assert!(whole.iter().filter(|b| b.header.is_stake()).count() > 70);
        assert!(whole.iter().map(|b| b.payload.votes.len()).sum::<usize>() >= 12);
        assert!(whole.iter().any(|b| !b.txs.is_empty()));
        let size = |n: u64| std::fs::metadata(format!("{}{}", path, if n == 0 { String::new() } else { format!(".{}", n) })).map_or(0, |m| m.len());
        assert!(size(0) == 0 && size(1) > 0 && size(10) > 0);
        for _ in 0..1650 {
            let time = net.chain.head().block.header.timestamp + 72;
            let block = net.chain.build([1; 20], time, b"test", false).unwrap();
            assert_eq!(net.chain.import(block, true), Ok(true));
        }
        assert!(size(0) > 0 && size(1) == 0 && size(10) == 0 && size(112) > 0);
        let short: Vec<Block> = (0..=150).map(|n| net.chain.at(n).unwrap().block.clone()).collect();
        for (n, (a, b)) in whole.iter().zip(&short).enumerate() {
            let hash = net.chain.at(n as u64).unwrap().hash;
            assert_eq!((a.header.hash(), b.header.hash()), (hash, hash));
            assert!(b.encode() == a.encode_stripped() && b.encode() == b.encode_stripped());
            assert!(b.encode().len() < 1500, "block {} has {} bytes", n, b.encode().len());
            for (x, y) in a.txs.iter().zip(&b.txs) {
                assert_eq!((x.hash, x.gas, x.frame_gas()), (y.hash, y.gas, y.frame_gas()));
                assert!(Tx::decode(&y.raw).is_err() && y.main_call() == x.main_call());
            }
        }

        // Another node takes them like that, and ends up with the same state.
        let mut other = new();
        for b in &short[1..] {
            assert_eq!(other.import(b.clone(), !b.header.is_stake()), Ok(true));
        }
        assert_eq!(other.head().hash, whole[150].header.hash());
        assert!(other.finalized.number > 60);
        // But with nothing else changed, and no signature that is wrong.
        let at = |other: &mut Chain, b: &Block, i: usize| {
            *other = new();
            for b in &short[1..i] {
                assert_eq!(other.import(b.clone(), true), Ok(true));
            }
            other.import(b.clone(), false)
        };
        let i = short.iter().position(|b| !b.payload.votes.is_empty()).unwrap();
        let mut b = short[i].clone();
        b.payload.votes[0].signature[5] ^= 1;
        assert_eq!(at(&mut other, &b, i), Err(Refused::Invalid("invalid consensus payload hash")));
        let mut b = whole[i].clone();
        b.payload.votes[0].signature[500] ^= 1;
        assert_eq!(at(&mut other, &b, i), Err(Refused::Invalid("invalid consensus payload hash")));
        let i = short.iter().position(|b| b.header.is_stake()).unwrap();
        let mut b = whole[i].clone();
        b.seal[500] ^= 1;
        assert_eq!(at(&mut other, &b, i), Err(Refused::Invalid("invalid proposer signature")));
        assert_eq!(at(&mut other, &short[i], i), Ok(true));

        // After a restart it is the same chain, also if the last move to the long
        // file was not finished.
        let head = net.chain.head().hash;
        drop(net);
        let mut again = new();
        assert_eq!(again.open(&path).unwrap(), 1800);
        assert_eq!(again.head().hash, head);
        assert!(again.at(100).unwrap().block.encode() == short[100].encode());
        drop(again);
        let long = std::fs::read(&path).unwrap();
        let after = |b: &Block| [&(b.encode().len() as u32).to_be_bytes()[..], &b.encode()].concat();
        std::fs::write(format!("{}.1", path), short[1..].iter().flat_map(after).collect::<Vec<u8>>()).unwrap();
        std::fs::write(&path, &long[..5000]).unwrap();
        let mut again = new();
        let reached = again.open(&path).unwrap();
        assert!(reached == 150 || reached == 1800, "{}", reached);
        for f in std::fs::read_dir(std::env::temp_dir()).unwrap() {
            let f = f.unwrap();
            if f.file_name().to_str().is_some_and(|n| n.starts_with(&format!("yin-short-{}", std::process::id()))) {
                std::fs::remove_file(f.path()).unwrap();
            }
        }

        // A recent block needs its signatures.
        let mut config = Config::dev(4, 12, 4);
        config.genesis_time = crate::chain::now() - 3600;
        let mut net = Net::new(4);
        net.chain = Chain::new(config, false);
        while !net.staked_next() {
            net.run(1);
        }
        let mut b = net.make(1, 12);
        let seal = std::mem::take(&mut b.seal);
        assert_eq!(net.chain.import(b.clone(), false), Err(Refused::Invalid("signatures are missing")));
        b.seal = seal;
        assert_eq!(net.chain.import(b, false), Ok(true));
    });
}

/// The files together stop at their limit, and what they have stays good.
#[test]
fn blocks_stop_at_the_limit_for_the_disk() {
    let path = format!("{}/yin-limit-{}.rlp", std::env::temp_dir().display(), std::process::id());
    let config = || Config::dev(1 << 40, 12, 0);
    let mut chain = Chain::new(config(), false);
    chain.open_with(&path, 20_000).unwrap();
    chain.set_part(8);
    for _ in 0..100 {
        let time = chain.head().block.header.timestamp + 12;
        let block = chain.build([1; 20], time, b"test", false).unwrap();
        assert_eq!(chain.import(block, true), Ok(true));
    }
    assert!(chain.is_disk_full() && chain.head().block.header.number == 100);
    drop(chain);
    let mut again = Chain::new(config(), false);
    let height = again.open(&path).unwrap();
    assert!((25..35).contains(&height), "{}", height);
    assert!(!again.is_disk_full());
    for n in std::iter::once(String::new()).chain((1..=5).map(|n| format!(".{}", n))).chain([String::from(".receipts")]) {
        let _ = std::fs::remove_file(format!("{}{}", path, n));
    }
}

/// Two chains have the same blocks, and know the same about them.
pub fn same(a: &Chain, b: &Chain) {
    assert_eq!(a.head().hash, b.head().hash);
    for n in 0..=b.head().block.header.number {
        let (x, y) = (a.at(n).unwrap(), b.at(n).unwrap());
        assert_eq!((x.hash, x.size, x.silence, x.work), (y.hash, y.size, y.silence, y.work), "block {}", n);
        assert_eq!((x.total_difficulty, x.reward), (y.total_difficulty, y.reward));
        assert_eq!((x.finality.finalized, x.finality.justified), (y.finality.finalized, y.finality.justified));
        assert_eq!((x.finality.next, x.set.len()), (y.finality.next, y.set.len()));
        assert_eq!(x.block.encode(), y.block.encode());
        let all = |e: &Entry| e.receipts.iter().flat_map(|r| [r.save(), r.encode()].concat()).collect::<Vec<u8>>();
        assert_eq!(all(&x), all(&y));
        for (i, tx) in y.block.txs.iter().enumerate() {
            let (e, at) = a.find_tx(&tx.hash).unwrap();
            assert_eq!((e.hash, at), (y.hash, i));
        }
        assert_eq!(a.entry(&y.hash).unwrap().hash, y.hash);
        assert!(!a.is_bare(n) || y.block.txs.is_empty());
        assert_eq!(a.ancestor(&a.head().hash, n), Some(y.hash));
    }
    assert!(a.stakes.latest().eq(b.stakes.latest()));
    assert_eq!(a.stakes.over, b.stakes.over);
}

/// Old blocks are only on disk, and nobody can tell: not when somebody asks for
/// them, not when a fork that began before them wins, and not after a restart.
#[test]
fn old_blocks_leave_the_memory() {
    deep(|| {
        let path = format!("{}/yin-old-{}.rlp", std::env::temp_dir().display(), std::process::id());
        let new = || Chain::new(Config::dev(1 << 40, 12, 0), false);
        let next = |c: &Chain, coinbase: u8, after: u64| {
            c.build([coinbase; 20], c.head().block.header.timestamp + after, b"test", false).unwrap()
        };
        let mut chain = new();
        chain.open(&path).unwrap();
        // One that keeps everything, and one that leaves it at block 300.
        let (mut plain, mut fork) = (new(), new());
        let mut me = key(4);
        for n in 1..=2000u64 {
            let id = chain.config.chain_id;
            let nonce = plain.head_world().get(&owner(4)).unwrap().nonce;
            let data = match n {
                10 | 50 | 900 => Some((COIN.wmul(big(100)), timestake::call("stakeStart(uint256)", 5))),
                100 => Some((U256::ZERO, timestake::call("stakeEnd(uint256)", 1))),
                _ => None,
            };
            if let Some((value, input)) = data {
                plain.submit(call(&mut me, id, nonce, TIME, value, input)).unwrap();
            }
            let block = next(&plain, 1, 12);
            assert_eq!(plain.import(block.clone(), true), Ok(true));
            if n <= 300 {
                assert_eq!(fork.import(block.clone(), true), Ok(true));
            } else {
                // Slower, so it is lighter.
                let side = next(&fork, 2, 13);
                assert_eq!(fork.import(side.clone(), true), Ok(true));
                if n > 310 {
                    assert_eq!(chain.import(fork.at(n - 10).unwrap().block.clone(), true), Ok(false));
                }
            }
            assert_eq!(chain.import(block, true), Ok(true));
        }
        assert_eq!((plain.stakes.len(), plain.stakes.over), (3, 1));
        assert!(plain.kept() == 2001 && chain.kept() < 1500 + 1700, "{} in memory", chain.kept());
        same(&chain, &plain);
        assert!(chain.is_bare(20) && !chain.is_bare(10) && !chain.is_bare(2000));
        for who in [owner(4), TIME] {
            let find = |c: &Chain| crate::history::search(c, &who, None, 25).list.iter().map(|(e, i)| (e.hash, *i)).collect::<Vec<_>>();
            assert_eq!(find(&chain), find(&plain));
            assert_eq!(find(&chain).len(), 4);
        }
        let old = plain.at(20).unwrap().block.clone();
        assert_eq!(chain.import(old, true), Err(Refused::Known));
        let late = plain.at(1).unwrap();
        assert_eq!(chain.after(&[late.hash], 3)[0].hash, plain.at(2).unwrap().hash);

        // After a restart it is the same chain.
        drop(chain);
        let mut chain = new();
        assert_eq!(chain.open(&path).unwrap(), 2000);
        same(&chain, &plain);

        // The fork gets heavier. Most of what it replaces is only on disk.
        for n in 1991..=2000 {
            assert_eq!(chain.import(fork.at(n).unwrap().block.clone(), true), Ok(false));
        }
        while fork.head().total_difficulty <= plain.head().total_difficulty {
            let block = next(&fork, 2, 1);
            assert_eq!(fork.import(block.clone(), true), Ok(true));
            let _ = chain.import(block, true).unwrap();
        }
        assert_eq!((fork.stakes.len(), fork.stakes.over), (2, 1));
        same(&chain, &fork);
        // And it goes on from there.
        for _ in 0..100 {
            let block = next(&fork, 3, 12);
            assert_eq!(fork.import(block.clone(), true), Ok(true));
            assert_eq!(chain.import(block, true), Ok(true));
        }
        same(&chain, &fork);
        for f in [path.clone(), format!("{}.receipts", path)] {
            std::fs::remove_file(f).unwrap();
        }
    });
}

// Transactions

pub const ME: usize = 0;
const PAYER: usize = 1;

pub fn key(i: usize) -> Signer {
    Signer::from_seed(dev_account_seed(i), Profile::Standard)
}

pub fn owner(i: usize) -> Address {
    Config::dev(10, 12, 0).alloc[i].0
}

fn world() -> World {
    let mut w = Config::dev(10, 12, 0).genesis_world();
    for i in [ME, PAYER] {
        let mut a = Account::empty();
        a.balance = COIN;
        w.put(&owner(i), a);
    }
    w
}

fn with_code(w: &mut World, at: u8, code: &str) -> Address {
    let mut a = Account::empty();
    a.code = Arc::new(hex::decode(code).unwrap());
    a.code_hash = keccak256(&a.code);
    a.nonce = 1;
    a.balance = COIN;
    w.put(&[at; 20], a);
    [at; 20]
}

fn env() -> Env {
    Env {
        chain_id: 1,
        number: 5,
        timestamp: 1000,
        coinbase: [0xcc; 20],
        gas_limit: 30_000_000,
        base_fee: big(7),
        randomness: [0; 32],
        blob_base_fee: U256::ONE,
        hashes: Arc::new(Vec::new()),
        ethereum: false,
    }
}

fn frame(mode: u8, flags: u8, target: Option<Address>, gas: u64, value: u64, data: Vec<u8>) -> Frame {
    Frame { mode, flags, target, gas, state_gas: 0, value: big(value), data, dropped: None }
}

fn proof(key: &Signer) -> Frame {
    let mut d = vec![40, 40];
    d.extend_from_slice(&key.public());
    d.resize(82 + SIGNATURE_SIZE, 0);
    frame(MODE_PROOF, 0, Some(LEANSPHINCS_VERIFIER), 23600, 0, d)
}

/// Builds a transaction and signs it with the keys of its proof frames.
fn sign(sender: Address, nonce: u64, frames: Vec<Frame>, mut keys: Vec<&mut Signer>) -> Tx {
    let mut tx = wallet::build(1, sender, nonce, big(2), big(20), frames);
    sign_tx(&mut tx, &mut keys).unwrap()
}

fn apply(w: &World, tx: &Tx) -> Result<(Executed, World), &'static str> {
    let mut state = State::new(w.clone());
    let done = execute(&mut state, &env(), tx, Checks::Full)?;
    Ok((done, state.commit()))
}

/// What the pool says about a transaction.
fn pool(w: &World, tx: &Tx) -> Result<(), &'static str> {
    check_public(tx)?;
    check_sender(tx, w.get(&tx.sender).unwrap(), 1000)
}

fn approve_all() -> Frame {
    frame(MODE_VERIFY, 3, None, 6000, 0, Vec::new())
}

fn balance(w: &World, a: &Address) -> U256 {
    w.get(a).map_or(U256::ZERO, |x| x.balance)
}

#[test]
fn an_address_is_the_hash_of_its_key() {
    let config = Config::dev(10, 12, 0);
    for (i, (address, _)) in config.alloc.iter().enumerate() {
        let k = key(i);
        let mut image = LEANSPHINCS_VERIFIER.to_vec();
        image.extend_from_slice(&k.public());
        assert_eq!(hex::encode(&keccak256(&image)[12..]), hex::encode(address));
        assert_eq!(k.account(), *address);
    }
}

#[test]
fn only_the_key_of_an_address_can_spend_from_it() {
    let (mut mine, mut other) = (key(ME), key(PAYER));
    let me = owner(ME);
    let w = world();
    let pay = || frame(MODE_SENDER, 0, Some([0xee; 20]), 40000, 5, Vec::new());
    let tx = sign(me, 0, vec![proof(&mine), approve_all(), pay()], vec![&mut mine]);
    pool(&w, &tx).unwrap();
    let (done, after) = apply(&w, &tx).unwrap();
    assert!(done.success);
    assert_eq!(balance(&after, &[0xee; 20]), big(5));
    // Whoever pays gets back all but the gas that was used, at its price.
    let spent = COIN.wsub(balance(&after, &me)).wsub(big(5));
    assert_eq!(spent, done.gas_price.wmul(big(done.gas_used)));
    assert_eq!(balance(&after, &[0xcc; 20]), done.gas_price.wsub(big(7)).wmul(big(done.gas_used)));
    // A second time, it does nothing.
    assert_eq!(apply(&after, &tx).err(), Some("nonce too low"));

    // Another key, or none.
    let theft = sign(me, 0, vec![proof(&other), approve_all(), pay()], vec![&mut other]);
    assert_eq!(apply(&w, &theft).err(), Some("a VERIFY frame failed"));
    assert_eq!(pool(&w, &theft), Err("the sender's key did not sign the transaction"));
    let bare = sign(me, 0, vec![approve_all(), pay()], vec![]);
    assert_eq!(apply(&w, &bare).err(), Some("a VERIFY frame failed"));
    assert!(pool(&w, &bare).is_err());
    // The right key's signature for something else.
    let mut moved = tx.clone();
    moved.frames[2].value = big(6);
    let moved = Tx::decode(&moved.encode_frame_tx()).unwrap();
    assert_eq!(apply(&w, &moved).err(), Some("a proof frame's claim does not hold"));
    // The key and a claim that names the hash, but no signature.
    let mut forged = tx.clone();
    forged.frames[0].data[82..].fill(0);
    let forged = Tx::decode(&forged.encode_frame_tx()).unwrap();
    assert!(apply(&w, &forged).is_err() && pool(&w, &forged).is_err());
}

/// Ethereum's transactions, whose ECDSA signatures a quantum computer forges.
#[test]
fn there_is_no_way_in_for_ecdsa() {
    // A signed EIP-1559 transaction, an old one, and the other types.
    let mut fields = Vec::new();
    for v in [946u64, 0, 1, 100, 21000] {
        rlp::put_u64(&mut fields, v);
    }
    let old = rlp::list(&fields);
    for kind in 0..=4u8 {
        let raw = if kind == 0 { old.clone() } else { [&[kind][..], &old].concat() };
        assert!(Tx::decode(&raw).err().unwrap().contains("post-quantum"), "type {}", kind);
    }
    // Not even code that skips decoding can run one.
    let plain = Tx { kind: 2, chain_id: Some(1), gas: 21000, fee: big(9), to: Some([1; 20]), sender: owner(ME), ..Tx::default() };
    assert_eq!(apply(&world(), &plain).err(), Some("only frame transactions can be in a block"));
    // EIP-8141's verifier for ECDSA proves nothing here.
    let mut claim = vec![32, 32];
    claim.resize(131, 0);
    claim[14..34].copy_from_slice(&owner(ME));
    let mut verifier = LEANSPHINCS_VERIFIER;
    verifier[19] = 0xa1;
    let frames = vec![frame(MODE_PROOF, 0, Some(verifier), 9000, 0, claim), approve_all()];
    let tx = wallet::build(1, owner(ME), 0, big(2), big(20), frames);
    let tx = Tx::decode(&tx.encode_frame_tx()).unwrap();
    assert!(apply(&world(), &tx).is_err() && check_public(&tx).is_err());
    // ECRECOVER gives what it gives for a bad signature. The input is the
    // example of the EVM's documentation, which has a signer on Ethereum.
    let input = "456e9aea5e197a1f1af7a3e85a3212fa4049a3ba34c2289b4c860fc0b0c64ef3\
                 000000000000000000000000000000000000000000000000000000000000001c\
                 9242685bf161793cc25603c231bc2f568eb630ea16aa137d2664ac8038825608\
                 4f8ae3bd7535248d0bd448298cc2e2071e56992d0774dc340c368ae950852ada";
    let mut one = [0u8; 20];
    one[19] = 1;
    let call = Tx { kind: 2, chain_id: Some(1), gas: 100_000, to: Some(one), data: hex::decode(input).unwrap(), ..Tx::default() };
    let done = execute(&mut State::new(world()), &env(), &call, Checks::Simulate).unwrap();
    assert!(done.success && done.output.is_empty());
}

#[test]
fn an_account_moves_to_another_key() {
    let (mut old, mut new) = (key(ME), Signer::from_seed([5; 32], Profile::Standard));
    let me = owner(ME);
    let w = world();
    let pay = |v| frame(MODE_SENDER, 0, Some([0xee; 20]), 40000, v, Vec::new());

    // The new key has to sign too, so nobody can lock themselves out.
    let mut frames = wallet::rotation(&old.public(), &new.public());
    frames.remove(1);
    let (done, after) = apply(&w, &sign(me, 0, frames, vec![&mut old])).unwrap();
    assert!(!done.success);
    assert!(after.get(&me).unwrap().code.is_empty());
    // So does the old one.
    let mut frames = wallet::rotation(&old.public(), &new.public());
    frames.remove(0);
    assert!(apply(&w, &sign(me, 0, frames, vec![&mut new])).is_err());

    let mut frames = wallet::rotation(&old.public(), &new.public());
    frames.push(pay(5));
    let tx = sign(me, 0, frames, vec![&mut old, &mut new]);
    pool(&w, &tx).unwrap();
    let (done, w) = apply(&w, &tx).unwrap();
    assert!(done.success, "{:?}", done.frames);
    assert_eq!(balance(&w, &[0xee; 20]), big(5));
    assert!(crate::evm::is_keyed(&w.get(&me).unwrap().code));

    // From now on the old key is worthless and the new one works.
    let late = sign(me, 1, vec![proof(&old), approve_all(), pay(5)], vec![&mut old]);
    assert_eq!(apply(&w, &late).err(), Some("a VERIFY frame failed"));
    assert!(pool(&w, &late).is_err());
    let next = sign(me, 1, vec![proof(&new), approve_all(), pay(6)], vec![&mut new]);
    pool(&w, &next).unwrap();
    let (done, w) = apply(&w, &next).unwrap();
    assert!(done.success);
    assert_eq!(balance(&w, &[0xee; 20]), big(11));
    // The account can move on, and deploy contracts.
    let mut third = Signer::from_seed([6; 32], Profile::Standard);
    let tx = sign(me, 2, wallet::rotation(&new.public(), &third.public()), vec![&mut new, &mut third]);
    let (done, w) = apply(&w, &tx).unwrap();
    assert!(done.success);
    let frames = wallet::call(&third.public(), None, U256::ZERO, hex::decode("5f5ff3").unwrap(), 60000);
    assert!(apply(&w, &sign(me, 3, frames, vec![&mut third])).unwrap().0.success);
}

#[test]
fn accounts_deploy_contracts() {
    let mut mine = key(ME);
    let me = owner(ME);
    let w = world();
    // The constructor stores its caller and the value it got, and returns
    // code that returns 7.
    let code = "60075f5260205ff3";
    let init = hex::decode(&format!("335f553460015567{}5f5260086018f3", code)).unwrap();
    let mut deploy = |value: u64, nonce: u64, gas: u64, init: &[u8], more: Vec<Frame>| {
        let mut frames = wallet::call(&mine.public(), None, big(value), init.to_vec(), gas);
        frames.extend(more);
        sign(me, nonce, frames, vec![&mut mine])
    };
    let at = create_address(&me, 0);
    let tx = deploy(9, 0, 200_000, &init, vec![]);
    assert_eq!(tx.main_call(), (None, big(9), &init[..]));
    pool(&w, &tx).unwrap();
    let (done, after) = apply(&w, &tx).unwrap();
    assert!(done.success, "{:?}", done.frames);
    // The address is the one that Ethereum gives, as tools predict it.
    assert_eq!(done.created, Some(at));
    let made = after.get(&at).unwrap();
    assert_eq!((made.nonce, made.balance), (1, big(9)));
    assert_eq!(made.slot(&U256::ZERO), U256::from_address(&me));
    assert_eq!(made.slot(&U256::ONE), big(9));
    assert_eq!(hex::encode(&made.code), code);
    // The next one gets another address, and the nonce rises by one each time.
    let (done, after) = apply(&after, &deploy(0, 1, 200_000, &init, vec![])).unwrap();
    assert_eq!(done.created, Some(create_address(&me, 1)));
    assert_eq!(after.get(&me).unwrap().nonce, 2);

    // Too little gas, a constructor that reverts, code that is too long, and
    // a second deployment in one transaction.
    let fails = |tx: &Tx| {
        let (done, after) = apply(&w, tx).unwrap();
        assert!(!done.success);
        assert_eq!(after.get(&me).unwrap().nonce, 1);
        (done.created, after.get(&at).is_none())
    };
    assert_eq!(fails(&deploy(0, 0, 32_000, &init, vec![])), (None, true));
    assert_eq!(fails(&deploy(1, 0, 200_000, &[0x5f, 0x5f, 0xfd], vec![])), (None, true));
    assert_eq!(fails(&deploy(0, 0, 200_000, &[0; 0xc001], vec![])), (None, true));
    let second = frame(MODE_SENDER, 0, None, 200_000, 0, [&[0xf0][..], &init].concat());
    assert_eq!(fails(&deploy(0, 0, 200_000, &init, vec![second])), (Some(at), false));
    // A batch that fails takes the contract back.
    let mut tx = deploy(0, 0, 200_000, &init, vec![frame(MODE_SENDER, 0, Some([1; 20]), 10, 0, vec![])]);
    tx.frames[2].flags = 4;
    let mut keys = key(ME);
    let tx = sign(me, 0, tx.frames, vec![&mut keys]);
    assert_eq!(fails(&tx), (None, true));
}

#[test]
fn someone_else_can_pay() {
    let (mut mine, mut theirs) = (key(ME), key(PAYER));
    let (me, payer) = (owner(ME), owner(PAYER));
    let mut w = world();
    let mut poor = Account::empty();
    poor.balance = big(9);
    w.put(&me, poor);
    let frames = vec![
        proof(&mine),
        proof(&theirs),
        frame(MODE_VERIFY, 2, None, 6000, 0, Vec::new()),
        frame(MODE_VERIFY, 1, Some(payer), 6000, 0, Vec::new()),
        frame(MODE_SENDER, 0, Some([0xee; 20]), 40000, 9, Vec::new()),
    ];
    let tx = sign(me, 0, frames.clone(), vec![&mut mine, &mut theirs]);
    let (done, after) = apply(&w, &tx).unwrap();
    assert!(done.success);
    assert_eq!(done.payer, payer);
    assert_eq!(balance(&after, &[0xee; 20]), big(9));
    assert_eq!(balance(&after, &me), U256::ZERO);
    assert!(balance(&after, &payer) < COIN);
    // Such a transaction is valid, but the pool doesn't take it.
    assert!(check_public(&tx).is_err());

    let mut unpaid = frames;
    unpaid.remove(3);
    let tx = sign(me, 0, unpaid, vec![&mut mine, &mut theirs]);
    assert_eq!(apply(&w, &tx).err(), Some("no frame approved payment"));
}

#[test]
fn batches_deadlines_and_contracts() {
    let mut mine = key(ME);
    let me = owner(ME);
    let mut w = world();
    let reverts = with_code(&mut w, 0xaa, "5f5ffd");
    let first = proof(&mine);
    let start = || vec![first.clone(), approve_all()];
    let pay = |flags, to| frame(MODE_SENDER, flags, Some(to), 40000, 3, Vec::new());
    let statuses = |d: &Executed| d.frames.iter().map(|f| f.status).collect::<Vec<u8>>();

    // The second of three batched calls fails, so all three have no effect.
    let mut frames = start();
    frames.extend([pay(4, [0xe1; 20]), pay(4, reverts), pay(0, [0xe2; 20]), pay(0, [0xe3; 20])]);
    let (done, after) = apply(&w, &sign(me, 0, frames, vec![&mut mine])).unwrap();
    assert_eq!(statuses(&done), [1, 1, 1, 0, 2, 1]);
    assert_eq!(balance(&after, &[0xe1; 20]), U256::ZERO);
    assert_eq!(balance(&after, &[0xe3; 20]), big(3));

    let expiry = |t: u64| frame(MODE_VERIFY, 0, Some(EXPIRY_VERIFIER), 2700, 0, t.to_be_bytes().to_vec());
    let mut at = |t| sign(me, 0, vec![first.clone(), expiry(t), approve_all()], vec![&mut mine]);
    assert!(apply(&w, &at(1000)).unwrap().0.success);
    assert_eq!(apply(&w, &at(999)).err(), Some("a VERIFY frame failed"));
    check_public(&at(1000)).unwrap();
    assert!(check_sender(&at(999), w.get(&me).unwrap(), 1000).is_err());

    // A contract that approves everything: push 3, push 0 twice, APPROVE.
    let open = with_code(&mut w, 0xab, "60035f5faa");
    let frames = vec![approve_all(), frame(MODE_SENDER, 0, Some([0xe4; 20]), 40000, 1, Vec::new())];
    let (done, after) = apply(&w, &sign(open, 1, frames, vec![])).unwrap();
    assert_eq!(statuses(&done), [1, 1]);
    assert_eq!(balance(&after, &[0xe4; 20]), U256::ONE);
    // One that calls it instead can't: only the target itself may approve.
    let caller = with_code(&mut w, 0xac, &format!("5f5f5f5f73{}5afa60035f5ffd", "ab".repeat(20)));
    assert!(apply(&w, &sign(caller, 1, vec![approve_all()], vec![])).is_err());

    // Nothing may call a verifier, and a SENDER frame needs approval.
    let frames = vec![first.clone(), frame(MODE_SENDER, 0, Some([1; 20]), 9000, 0, vec![]), approve_all()];
    assert!(apply(&w, &sign(me, 0, frames, vec![&mut mine])).is_err());
    let mut frames = start();
    frames.push(frame(MODE_SENDER, 0, Some(LEANSPHINCS_VERIFIER), 9000, 0, vec![1]));
    assert_eq!(statuses(&apply(&w, &sign(me, 0, frames, vec![&mut mine])).unwrap().0), [1, 1, 0]);
}

#[test]
fn malformed_frames_do_not_decode() {
    let mut mine = key(ME);
    let me = owner(ME);
    let ok = vec![proof(&mine), approve_all()];
    let decode = |frames: Vec<Frame>| {
        let mut tx = Tx { kind: FRAME_TYPE, chain_id: Some(1), sender: me, frames, ..Tx::default() };
        tx.fee = big(1 << 40);
        Tx::decode(&tx.encode_frame_tx()).map(|_| ())
    };
    assert!(decode(ok.clone()).is_ok());
    assert!(decode(vec![]).is_err());
    assert!(decode(vec![approve_all(); 65]).is_err());
    assert!(decode(vec![approve_all(), proof(&mine)]).is_err());
    let change = |at: usize, edit: &dyn Fn(&mut Frame)| {
        let mut frames = ok.clone();
        edit(&mut frames[at]);
        decode(frames)
    };
    assert!(change(0, &|f| f.data.truncate(60)).is_err());
    assert!(change(0, &|f| f.data[0] = 31).is_err());
    assert!(change(0, &|f| f.flags = 1).is_err());
    assert!(change(1, &|f| f.value = U256::ONE).is_err());
    assert!(change(1, &|f| f.flags = 0x43).is_err());
    assert!(change(1, &|f| f.flags = 4).is_err());
    assert!(change(1, &|f| f.state_gas = 1).is_err());
    assert!(change(1, &|f| f.gas = 1 << 24).is_err());
    assert!(change(1, &|f| f.mode = 4).is_err());
    assert!(change(1, &|f| f.target = Some([9; 20])).is_err());
    // Truncated and extended encodings of a good transaction.
    let good = sign(me, 0, ok.clone(), vec![&mut mine]).raw;
    for cut in 0..good.len() {
        assert!(Tx::decode(&good[..cut]).is_err());
    }
    let mut long = good;
    long.push(0);
    assert!(Tx::decode(&long).is_err());
}

#[test]
fn the_full_dataset_agrees_with_the_cache() {
    let light = Arc::new(ethash::Light::with_sizes(0, 1024, 32 * 1024));
    let full = ethash::Full::new(light.clone(), 3);
    for nonce in 0..50 {
        assert_eq!(light.hash(&[9; 32], nonce), full.hash(&[9; 32], nonce));
    }
    assert_eq!((ethash::cache_size(0), ethash::dataset_size(0)), (16776896, 1073739904));
    assert_eq!((ethash::cache_size(2047), ethash::dataset_size(2047)), (285081536, 18245220736));
}

// Staking

pub fn coins(n: u64) -> U256 {
    COIN.wmul(big(n))
}

/// A call from an account, as a wallet signs it.
fn call(key: &mut Signer, chain_id: u64, nonce: u64, to: Address, value: U256, input: Vec<u8>) -> Tx {
    let frames = wallet::call(&key.public(), Some(to), value, input, 1_000_000);
    let mut tx = wallet::build(chain_id, key.account(), nonce, big(1), big(100_000_000_000), frames);
    sign_tx(&mut tx, &mut [key]).unwrap()
}

/// The first block of a day ends the one before, whoever makes it, and no
/// transaction can.
#[test]
fn blocks_end_the_days_of_time_stakes() {
    deep(|| {
        let mut net = Net { chain: Chain::new(Config::dev(4, 12, 0), true), signers: Vec::new() };
        assert_eq!(net.chain.config.day, 60);
        let id = net.chain.config.chain_id;
        let (mut mine, me) = (key(ME), owner(ME));
        let had = balance(net.chain.head_world(), &me);
        let mut nonce = 0;
        let mut send = |net: &mut Net, to: Address, value: U256, input: Vec<u8>| {
            net.chain.submit(call(&mut mine, id, nonce, to, value, input)).unwrap();
            nonce += 1;
        };

        // Day 1 begins with block 1, and blocks come every 12 s. So block 6 is
        // the first of day 2.
        send(&mut net, TIME, coins(5000), timestake::call("stakeStart(uint256)", 3));
        send(&mut net, TIME, coins(5000), timestake::call("stakeStart(uint256)", 200));
        // Nobody can give the contract coins that belong to no stake.
        send(&mut net, TIME, COIN, Vec::new());
        net.run(1);
        let done: Vec<bool> = net.chain.head().receipts.iter().map(|r| r.success).collect();
        assert_eq!(done, [true, true, false]);
        net.run(4);
        let t = net.time();
        assert_eq!((t.today, t.active, t.locked), (1, U256::ZERO, coins(10_000)));
        assert_eq!(balance(net.chain.head_world(), &TIME), t.locked);
        net.run(1);
        let t = net.time();
        assert_eq!((t.today, t.pending), (2, U256::ZERO));
        assert!(!t.active.is_zero());
        // Day 2 pays when day 3 begins, and not before.
        net.run(4);
        assert_eq!(balance(net.chain.head_world(), &TIME), t.locked);
        let most = net.time().part;
        net.run(1);
        assert_eq!(net.time().today, 3);
        let paid = balance(net.chain.head_world(), &TIME).wsub(t.locked);
        assert!(!paid.is_zero() && paid < most);

        // A gap of several days in one block. The stake of 3 days is over at
        // the beginning of day 5.
        let block = net.make(1, 12 * 5 * 2);
        assert_eq!(net.add(block), Ok(true));
        assert_eq!(net.time().today, 5);
        send(&mut net, TIME, U256::ZERO, timestake::call("stakeEnd(uint256)", 1));
        // The one of 200 days ends early, and costs a penalty.
        send(&mut net, TIME, U256::ZERO, timestake::call("stakeEnd(uint256)", 2));
        let before = net.time();
        net.run(1);
        assert!(net.chain.head().receipts.iter().all(|r| r.success));
        let t = net.time();
        assert!(t.active.is_zero() && t.locked.is_zero() && !t.pool.is_zero());
        assert!(t.supply <= before.supply.wadd(net.chain.head().reward));
        net.run(5);
        // Half of the penalty is burned by now, and half waits for stakers.
        let t = net.time();
        assert_eq!(t.today, 6);
        assert!(balance(net.chain.head_world(), &TIME).wsub(t.pool) < big(1000));

        // Coins that go down with a contract are counted too.
        let frames = wallet::call(&key(ME).public(), None, COIN, vec![0x30, 0xff], 300_000);
        let mut tx = wallet::build(id, me, 5, big(1), big(100_000_000_000), frames);
        net.chain.submit(sign_tx(&mut tx, &mut [&mut key(ME)]).unwrap()).unwrap();
        let before = net.time().supply;
        net.run(1);
        assert!(net.chain.head().receipts[0].success);
        assert!(net.time().supply < before.wadd(net.chain.head().reward).wsub(COIN));
        assert!(balance(net.chain.head_world(), &me) < had);
    });
}

/// What a contract answers in the block after the head.
fn ask(net: &Net, to: Address, function: &str, words: &[U256]) -> Vec<U256> {
    let head = net.chain.head();
    let time = head.block.header.timestamp + 1;
    let mut state = State::new(net.chain.head_world().clone());
    timestake::open_day(&mut state, time);
    let mut tx = crate::rpc::a_call([0; 20], Some(to), U256::ZERO, timestake::call_with(function, words));
    tx.gas = 2_000_000;
    let done = execute(&mut state, &net.chain.env(&head, [0; 20], time, 30_000_000), &tx, Checks::Simulate).unwrap();
    assert!(done.success, "{}: {:?}", function, done.error);
    done.output.chunks(32).map(U256::from_be).collect()
}

/// Accounts of a development network that send calls.
struct Crowd {
    keys: Vec<Signer>,
    nonces: Vec<u64>,
}

impl Crowd {
    fn new() -> Crowd {
        Crowd { keys: (0..5).map(key).collect(), nonces: vec![0; 5] }
    }

    /// Sends some calls in one block, and returns which ones succeeded.
    fn send(&mut self, net: &mut Net, calls: Vec<(usize, Address, U256, Vec<u8>)>) -> Vec<bool> {
        let id = net.chain.config.chain_id;
        let mut hashes = Vec::new();
        for (who, to, value, data) in calls {
            let tx = call(&mut self.keys[who], id, self.nonces[who], to, value, data);
            self.nonces[who] += 1;
            hashes.push(net.chain.submit(tx).unwrap().hash);
        }
        net.run(1);
        let find = |h: &[u8; 32]| net.chain.find_tx(h).map(|(e, i)| e.receipts[i].success).unwrap();
        hashes.iter().map(find).collect()
    }
}

/// The contract of the validators has the bonds, what was earned, what votes
/// can still earn, and no more than some dust.
fn audit_bonds(net: &Net) {
    let staking = net.chain.head_world().get(&STAKING).unwrap();
    let mut owed = (0..5).fold(U256::ZERO, |sum, n| sum.wadd(staking.slot(&big(n))));
    let mut behind = 0;
    for i in 0..5 {
        for p in stake::positions_of(staking, &owner(i), 100) {
            owed = owed.wadd(ask(net, STAKING, "earned(uint256)", &[big(p.id)])[0]);
            if ask(net, STAKING, "bondState(uint256)", &[big(p.id)])[0].is_zero() {
                owed = owed.wadd(p.bond);
                let v = stake::validator(staking, p.validator).unwrap();
                behind += if v.risk > 0 { p.bond.to_u128().unwrap() } else { 0 };
            }
        }
    }
    let dust = staking.balance.checked_sub(owed).expect("the contract has what it owes");
    assert!(dust < big(1_000_000_000), "{} wei are nobody's", dust.to_dec());
    let all = stake::validators(staking, 0, 100);
    assert!(all.iter().fold(0, |sum, v| sum + v.risk) <= behind);
    let active: Vec<Validator> = all.into_iter().filter(|v| v.bond > 0).collect();
    let set = &net.chain.head().set;
    assert_eq!(active.iter().map(|v| (v.index, v.bond, v.units)).collect::<Vec<_>>(), set.list.iter().map(|v| (v.index, v.bond, v.units)).collect::<Vec<_>>());
    assert_eq!((set.bond, set.units), active.iter().fold((0, U256::ZERO), |s, v| (s.0 + v.bond, s.1.wadd(v.units))));
}

/// Runs to the first block of a day.
fn run_to_day(net: &mut Net, day: u64) {
    while net.time().today < day {
        net.run(1);
    }
}

fn staked_blocks(net: &Net, from: u64, to: u64) -> usize {
    (from..=to).filter(|n| net.chain.at(*n).unwrap().block.header.is_stake()).count()
}

const REGISTER: &str = "register(bytes32,uint256,uint256)";
const JOIN: &str = "join(uint256,uint256)";

#[test]
fn a_time_stake_validates() {
    deep(|| {
        // Without validators, miners make every block.
        let chain = Chain::new(Config::dev(1, 12, 0), true);
        let mut net = Net { chain, signers: vec![Signer::from_seed([3; 32], Profile::Standard)] };
        let mut crowd = Crowd::new();
        let start = |days: u64| timestake::call("stakeStart(uint256)", days);
        let of = timestake::call_with;
        let (me, lender) = (owner(0), owner(1));
        let none = U256::ZERO;
        assert_eq!(crowd.send(&mut net, vec![(0, TIME, coins(400), start(400)), (1, TIME, coins(4000), start(5555))]), [true; 2]);
        assert_eq!(crowd.send(&mut net, vec![(2, TIME, coins(400), start(363)), (0, TIME, coins(100), start(364))]), [true; 2]);
        let stakes = |net: &Net, a: &Address| timestake::stakes_of(net.chain.head_world().get(&TIME).unwrap(), a, 9);
        let mine = stakes(&net, &me)[0].id;
        let lent = stakes(&net, &lender)[0].id;
        let short = stakes(&net, &owner(2))[0].id;
        let small = stakes(&net, &me)[1].id;

        let hash = U256::from_be(&net.signers[0].key_hash(&me));
        let register = |fee: u64, id: u64| of(REGISTER, &[hash, big(fee), big(id)]);
        let bond = coins(100);
        assert_eq!(stake::MIN_BOND, coins(32));
        // The bond must be a quarter and at least 32, the stake 364 days long
        // and one's own, and the fee at most 100%.
        assert_eq!(
            crowd.send(&mut net, vec![
                (0, STAKING, bond.wsub(U256::ONE), register(1000, mine)),
                (0, STAKING, coins(31), register(1000, small)),
                (0, STAKING, bond, register(10_001, mine)),
                (0, STAKING, bond, of(REGISTER, &[none, none, big(mine)])),
                (1, STAKING, bond, register(1000, mine)),
                (2, STAKING, bond, register(1000, short)),
                (1, STAKING, coins(1000), of(JOIN, &[none, big(lent)])),
            ]),
            [false; 7]
        );
        let day = net.time().today;
        assert_eq!(crowd.send(&mut net, vec![(0, STAKING, bond, register(1000, mine))]), [true]);
        assert_eq!(
            crowd.send(&mut net, vec![
                (0, STAKING, bond, register(1000, mine)),
                (1, STAKING, coins(999), of(JOIN, &[none, big(lent)])),
                (1, STAKING, coins(1000), of(JOIN, &[none, big(lent)])),
                // From now on, none of the two can end early or change hands.
                (0, TIME, none, timestake::call("stakeEnd(uint256)", mine)),
                (1, TIME, none, of("transferFrom(address,address,uint256)", &[U256::from_address(&lender), U256::from_address(&me), big(lent)])),
                (1, STAKING, none, timestake::call("leave(uint256)", mine)),
                (1, STAKING, none, timestake::call("withdraw(uint256)", lent)),
            ]),
            [false, false, true, false, false, false, false]
        );
        assert_eq!(net.time().today, day, "all of that was on one day");
        audit_bonds(&net);

        // Both begin two days later, and until then miners make all blocks.
        run_to_day(&mut net, day + 2);
        let begun = net.chain.head().block.header.number;
        assert_eq!(staked_blocks(&net, 1, begun), 0);
        let set = net.chain.head().set.clone();
        assert_eq!((set.len(), set.bond), (1, coins(1100).to_u128().unwrap()));
        let (a, b) = (shares::units(coins(400), 400), shares::units(coins(4000), 5555));
        assert!(set.units <= a.wadd(b) && set.units > a.wadd(b).wmul(big(999)).div(big(1000)));
        net.run(150);
        let head = net.chain.head().block.header.number;
        assert_eq!(staked_blocks(&net, begun + 1, head), (begun + 1..=head).filter(|n| schedule::is_stake(*n, 1)).count());
        assert!(net.chain.finalized.number > begun);
        audit_bonds(&net);

        // Rewards go by shares, after a tenth for the operator.
        let earned = |net: &Net, id: u64| ask(net, STAKING, "earned(uint256)", &[big(id)])[0];
        let (e, f) = (earned(&net, mine), earned(&net, lent));
        assert!(!e.is_zero() && !f.is_zero());
        let own = f.wmul(stakes(&net, &me)[0].units).div(stakes(&net, &lender)[0].units);
        let fees = own.wadd(f).div(big(9));
        assert!(e.wsub(own.wadd(fees)).wadd(big(1_000_000_000)) < big(2_000_000_000));
        let had = balance(net.chain.head_world(), &lender);
        assert_eq!(crowd.send(&mut net, vec![(1, STAKING, none, timestake::call("claim(uint256)", lent))]), [true]);
        let got = balance(net.chain.head_world(), &lender).wsub(had);
        assert!(got <= f.wadd(net.chain.head().reward) && got.wadd(COIN.div(big(100))) > f);
        audit_bonds(&net);

        // The lender leaves: it counts for two more days, and the bond stays
        // for another seven.
        let leave = |id: u64| timestake::call("leave(uint256)", id);
        let withdraw = |id: u64| timestake::call("withdraw(uint256)", id);
        let day = net.time().today;
        assert_eq!(crowd.send(&mut net, vec![(1, STAKING, none, leave(lent)), (1, STAKING, none, leave(lent))]), [true, false]);
        let last = net.time().today + 2;
        assert!(last - day <= 3);
        run_to_day(&mut net, last - 1);
        assert_eq!(net.chain.head().set.bond, coins(1100).to_u128().unwrap());
        run_to_day(&mut net, last);
        assert_eq!(net.chain.head().set.bond, coins(100).to_u128().unwrap());
        let final_pay = earned(&net, lent);
        run_to_day(&mut net, last + 6);
        assert_eq!(earned(&net, lent), final_pay);
        audit_bonds(&net);
        assert_eq!(crowd.send(&mut net, vec![(1, STAKING, none, withdraw(lent))]), [false]);
        run_to_day(&mut net, last + 7);
        let had = balance(net.chain.head_world(), &lender);
        let give = of("transferFrom(address,address,uint256)", &[U256::from_address(&lender), U256::from_address(&owner(3)), big(lent)]);
        assert_eq!(
            crowd.send(&mut net, vec![
                (1, TIME, none, give.clone()),
                (1, STAKING, none, withdraw(lent)),
                (1, STAKING, none, withdraw(lent)),
                (1, TIME, none, timestake::call("stakeEnd(uint256)", lent)),
                (1, TIME, none, give),
            ]),
            // The new owner can't end it early either.
            [false, true, false, false, true]
        );
        let got = balance(net.chain.head_world(), &lender).wsub(had);
        assert!(got > coins(1000).wadd(final_pay).wsub(COIN.div(big(10))) && got <= coins(1000).wadd(final_pay));
        assert_eq!(crowd.send(&mut net, vec![(3, TIME, none, timestake::call("stakeEnd(uint256)", lent))]), [false]);
        // But the stake can validate again.
        assert_eq!(crowd.send(&mut net, vec![(3, STAKING, coins(1000), of(JOIN, &[none, big(lent)]))]), [true]);
        let again = net.time().today + 2;
        run_to_day(&mut net, again);
        assert_eq!(net.chain.head().set.bond, coins(1100).to_u128().unwrap());

        // When the operator leaves, the validator closes for all, and miners
        // make every block again.
        assert_eq!(crowd.send(&mut net, vec![(0, STAKING, none, leave(mine))]), [true]);
        let last = net.time().today + 2;
        assert_eq!(crowd.send(&mut net, vec![(3, STAKING, none, leave(lent)), (0, STAKING, bond, of(JOIN, &[none, big(small)]))]), [false; 2]);
        run_to_day(&mut net, last);
        assert!(net.chain.head().set.is_empty());
        audit_bonds(&net);
        let closed = net.chain.head().block.header.number;
        run_to_day(&mut net, last + 7);
        assert_eq!(staked_blocks(&net, closed + 1, net.chain.head().block.header.number), 0);
        assert_eq!(crowd.send(&mut net, vec![(0, STAKING, none, withdraw(mine)), (3, STAKING, none, withdraw(lent))]), [true; 2]);
        // What nobody voted for is burned four checkpoints later.
        net.run(170);
        audit_bonds(&net);
        assert!(balance(net.chain.head_world(), &STAKING) < big(1_000_000_000));
    });
}

#[test]
fn lenders_share_the_slashing() {
    deep(|| {
        let mut net = Net::new(1);
        let mut crowd = Crowd::new();
        let of = timestake::call_with;
        let none = U256::ZERO;
        // Genesis gave account 2 the stake 3 behind validator 2.
        assert_eq!(crowd.send(&mut net, vec![(4, TIME, coins(400), timestake::call("stakeStart(uint256)", 364))]), [true]);
        let lent = 5;
        assert_eq!(crowd.send(&mut net, vec![(4, STAKING, coins(100), of(JOIN, &[big(2), big(lent)]))]), [true]);
        let first = net.time().today + 2;
        run_to_day(&mut net, first);
        net.run(60);
        audit_bonds(&net);
        assert_eq!(net.chain.head().set.get(2).unwrap().bond, coins(1100).to_u128().unwrap());

        // Validator 2 votes for another block than the others see.
        let latest = net.chain.head().finality.latest();
        let vote = Vote {
            validator: 2,
            source: Checkpoint { epoch: 0, number: 0, hash: net.chain.genesis_hash() },
            target: Checkpoint { hash: [7; 32], ..latest },
            signature: Vec::new(),
        };
        let mut rogue = Signer::from_seed(dev_seed(2), Profile::Standard);
        let id = net.chain.config.chain_id;
        if net.chain.ballot(2).is_some_and(|b| b.target != latest) {
            net.run(5);
        }
        let earned = |net: &Net, id: u64| ask(net, STAKING, "earned(uint256)", &[big(id)])[0];
        net.chain.add_vote(rogue.sign_vote(vote, id).unwrap().unwrap());
        assert_eq!(net.chain.evidence_count(), 1);
        let supply = net.time().supply;
        let had = earned(&net, lent);
        assert!(!had.is_zero());
        net.run(1);
        assert_eq!(net.chain.head().block.payload.evidence.len(), 1);
        assert!(net.time().supply < supply.wsub(coins(1100)).wadd(coins(600)));
        audit_bonds(&net);
        for id in [3, lent] {
            assert_eq!(ask(&net, STAKING, "bondState(uint256)", &[big(id)]), [U256::ONE, none]);
        }
        // Nobody can join it any more. What both earned before is still theirs,
        // and so are the stakes.
        let withdraw = |id: u64| timestake::call("withdraw(uint256)", id);
        let had = balance(net.chain.head_world(), &owner(4));
        let rest = earned(&net, lent);
        assert_eq!(
            crowd.send(&mut net, vec![(2, STAKING, none, withdraw(3)), (4, STAKING, none, withdraw(lent))]),
            [true; 2]
        );
        let got = balance(net.chain.head_world(), &owner(4)).wadd(COIN.div(big(100))).wsub(had);
        assert!(got > rest && got < rest.wadd(COIN));
        audit_bonds(&net);
        let hash = U256::from_be(&rogue.key_hash(&owner(2)));
        assert_eq!(
            crowd.send(&mut net, vec![
                (2, STAKING, coins(1000), of(REGISTER, &[hash, none, big(3)])),
                (2, STAKING, coins(1000), of(JOIN, &[big(1), big(3)])),
                (4, STAKING, coins(100), of(JOIN, &[big(2), big(lent)])),
                // The lender did nothing wrong, and can go to somebody else.
                (4, STAKING, coins(100), of(JOIN, &[big(1), big(lent)])),
                (4, TIME, none, timestake::call("stakeEnd(uint256)", lent)),
            ]),
            [false, false, false, true, false]
        );
        let t = timestake::stake(net.chain.head_world().get(&TIME).unwrap(), 3).unwrap();
        assert_eq!(t.state(net.time().today), "active");
        net.run(80);
        audit_bonds(&net);
        assert!(net.chain.finalized.number > 90);
    });
}

/// With nearly all coins staked for the longest time, a year makes almost, but
/// never quite, 3.69% more coins. That is also so when blocks come too fast.
#[test]
fn a_year_stays_below_the_cap() {
    let year = |fast: bool| {
        move || {
            let mut config = Config::dev(1, 30, 4);
            config.launch = 0;
            config.alloc.iter_mut().for_each(|a| a.1 = coins(1000));
            config.genesis_stake = coins(1_000_000);
            let mut net = Net { chain: Chain::new(config, true), signers: Net::new(1).signers };
            let first = net.time().supply;
            let mut blocks = 0;
            while net.time().today < 367 {
                let stake = net.chain.is_stake_height(&net.chain.head());
                let block = net.make(1, if fast && !stake { 1 } else { 30 });
                // Each block checks the whole supply, so this skips it.
                let trusted = !stake;
                assert_eq!(net.chain.import(block, trusted), Ok(true));
                net.vote();
                blocks += 1;
            }
            let made = net.time().supply.wsub(first).wmul(big(1_000_000)).div(first).sat_u64();
            println!("{} blocks in 366 days made {} millionths", blocks, made);
            assert!(made <= 36_900);
            // A tenth less than the cap, as a fifth of the coins are bonds.
            assert!(made > 32_000);
            audit_bonds(&net);
        }
    };
    std::thread::scope(|s| {
        for fast in [false, true] {
            std::thread::Builder::new().stack_size(crate::evm::THREAD_STACK).spawn_scoped(s, year(fast)).unwrap();
        }
    });
}

/// More validators than one epoch of 32 blocks has places for: checkpoints move
/// apart, and all of them vote, earn and finalize.
#[test]
fn there_is_no_limit_on_validators() {
    deep(|| {
        const MANY: usize = 1100;
        // One key for all of them. They differ by their numbers.
        let private = PrivateKey::generate(&[5; 32], Profile::Standard, 4);
        let mut config = Config::dev(1, 12, 0);
        config.genesis_stake = coins(200);
        for i in 0..MANY {
            let operator = owner(i % 5);
            config.validators.push((operator, stake::key_hash(&private.public(), &operator)));
        }
        let mut chain = Chain::new(config, true);
        let set = chain.head().set.clone();
        assert_eq!((set.len(), set.bond), (MANY, coins(50 * MANY as u64).to_u128().unwrap()));
        let id = chain.config.chain_id;
        let sign = |message: &[u8; 40]| {
            let mut out = private.public().to_vec();
            out.extend_from_slice(&private.sign(message).unwrap());
            out
        };
        let mut most = 0;
        for _ in 0..64 * 2 + 25 {
            let head = chain.head();
            let time = head.block.header.timestamp + 12;
            let mut block = chain.build([1; 20], time, b"test", chain.is_stake_height(&chain.head())).unwrap();
            if block.header.is_stake() {
                block.seal = sign(&chain.seal_message(&block));
            }
            most = most.max(block.payload.votes.len());
            let trusted = !block.header.is_stake();
            assert_eq!(chain.import(block, trusted), Ok(true));
            // Everybody votes as soon as they can.
            if chain.head().block.header.number % 64 == 4 {
                let ballots: Vec<Vote> = (0..MANY as u32).filter_map(|i| chain.ballot(i)).collect();
                let signed: Vec<Vote> = std::thread::scope(|s| {
                    let work: Vec<_> = ballots
                        .chunks(MANY.div_ceil(6))
                        .map(|part| {
                            let vote = |v: &Vote| Vote { signature: sign(&v.message(id)), ..v.clone() };
                            s.spawn(move || part.iter().map(vote).collect::<Vec<Vote>>())
                        })
                        .collect();
                    work.into_iter().flat_map(|w| w.join().unwrap()).collect()
                });
                for v in signed {
                    assert!(chain.add_vote(v));
                }
            }
        }
        let f = &chain.head().finality;
        assert_eq!((f.latest().epoch, f.latest().number, f.next), (2, 128, 192));
        assert_eq!((f.justified.epoch, f.finalized.epoch), (2, 1));
        assert_eq!(most, stake::MAX_VOTES);
        assert_eq!(chain.pending_votes().len(), 0, "every vote has found its place");
        // All of them have earned the same.
        let staking = chain.head_world().get(&STAKING).unwrap();
        let all = stake::validators(staking, 0, MANY as u32);
        assert!(!all[0].per_unit.is_zero() && all.iter().all(|v| v.per_unit == all[0].per_unit));
    });
}

/// With 3SF-mini's rule, which Yin had at first, these votes made epoch 7
/// final on one fork and epoch 9 on the other, though nobody can be slashed
/// for them and an honest validator's key signs them all.
#[test]
fn forks_do_not_both_finalize() {
    let set = Arc::new({
        let config = Config::dev(1, 12, 3);
        Set::read(config.genesis_world().get(&STAKING))
    });
    let step = rules::epoch_blocks(3);
    // The forks share the checkpoints up to epoch 2.
    let point = |fork: u8, epoch: u64| Checkpoint {
        epoch,
        number: epoch * step,
        hash: if epoch == 0 { [0; 32] } else { [10 * epoch as u8 + if epoch > 2 { fork } else { 0 }; 32] },
    };
    let mut forks = [Finality::genesis([0; 32], set.clone()), Finality::genesis([0; 32], set.clone())];
    let mut votes: Vec<Vote> = Vec::new();
    // The fork, the source and the target, in the order of signing.
    for (fork, s, t) in [(1, 0, 1), (2, 0, 1), (1, 1, 2), (1, 1, 7), (2, 1, 9), (1, 7, 10), (2, 9, 12)] {
        let f = &mut forks[fork as usize - 1];
        while f.latest().epoch < t {
            let next = point(fork, f.latest().epoch + 1);
            f.close(next.number, next.hash, set.clone(), U256::ZERO);
        }
        for v in &set.list {
            let vote = Vote { validator: v.index, source: point(fork, s), target: point(fork, t), signature: Vec::new() };
            if f.accepts(&vote) {
                f.count(&vote);
                assert!(!f.accepts(&vote));
            }
            votes.push(vote);
        }
    }
    assert!(!votes.iter().any(|a| votes.iter().any(|b| stake::conflict(a, b))));
    // Both justified their own checkpoints, but only what they share is final.
    assert_eq!([forks[0].justified, forks[1].justified], [point(1, 10), point(2, 12)]);
    assert_eq!([forks[0].finalized, forks[1].finalized], [point(1, 1), point(2, 0)]);
}

/// How much memory empty blocks take. Not a test: it prints what it measures.
#[test]
#[ignore]
fn memory_of_empty_blocks() {
    deep(|| {
        let size = || {
            let me = format!("{}", std::process::id());
            let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &me]).output().unwrap();
            String::from_utf8(out.stdout).unwrap().trim().parse::<u64>().unwrap()
        };
        let mut config = Config::dev(1 << 40, 12, 0);
        config.day = 86_400;
        let mut chain = Chain::new(config, false);
        let path = format!("{}/yin-memory-{}.rlp", std::env::temp_dir().display(), std::process::id());
        chain.open(&path).unwrap();
        let mut before = size();
        for part in 1..=4 {
            for _ in 0..50_000 {
                let time = chain.head().block.header.timestamp + 12;
                let block = chain.build([1; 20], time, b"test", false).unwrap();
                assert_eq!(chain.import(block, true), Ok(true));
            }
            let now = size();
            println!("{} blocks: {} MB, {} bytes a block", part * 50_000, now / 1024, (now - before) * 1024 / 50_000);
            before = now;
        }
        for f in [path.clone(), format!("{}.receipts", path)] {
            println!("{} bytes a block on disk", std::fs::metadata(&f).unwrap().len() / 200_000);
            std::fs::remove_file(f).unwrap();
        }
    });
}
