//! Pictures: those of tokens, which the registry on the chain (`IMAGES`) names by
//! their hash, and those of collections (`COLLECTIONS`), which are folders on
//! IPFS. The chain has only the hashes, and a node has only the files that were
//! uploaded to it. Those it gives to everybody who asks, on IPFS too. All others
//! it gets when somebody looks at them, from nodes of Yin or from IPFS, and has
//! them in memory for a while. A file is what its hash says, whoever it comes
//! from. A node without room for pictures has nothing to do with them.

use crate::account::{Address, H256, IMAGES};
use crate::battle;
use crate::cid::{self, kind, Codec};
use crate::crypto::sha2::sha256;
use crate::folder::{self, Folder, Traits};
use crate::nft;
use crate::node::Node;
use crate::p2p;
use crate::state::World;
use crate::term;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

/// The largest picture, in bytes. Up to here a file is one block of IPFS.
pub const LARGEST: usize = 256 << 10;
/// How many megabytes of uploads a node keeps, unless its owner says otherwise.
pub const ROOM: u64 = 2048;
/// Pictures that anybody hands in and the chain doesn't have: how many bytes, and
/// for how long. The owner's can stay for as long too.
const WAITING_BYTES: usize = 8 << 20;
const WAITING_TIME: u64 = 86_400;
/// How many bytes of other people's files are in memory at most.
const CACHE: usize = 64 << 20;
/// How many files to ask for at a time, and to want at all.
pub const ASKED: usize = 16;
const WANTED: usize = 1024;
/// For how long to want a file that nobody asks for any more, in seconds.
const PATIENT: u64 = 300;
/// How many folders are open at once.
const OPEN: usize = 32;

/// What the chain has to do with a file that was uploaded here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Nothing yet.
    Draft,
    /// It names the file.
    Named,
    /// It names the folder that the file is in.
    Inside,
}

struct Held {
    size: u64,
    /// Without a disk, the files are in memory.
    data: Option<Arc<Vec<u8>>>,
    since: u64,
    part: Part,
}

/// What a file has to be.
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Picture(Codec),
    Folder,
    List(Codec),
}

struct Want {
    what: What,
    /// The folder that it is in. Whoever has that has the file too.
    within: Option<H256>,
    tries: u32,
    next: u64,
    /// When somebody last asked for it.
    asked: u64,
}

/// A file, or why there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found<T> {
    Here(T),
    /// It may come.
    Loading,
    /// There is no such file, or it isn't what it should be.
    Not,
}

impl<T> Found<T> {
    pub fn here(self) -> Option<T> {
        match self {
            Found::Here(x) => Some(x),
            _ => None,
        }
    }
}

pub struct Images {
    dir: Option<String>,
    /// How many bytes of uploads there can be, and how many there are.
    room: u64,
    used: u64,
    held: HashMap<H256, Held>,
    /// Uploads by anybody that the registry doesn't have yet.
    waiting: VecDeque<(u64, H256, Arc<Vec<u8>>)>,
    /// Files of others, each with the last turn in which it was of use.
    cache: HashMap<H256, (u64, Arc<Vec<u8>>)>,
    cached: usize,
    turn: u64,
    wanted: HashMap<H256, Want>,
    folders: HashMap<H256, Arc<Folder>>,
    traits: HashMap<H256, Option<Arc<Traits>>>,
    /// How much of the registry, of the collections and of the memes was read.
    read: u64,
    collections: u64,
    memes: HashMap<Address, u64>,
}

impl Images {
    /// With the uploads that are on the disk already.
    pub fn new(dir: Option<String>, megabytes: u64) -> Images {
        let mut out = Images {
            dir,
            room: megabytes << 20,
            used: 0,
            held: HashMap::new(),
            waiting: VecDeque::new(),
            cache: HashMap::new(),
            cached: 0,
            turn: 0,
            wanted: HashMap::new(),
            folders: HashMap::new(),
            traits: HashMap::new(),
            read: 0,
            collections: 0,
            memes: HashMap::new(),
        };
        let files = out.dir.as_ref().and_then(|d| std::fs::read_dir(d).ok());
        for f in files.into_iter().flatten().flatten() {
            let file = f.file_name().to_str().and_then(cid::read);
            if let (Some(file), Ok(m)) = (file, f.metadata()) {
                out.used += m.len();
                let since = crate::chain::now();
                out.held.insert(file, Held { size: m.len(), data: None, since, part: Part::Draft });
            }
        }
        out
    }

