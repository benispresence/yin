//! Proof of stake: who proposes, and when a checkpoint is final.
//!
//! Finality is Casper FFG's: a vote links a justified checkpoint to a later one,
//! two thirds of the stake justify the later one, and a checkpoint is final once
//! the very next one is justified directly from it. Two checkpoints that
//! conflict can then only both be final if validators with a third of the stake
//! can be slashed (`accountable_safety` in verified/proofs). 3SF-mini, from
//! Ethereum's lean consensus specification, would let more links finalize, but
//! what it may justify depends on what is already final. Two forks can disagree
//! on that, and then both finalize without anyone breaking a rule.
//!
//! There is a checkpoint every 32 blocks. Votes count by stake and are signed
//! with leanSPHINCS, which needs no aggregation proof. That bounds the active
//! set to 128 validators.

use crate::block::{Block, Checkpoint, Evidence, Header, Vote};
use crate::crypto::keccak::{keccak256, keccak256_parts};
use crate::crypto::leansphincs;
use crate::rules;
use crate::state::{Account, Address, State};
use crate::trie::H256;
use crate::u256::U256;
use std::collections::BTreeSet;

/// 0x..0946, where genesis puts the staking contract.
pub const STAKING: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0x46];

pub use crate::rules::EPOCH;
pub const MAX_ACTIVE: usize = 128;
/// How far back the seed of the proposer lottery is.
pub const LOOKBACK: u64 = 64;
pub const MAX_VOTES: usize = 16;
pub const MAX_EVIDENCE: usize = 2;
/// After this many missed rounds, miners may fill a proof-of-stake height.
pub const MAX_ROUNDS: u64 = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validator {
    pub index: u32,
    pub owner: Address,
    pub activation: u64,
    pub exit: u64,
    pub stake: U256,
    pub key_hash: H256,
}

/// The slot of a word of a validator, in the layout of YinStaking.sol.
pub fn validator_slot(index: u32, word: u64) -> U256 {
    U256::from_be(&keccak256(&[0; 32])).wadd(U256::from_u64(3 * index as u64 + word))
}

/// Every entry of the staking contract that still has a stake.
pub fn read_validators(staking: Option<&Account>) -> Vec<Validator> {
    let mut out = Vec::new();
    let account = match staking {
        Some(a) => a,
        None => return out,
    };
    let count = account.slot(&U256::ZERO).sat_u64().min(4096) as u32;
    for index in 0..count {
        let stake = account.slot(&validator_slot(index, 1));
        if stake.is_zero() {
            continue;
        }
        // Packed from the low end: owner (160 bits), activation (48), exit (48).
        let packed = account.slot(&validator_slot(index, 0));
        let high = packed.shr(160);
        out.push(Validator {
            index,
            owner: packed.to_address(),
            activation: high.0[0] & ((1 << 48) - 1),
            exit: high.shr(48).0[0] & ((1 << 48) - 1),
            stake,
            key_hash: account.slot(&validator_slot(index, 2)).to_be(),
        });
    }
    out
}

/// The validators that may act at `height`: those with the most stake.
pub fn active(all: &[Validator], height: u64) -> Vec<Validator> {
    let mut out: Vec<Validator> =
        all.iter().filter(|v| v.activation <= height && (v.exit == 0 || height < v.exit)).cloned().collect();
    out.sort_by(|a, b| b.stake.cmp(&a.stake).then(a.index.cmp(&b.index)));
    out.truncate(MAX_ACTIVE);
    out
}

/// A stake in wei. All coins that can ever exist are far fewer than 2^128 wei.
fn amount(v: U256) -> u128 {
    v.to_u128().unwrap_or(u128::MAX)
}

pub fn total(set: &[Validator]) -> U256 {
    let mut sum = U256::ZERO;
    for v in set {
        sum = sum.wadd(v.stake);
    }
    sum
}

/// Picks the proposer of a round, with a chance in proportion to stake.
pub fn proposer<'a>(set: &'a [Validator], seed: &H256, height: u64, round: u64) -> Option<&'a Validator> {
    let all = total(set);
    if all.is_zero() {
        return None;
    }
    let draw = keccak256_parts(&[b"yin proposer v1", seed, &height.to_be_bytes(), &round.to_be_bytes()]);
    let draw = U256::from_be(&draw).rem(all);
    let stakes: Vec<u128> = set.iter().map(|v| amount(v.stake)).collect();
    set.get(rules::pick(&stakes, amount(draw)))
}

/// Checks a public key and a signature against a validator's key.
pub fn verify_signature(key_hash: &H256, message: &[u8; 40], signature: &[u8]) -> bool {
    signature.len() == leansphincs::PUBLIC_KEY_SIZE + leansphincs::SIGNATURE_SIZE
        && keccak256(&signature[..40]) == *key_hash
        && leansphincs::verify(&signature[..40], message, &signature[40..])
}

