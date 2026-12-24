//! Proof of stake: who proposes, and when a checkpoint is final.
//!
//! Finality follows 3SF-mini, from Ethereum's lean consensus specification
//! (leanEthereum/leanSpec at 657c740f, MIT): a vote links a justified source to
//! a target, two thirds of the stake justify the target, and the source becomes
//! final if no justifiable checkpoint lies between the two. Yin's votes are for
//! a checkpoint every 32 blocks, count by stake instead of by head, and are
//! signed with leanSPHINCS, which needs no aggregation proof. That bounds the
//! active set to 128 validators.

use crate::block::{Block, Checkpoint, Evidence, Header, Vote};
use crate::crypto::keccak::{keccak256, keccak256_parts};
use crate::crypto::leansphincs;
use crate::state::{Account, Address, State};
use crate::trie::H256;
use crate::u256::U256;
use std::collections::BTreeSet;

/// 0x..0946, where genesis puts the staking contract.
pub const STAKING: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0x46];

pub const EPOCH: u64 = 32;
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
    let mut at = U256::from_be(&draw).rem(all);
    for v in set {
        if at < v.stake {
            return Some(v);
        }
        at = at.wsub(v.stake);
    }
    None
}

/// Checks a public key and a signature against a validator's key.
pub fn verify_signature(key_hash: &H256, message: &[u8; 40], signature: &[u8]) -> bool {
    signature.len() == leansphincs::PUBLIC_KEY_SIZE + leansphincs::SIGNATURE_SIZE
        && keccak256(&signature[..40]) == *key_hash
        && leansphincs::verify(&signature[..40], message, &signature[40..])
}

/// Whether 3SF-mini lets a checkpoint be justified that is `distance` epochs
/// after the final one: up to 5, a square, or a product of two neighbours.
pub fn is_justifiable(distance: u64) -> bool {
    if distance <= 5 {
        return distance > 0;
    }
    let root = distance.isqrt();
    root * root == distance || root * (root + 1) == distance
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
            && is_justifiable((t - self.finalized.number) / EPOCH)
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
        if weight.wmul(U256::from_u64(3)) < total(set).wmul(U256::from_u64(2)) {
            return;
        }
        self.links.push(vote.target);
        if vote.target.number > self.justified.number {
            self.justified = vote.target;
        }
        self.tallies.retain(|t| t.target != vote.target);
        // The source is final if nothing between could have been justified.
        let base = self.finalized.number;
        let mut between = vote.source.number + EPOCH;
        while between < vote.target.number {
            if between > base && is_justifiable((between - base) / EPOCH) {
                return;
            }
            between += EPOCH;
        }
        if vote.source.number > base {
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
    let around = |x: &Vote, y: &Vote| x.source.number < y.source.number && y.target.number < x.target.number;
    a.validator == b.validator
        && ((a.target.number == b.target.number && a.target.hash != b.target.hash) || around(a, b) || around(b, a))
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