    pub fn set_room(&mut self, megabytes: u64) {
        self.room = megabytes << 20;
    }

    fn place(&self, file: &H256) -> Option<String> {
        self.dir.as_ref().map(|d| format!("{}/{}", d, cid::show(file)))
    }

    /// A file, if this node has it.
    pub fn get(&mut self, file: &H256) -> Option<Arc<Vec<u8>>> {
        if self.room == 0 {
            return None;
        }
        self.turn += 1;
        if let Some((turn, data)) = self.cache.get_mut(file) {
            *turn = self.turn;
            return Some(data.clone());
        }
        if let Some((.., data)) = self.waiting.iter().find(|w| w.1 == *file) {
            return Some(data.clone());
        }
        if let Some(data) = &self.held.get(file)?.data {
            return Some(data.clone());
        }
        let data = self.place(file).and_then(|p| std::fs::read(p).ok()).filter(|d| sha256(d) == *file);
        if data.is_none() {
            // The disk lost or changed it, so it has to come from others.
            self.drop(file);
        }
        data.map(Arc::new)
    }

    pub fn has(&self, file: &H256) -> bool {
        self.held.contains_key(file) || self.cache.contains_key(file) || self.waiting.iter().any(|w| w.1 == *file)
    }

    /// Whether it was uploaded here and the chain names it, or the folder it is in.
    pub fn is_listed(&self, file: &H256) -> bool {
        self.room > 0 && self.held.get(file).is_some_and(|h| h.part != Part::Draft)
    }

    /// What to announce on IPFS: whoever finds a folder there also finds its files.
    pub fn listed(&self) -> Vec<H256> {
        self.held.iter().filter(|h| h.1.part == Part::Named && self.room > 0).map(|h| *h.0).collect()
    }

    /// The files that no node of Yin has given so far: what to look for, which is
    /// the folder they are in or they themselves, and the file.
    pub fn missing(&self) -> Vec<(H256, H256, Codec)> {
        let late = self.wanted.iter().filter(|(_, w)| w.tries >= 2 && w.next != u64::MAX);
        let codec = |w: &What| match w {
            What::Picture(c) | What::List(c) => *c,
            What::Folder => Codec::Folder,
        };
        late.map(|(f, w)| (w.within.unwrap_or(*f), *f, codec(&w.what))).collect()
    }

    fn drop(&mut self, file: &H256) {
        if let Some(h) = self.held.remove(file) {
            self.used = self.used.saturating_sub(h.size);
            if let Some(p) = self.place(file) {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    /// Keeps a file that was uploaded here.
    fn keep(&mut self, file: &H256, data: Arc<Vec<u8>>, part: Part, now: u64) -> Result<(), &'static str> {
        if let Some(h) = self.held.get_mut(file) {
            h.since = now;
            return Ok(());
        }
        let size = data.len() as u64;
        if self.used + size > self.room {
            return Err("this node has no more room for pictures: start it with a larger --images");
        }
        let mut held = Held { size, data: Some(data), since: now, part };
        if let (Some(d), Some(p), Some(data)) = (&self.dir, self.place(file), &held.data) {
            // Under another name first, so that no half file has the right one.
            let half = format!("{}.part", p);
            let written = std::fs::create_dir_all(d).and_then(|_| std::fs::write(&half, &data[..])).and_then(|_| std::fs::rename(&half, &p));
            if let Err(e) = written {
                term::note(&format!("can't keep a picture: {}", e));
                return Err("the node can't write the picture to its disk");
            }
            held.data = None;
        }
        self.used += size;
        self.held.insert(*file, held);
        Ok(())
    }

    fn check(&self, data: &[u8]) -> Result<(), &'static str> {
        if self.room == 0 {
            return Err("this node keeps no pictures: it was started with --images 0");
        }
        if data.len() > LARGEST {
            return Err("the picture is too large: it can have 256 KB");
        }
        if kind(data).is_none() { Err("only PNG, JPEG, GIF and WebP pictures work") } else { Ok(()) }
    }

    /// Takes a file that somebody wants to use as an image. The node keeps it for
    /// a day, or for good once the registry has it.
    pub fn offer(&mut self, data: Vec<u8>, now: u64) -> Result<H256, &'static str> {
        self.check(&data)?;
        let file = sha256(&data);
        if !self.held.contains_key(&file) && !self.waiting.iter().any(|w| w.1 == file) {
            self.waiting.push_back((now, file, Arc::new(data)));
            let size = |w: &VecDeque<(u64, H256, Arc<Vec<u8>>)>| w.iter().map(|x| x.2.len()).sum::<usize>();
            while size(&self.waiting) > WAITING_BYTES || self.waiting.front().is_some_and(|w| w.0 + WAITING_TIME < now) {
                self.waiting.pop_front();
            }
        }
        Ok(file)
    }

