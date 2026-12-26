//! What happened to an account, found by going back through the blocks.

use crate::account::Address;
use crate::chain::{Chain, Entry};
use crate::trie::H256;
use crate::u256::U256;
use std::sync::Arc;

/// The most blocks that one search goes through.
const MAX_BLOCKS: u64 = 20_000;
/// keccak256("Transfer(address,address,uint256)")
pub const TRANSFER: H256 = [
    0xdd, 0xf2, 0x52, 0xad, 0x1b, 0xe2, 0xc8, 0x9b, 0x69, 0xc2, 0xb0, 0x68, 0xfc, 0x37, 0x8d, 0xaa, 0x95, 0x2b, 0xa7,
    0xf1, 0x63, 0xc4, 0xa1, 0x16, 0x28, 0xf5, 0x5a, 0x4d, 0xf5, 0x23, 0xb3, 0xef,
];

/// Whether a transaction names an account: as its sender, payer or target, as
/// the contract that it made, or in an event.
pub fn touches(e: &Entry, i: usize, who: &Address) -> bool {
    let (tx, receipt) = (&e.block.txs[i], &e.receipts[i]);
    let topic = U256::from_address(who).to_be();
    tx.sender == *who
        || receipt.payer == *who
        || receipt.created == Some(*who)
        || tx.frames.iter().any(|f| f.target == Some(*who))
        || receipt.logs.iter().any(|l| l.address == *who || l.topics.contains(&topic))
}

pub struct Found {
    pub list: Vec<(Arc<Entry>, usize)>,
    /// The block to go on from.
    pub next: Option<u64>,
}

/// An account's transactions from block `from` downwards. It stops after the
/// block in which there are `enough`.
pub fn search(chain: &Chain, who: &Address, from: Option<u64>, enough: usize) -> Found {
    let head = chain.head().block.header.number;
    let start = from.unwrap_or(head).min(head);
    let mut list = Vec::new();
    let mut n = start;
    loop {
        if let Some(e) = if chain.is_bare(n) { None } else { chain.at(n) } {
            for i in (0..e.block.txs.len()).rev() {
                if touches(&e, i, who) {
                    list.push((e.clone(), i));
                }
            }
        }
        if n == 0 {
            return Found { list, next: None };
        }
        n -= 1;
        if list.len() >= enough || start - n >= MAX_BLOCKS {
            return Found { list, next: Some(n) };
        }
    }
}

/// A token's transfer: the token, from, to and the amount or the ID.
pub struct Transfer {
    pub token: Address,
    pub from: Address,
    pub to: Address,
    pub amount: U256,
    /// Whether the amount is the ID of an ERC-721 token.
    pub unique: bool,
}

/// The token transfers of a transaction that has run.
pub fn transfers(e: &Entry, i: usize) -> Vec<Transfer> {
    let mut out = Vec::new();
    for l in &e.receipts[i].logs {
        if l.topics.first() != Some(&TRANSFER) || !matches!(l.topics.len(), 3 | 4) {
            continue;
        }
        let unique = l.topics.len() == 4;
        if !unique && l.data.len() != 32 {
            continue;
        }
        out.push(Transfer {
            token: l.address,
            from: U256::from_be(&l.topics[1]).to_address(),
            to: U256::from_be(&l.topics[2]).to_address(),
            amount: U256::from_be(if unique { &l.topics[3] } else { &l.data }),
            unique,
        });
    }
    out
}
