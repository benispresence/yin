//! Proof of stake: who proposes, when a checkpoint is final, and what
//! validators earn.
//!
//! Finality is Casper FFG's: a vote links a justified checkpoint to a later one,
//! two thirds of the bonds justify the later one, and a checkpoint is final once
//! the very next one is justified directly from it. Two checkpoints that
//! conflict can then only both be final if validators with a third of the bonds
//! can be slashed (`accountable_safety` in verified/proofs). 3SF-mini, from
//! Ethereum's lean consensus specification, would let more links finalize, but
//! what it may justify depends on what is already final. Two forks can disagree
//! on that, and then both finalize without anyone breaking a rule.
//!
//! Anybody with a stake and a bond can validate, and there is no limit on
//! how many do. Post-quantum signatures can't be merged into one, so blocks
//! carry them all: up to 64 votes each. With more validators, checkpoints are
//! further apart, so that every vote has its place, and blocks take longer to
//! become final. Votes and the rules about them count checkpoints by their
//! epochs, not by their heights.
//!
//! Votes weigh as much as the bond behind them. What they earn goes by the
//! shares of the stakes instead: see contracts/YinValidating.sol.

use crate::block::{Block, Checkpoint, Evidence, Header, Vote};
use crate::config::Config;
use crate::crypto::keccak::keccak256_parts;
use crate::crypto::leansphincs;
use crate::rules;
use crate::shares;
use crate::state::{Account, Address, State};
use crate::timestake::{entry, first_of, slot};
use crate::trie::H256;
use crate::u256::U256;
use std::sync::Arc;

pub use crate::account::STAKING;

pub const MAX_VOTES: usize = rules::MAX_VOTES as usize;
/// How far back the seed of the proposer lottery is.
pub const LOOKBACK: u64 = 64;
pub const MAX_EVIDENCE: usize = 2;
/// After this many missed rounds, miners may fill a proof-of-stake height.
pub const MAX_ROUNDS: u64 = 64;
/// Votes count and earn while their target is one of so many latest checkpoints.
pub const OPEN_EPOCHS: u64 = 4;
/// A stake must be for so many days to validate, as in YinValidating.sol.
pub const MIN_DAYS: u64 = 364;
/// The bond is at least one part in so many of the staked amount.
pub const BOND_PART: u64 = 4;
/// The least bond of an operator.
pub const MIN_BOND: U256 = U256([13_553_255_926_290_448_384, 1, 0, 0]);
/// Days until something begins or ends.
pub const DELAY: u64 = 2;
/// Days after the end in which a bond can still be burned.
pub const RELEASE: u64 = 7;
/// Whoever makes a block gets one part in so many of what its votes earn, as on
/// Ethereum. Without that, leaving votes out would pay.
const INCLUDER_PART: u64 = 8;

// The slots of YinValidating.sol
const POT: u64 = 0;
const OWED: u64 = 1;
const LAST_CHANGE: u64 = 5;
const VALIDATORS: u64 = 6;
const CHANGES: u64 = 7;
const LISTED: u64 = 8;
const PER_UNIT_AT: u64 = 9;
const POSITIONS: u64 = 10;
const BANNED: u64 = 11;
const LISTS: u64 = 12;
/// The words of a validator.
const WORDS: u64 = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validator {
    pub index: u32,
    pub operator: Address,
    /// The operator's part of all rewards, in hundredths of a percent.
    pub fee: u64,
    /// The first day on which it no longer acts.
    pub until: u64,
    /// The day on which it was slashed, or 0.
    pub slashed: u64,
    /// The bonds that vote.
    pub bond: u128,
    /// The bonds that can be burned.
    pub risk: u128,
    /// The units of the stakes that earn.
    pub units: U256,
    pub per_unit: U256,
    pub fees: U256,
    pub key_hash: H256,
    /// The operator's own stake.
    pub founder: u64,
}

/// What stands for a validator's key in the contract. It covers the operator
/// too, so that nobody can register somebody else's key as their own.
pub fn key_hash(public: &[u8], operator: &Address) -> H256 {
    keccak256_parts(&[public, operator])
}

fn validator_slot(index: u32, word: u64) -> U256 {
    first_of(slot(VALIDATORS)).wadd(slot(WORDS * index as u64 + word))
}