    /// Takes a picture of a collection from the node's owner.
    pub fn add(&mut self, data: Vec<u8>, now: u64) -> Result<H256, &'static str> {
        self.check(&data)?;
        if kind(&data) != Some("image/jpeg") {
            return Err("the pictures of a collection are JPEG files");
        }
        let file = sha256(&data);
        self.keep(&file, Arc::new(data), Part::Draft, now)?;
        Ok(file)
    }

    /// Makes the folder of a collection from pictures that the owner has added.
    pub fn pack(&mut self, pictures: &[H256], traits: &Traits, now: u64) -> Result<H256, &'static str> {
        if pictures.is_empty() || pictures.len() > folder::MOST {
            return Err("a collection has 1 to 10,000 pictures");
        }
        let mut files = BTreeMap::new();
        for (i, p) in pictures.iter().enumerate() {
            let h = self.held.get_mut(p).ok_or("one of the pictures isn't here any more")?;
            h.since = now;
            files.insert(folder::picture(i as u64 + 1), (*p, h.size as usize));
        }
        let list = traits.write().into_bytes();
        if list.len() > folder::LARGEST {
            return Err("the elements take too much room");
        }
        let hash = sha256(&list);
        files.insert(String::from(folder::LIST), (hash, list.len()));
        self.keep(&hash, Arc::new(list), Part::Draft, now)?;
        let block = folder::block(&files);
        let root = sha256(&block);
        self.keep(&root, Arc::new(block), Part::Draft, now)?;
        Ok(root)
    }

    /// Reads which files the chain names, after it has changed. If this node is
    /// up to date, uploads that it hasn't named for a day go.
    fn follow(&mut self, world: &World, now: u64, is_late: bool) {
        let (memes, images) = match battle::contracts(world) {
            (Some(m), Some(i)) => (m, i),
            _ => return,
        };
        let count = battle::Battle::read(memes).count;
        for id in self.memes.len() as u64 + 1..=count {
            // The token of a number is always the same, on every fork.
            if let Some(token) = battle::token_of(memes, id) {
                self.memes.insert(token, id);
            }
        }
        if self.room == 0 {
            return;
        }
        let count = battle::images_count(images);
        // Forks can have changed the latest ones.
        for i in self.read.min(count).saturating_sub(64)..count {
            let token = battle::image_token(images, i);
            if let Some(file) = battle::image_of(Some(images), &token) {
                if let Some(at) = self.waiting.iter().position(|w| w.1 == file) {
                    if let Some((.., data)) = self.waiting.remove(at) {
                        let _ = self.keep(&file, data, Part::Named, now);
                    }
                }
                self.name(&file, Part::Named);
            }
        }
        self.read = count;
        let count = nft::count(world);
        for i in self.collections.min(count).saturating_sub(16)..count {
            let root = nft::nth(world, i).and_then(|a| nft::folder_of(world, &a));
            if let Some(root) = root.filter(|r| self.held.contains_key(r)) {
                self.name(&root, Part::Named);
                if let Some(f) = self.folder(&root, now).here() {
                    for (file, _) in f.0.values() {
                        self.name(file, Part::Inside);
                    }
                }
            }
        }
        self.collections = count;
        if !is_late {
            let old = |h: &Held| h.part == Part::Draft && h.since + WAITING_TIME < now;
            for file in self.held.iter().filter(|h| old(h.1)).map(|h| *h.0).collect::<Vec<_>>() {
                self.drop(&file);
            }
        }
    }

    fn name(&mut self, file: &H256, part: Part) {
        if let Some(h) = self.held.get_mut(file).filter(|h| h.part != Part::Named) {
            h.part = part;
        }
    }

    // What somebody looks at

    fn want(&mut self, file: &H256, what: What, within: Option<H256>, now: u64) {
        if self.room == 0 || (self.wanted.len() >= WANTED && !self.wanted.contains_key(file)) {
            return;
        }
        self.wanted.entry(*file).or_insert(Want { what, within, tries: 0, next: now, asked: now }).asked = now;
    }

    /// Whether a file that isn't here may come, or did and wasn't what it should be.
    fn look<T>(&self, file: &H256) -> Found<T> {
        let is_bad = self.wanted.get(file).is_some_and(|w| w.next == u64::MAX);
        if self.room == 0 || is_bad { Found::Not } else { Found::Loading }
    }

    /// A picture that the chain names. If it isn't here, it may be soon.
    pub fn picture(&mut self, file: &H256, now: u64) -> Found<Arc<Vec<u8>>> {
        if let Some(d) = self.get(file) {
            return Found::Here(d);
        }
        self.want(file, What::Picture(Codec::Raw), None, now);
        self.look(file)
    }

    /// The names of the files in a folder.
    pub fn folder(&mut self, root: &H256, now: u64) -> Found<Arc<Folder>> {
        if let Some(f) = self.folders.get(root) {
            return Found::Here(f.clone());
        }
        let block = match self.get(root) {
            Some(b) => b,
            None => {
                self.want(root, What::Folder, None, now);
                return self.look(root);
            }
        };
        let f = match Folder::read(&block) {
            Some(f) => Arc::new(f),
            None => return Found::Not,
        };
        if self.folders.len() >= OPEN {
            self.folders.clear();
        }
        self.folders.insert(*root, f.clone());
        Found::Here(f)
    }

    fn within(&mut self, root: &H256, name: &str, now: u64) -> Found<Arc<Vec<u8>>> {
        let (file, codec) = match self.folder(root, now) {
            Found::Here(f) => match f.0.get(name) {
                Some(x) => *x,
                None => return Found::Not,
            },
            Found::Loading => return Found::Loading,
            Found::Not => return Found::Not,
        };
        match self.get(&file) {
            Some(d) if codec == Codec::Raw => Found::Here(d),
            Some(d) => folder::unwrap(&d, codec).map_or(Found::Not, |d| Found::Here(Arc::new(d.to_vec()))),
            None => {
                let what = if name == folder::LIST { What::List(codec) } else { What::Picture(codec) };
                self.want(&file, what, Some(*root), now);
                self.look(&file)
            }
        }
    }

    /// A file of a folder, if both are here. Nobody else is asked for them.
    pub fn inside(&mut self, root: &H256, name: &str) -> Option<Arc<Vec<u8>>> {
        let block = self.get(root)?;
        let (file, codec) = *Folder::read(&block)?.0.get(name)?;
        let data = self.get(&file)?;
        if codec == Codec::Raw { Some(data) } else { folder::unwrap(&data, codec).map(|d| Arc::new(d.to_vec())) }
    }

    /// The picture of a number in a collection's folder.
    pub fn of_collection(&mut self, root: &H256, id: u64, now: u64) -> Found<Arc<Vec<u8>>> {
        self.within(root, &folder::picture(id), now)
    }

    /// Whether that picture would be there at once.
    pub fn is_here(&mut self, root: &H256, id: u64) -> bool {
        let file = self.folders.get(root).and_then(|f| f.0.get(&folder::picture(id))).map(|x| x.0);
        file.is_some_and(|f| self.has(&f))
    }

    /// What describes the pictures of a collection.
    pub fn traits(&mut self, root: &H256, now: u64) -> Found<Arc<Traits>> {
        if let Some(t) = self.traits.get(root) {
            return t.clone().map_or(Found::Not, Found::Here);
        }
        let t = match self.within(root, folder::LIST, now) {
            Found::Here(d) => Traits::read(&d).map(Arc::new),
            Found::Loading => return Found::Loading,
            Found::Not => None,
        };
        if self.traits.len() >= OPEN {
            self.traits.clear();
        }
        self.traits.insert(*root, t.clone());
        t.map_or(Found::Not, Found::Here)
    }

    /// Takes a file that somebody else sent, if it is one of those that are wanted.
    pub fn receive(&mut self, data: Vec<u8>) {
        let file = sha256(&data);
        let what = match self.wanted.get(&file) {
            Some(w) => w.what,
            None => return,
        };
        let good = match what {
            What::Picture(c) => folder::unwrap(&data, c).is_some_and(|d| d.len() <= LARGEST && kind(d).is_some()),
            What::Folder => Folder::read(&data).is_some(),
            What::List(_) => true,
        };
        if !good || data.len() > folder::LARGEST {
            // It is what the chain says, but no picture, so nobody needs it.
            if let Some(w) = self.wanted.get_mut(&file) {
                w.next = u64::MAX;
            }
            return;
        }
        self.wanted.remove(&file);
        self.turn += 1;
        self.cached += data.len();
        self.cache.insert(file, (self.turn, Arc::new(data)));
        while self.cached > CACHE {
            let oldest = self.cache.iter().min_by_key(|c| c.1.0).map(|c| *c.0);
            match oldest.and_then(|f| self.cache.remove(&f)) {
                Some((_, d)) => self.cached -= d.len(),
                None => break,
            }
        }
    }

    /// The files to ask for now. Those that nobody had are asked for less often,
    /// and those that nobody looks at any more not at all.
    fn due(&mut self, now: u64) -> Vec<H256> {
        self.wanted.retain(|_, w| w.asked + PATIENT > now);
        let mut out = Vec::new();
        for (file, w) in self.wanted.iter_mut().filter(|w| w.1.next <= now).take(ASKED) {
            w.tries += 1;
            w.next = now + (1 << w.tries.min(6));
            out.push(*file);
        }
        out
    }

    /// The number of the meme whose token this is.
    pub fn meme_of(&self, token: &Address) -> Option<u64> {
        self.memes.get(token).copied()
    }

    /// How many uploads there are and how many bytes they take, and how many bytes
    /// of other files are in memory.
    pub fn sums(&self) -> (usize, u64, u64) {
        (self.held.len(), self.used, self.cached as u64)
    }
}

