//! Transactions that wait for a block.

use crate::state::Address;
use crate::trie::H256;
use crate::tx::Tx;
use crate::u256::U256;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const MAX_TXS: usize = 8192;
const MAX_PER_SENDER: usize = 64;

#[derive(Default)]
pub struct Pool {
    by_sender: HashMap<Address, BTreeMap<u64, Arc<Tx>>>,
    by_hash: HashMap<H256, Arc<Tx>>,
}

impl Pool {
    pub fn get(&self, hash: &H256) -> Option<&Arc<Tx>> {
        self.by_hash.get(hash)
    }

    pub fn len(&self) -> usize {
        self.by_hash.len()
    }

    pub fn all(&self) -> Vec<Arc<Tx>> {
        self.by_hash.values().cloned().collect()
    }

    /// Adds a transaction that has passed the chain's checks. One that takes
    /// the place of another has to pay a tenth more.
    pub fn add(&mut self, tx: Arc<Tx>) -> Result<(), &'static str> {
        if self.by_hash.contains_key(&tx.hash) {
            return Err("already known");
        }
        let queue = self.by_sender.entry(tx.sender).or_default();
        let old = queue.get(&tx.nonce).cloned();
        match &old {
            Some(o) => {
                let least = |v: U256| v.wadd(v.div(U256::from_u64(10)));
                if tx.fee < least(o.fee) || tx.tip < least(o.tip) {
                    return Err("replacement transaction underpriced");
                }
            }
            None => {
                if self.by_hash.len() >= MAX_TXS || queue.len() >= MAX_PER_SENDER {
                    return Err("txpool is full");
                }
            }
        }
        queue.insert(tx.nonce, tx.clone());
        if let Some(o) = old {
            self.by_hash.remove(&o.hash);
        }
        self.by_hash.insert(tx.hash, tx);
        Ok(())
    }

    pub fn remove(&mut self, tx: &Tx) {
        let emptied = match self.by_sender.get_mut(&tx.sender) {
            None => false,
            Some(queue) => {
                if queue.get(&tx.nonce).is_some_and(|t| t.hash == tx.hash) {
                    queue.remove(&tx.nonce);
                }
                queue.is_empty()
            }
        };
        if emptied {
            self.by_sender.remove(&tx.sender);
        }
        self.by_hash.remove(&tx.hash);
    }

    /// Drops what can no longer run.
    pub fn retain(&mut self, keep: impl Fn(&Tx) -> bool) {
        let mut stale = Vec::new();
        for tx in self.by_hash.values() {
            if !keep(tx) {
                stale.push(tx.clone());
            }
        }
        for tx in stale {
            self.remove(&tx);
        }
    }

    /// The nonce after the sender's last waiting transaction that has no gap
    /// before it.
    pub fn next_nonce(&self, sender: &Address, from: u64) -> u64 {
        let mut nonce = from;
        if let Some(queue) = self.by_sender.get(sender) {
            while queue.contains_key(&nonce) {
                nonce += 1;
            }
        }
        nonce
    }

    /// Each sender's transactions, in order.
    pub fn queues(&self) -> Vec<Vec<Arc<Tx>>> {
        self.by_sender.values().map(|q| q.values().cloned().collect()).collect()
    }
}