fn halves(v: U256) -> (u128, u128) {
    (v.0[0] as u128 | (v.0[1] as u128) << 64, v.0[2] as u128 | (v.0[3] as u128) << 64)
}

fn join(low: u128, high: u128) -> U256 {
    U256([low as u64, (low >> 64) as u64, high as u64, (high >> 64) as u64])
}

fn read(index: u32, mut load: impl FnMut(&U256) -> U256) -> Option<Validator> {
    let mut word = |n: u64| load(&validator_slot(index, n));
    let key_hash = word(5).to_be();
    if key_hash == [0; 32] {
        return None;
    }
    // Packed from the low end: operator (160 bits), fee (16), until (40) and
    // slashed (40).
    let packed = word(0);
    let high = packed.shr(160).0;
    let (bond, risk) = halves(word(1));
    Some(Validator {
        index,
        operator: packed.to_address(),
        fee: high[0] & 0xffff,
        until: high[0] >> 16 & ((1 << 40) - 1),
        slashed: high[0] >> 56 | (high[1] & 0xffff_ffff) << 8,
        bond,
        risk,
        units: word(2),
        per_unit: word(3),
        fees: word(4),
        key_hash,
        founder: word(6).sat_u64(),
    })
}

/// A validator, active or not.
pub fn validator(staking: &Account, index: u32) -> Option<Validator> {
    read(index, |s| staking.slot(s))
}

/// The same in the middle of a block.
pub fn current(state: &mut State, index: u32) -> Option<Validator> {
    read(index, |s| state.sload(&STAKING, s))
}

/// How many validators were ever registered.
pub fn registered(staking: &Account) -> u32 {
    staking.slot(&slot(VALIDATORS)).sat_u64().min(u32::MAX as u64) as u32
}

/// Up to `most` validators from an index on.
pub fn validators(staking: &Account, from: u32, most: u32) -> Vec<Validator> {
    (from..registered(staking).min(from.saturating_add(most))).filter_map(|i| validator(staking, i)).collect()
}

/// The validators of a day. They stay the same until the next day, unless one
/// is slashed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Set {
    /// In the order of their indices.
    pub list: Vec<Validator>,
    /// The bond of each one.
    bonds: Vec<u128>,
    /// All bonds together. All coins that can ever exist are far fewer than
    /// 2^128 wei.
    pub bond: u128,
    pub units: U256,
}

impl Set {
    fn new(mut list: Vec<Validator>) -> Set {
        list.sort_by_key(|v| v.index);
        let bonds: Vec<u128> = list.iter().map(|v| v.bond).collect();
        let bond = bonds.iter().fold(0u128, |sum, b| sum.saturating_add(*b));
        let units = list.iter().fold(U256::ZERO, |sum, v| sum.wadd(v.units));
        Set { list, bonds, bond, units }
    }

    /// All active validators of a state, for the first block.
    pub fn read(staking: Option<&Account>) -> Set {
        let all = staking.map_or(Vec::new(), |a| validators(a, 0, u32::MAX));
        Set::new(all.into_iter().filter(|v| v.bond > 0).collect())
    }