/// Whether the chain names this picture for a token.
pub fn is_named(world: &World, file: &H256, token: &Address) -> bool {
    battle::image_of(world.get(&IMAGES), token) == Some(*file)
}

/// Follows the chain, and asks other nodes for what somebody wants to see.
pub fn keep(node: Arc<Node>) {
    let (mut last, mut turn) = ([0; 32], 0);
    loop {
        let now = crate::chain::now();
        let changed = {
            let chain = node.chain.lock().unwrap();
            let head = chain.head();
            let late = head.block.header.timestamp + 3600 < now;
            if head.hash == last { None } else { Some((head.hash, late, chain.head_world().clone())) }
        };
        let asked = {
            let mut images = node.images.lock().unwrap();
            if let Some((head, late, world)) = changed {
                images.follow(&world, now, late);
                last = head;
            }
            images.due(now)
        };
        if !asked.is_empty() {
            let peers = node.peers.lock().unwrap().clone();
            // Only the node of whoever uploaded it has it, so many of them get asked.
            for _ in 0..peers.len().min(16) {
                turn = (turn + 1) % peers.len();
                peers[turn].send(p2p::ask_images(&asked));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(n: u8, size: usize) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        out.resize(size, n);
        out
    }

    fn jpeg(n: u8, size: usize) -> Vec<u8> {
        let mut out = b"\xff\xd8\xff\xe0".to_vec();
        out.resize(size, n);
        out
    }

    #[test]
    fn only_small_images_are_taken() {
        let mut i = Images::new(None, 1);
        assert!(i.offer(png(1, LARGEST + 1), 0).is_err());
        assert!(i.offer(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(), 0).is_err());
        assert!(i.offer(b"<html>".to_vec(), 0).is_err());
        let file = i.offer(png(1, LARGEST), 0).unwrap();
        assert_eq!(i.get(&file).map(|d| d.len()), Some(LARGEST));
        for jpeg_gif_webp in [&b"\xff\xd8\xff\xe0"[..], b"GIF89a..", b"RIFF1234WEBPVP8 "] {
            assert!(i.offer(jpeg_gif_webp.to_vec(), 0).is_ok());
        }
        // The oldest ones go when there are too many, or after a day.
        for n in 2..40 {
            i.offer(png(n, LARGEST), 1).unwrap();
        }
        assert!(!i.has(&file) && i.waiting.len() == WAITING_BYTES / LARGEST);
        let last = i.offer(png(50, 100), WAITING_TIME + 2).unwrap();
        assert!(i.has(&last) && i.waiting.len() == 1);
    }

    #[test]
    fn files_come_when_somebody_looks() {
        let mut i = Images::new(None, 1);
        let data = png(3, 1000);
        let file = sha256(&data);
        // Nobody asked for it.
        i.receive(data.clone());
        assert!(!i.has(&file));
        assert_eq!(i.picture(&file, 0), Found::Loading);
        assert_eq!((i.due(0), i.due(1).len(), i.missing().len()), (vec![file], 0, 0));
        assert_eq!((i.due(2), i.missing()), (vec![file], vec![(file, file, Codec::Raw)]));
        i.receive(data.clone());
        assert_eq!(i.picture(&file, 3), Found::Here(Arc::new(data)));
        // It is only in memory, and not for others on IPFS.
        assert!(i.wanted.is_empty() && i.sums() == (0, 0, 1000) && i.listed().is_empty() && !i.is_listed(&file));
        // A file with the right hash that is no picture is never asked for again.
        let text = sha256(b"hello");
        assert_eq!(i.picture(&text, 4), Found::Loading);
        i.receive(b"hello".to_vec());
        assert_eq!(i.picture(&text, 5), Found::Not);
        assert!(i.due(6).is_empty());
        // Nor one that nobody looks at any more.
        let other = sha256(b"other");
        assert_eq!(i.picture(&other, 10), Found::Loading);
        assert!(i.due(10 + PATIENT).is_empty() && i.wanted.is_empty());
    }

    #[test]
    fn the_memory_for_files_of_others_has_a_limit() {
        let mut i = Images::new(None, 1);
        let first = sha256(&png(0, LARGEST));
        for n in 0..=255u8 {
            i.picture(&sha256(&png(n, LARGEST)), 0);
            i.receive(png(n, LARGEST));
            assert!(i.get(&first).is_some());
        }
        i.picture(&sha256(&jpeg(1, LARGEST)), 0);
        i.receive(jpeg(1, LARGEST));
        // The first was of use all the time, and the second not since it came.
        assert!(i.cached == CACHE && i.has(&first) && !i.has(&sha256(&png(1, LARGEST))));
    }

    #[test]
    fn a_collection_travels_as_a_folder() {
        let mut a = Images::new(None, 1);
        let files: Vec<H256> = (0..3).map(|n| a.add(jpeg(n, 500), 0).unwrap()).collect();
        assert!(a.add(png(1, 100), 0).is_err());
        let pair = |v: &str| vec![(String::from("Hat"), String::from(v))];
        let traits = Traits::new(&[pair("Cap"), pair("Crown"), pair("Cap")]).unwrap();
        let root = a.pack(&files, &traits, 0).unwrap();
        assert!(a.pack(&[[1; 32]], &traits, 0).is_err() && a.pack(&[], &traits, 0).is_err());
        assert_eq!(a.of_collection(&root, 2, 0), Found::Here(Arc::new(jpeg(1, 500))));
        assert_eq!(a.of_collection(&root, 4, 0), Found::Not);

        // Somebody else first gets the folder, and then what they look at.
        let mut b = Images::new(None, 1);
        assert_eq!((b.of_collection(&root, 2, 0), b.traits(&root, 0)), (Found::Loading, Found::Loading));
        assert_eq!(b.due(0), vec![root]);
        b.receive(a.get(&root).unwrap().to_vec());
        assert_eq!(b.of_collection(&root, 2, 0), Found::Loading);
        assert_eq!((b.due(0), b.due(2)), (vec![files[1]], vec![files[1]]));
        assert_eq!(b.missing(), vec![(root, files[1], Codec::Raw)]);
        assert!(!b.is_here(&root, 2));
        b.receive(a.get(&files[1]).unwrap().to_vec());
        assert!(b.of_collection(&root, 2, 3) == a.of_collection(&root, 2, 3) && b.is_here(&root, 2) && !b.is_here(&root, 1));
        assert_eq!(b.traits(&root, 3), Found::Loading);
        let list = b.due(3)[0];
        b.receive(a.get(&list).unwrap().to_vec());
        assert_eq!(b.traits(&root, 3), Found::Here(Arc::new(traits)));
        // Something else than a folder is none.
        let c = sha256(b"no folder");
        b.folder(&c, 4);
        b.receive(b"no folder".to_vec());
        assert_eq!(b.of_collection(&c, 1, 4), Found::Not);
    }

    #[test]
    fn without_room_there_are_no_images() {
        let world = crate::config::Config::dev(1, 12, 0).genesis_world();
        let mut i = Images::new(None, 0);
        i.follow(&world, 0, false);
        assert!(i.offer(png(6, 100), 0).is_err() && i.add(jpeg(6, 100), 0).is_err());
        let file = sha256(&png(6, 100));
        assert_eq!(i.picture(&file, 0), Found::Not);
        i.receive(png(6, 100));
        assert!(i.due(0).is_empty() && !i.has(&file) && i.sums() == (0, 0, 0));
    }

    #[test]
    fn a_folder_keeps_the_uploads() {
        let dir = format!("{}/yin-images-{}", std::env::temp_dir().display(), std::process::id());
        let world = crate::config::Config::dev(1, 12, 0).genesis_world();
        let now = crate::chain::now();
        let mut i = Images::new(Some(dir.clone()), 1);
        let file = i.add(jpeg(4, 5000), now).unwrap();
        assert!(i.held[&file].data.is_none());
        let mut again = Images::new(Some(dir.clone()), 1);
        assert_eq!((again.sums(), again.get(&file)), ((1, 5000, 0), Some(Arc::new(jpeg(4, 5000)))));
        assert!((0..200).any(|n| again.add(jpeg(n, 200_000), now).is_err()));
        // One that the chain never named goes after a day, but not while the node
        // still loads the chain.
        again.follow(&world, now + 2 * WAITING_TIME, true);
        assert!(again.has(&file));
        let mut again = Images::new(Some(dir.clone()), 1);
        again.held.get_mut(&file).unwrap().part = Part::Named;
        again.follow(&world, now + 2 * WAITING_TIME, false);
        assert_eq!(again.sums(), (1, 5000, 0));
        // What the disk changed is gone.
        std::fs::write(format!("{}/{}", dir, cid::show(&file)), b"\xff\xd8\xff").unwrap();
        assert_eq!((again.get(&file), again.has(&file)), (None, false));
        std::fs::remove_dir(&dir).unwrap();
    }
}
