//! Tests of the consensus and of transactions.

use crate::block::{Block, Checkpoint, Evidence, Vote};
use crate::chain::{Chain, Refused, Turn};
use crate::config::{dev_account_seed, dev_seed, Config, COIN, YEAR};
use crate::crypto::keccak::keccak256;
use crate::crypto::leansphincs::{Profile, SIGNATURE_SIZE};
use crate::evm::frames::{check_public, check_sender};
use crate::evm::interpreter::create_address;
use crate::evm::transaction::{execute, Checks, Executed};
use crate::evm::{Env, EXPIRY_VERIFIER, LEANSPHINCS_VERIFIER};
use crate::keys::{sign_tx, Signer};
use crate::rlp;
use crate::stake::{self, Finality, Validator, EPOCH, STAKING};
use crate::state::{Account, Address, State, World};
use crate::timestake::{self, Totals, TIME};
use crate::tx::{Frame, Tx, FRAME_TYPE, MODE_PROOF, MODE_SENDER, MODE_VERIFY};
use crate::u256::U256;
use crate::{ethash, hex, rules, schedule, wallet};
use std::sync::Arc;

fn big(v: u64) -> U256 {
    U256::from_u64(v)
}

/// Runs a test with the stack that the node's threads have.
fn deep(test: fn()) {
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
struct Net {
    chain: Chain,
    signers: Vec<Signer>,
}

impl Net {
    fn new(transition: u64) -> Net {
        let chain = Chain::new(Config::dev(transition, 12, 4), true);
        let signers = (0..4).map(|i| Signer::from_seed(dev_seed(i), Profile::Standard)).collect();
        Net { chain, signers }
    }

    /// Makes the next block, sealed if it is proof of stake. The proof of work
    /// is left out: blocks with it go in as trusted.
    fn make(&mut self, coinbase: u8, after: u64) -> Block {
        let time = self.chain.head().block.header.timestamp + after;
        let mut block = self.chain.build([coinbase; 20], time, b"test").unwrap();
        if block.header.is_stake() {
            let message = self.chain.seal_message(&block);
            let at = block.header.proposer().unwrap() as usize;
            let (height, round) = (block.header.number, block.header.nonce);
            block.seal = self.signers[at].sign_proposal(height, round, &message).unwrap().unwrap();
        }
        block
    }

    fn add(&mut self, block: Block) -> Result<bool, Refused> {
        let trusted = !block.header.is_stake();
        let done = self.chain.import(block, trusted);
        // No block makes or loses a coin that the chain doesn't count.
        let mut coins = U256::ZERO;
        self.chain.head_world().accounts.each(|a| coins = coins.wadd(a.balance));
        assert_eq!(self.time().supply, coins, "at block {}", self.chain.head().block.header.number);
        done
    }

    fn time(&self) -> Totals {
        Totals::read(self.chain.head_world().get(&TIME)).unwrap()
    }

    fn vote(&mut self) {
        for i in 0..self.signers.len() {
            let ballot = self.chain.ballot(i as u32);
            let id = self.chain.config.chain_id;
            if let Some(v) = ballot.and_then(|b| self.signers[i].sign_vote(b, id)) {
                self.chain.add_vote(v.unwrap());
            }
        }
    }

    fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            let block = self.make(1, 12);
            assert_eq!(self.add(block), Ok(true));
            self.vote();
        }
    }

    fn staked(&self) -> U256 {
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
            let round = (0..60).find(|r| match net.chain.turn(&net.chain.head(), time + 12 * (r + 1)) {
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
        refused(&mut net, b, "this height needs proof of stake");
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
        // Miners may fill a stake height once 64 rounds were missed.
        net.run(1);
        let head = net.chain.head();
        assert!(net.chain.is_stake_height(&head));
        let at = |s: u64| net.chain.turn(&head, head.block.header.timestamp + s);
        assert!(at(11).is_none());
        assert!(matches!(at(12), Some(Turn::Stake { round: 0, .. })));
        assert!(matches!(at(12 * 65 - 1), Some(Turn::Stake { round: 63, .. })));
        assert!(matches!(at(12 * 65), Some(Turn::Work { .. })));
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
            source: Checkpoint { number: 0, hash: zero },
            target: Checkpoint { number: 32, hash: [7; 32] },
            signature: Vec::new(),
        };
        assert_eq!(net.staked(), COIN.wmul(big(128)));
        assert_eq!(net.chain.evidence_count(), 0);
        net.chain.add_vote(rogue.sign_vote(vote, id).unwrap().unwrap());
        assert_eq!(net.chain.evidence_count(), 1);
        net.run(1);
        assert_eq!(net.chain.head().block.payload.evidence.len(), 1);
        assert_eq!(net.staked(), COIN.wmul(big(96)));
        assert!(net.chain.head().validators.iter().all(|v| v.index != 2));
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
        let mut second = net.chain.build([2; 20], first.header.timestamp, b"test").unwrap();
        let at = first.header.proposer().unwrap() as usize;
        let message = net.chain.seal_message(&second);
        second.seal = Signer::from_seed(dev_seed(at), Profile::Standard).sign_proposal(99, 0, &message).unwrap().unwrap();
        assert_eq!(net.add(first.clone()), Ok(true));
        assert_eq!(net.add(second.clone()), Ok(false));
        assert_eq!(net.chain.evidence_count(), 1);
        net.run(1);
        assert_eq!(net.staked(), COIN.wmul(big(96)));
        // The same block twice proves nothing.
        let e = Evidence::Headers(
            Box::new(first.header.clone()),
            first.seal.clone(),
            Box::new(first.header.clone()),
            first.seal,
        );
        let all = net.chain.at(1).unwrap().validators.clone();
        assert!(stake::convict(&e, &all, net.chain.config.chain_id).is_none());
    });
}

