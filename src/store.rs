//! Blocks on disk, which is also what a node starts from. New ones go to files of
//! about three hours each. Once such a file is two weeks old, its blocks move to
//! one long file, without their signatures: those are most of a block's bytes,
//! and nobody needs them any more. An archive keeps all files as they are.
//!
//! What the node worked out about a block, such as its receipts, goes to another
//! file once the block is too old to matter for new ones, and the block leaves
//! the memory. That file is made anew at each start.

use crate::battle::Launch;
use crate::block::{Block, Checkpoint, Receipt};
use crate::chain::Entry;
use crate::rlp::{self, Item};
use crate::stake::{Finality, Set};
use crate::term;
use crate::trie::H256;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

/// How many blocks a file takes before the next one begins.
const PART: u64 = 1024;
/// Where a block is: the number of its file, and then how far into it.
const OFFSET_BITS: u32 = 40;

fn file_of(place: u64) -> u64 {
    place >> OFFSET_BITS
}

fn offset(place: u64) -> u64 {
    place & ((1 << OFFSET_BITS) - 1)
}

/// One file of blocks. Number 0 is the long one.
struct Part {
    number: u64,
    /// How long it is.
    end: u64,
    blocks: u64,
    /// When its newest block was made.
    newest: u64,
}

/// Where a block that is only on disk lies.
struct Place {
    block: u64,
    rest: u64,
    set: Arc<Set>,
    /// It has no transactions.
    bare: bool,
}

pub struct Store {
    path: String,
    /// The first is the long file, and the last takes new blocks.
    parts: Vec<Part>,
    /// How many blocks a file takes.
    pub part: u64,
    /// The most bytes that all files may have.
    most: u64,
    rest: File,
    rest_end: u64,
    /// Blocks 1, 2 and so on of the chain, as far as they are only here.
    old: Vec<Place>,
    /// How many of them are in the long file.
    settled: usize,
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
    /// `path` is the long file. The others have its name and a number.
    pub fn new(path: &str, most: u64) -> std::io::Result<Store> {
        let how = |fresh: bool| {
            let mut o = std::fs::OpenOptions::new();
            o.read(true).write(true).create(true).truncate(fresh);
            o
        };
        how(false).open(path)?;
        Ok(Store {
            path: String::from(path),
            parts: Vec::new(),
            part: PART,
            most,
            rest: how(true).open(format!("{}.receipts", path))?,
            rest_end: 0,
            old: Vec::new(),
            settled: 0,
            numbers: HashMap::new(),
            full: false,
        })
    }

    /// The numbers of the files that there are.
    pub fn files(&self) -> std::io::Result<Vec<u64>> {
        let (dir, name) = self.path.rsplit_once('/').unwrap_or((".", &self.path));
        let mut out = vec![0];
        for f in std::fs::read_dir(if dir.is_empty() { "/" } else { dir })? {
            let file = f?.file_name();
            let number = file.to_str().and_then(|f| f.strip_prefix(name)).and_then(|f| f.strip_prefix('.'));
            if let Some(n) = number.and_then(|n| n.parse::<u64>().ok()).filter(|n| *n > 0) {
                out.push(n);
            }
        }
        out.sort_unstable();
        Ok(out)
    }

    pub fn name(&self, number: u64) -> String {
        if number == 0 { self.path.clone() } else { format!("{}.{}", self.path, number) }
    }

    /// The file whose blocks come next, or a new one.
    pub fn begin(&mut self, number: u64) {
        self.parts.push(Part { number, end: 0, blocks: 0, newest: 0 });
    }

    /// Notes a block that the last file has. Returns where it is.
    pub fn found(&mut self, len: usize, time: u64) -> u64 {
        let p = match self.parts.last_mut() {
            Some(p) => p,
            None => return 0,
        };
        let at = p.end;
        p.end += 4 + len as u64;
        p.blocks += 1;
        p.newest = p.newest.max(time);
        (p.number << OFFSET_BITS) | at
    }