    /// The set after some validators have changed.
    pub fn updated(&self, changed: &[u32], state: &mut State) -> Set {
        let mut fresh: Vec<u32> = changed.to_vec();
        fresh.sort_unstable();
        fresh.dedup();
        let mut list: Vec<Validator> =
            self.list.iter().filter(|v| fresh.binary_search(&v.index).is_err()).cloned().collect();
        for index in fresh {
            list.extend(current(state, index).filter(|v| v.bond > 0));
        }
        Set::new(list)
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    fn place(&self, index: u32) -> Option<usize> {
        self.list.binary_search_by_key(&index, |v| v.index).ok()
    }

    pub fn get(&self, index: u32) -> Option<&Validator> {
        self.list.get(self.place(index)?)
    }

    /// The validator that signs with a key.
    pub fn find(&self, public: &[u8]) -> Option<&Validator> {
        self.list.iter().find(|v| v.key_hash == key_hash(public, &v.operator))
    }

    /// Picks the proposer of a round, with a chance in proportion to its bond.
    pub fn proposer(&self, seed: &H256, height: u64, round: u64) -> Option<&Validator> {
        if self.bond == 0 {
            return None;
        }
        let draw = keccak256_parts(&[b"yin proposer v1", seed, &height.to_be_bytes(), &round.to_be_bytes()]);
        let (draw, _) = halves(U256::from_be(&draw).rem(U256::from_u128(self.bond)));
        self.list.get(rules::pick(&self.bonds, draw))
    }
}

/// Checks a public key and a signature against a validator's key.
pub fn verify_signature(v: &Validator, message: &[u8; 40], signature: &[u8]) -> bool {
    signature.len() == leansphincs::PUBLIC_KEY_SIZE + leansphincs::SIGNATURE_SIZE
        && key_hash(&signature[..40], &v.operator) == v.key_hash
        && leansphincs::verify(&signature[..40], message, &signature[40..])
}

/// The votes for one checkpoint.
#[derive(Clone, Debug)]
struct Poll {
    target: Checkpoint,
    /// Who may vote: the validators after the checkpoint.
    set: Arc<Set>,
    /// What all votes earn together.
    amount: U256,
    /// Who has voted, one bit for each place in the set.
    voted: Vec<u64>,
    /// The bonds behind the votes, by the epoch of their source.
    bonds: Vec<(u64, u128)>,
}

impl Poll {
    fn has_voted(&self, place: usize) -> bool {
        self.voted.get(place / 64).is_some_and(|w| w >> (place % 64) & 1 == 1)
    }
}

/// What a chain of blocks has justified and finalized.
#[derive(Clone, Debug)]
pub struct Finality {
    pub finalized: Checkpoint,
    pub justified: Checkpoint,
    /// The height of the next checkpoint.
    pub next: u64,
    /// Justified checkpoints that a vote can still begin from.
    links: Vec<Checkpoint>,
    /// The latest checkpoints, oldest first.
    polls: Vec<Arc<Poll>>,
}

impl Finality {
    pub fn genesis(hash: H256, set: Arc<Set>) -> Finality {
        let g = Checkpoint { epoch: 0, number: 0, hash };
        let next = rules::epoch_blocks(set.len() as u64);
        let poll = Poll { target: g, set, amount: U256::ZERO, voted: Vec::new(), bonds: Vec::new() };
        Finality { finalized: g, justified: g, next, links: vec![g], polls: vec![Arc::new(poll)] }
    }

    /// What an old block had made final. Nobody votes from there any more.
    pub fn past(finalized: Checkpoint, justified: Checkpoint, next: u64, set: Arc<Set>) -> Finality {
        let poll = Poll { target: justified, set, amount: U256::ZERO, voted: Vec::new(), bonds: Vec::new() };
        Finality { finalized, justified, next, links: vec![justified], polls: vec![Arc::new(poll)] }
    }

    /// The latest checkpoint.
    pub fn latest(&self) -> Checkpoint {
        self.polls[self.polls.len() - 1].target
    }

    fn poll(&self, target: &Checkpoint) -> Option<usize> {
        self.polls.iter().position(|p| p.target == *target)
    }

    /// Who can vote for a checkpoint, if it is still open.
    pub fn voter(&self, vote: &Vote) -> Option<&Validator> {
        self.polls[self.poll(&vote.target)?].set.get(vote.validator)
    }

    /// Whether a vote could still count. This doesn't check its signature. A
    /// target that is open is on the chain, and so is a source that is justified.
    pub fn accepts(&self, vote: &Vote) -> bool {
        let poll = match self.poll(&vote.target) {
            Some(i) => &self.polls[i],
            None => return false,
        };
        vote.source.epoch < vote.target.epoch
            && self.links.contains(&vote.source)
            && poll.set.place(vote.validator).is_some_and(|p| !poll.has_voted(p))
    }