/// The votes for one target.
#[derive(Clone, Debug)]
struct Tally {
    source: Checkpoint,
    target: Checkpoint,
    voters: BTreeSet<u32>,
}

/// What a chain of blocks has justified and finalized.
#[derive(Clone, Debug)]
pub struct Finality {
    pub finalized: Checkpoint,
    pub justified: Checkpoint,
    /// The justified checkpoints since the final one, which it includes.
    links: Vec<Checkpoint>,
    tallies: Vec<Tally>,
}

impl Finality {
    pub fn genesis(hash: H256) -> Finality {
        let g = Checkpoint { number: 0, hash };
        Finality { finalized: g, justified: g, links: vec![g], tallies: Vec::new() }
    }

    fn is_justified(&self, c: &Checkpoint) -> bool {
        self.links.contains(c)
    }

    /// Whether a vote could still count. This doesn't check that its target is
    /// on the chain, nor its signature.
    pub fn accepts(&self, vote: &Vote) -> bool {
        let t = vote.target.number;
        self.is_justified(&vote.source)
            && !self.is_justified(&vote.target)
            && t % EPOCH == 0
            && t > vote.source.number
            && t > self.finalized.number
            && !self.has_voted(vote)
    }

    fn has_voted(&self, vote: &Vote) -> bool {
        self.tallies
            .iter()
            .any(|t| t.target == vote.target && t.source == vote.source && t.voters.contains(&vote.validator))
    }

    /// Counts a vote that `accepts` has let through.
    pub fn count(&mut self, vote: &Vote, set: &[Validator]) {
        let at = self.tallies.iter().position(|t| t.target == vote.target && t.source == vote.source);
        let at = match at {
            Some(i) => i,
            None => {
                self.tallies.push(Tally { source: vote.source, target: vote.target, voters: BTreeSet::new() });
                self.tallies.len() - 1
            }
        };
        self.tallies[at].voters.insert(vote.validator);
        let mut weight = U256::ZERO;
        for v in set {
            if self.tallies[at].voters.contains(&v.index) {
                weight = weight.wadd(v.stake);
            }
        }
        if !rules::two_thirds(amount(weight), amount(total(set))) {
            return;
        }
        self.links.push(vote.target);
        if vote.target.number > self.justified.number {
            self.justified = vote.target;
        }
        self.tallies.retain(|t| t.target != vote.target);
        if rules::finalizes(vote.source.number, vote.target.number) && vote.source.number > self.finalized.number {
            self.finalized = vote.source;
            let floor = vote.source.number;
            self.links.retain(|c| c.number >= floor);
            self.tallies.retain(|t| t.target.number > floor);
        }
    }
}

/// Whether two votes of one validator break a rule: they have different
/// targets at one height, or one surrounds the other.
pub fn conflict(a: &Vote, b: &Vote) -> bool {
    let same = a.target.hash == b.target.hash;
    a.validator == b.validator
        && rules::votes_clash(a.source.number, a.target.number, b.source.number, b.target.number, same)
}

/// Whether two headers have the same proposer, height and round.
pub fn double_proposal(a: &Header, b: &Header) -> bool {
    a.is_stake() && b.is_stake() && a != b && a.number == b.number && a.nonce == b.nonce && a.mix == b.mix
}

/// The validator that evidence convicts, if it holds.
pub fn convict(evidence: &Evidence, all: &[Validator], chain_id: u64) -> Option<Validator> {
    let (index, signed) = match evidence {
        Evidence::Votes(a, b) => {
            if !conflict(a, b) {
                return None;
            }
            let signed = [(a.message(chain_id), &a.signature), (b.message(chain_id), &b.signature)];
            (a.validator, signed)
        }
        Evidence::Headers(a, x, b, y) => {
            if !double_proposal(a, b) {
                return None;
            }
            let message = |h: &Header| crate::block::seal_message(chain_id, &h.hash());
            (a.proposer()?, [(message(a), x), (message(b), y)])
        }
    };
    let v = all.iter().find(|v| v.index == index)?;
    for (message, signature) in signed {
        if !verify_signature(&v.key_hash, &message, signature) {
            return None;
        }
    }
    Some(v.clone())
}

/// Burns a validator's stake.
pub fn slash(state: &mut State, v: &Validator) {
    state.sstore(&STAKING, &validator_slot(v.index, 1), U256::ZERO);
    let rest = state.balance(&STAKING).checked_sub(v.stake).unwrap_or(U256::ZERO);
    state.set_balance(&STAKING, rest);
}

/// The proposer's signature over a proof-of-stake block.
pub fn verify_seal(block: &Block, v: &Validator, chain_id: u64) -> bool {
    verify_signature(&v.key_hash, &crate::block::seal_message(chain_id, &block.header.hash()), &block.seal)
}
