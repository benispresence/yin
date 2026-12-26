//! Every stake that there has been, also those that are over. The contract
//! forgets a stake when it ends, so this follows the contract's events.

use crate::account::Address;
use crate::block::Receipt;
use crate::state::Account;
use crate::timestake::{self, Totals, TIME};
use crate::trie::H256;
use crate::u256::U256;

const START: &str = "StakeStart(uint256,address,uint256,uint256,uint256,uint256)";
const END: &str = "StakeEnd(uint256,address,uint256,uint256,uint256)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: u64,
    /// Who started it.
    pub owner: Address,
    pub amount: U256,
    pub units: U256,
    /// The first day that paid, and how many days it was for.
    pub first: u64,
    pub days: u64,
    pub ended: Option<Ended>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// Who got the coins.
    pub owner: Address,
    pub time: u64,
    pub payout: U256,
    pub penalty: U256,
}

impl Ended {
    /// What the owner got back of this amount.
    pub fn back(&self, amount: U256) -> U256 {
        amount.wadd(self.payout).checked_sub(self.penalty).unwrap_or(U256::ZERO)
    }
}

pub struct Ledger {
    /// Stake 1, 2 and so on.
    list: Vec<Record>,
    /// How many are over.
    pub over: usize,
    start: H256,
    end: H256,
}

impl Ledger {
    /// With the stakes that genesis gave, if there are any.
    pub fn new(contract: Option<&Account>) -> Ledger {
        let topic = |event: &str| crate::crypto::keccak::keccak256(event.as_bytes());
        let mut out = Ledger { list: Vec::new(), over: 0, start: topic(START), end: topic(END) };
        if let (Some(a), Some(t)) = (contract, Totals::read(contract)) {
            for s in (1..=t.last_id).filter_map(|id| timestake::stake(a, id)) {
                let (id, owner, amount, units, first, days) = (s.id, s.owner, s.amount, s.units, s.first, s.days);
                out.list.push(Record { id, owner, amount, units, first, days, ended: None });
            }
        }
        out
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn get(&self, id: u64) -> Option<&Record> {
        self.list.get(usize::try_from(id.checked_sub(1)?).ok()?)
    }

    /// All stakes, from the latest to the first.
    pub fn latest(&self) -> impl Iterator<Item = &Record> {
        self.list.iter().rev()
    }

    /// Adds what a new block of the chain did.
    pub fn add(&mut self, receipts: &[Receipt], time: u64) {
        for l in receipts.iter().flat_map(|r| &r.logs).filter(|l| l.address == TIME && l.topics.len() == 3) {
            let (id, owner) = (U256::from_be(&l.topics[1]).sat_u64(), U256::from_be(&l.topics[2]).to_address());
            let word = |i: usize| l.data.get(32 * i..32 * i + 32).map_or(U256::ZERO, U256::from_be);
            if l.topics[0] == self.start && id == self.list.len() as u64 + 1 {
                let (first, days) = (word(2).sat_u64(), word(3).sat_u64());
                self.list.push(Record { id, owner, amount: word(0), units: word(1), first, days, ended: None });
            } else if l.topics[0] == self.end {
                if let Some(r) = self.list.get_mut((id as usize).wrapping_sub(1)).filter(|r| r.ended.is_none()) {
                    r.ended = Some(Ended { owner, time, payout: word(1), penalty: word(2) });
                    self.over += 1;
                }
            }
        }
    }

    /// Takes back what a block did that is no longer on the chain. It must be the
    /// latest one that was added.
    pub fn remove(&mut self, receipts: &[Receipt]) {
        let logs: Vec<_> = receipts.iter().flat_map(|r| &r.logs).collect();
        for l in logs.iter().rev().filter(|l| l.address == TIME && l.topics.len() == 3) {
            let id = U256::from_be(&l.topics[1]).sat_u64();
            if l.topics[0] == self.start && id == self.list.len() as u64 {
                self.list.pop();
            } else if l.topics[0] == self.end {
                if let Some(r) = self.list.get_mut((id as usize).wrapping_sub(1)).filter(|r| r.ended.is_some()) {
                    r.ended = None;
                    self.over -= 1;
                }
            }
        }
    }
}