    /// Counts a vote that `accepts` has let through. Returns what it earns.
    pub fn count(&mut self, vote: &Vote) -> U256 {
        let at = match self.poll(&vote.target) {
            Some(i) => i,
            None => return U256::ZERO,
        };
        let mut poll = Poll::clone(&self.polls[at]);
        let place = match poll.set.place(vote.validator) {
            Some(p) => p,
            None => return U256::ZERO,
        };
        if poll.voted.is_empty() {
            poll.voted = vec![0; poll.set.len().div_ceil(64)];
        }
        poll.voted[place / 64] |= 1 << (place % 64);
        let voter = &poll.set.list[place];
        let all = poll.set.units;
        let earned = if all.is_zero() { U256::ZERO } else { poll.amount.wmul(voter.units).div(all) };
        let source = vote.source.epoch;
        let had = poll.bonds.iter().find(|b| b.0 == source).map_or(0, |b| b.1);
        let behind = had.saturating_add(voter.bond);
        poll.bonds.retain(|b| b.0 != source);
        poll.bonds.push((source, behind));
        let enough = rules::two_thirds(behind, poll.set.bond);
        self.polls[at] = Arc::new(poll);
        if enough {
            if !self.links.contains(&vote.target) {
                self.links.push(vote.target);
            }
            if vote.target.epoch > self.justified.epoch {
                self.justified = vote.target;
            }
            if rules::finalizes(source, vote.target.epoch) && source > self.finalized.epoch {
                self.finalized = vote.source;
            }
        }
        earned
    }

    /// Notes that a block is a checkpoint, with the validators after it and
    /// with what the votes for it earn.
    pub fn close(&mut self, number: u64, hash: H256, set: Arc<Set>, amount: U256) {
        let target = Checkpoint { epoch: self.latest().epoch + 1, number, hash };
        self.next = number + rules::epoch_blocks(set.len() as u64);
        self.polls.push(Arc::new(Poll { target, set, amount, voted: Vec::new(), bonds: Vec::new() }));
        if self.polls.len() as u64 > OPEN_EPOCHS {
            self.polls.remove(0);
        }
        // Votes for the open checkpoints may come from before the final one.
        let floor = self.finalized.epoch.min(self.polls[0].target.epoch.saturating_sub(1));
        self.links.retain(|c| c.epoch >= floor);
    }

