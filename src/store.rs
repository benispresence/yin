//! Old blocks on disk. All blocks are in one file, and that is also what a node
//! starts from. What it worked out about them, such as their receipts, goes to a
//! second file once they are too old to matter for new blocks, and they leave
//! the memory. The second file is made anew at each start.

use crate::battle::Launch;
use crate::block::{Block, Checkpoint, Receipt};
use crate::chain::Entry;
use crate::rlp::{self, Item};
use crate::stake::{Finality, Set};
use crate::term;
use crate::trie::H256;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::Arc;

/// Where a block that is only on disk lies in the two files.
struct Place {
    block: u64,
    rest: u64,
    set: Arc<Set>,
    /// It has no transactions.
    bare: bool,
}

pub struct Store {
    blocks: File,
    /// How long the file of blocks is.
    end: u64,
    rest: File,
    rest_end: u64,
    /// Blocks 1, 2 and so on of the chain, as far as they are only here.
    old: Vec<Place>,
    numbers: HashMap<H256, u64>,
    /// The disk took no more. From then on, blocks stay in memory.
    full: bool,
}

fn write(file: &File, at: u64, data: &[u8]) -> std::io::Result<()> {
    let mut f = file;
    f.seek(SeekFrom::Start(at))?;
    let mut record = (data.len() as u32).to_be_bytes().to_vec();
    record.extend_from_slice(data);
    f.write_all(&record)
}

fn read(file: &File, at: u64) -> Option<Vec<u8>> {
    let mut f = file;
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut len = [0u8; 4];
    f.read_exact(&mut len).ok()?;
    let mut data = Vec::new();
    let len = u32::from_be_bytes(len) as u64;
    f.take(len).read_to_end(&mut data).ok()?;
    if data.len() as u64 == len { Some(data) } else { None }
}

fn put_point(out: &mut Vec<u8>, c: &Checkpoint) {
    rlp::put_u64(out, c.epoch);
    rlp::put_u64(out, c.number);
    rlp::put_bytes(out, &c.hash);
}

fn point(i: &[Item]) -> Option<Checkpoint> {
    Some(Checkpoint { epoch: i[0].u64()?, number: i[1].u64()?, hash: i[2].array()? })
}

impl Store {
    /// `blocks` is read already, and good up to `end`.
    pub fn new(blocks: File, rest: File) -> Store {
        Store { blocks, end: 0, rest, rest_end: 0, old: Vec::new(), numbers: HashMap::new(), full: false }
    }

    /// Notes a block that the file has already. Returns where it is.
    pub fn found(&mut self, len: usize) -> u64 {
        let at = self.end;
        self.end += 4 + len as u64;
        at
    }

    /// Cuts off what follows the last good block.
    pub fn trim(&mut self) -> std::io::Result<()> {
        self.blocks.set_len(self.end)
    }

    /// Writes a new block. Returns where it is, or None if the disk is full.
    pub fn append(&mut self, encoded: &[u8]) -> Option<u64> {
        if self.full {
            return None;
        }
        if let Err(e) = write(&self.blocks, self.end, encoded) {
            term::note(&format!("can't write blocks to disk any more, so a restart will load them from other nodes: {}", e));
            let _ = self.trim();
            self.full = true;
            return None;
        }
        Some(self.found(encoded.len()))
    }

    /// The next block of the chain that could leave the memory.
    pub fn next(&self) -> u64 {
        self.old.len() as u64 + 1
    }

    pub fn number(&self, hash: &H256) -> Option<u64> {
        self.numbers.get(hash).copied()
    }

    /// Whether an old block has no transactions, without reading it.
    pub fn is_bare(&self, number: u64) -> bool {
        number.checked_sub(1).and_then(|i| self.old.get(i as usize)).is_some_and(|p| p.bare)
    }

    /// Takes the next block of the chain over from the memory.
    pub fn put(&mut self, e: &Entry) -> bool {
        let block = match e.place {
            Some(p) if !self.full && e.block.header.number == self.next() => p,
            _ => return false,
        };
        let mut p = Vec::new();
        rlp::put_u64(&mut p, e.size as u64);
        for v in [&e.total_difficulty, &e.work, &e.reward, &e.burned] {
            rlp::put_u256(&mut p, v);
        }
        rlp::put_u64(&mut p, e.silence);
        put_point(&mut p, &e.finality.finalized);
        put_point(&mut p, &e.finality.justified);
        rlp::put_u64(&mut p, e.finality.next);
        let mut receipts = Vec::new();
        for r in &e.receipts {
            receipts.extend_from_slice(&r.save());
        }
        p.extend_from_slice(&rlp::list(&receipts));
        let mut launch = Vec::new();
        if let Some(l) = &e.launch {
            rlp::put_u64(&mut launch, l.id);
            rlp::put_bytes(&mut launch, &l.token);
            rlp::put_bytes(&mut launch, &l.pool);
        }
        p.extend_from_slice(&rlp::list(&launch));
        let record = rlp::list(&p);
        if write(&self.rest, self.rest_end, &record).is_err() {
            self.full = true;
            return false;
        }
        self.numbers.insert(e.hash, e.block.header.number);
        self.old.push(Place { block, rest: self.rest_end, set: e.set.clone(), bare: e.block.txs.is_empty() });
        self.rest_end += 4 + record.len() as u64;
        true
    }

    /// Reads a block that has left the memory. Votes can't build on it any more.
    pub fn get(&self, number: u64) -> Option<Entry> {
        let place = self.old.get(usize::try_from(number.checked_sub(1)?).ok()?)?;
        let block = Block::decode(&read(&self.blocks, place.block)?)?;
        let rest = rlp::decode(&read(&self.rest, place.rest)?)?;
        let i = rest.list()?;
        if i.len() != 15 {
            return None;
        }
        let mut receipts = Vec::new();
        for r in i[13].list()? {
            receipts.push(Receipt::load(r)?);
        }
        let launch = match i[14].list()? {
            [id, token, pool] => Some(Launch { id: id.u64()?, token: token.array()?, pool: pool.array()? }),
            _ => None,
        };
        Some(Entry {
            launch,
            hash: block.header.hash(),
            block,
            size: i[0].u64()? as usize,
            total_difficulty: i[1].u256()?,
            work: i[2].u256()?,
            reward: i[3].u256()?,
            burned: i[4].u256()?,
            silence: i[5].u64()?,
            finality: Finality::past(point(&i[6..9])?, point(&i[9..12])?, i[12].u64()?, place.set.clone()),
            set: place.set.clone(),
            receipts,
            place: Some(place.block),
        })
    }

    /// Forgets the blocks from `number` on, as they are no longer on the chain.
    pub fn cut(&mut self, number: u64) {
        self.old.truncate(usize::try_from(number.saturating_sub(1)).unwrap_or(usize::MAX));
        self.numbers.retain(|_, n| *n < number);
    }
}