    /// Cuts off what follows the last good block of the last file.
    pub fn trim(&mut self) -> std::io::Result<()> {
        let (number, end) = match self.parts.last() {
            Some(p) => (p.number, p.end),
            None => return Ok(()),
        };
        if end == 0 && number > 0 {
            self.parts.pop();
            return std::fs::remove_file(self.name(number));
        }
        std::fs::OpenOptions::new().write(true).open(self.name(number))?.set_len(end)
    }

    fn write_block(&mut self, encoded: &[u8]) -> std::io::Result<()> {
        if self.size() + encoded.len() as u64 > self.most {
            return Err(std::io::Error::other("the files have reached their limit"));
        }
        let last = self.parts.last().map_or((0, 0), |p| (p.number, p.blocks));
        if last.0 == 0 || last.1 >= self.part {
            File::create(self.name(last.0 + 1))?;
            self.begin(last.0 + 1);
        }
        let (number, end) = self.parts.last().map_or((0, 0), |p| (p.number, p.end));
        write(&std::fs::OpenOptions::new().write(true).open(self.name(number))?, end, encoded)
    }

    /// Writes a new block. Returns where it is, or None if the disk is full.
    pub fn append(&mut self, encoded: &[u8], time: u64) -> Option<u64> {
        if self.full {
            return None;
        }
        if let Err(e) = self.write_block(encoded) {
            term::note(&format!("can't write blocks to disk any more, so a restart will load them from other nodes: {}", e));
            let _ = self.trim();
            self.full = true;
            return None;
        }
        Some(self.found(encoded.len(), time))
    }

    /// How many bytes all files have.
    pub fn size(&self) -> u64 {
        self.parts.iter().map(|p| p.end).sum::<u64>() + self.rest_end
    }

    /// Whether the disk or the limit is reached.
    pub fn is_full(&self) -> bool {
        self.full
    }

    /// Moves the blocks of the oldest file to the long one, without their
    /// signatures, if all of them are from before a time. `next` is where the
    /// oldest block is that the memory still has. Returns whether it did.
    pub fn settle(&mut self, before: u64, next: Option<u64>) -> bool {
        if self.full || self.parts.len() < 3 || self.parts[1].newest >= before {
            return false;
        }
        let number = self.parts[1].number;
        if next.is_none_or(|p| file_of(p) <= number) {
            return false;
        }
        while self.old.get(self.settled).is_some_and(|p| file_of(p.block) == 0) {
            self.settled += 1;
        }
        match self.move_blocks(number) {
            Ok((places, end)) => {
                for p in places {
                    self.old[self.settled].block = p;
                    self.settled += 1;
                }
                self.parts[0].end = end;
                self.parts.remove(1);
                let _ = std::fs::remove_file(self.name(number));
                true
            }
            Err(e) => {
                term::note(&format!("can't make old blocks smaller: {}", e));
                if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&self.path) {
                    let _ = f.set_len(self.parts[0].end);
                }
                self.full = true;
                false
            }
        }
    }

    /// Copies the chain's blocks of a file to the end of the long one. Those of
    /// forks stay behind. Returns where they are, and how long the file is then.
    fn move_blocks(&self, number: u64) -> std::io::Result<(Vec<u64>, u64)> {
        let from = File::open(self.name(number))?;
        let mut to = std::fs::OpenOptions::new().write(true).open(&self.path)?;
        let mut end = self.parts[0].end;
        to.seek(SeekFrom::Start(end))?;
        let mut out = BufWriter::new(to);
        let mut places = Vec::new();
        for p in self.old[self.settled..].iter().take_while(|p| file_of(p.block) == number) {
            let block = read(&from, offset(p.block)).and_then(|b| Block::decode(&b));
            let small = block.ok_or_else(|| std::io::Error::other("a block is damaged"))?.encode_stripped();
            out.write_all(&(small.len() as u32).to_be_bytes())?;
            out.write_all(&small)?;
            places.push(end);
            end += 4 + small.len() as u64;
        }
        out.flush()?;
        out.get_ref().sync_data()?;
        Ok((places, end))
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
        let file = File::open(self.name(file_of(place.block))).ok()?;
        let block = Block::decode(&read(&file, offset(place.block))?)?;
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
        self.settled = self.settled.min(self.old.len());
        self.numbers.retain(|_, n| *n < number);
    }
}
