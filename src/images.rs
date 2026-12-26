//! The files of the tokens' images. The registry on the chain (`IMAGES`) says
//! which ones there are, by their hash. Every node keeps them, gets those that it
//! lacks from others, and gives them out: to nodes, and at /ipfs/ to browsers and
//! IPFS programs. A file is what its hash says, whoever it comes from. A node
//! without room for images has nothing to do with them.

use crate::account::{Address, H256};
use crate::battle;
use crate::cid::{self, kind};
use crate::crypto::sha2::sha256;
use crate::node::Node;
use crate::p2p;
use crate::state::World;
use crate::term;
use crate::u256::U256;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

/// The largest file, in bytes. Up to here a file is one block of IPFS.
pub const LARGEST: usize = 256 << 10;
/// How many megabytes of images a node keeps, unless its owner says otherwise.
pub const ROOM: u64 = 512;
/// Files that the chain doesn't know yet: how many bytes and for how long.
const WAITING_BYTES: usize = 8 << 20;
const WAITING_TIME: u64 = 86_400;
/// How many images to ask for at a time.
pub const ASKED: usize = 16;

struct Held {
    size: u64,
    /// Without a folder, the files are in memory.
    data: Option<Arc<Vec<u8>>>,
}

struct Want {
    tries: u32,
    next: u64,
}

pub struct Images {
    dir: Option<String>,
    /// How many bytes there can be, and how many there are.
    room: u64,
    used: u64,
    held: HashMap<H256, Held>,
    /// Uploads that the registry doesn't have yet.
    waiting: VecDeque<(u64, H256, Arc<Vec<u8>>)>,
    wanted: HashMap<H256, Want>,
    /// The token of each file in the registry, and how much of the registry and
    /// of the memes was read for it.
    tokens: HashMap<H256, Address>,
    read: u64,
    memes: HashMap<Address, u64>,
    is_full: bool,
}