#[test]
fn which_votes_conflict() {
    let vote = |s: u64, t: u64, h: u8| Vote {
        validator: 1,
        source: Checkpoint { number: s, hash: [0; 32] },
        target: Checkpoint { number: t, hash: [h; 32] },
        signature: Vec::new(),
    };
    assert!(stake::conflict(&vote(0, 64, 1), &vote(0, 64, 2)));
    assert!(stake::conflict(&vote(0, 128, 1), &vote(32, 96, 1)));
    assert!(stake::conflict(&vote(32, 96, 1), &vote(0, 128, 1)));
    assert!(!stake::conflict(&vote(0, 64, 1), &vote(0, 64, 1)));
    assert!(!stake::conflict(&vote(0, 32, 1), &vote(32, 64, 1)));
    assert!(!stake::conflict(&vote(0, 64, 1), &vote(0, 96, 1)));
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
    });
}

// Transactions

const ME: usize = 0;
const PAYER: usize = 1;

fn key(i: usize) -> Signer {
    Signer::from_seed(dev_account_seed(i), Profile::Standard)
}

fn owner(i: usize) -> Address {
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
    Frame { mode, flags, target, gas, state_gas: 0, value: big(value), data }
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

/// A call from an account, as a wallet signs it.
fn call(key: &mut Signer, chain_id: u64, nonce: u64, to: Address, value: U256, input: Vec<u8>) -> Tx {
    let frames = wallet::call(&key.public(), Some(to), value, input, 300_000);
    let mut tx = wallet::build(chain_id, key.account(), nonce, big(1), big(100_000_000_000), frames);
    sign_tx(&mut tx, &mut [key]).unwrap()
}

/// The call data of a function with up to one argument.
fn call_data(signature: &str, argument: Option<U256>) -> Vec<u8> {
    let mut out = crate::crypto::keccak::keccak256(signature.as_bytes())[..4].to_vec();
    if let Some(a) = argument {
        out.extend_from_slice(&a.to_be());
    }
    out
}

#[test]
fn a_validator_joins_and_leaves() {
    deep(|| {
        // Without validators, miners make every block.
        let chain = Chain::new(Config::dev(1, 12, 0), true);
        let mut net = Net { chain, signers: vec![Signer::from_seed([3; 32], Profile::Standard)] };
        net.run(5);
        assert!((1..=5).all(|n| !net.chain.at(n).unwrap().block.header.is_stake()));

        let (mut mine, mut other) = (key(ME), key(PAYER));
        let id = net.chain.config.chain_id;
        let me = owner(ME);
        let key_hash = U256::from_be(&net.signers[0].key_hash());
        let stake = COIN.wmul(big(40));
        let join = call(&mut mine, id, 0, STAKING, stake, call_data("stake(bytes32)", Some(key_hash)));
        assert_eq!(join.sender, me);
        net.chain.submit(join).unwrap();
        net.run(1);
        assert!(net.chain.head().receipts[0].success);
        let v = net.chain.head().validators[0].clone();
        assert_eq!((v.index, v.owner, v.stake, v.activation, v.exit), (0, me, stake, 6 + 128, 0));
        assert_eq!(U256::from_be(&v.key_hash), key_hash);

        net.run(127);
        assert!((1..=133).all(|n| !net.chain.at(n).unwrap().block.header.is_stake()));
        net.run(100);
        assert!((134..=233).all(|n| net.chain.at(n).unwrap().block.header.is_stake() == schedule::is_stake(n, 1)));
        assert!(net.chain.finalized.number >= 160);

        // Only the owner may ask to leave.
        let leave = call_data("requestExit(uint256)", Some(U256::ZERO));
        net.chain.submit(call(&mut other, id, 0, STAKING, U256::ZERO, leave.clone())).unwrap();
        net.chain.submit(call(&mut mine, id, 1, STAKING, U256::ZERO, leave)).unwrap();
        net.run(1);
        let e = net.chain.head();
        for (tx, r) in e.block.txs.iter().zip(e.receipts.iter()) {
            assert_eq!(r.success, tx.sender == me);
        }
        assert_eq!(e.validators[0].exit, 234 + 128);
        net.run(140);
        let after = net.chain.at(363).unwrap();
        assert!(!after.block.header.is_stake() && !net.chain.at(364).unwrap().block.header.is_stake());

        // The stake comes back about a week later, and only once.
        let mut withdraw =
            |n| call(&mut mine, id, n, STAKING, U256::ZERO, call_data("withdraw(uint256)", Some(U256::ZERO)));
        let head = net.chain.head();
        let mut env = net.chain.env(&head, [0; 20], head.block.header.timestamp + 12, 30_000_000);
        let mut state = State::new(net.chain.head_world().clone());
        env.number = 362 + 50400 - 1;
        assert!(!execute(&mut state, &env, &withdraw(2), Checks::Full).unwrap().success);
        env.number += 1;
        let before = state.balance(&me);
        let done = execute(&mut state, &env, &withdraw(3), Checks::Full).unwrap();
        assert!(done.success);
        let paid = done.gas_price.wmul(big(done.gas_used));
        assert_eq!(state.balance(&me), before.wadd(stake).wsub(paid));
        assert_eq!(state.balance(&STAKING), U256::ZERO);
        assert!(!execute(&mut state, &env, &withdraw(4), Checks::Full).unwrap().success);
        assert!(stake::read_validators(state.commit().get(&STAKING)).is_empty());
    });
}

/// The first block of a day ends the one before, whoever makes it, and no
/// transaction can.
#[test]
fn blocks_end_the_days_of_time_stakes() {
    deep(|| {
        let mut net = Net::new(4);
        assert_eq!(net.chain.config.day, 60);
        let id = net.chain.config.chain_id;
        let (mut mine, me) = (key(ME), owner(ME));
        let had = balance(net.chain.head_world(), &me);
        let mut nonce = 0;
        let mut send = |net: &mut Net, to: Address, value: U256, input: Vec<u8>| {
            net.chain.submit(call(&mut mine, id, nonce, to, value, input)).unwrap();
            nonce += 1;
        };

        // Blocks come every 12 s, so block 5 is the first of day 1.
        send(&mut net, TIME, COIN.wmul(big(5000)), timestake::call("stakeStart(uint256)", 3));
        send(&mut net, TIME, COIN.wmul(big(5000)), timestake::call("stakeStart(uint256)", 200));
        // Nobody can give the contract coins that belong to no stake.
        send(&mut net, TIME, COIN, Vec::new());
        net.run(1);
        let done: Vec<bool> = net.chain.head().receipts.iter().map(|r| r.success).collect();
        assert_eq!(done, [true, true, false]);
        net.run(3);
        let t = net.time();
        assert_eq!((t.today, t.active, t.locked), (0, U256::ZERO, COIN.wmul(big(10_000))));
        assert_eq!(balance(net.chain.head_world(), &TIME), t.locked);
        net.run(1);
        let t = net.time();
        assert_eq!((t.today, t.pending), (1, U256::ZERO));
        assert!(!t.active.is_zero());
        // Day 1 pays when day 2 begins, and not before.
        net.run(4);
        assert_eq!(balance(net.chain.head_world(), &TIME), t.locked);
        let supply = net.time().supply;
        net.run(1);
        assert_eq!(net.time().today, 2);
        let paid = balance(net.chain.head_world(), &TIME).wsub(t.locked);
        let most = U256::from_u128(rules::day_reward(supply.to_u128().unwrap()));
        assert!(!paid.is_zero() && paid < most);

        // A gap of several days in one block. The stake of 3 days is over at
        // the beginning of day 4.
        let block = net.make(1, 12 * 5 * 2);
        assert_eq!(net.add(block), Ok(true));
        assert_eq!(net.time().today, 4);
        send(&mut net, TIME, U256::ZERO, timestake::call("stakeEnd(uint256)", 1));
        // The one of 200 days ends early, and costs a penalty.
        send(&mut net, TIME, U256::ZERO, timestake::call("stakeEnd(uint256)", 2));
        let before = net.time();
        net.run(1);
        assert!(net.chain.head().receipts.iter().all(|r| r.success));
        let t = net.time();
        assert!(t.active.is_zero() && t.locked.is_zero() && !t.pool.is_zero());
        assert!(t.supply <= before.supply.wadd(net.chain.config.reward));
        net.run(5);
        // Half of the penalty is burned by now, and half waits for stakers.
        let t = net.time();
        assert_eq!(t.today, 5);
        assert!(balance(net.chain.head_world(), &TIME).wsub(t.pool) < big(1000));

        // Coins that go down with a contract are counted too.
        let frames = wallet::call(&key(ME).public(), None, COIN, vec![0x30, 0xff], 300_000);
        let mut tx = wallet::build(id, me, 5, big(1), big(100_000_000_000), frames);
        net.chain.submit(sign_tx(&mut tx, &mut [&mut key(ME)]).unwrap()).unwrap();
        let before = net.time().supply;
        net.run(1);
        assert!(net.chain.head().receipts[0].success);
        assert!(net.time().supply < before.wadd(net.chain.config.reward).wsub(COIN));
        assert!(balance(net.chain.head_world(), &me) < had);
    });
}

/// With 3SF-mini's rule, which Yin had at first, these votes made epoch 7
/// final on one fork and epoch 9 on the other, though nobody can be slashed
/// for them and an honest validator's key signs them all.
#[test]
fn forks_do_not_both_finalize() {
    let set: Vec<Validator> = (0..3)
        .map(|i| Validator { index: i, owner: [0; 20], activation: 0, exit: 0, stake: big(32), key_hash: [0; 32] })
        .collect();
    // The forks share the checkpoints up to epoch 2.
    let point = |fork: u8, epoch: u64| Checkpoint {
        number: epoch * EPOCH,
        hash: if epoch == 0 { [0; 32] } else { [10 * epoch as u8 + if epoch > 2 { fork } else { 0 }; 32] },
    };
    let mut forks = [Finality::genesis([0; 32]), Finality::genesis([0; 32])];
    let mut votes: Vec<Vote> = Vec::new();
    // The fork, the source and the target, in the order of signing.
    for (fork, s, t) in [(1, 0, 1), (2, 0, 1), (1, 1, 2), (1, 1, 7), (2, 1, 9), (1, 7, 10), (2, 9, 12)] {
        for v in &set {
            let vote = Vote { validator: v.index, source: point(fork, s), target: point(fork, t), signature: Vec::new() };
            let f = &mut forks[fork as usize - 1];
            if f.accepts(&vote) {
                f.count(&vote, &set);
            }
            votes.push(vote);
        }
    }
    assert!(!votes.iter().any(|a| votes.iter().any(|b| stake::conflict(a, b))));
    // Both justified their own checkpoints, but only what they share is final.
    assert_eq!([forks[0].justified, forks[1].justified], [point(1, 10), point(2, 12)]);
    assert_eq!([forks[0].finalized, forks[1].finalized], [point(1, 1), Checkpoint { number: 0, hash: [0; 32] }]);
}