    /// The vote that a validator should sign now: for the latest checkpoint with
    /// some blocks on top, from the latest justified one before it.
    pub fn ballot(&self, validator: u32, height: u64, depth: u64) -> Option<Vote> {
        let poll = self.polls.iter().rev().find(|p| p.target.number + depth <= height)?;
        poll.set.place(validator)?;
        let source = self.links.iter().filter(|c| c.epoch < poll.target.epoch).max_by_key(|c| c.epoch)?;
        Some(Vote { validator, source: *source, target: poll.target, signature: Vec::new() })
    }
}

/// Whether two votes of one validator break a rule: they have different
/// targets for one epoch, or one surrounds the other.
pub fn conflict(a: &Vote, b: &Vote) -> bool {
    let same = a.target.hash == b.target.hash;
    a.validator == b.validator
        && rules::votes_clash(a.source.epoch, a.target.epoch, b.source.epoch, b.target.epoch, same)
}

/// Whether two headers have the same proposer, height and round.
pub fn double_proposal(a: &Header, b: &Header) -> bool {
    a.is_stake() && b.is_stake() && a != b && a.number == b.number && a.nonce == b.nonce && a.mix == b.mix
}

/// The validator that evidence convicts, if it holds and there still is a bond
/// to burn.
pub fn convict(evidence: &Evidence, staking: Option<&Account>, chain_id: u64) -> Option<Validator> {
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
    let v = validator(staking?, index).filter(|v| v.slashed == 0 && v.risk > 0)?;
    for (message, signature) in signed {
        if !verify_signature(&v, &message, signature) {
            return None;
        }
    }
    Some(v)
}

/// The proposer's signature over a proof-of-stake block.
pub fn verify_seal(block: &Block, v: &Validator, chain_id: u64) -> bool {
    verify_signature(v, &crate::block::seal_message(chain_id, &block.header.hash()), &block.seal)
}

// Writing the contract

/// The last day on which something begins or ends for a validator.
pub fn last_change(state: &mut State) -> u64 {
    state.sload(&STAKING, &slot(LAST_CHANGE)).sat_u64()
}

/// Lets bonds and shares begin and stop to count with a day. Returns the
/// validators that this is about.
pub fn open_day(state: &mut State, day: u64) -> Vec<u32> {
    let list = entry(slot(LISTED), slot(day));
    let count = state.sload(&STAKING, &list).sat_u64();
    let mut out = Vec::new();
    for i in 0..count {
        let index = state.sload(&STAKING, &first_of(list).wadd(slot(i))).sat_u64() as u32;
        let v = match current(state, index) {
            Some(v) => v,
            None => continue,
        };
        out.push(index);
        let at = entry(entry(slot(PER_UNIT_AT), slot(index as u64)), slot(day));
        state.sstore(&STAKING, &at, v.per_unit);
        if v.slashed != 0 {
            continue;
        }
        let change = entry(entry(slot(CHANGES), slot(index as u64)), slot(day));
        let mut word = |n: u64| halves(state.sload(&STAKING, &change.wadd(slot(n))));
        let ((bond_in, bond_out), (units_in, units_out), (release, _)) = (word(0), word(1), word(2));
        let (mut bond, mut units, mut risk) = (0, U256::ZERO, 0);
        if day < v.until {
            bond = v.bond.saturating_add(bond_in).saturating_sub(bond_out);
            units = v.units.wadd(U256::from_u128(units_in)).wsub(U256::from_u128(units_out));
            risk = v.risk.saturating_add(bond_in).saturating_sub(release);
        } else if day < v.until + RELEASE {
            // It is closed. What would have begun after that never does.
            risk = v.risk.saturating_sub(release);
        }
        state.sstore(&STAKING, &validator_slot(index, 1), join(bond, risk));
        state.sstore(&STAKING, &validator_slot(index, 2), units);
    }
    out
}

/// Puts the reward of a proof-of-stake block into the pot for the next votes.
pub fn earn(state: &mut State, reward: U256) {
    let pot = state.sload(&STAKING, &slot(POT));
    state.sstore(&STAKING, &slot(POT), pot.wadd(reward));
    state.credit(&STAKING, reward);
}

/// Makes the pot what the votes for a new checkpoint can earn. Returns that,
/// and what the votes for an old one have left, which is burned.
pub fn close_epoch(state: &mut State, epoch: u64) -> (U256, U256) {
    let at = slot(OWED + epoch % OPEN_EPOCHS);
    let (pot, left) = (state.sload(&STAKING, &slot(POT)), state.sload(&STAKING, &at));
    state.sstore(&STAKING, &at, pot);
    state.sstore(&STAKING, &slot(POT), U256::ZERO);
    state.debit(&STAKING, left);
    (pot, left)
}

/// Pays for a vote: a part to whoever put it into a block, the operator's fee,
/// and the rest to all stakes behind the validator, by their shares.
pub fn pay_vote(state: &mut State, vote: &Vote, earned: U256, maker: &Address) {
    let at = slot(OWED + vote.target.epoch % OPEN_EPOCHS);
    let owed = state.sload(&STAKING, &at);
    let earned = earned.min(owed);
    let v = match current(state, vote.validator) {
        Some(v) if !v.units.is_zero() && !earned.is_zero() => v,
        _ => return,
    };
    state.sstore(&STAKING, &at, owed.wsub(earned));
    let tip = earned.div(slot(INCLUDER_PART));
    state.debit(&STAKING, tip);
    state.credit(maker, tip);
    let rest = earned.wsub(tip);
    let fee = rest.wmul(slot(v.fee)).div(slot(10_000));
    let each = rest.wsub(fee).shl(96).div(v.units);
    state.sstore(&STAKING, &validator_slot(v.index, 3), v.per_unit.wadd(each));
    state.sstore(&STAKING, &validator_slot(v.index, 4), v.fees.wadd(fee));
}

/// Burns all bonds behind a validator. Returns how many coins that were.
pub fn slash(state: &mut State, v: &Validator, today: u64) -> U256 {
    let packed = state.sload(&STAKING, &validator_slot(v.index, 0));
    state.sstore(&STAKING, &validator_slot(v.index, 0), packed.wadd(slot(today).shl(216)));
    state.sstore(&STAKING, &validator_slot(v.index, 1), U256::ZERO);
    state.sstore(&STAKING, &validator_slot(v.index, 2), U256::ZERO);
    let burned = U256::from_u128(v.risk);
    state.debit(&STAKING, burned);
    burned
}

/// What genesis writes into the contract for its validators, and their bonds.
/// They act from the first block on, with the stakes 1, 2 and so on.
pub fn genesis(config: &Config) -> (Vec<(U256, U256)>, U256) {
    let mut out = Vec::new();
    let count = config.validators.len() as u64;
    if count == 0 {
        return (out, U256::ZERO);
    }
    let end = 1 + shares::MAX_DAYS;
    let bond = config.genesis_bond();
    let half = halves(bond).0;
    let units = shares::units(config.genesis_stake, shares::MAX_DAYS);
    out.push((slot(LAST_CHANGE), slot(end + RELEASE)));
    out.push((slot(VALIDATORS), slot(count)));
    for day in [end, end + RELEASE] {
        out.push((entry(slot(LISTED), slot(day)), slot(count)));
    }
    for (i, (operator, key)) in config.validators.iter().enumerate() {
        let (index, id) = (i as u32, i as u64 + 1);
        let word = |n: u64| validator_slot(index, n);
        out.push((word(0), U256::from_address(operator).wadd(slot(end).shl(176))));
        out.push((word(1), join(half, half)));
        out.push((word(2), units));
        out.push((word(5), U256::from_be(key)));
        out.push((word(6), slot(id)));
        let changes = entry(slot(CHANGES), slot(i as u64));
        let (last, free) = (entry(changes, slot(end)), entry(changes, slot(end + RELEASE)));
        let listed = U256::ONE.shl(128);
        out.push((last, join(0, half)));
        out.push((last.wadd(slot(1)), units.shl(128)));
        out.push((last.wadd(slot(2)), listed));
        out.push((free.wadd(slot(2)), listed.wadd(bond)));
        for day in [end, end + RELEASE] {
            out.push((first_of(entry(slot(LISTED), slot(day))).wadd(slot(i as u64)), slot(i as u64)));
        }
        let position = entry(slot(POSITIONS), slot(id));
        // Owner (160 bits), validator (32) and the first day (40).
        let packed = U256::from_address(operator).wadd(slot(i as u64).shl(160)).wadd(slot(1).shl(192));
        out.push((position, packed));
        out.push((position.wadd(slot(1)), bond.wadd(units.shl(128))));
        let place = config.validators[..i].iter().filter(|v| v.0 == *operator).count() as u64;
        out.push((position.wadd(slot(3)), slot(end).wadd(slot(place).shl(40))));
        let list = entry(slot(LISTS), U256::from_address(operator));
        out.push((list, slot(place + 1)));
        out.push((first_of(list).wadd(slot(place)), slot(id)));
    }
    (out, bond.wmul(slot(count)))
}

// Reading positions

/// A stake that validates, or has done so and still has its bond here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pub id: u64,
    pub owner: Address,
    pub validator: u32,
    /// The first day that counts, and the first one that no longer does.
    pub first: u64,
    pub last: u64,
    pub bond: U256,
    pub units: U256,
}