impl Images {
    /// With the files that are in the folder already.
    pub fn new(dir: Option<String>, megabytes: u64) -> Images {
        let mut out = Images {
            dir,
            room: megabytes << 20,
            used: 0,
            held: HashMap::new(),
            waiting: VecDeque::new(),
            wanted: HashMap::new(),
            tokens: HashMap::new(),
            read: 0,
            memes: HashMap::new(),
            is_full: false,
        };
        let files = out.dir.as_ref().and_then(|d| std::fs::read_dir(d).ok());
        for f in files.into_iter().flatten().flatten() {
            let file = f.file_name().to_str().and_then(cid::read);
            if let (Some(file), Ok(m)) = (file, f.metadata()) {
                out.used += m.len();
                out.held.insert(file, Held { size: m.len(), data: None });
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
        if let Some((.., data)) = self.waiting.iter().find(|w| w.1 == *file) {
            return Some(data.clone());
        }
        if let Some(data) = &self.held.get(file)?.data {
            return Some(data.clone());
        }
        let data = self.place(file).and_then(|p| std::fs::read(p).ok()).filter(|d| sha256(d) == *file);
        if data.is_none() {
            // The disk lost or changed it, so it has to come again.
            self.drop(file);
            self.read = 0;
        }
        data.map(Arc::new)
    }

    pub fn has(&self, file: &H256) -> bool {
        self.held.contains_key(file) || self.waiting.iter().any(|w| w.1 == *file)
    }

    /// Whether the registry has this file, and this node too.
    pub fn is_listed(&self, file: &H256) -> bool {
        self.held.contains_key(file) && self.tokens.contains_key(file)
    }

    pub fn listed(&self) -> Vec<H256> {
        self.held.keys().filter(|f| self.tokens.contains_key(*f)).copied().collect()
    }

    /// The files that no node of Yin has given so far.
    pub fn missing(&self) -> Vec<H256> {
        self.wanted.iter().filter(|(_, w)| w.tries >= 3 && w.next != u64::MAX).map(|(f, _)| *f).collect()
    }

    fn drop(&mut self, file: &H256) {
        if let Some(h) = self.held.remove(file) {
            self.used = self.used.saturating_sub(h.size);
            if let Some(p) = self.place(file) {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    fn write(&mut self, file: &H256, data: Arc<Vec<u8>>) -> std::io::Result<()> {
        let size = data.len() as u64;
        let mut held = Held { size, data: Some(data) };
        if let (Some(d), Some(p), Some(data)) = (&self.dir, self.place(file), &held.data) {
            std::fs::create_dir_all(d)?;
            // Under another name first, so that no half file has the right one.
            let part = format!("{}.part", p);
            std::fs::write(&part, &data[..])?;
            std::fs::rename(&part, &p)?;
            held.data = None;
        }
        self.used += size;
        self.held.insert(*file, held);
        Ok(())
    }

    /// Takes a file that somebody wants to use as an image. The node keeps it for
    /// a day, or for good once the registry has it.
    pub fn offer(&mut self, data: Vec<u8>, now: u64) -> Result<H256, &'static str> {
        if self.room == 0 {
            return Err("this node keeps no images: it was started with --images 0");
        }
        if data.len() > LARGEST {
            return Err("the image is too large: it can have 256 KB");
        }
        if kind(&data).is_none() {
            return Err("only PNG, JPEG, GIF and WebP images work");
        }
        let file = sha256(&data);
        if !self.has(&file) {
            self.waiting.push_back((now, file, Arc::new(data)));
            let size = |w: &VecDeque<(u64, H256, Arc<Vec<u8>>)>| w.iter().map(|x| x.2.len()).sum::<usize>();
            while size(&self.waiting) > WAITING_BYTES || self.waiting.front().is_some_and(|w| w.0 + WAITING_TIME < now) {
                self.waiting.pop_front();
            }
        }
        Ok(file)
    }

    /// Reads which images there are, after the chain has changed.
    fn follow(&mut self, world: &World, now: u64) {
        let (memes, images) = battle::contracts(world);
        let (memes, images) = match (memes, images) {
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
            for file in self.held.keys().copied().collect::<Vec<_>>() {
                self.drop(&file);
            }
            return;
        }
        let count = battle::images_count(images);
        // Forks can have changed the latest ones.
        for i in self.read.min(count).saturating_sub(64)..count {
            let token = battle::image_token(images, i);
            let file = match battle::image_of(Some(images), &token) {
                Some(f) => f,
                None => continue,
            };
            self.tokens.insert(file, token);
            if self.held.contains_key(&file) {
                continue;
            }
            match self.waiting.iter().position(|w| w.1 == file) {
                Some(at) => {
                    if let Some((.., data)) = self.waiting.remove(at) {
                        self.store(&file, data, world, now);
                    }
                }
                None => {
                    self.wanted.entry(file).or_insert(Want { tries: 0, next: now });
                }
            }
        }
        self.read = count;
    }

    /// How much a file matters: the YIN behind a meme that may never launch, or
    /// the most for everything else.
    fn weight(&self, file: &H256, world: &World) -> U256 {
        let id = self.tokens.get(file).and_then(|t| self.memes.get(t));
        match (id, battle::contracts(world).0) {
            (Some(id), Some(memes)) => battle::weight(memes, *id),
            _ => U256::MAX,
        }
    }

    /// Keeps a file for good. If there is no more room, the image of the meme with
    /// the least YIN goes.
    fn store(&mut self, file: &H256, data: Arc<Vec<u8>>, world: &World, now: u64) -> bool {
        let size = data.len() as u64;
        while self.used + size > self.room {
            let least = self.held.keys().map(|f| (self.weight(f, world), *f)).min();
            match least.filter(|(w, _)| *w < self.weight(file, world)) {
                Some((_, f)) => self.drop(&f),
                None => {
                    self.is_full = true;
                    self.wanted.insert(*file, Want { tries: 10, next: now + 3600 });
                    return false;
                }
            }
        }
        match self.write(file, data) {
            Ok(()) => {
                self.wanted.remove(file);
                true
            }
            Err(e) => {
                term::note(&format!("can't keep an image: {}", e));
                self.wanted.insert(*file, Want { tries: 10, next: now + 3600 });
                false
            }
        }
    }

    /// Takes a file that somebody else sent, if it is one of those that are missing.
    pub fn receive(&mut self, data: Vec<u8>, world: &World, now: u64) {
        let file = sha256(&data);
        if !self.wanted.contains_key(&file) || data.len() > LARGEST {
            return;
        }
        if kind(&data).is_none() {
            // It is what the chain says, but no image, so nobody needs it.
            self.wanted.insert(file, Want { tries: 20, next: u64::MAX });
            return;
        }
        self.store(&file, Arc::new(data), world, now);
    }

    /// The files to ask for now. Those that nobody had are asked for less often.
    fn due(&mut self, now: u64) -> Vec<H256> {
        let mut out = Vec::new();
        for (file, w) in self.wanted.iter_mut().filter(|w| w.1.next <= now).take(ASKED) {
            w.tries += 1;
            w.next = now + (2 << w.tries.min(11)).min(3600);
            out.push(*file);
        }
        out
    }

    /// The number of the meme whose token this is.
    pub fn meme_of(&self, token: &Address) -> Option<u64> {
        self.memes.get(token).copied()
    }

    /// How many images there are here, how many are missing, and how many bytes
    /// they take.
    pub fn sums(&self) -> (usize, usize, u64) {
        (self.held.len(), self.wanted.len(), self.used)
    }
}

/// Gets the images that the registry has and this node lacks.
pub fn keep(node: Arc<Node>) {
    let (mut last, mut turn, mut told) = ([0; 32], 0, false);
    loop {
        let (head, world) = {
            let chain = node.chain.lock().unwrap();
            (chain.head().hash, chain.head_world().clone())
        };
        let (asked, is_full) = {
            let mut images = node.images.lock().unwrap();
            let now = crate::chain::now();
            if head != last {
                images.follow(&world, now);
                last = head;
            }
            (images.due(now), images.is_full)
        };
        if is_full && !told {
            told = true;
            node.note(String::from(
                "There is no more room for the images of tokens, so some won't show. Start the node with a larger --images.",
            ));
        }
        let peers = node.peers.lock().unwrap().clone();
        if !asked.is_empty() && !peers.is_empty() {
            for _ in 0..peers.len().min(3) {
                turn = (turn + 1) % peers.len();
                peers[turn].send(p2p::ask_images(&asked));
            }
        }
        std::thread::sleep(Duration::from_secs(2));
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
    fn files_that_nobody_asked_for_are_left() {
        let (mut i, world) = (Images::new(None, 1), World::new());
        let data = png(3, 1000);
        let file = sha256(&data);
        i.receive(data.clone(), &world, 0);
        assert!(!i.has(&file));
        i.wanted.insert(file, Want { tries: 0, next: 0 });
        assert_eq!((i.due(0), i.due(3).len(), i.due(4).len()), (vec![file], 0, 1));
        i.receive(data, &world, 0);
        assert!(i.has(&file) && i.wanted.is_empty());
        assert_eq!(i.sums(), (1, 0, 1000));
        // A file with the right hash that is no image is never asked for again.
        let text = b"hello".to_vec();
        i.wanted.insert(sha256(&text), Want { tries: 0, next: 0 });
        i.receive(text, &world, 0);
        assert!(i.held.len() == 1 && i.due(1 << 40).is_empty());
    }

    #[test]
    fn without_room_there_are_no_images() {
        let world = crate::config::Config::dev(1, 12, 0).genesis_world();
        assert!(battle::contracts(&world).1.is_some());
        let mut i = Images::new(None, 1);
        assert!(i.store(&sha256(&png(5, 100)), Arc::new(png(5, 100)), &world, 0));
        i.follow(&world, 0);
        assert_eq!(i.sums(), (1, 0, 100));
        i.set_room(0);
        i.follow(&world, 0);
        assert_eq!(i.sums(), (0, 0, 0));
        assert!(i.offer(png(6, 100), 0).is_err() && i.waiting.is_empty());
    }

    #[test]
    fn a_folder_keeps_the_files() {
        let dir = format!("{}/yin-images-{}", std::env::temp_dir().display(), std::process::id());
        let (world, data) = (World::new(), Arc::new(png(4, 5000)));
        let file = sha256(&data);
        let mut i = Images::new(Some(dir.clone()), 1);
        assert!(i.store(&file, data.clone(), &world, 0));
        assert!(i.held[&file].data.is_none());
        let mut again = Images::new(Some(dir.clone()), 1);
        assert_eq!((again.sums(), again.get(&file)), ((1, 0, 5000), Some(data)));
        // What the disk changed is gone.
        std::fs::write(format!("{}/{}", dir, cid::show(&file)), b"\x89PNG").unwrap();
        assert_eq!((again.get(&file), again.has(&file)), (None, false));
        std::fs::remove_dir(&dir).unwrap();
    }
}