pub fn position(staking: &Account, id: u64) -> Option<Position> {
    let at = entry(slot(POSITIONS), slot(id));
    let packed = staking.slot(&at);
    if packed.is_zero() {
        return None;
    }
    let high = packed.shr(160).0[0];
    let (bond, units) = halves(staking.slot(&at.wadd(slot(1))));
    Some(Position {
        id,
        owner: packed.to_address(),
        validator: high as u32,
        first: packed.shr(192).0[0] & ((1 << 40) - 1),
        last: staking.slot(&at.wadd(slot(3))).0[0] & ((1 << 40) - 1),
        bond: U256::from_u128(bond),
        units: U256::from_u128(units),
    })
}

/// Up to `most` positions of an account.
pub fn positions_of(staking: &Account, owner: &Address, most: u64) -> Vec<Position> {
    let list = entry(slot(LISTS), U256::from_address(owner));
    let count = staking.slot(&list).sat_u64().min(most);
    let first = first_of(list);
    (0..count).filter_map(|i| position(staking, staking.slot(&first.wadd(slot(i))).sat_u64())).collect()
}

/// Whether a stake belonged to an operator that was slashed.
pub fn is_banned(staking: &Account, id: u64) -> bool {
    !staking.slot(&entry(slot(BANNED), slot(id))).is_zero()
}

/// The least bond for a stake of this amount.
pub fn least_bond(amount: U256, operator: bool) -> U256 {
    let part = amount.wadd(slot(BOND_PART - 1)).div(slot(BOND_PART));
    if operator { part.max(MIN_BOND) } else { part }
}
