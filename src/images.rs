//! Pictures: those of tokens, which the registry on the chain (`IMAGES`) names by
//! their hash, and those of collections (`COLLECTIONS`), which are folders on
//! IPFS. The chain has only the hashes, and a node has only the files that were
//! uploaded to it. Those it gives to everybody who asks, on IPFS too. All others
//! it gets when somebody looks at them, from nodes of Yin or from IPFS, and has
//! them in memory for a while. If its owner wants that, it keeps the pictures of
//! tokens that it gets this way, and gives them to everybody too. A file is what
//! its hash says, whoever it comes from. A node without room for pictures has
//! nothing to do with them.

use crate::account::{Address, H256, NEW_IMAGES};
use crate::battle;
use crate::cid::{self, kind, Codec};
use crate::crypto::sha2::sha256;
use crate::folder::{self, Folder, Traits};
use crate::nft;
use crate::node::Node;
use crate::p2p;
use crate::state::{Account, World};
use crate::term;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

/// The largest picture, in bytes. Up to here a file is one block of IPFS.
pub const LARGEST: usize = 256 << 10;
/// How many megabytes of uploads a node keeps, unless its owner says otherwise.
pub const ROOM: u64 = 2048;
/// How many megabytes of other people's pictures a node keeps if its owner wants to
/// keep them, unless they say otherwise.
pub const SHARE: u64 = 1024;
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
    /// Whether it was uploaded here. All others came from elsewhere.
    own: bool,
    /// The last turn in which it was of use
    turn: u64,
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

/// The folders for uploads that the chain hasn't named yet, and for the pictures of
/// others, next to those that were uploaded here
const WAITING: &str = "waiting";
const OTHERS: &str = "others";

/// The files in a folder whose names are hashes: when each was written, its hash and
/// its size. The oldest ones come first.
fn files_in(dir: &str) -> Vec<(u64, H256, u64)> {
    let mut out = Vec::new();
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if let (Some(file), Ok(m)) = (f.file_name().to_str().and_then(cid::read), f.metadata()) {
            let time = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            out.push((time.map_or(0, |t| t.as_secs()), file, m.len()));
        }
    }
    out.sort();
    out
}

fn write(dir: &str, file: &H256, data: &[u8]) -> Result<(), &'static str> {
    let path = format!("{}/{}", dir, cid::show(file));
    // Under another name first, so that no half file has the right one.
    let half = format!("{}.part", path);
    let written = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&half, data)).and_then(|_| std::fs::rename(&half, &path));
    written.map_err(|e| {
        term::note(&format!("can't keep a picture: {}", e));
        "the node can't write the picture to its disk"
    })
}

pub struct Images {
    dir: Option<String>,
    /// How many bytes of uploads there can be, and how many there are.
    room: u64,
    used: u64,
    held: HashMap<H256, Held>,
    /// How many bytes of others' pictures there can be, and how many there are. With
    /// no room for them, the node doesn't keep any.
    share: u64,
    shared: u64,
    /// Uploads by anybody that the registry doesn't have yet. They are on the disk
    /// too, so that they are still here after a restart.
    waiting: VecDeque<(u64, H256, Arc<Vec<u8>>)>,
    /// Files of others, each with the last turn in which it was of use.
    cache: HashMap<H256, (u64, Arc<Vec<u8>>)>,
    cached: usize,
    turn: u64,
    wanted: HashMap<H256, Want>,
    folders: HashMap<H256, Arc<Folder>>,
    traits: HashMap<H256, Option<Arc<Traits>>>,
    /// The picture that the chain names for each token.
    shown: HashMap<Address, H256>,
    /// How much of the registry, of the replaced pictures, of the collections and of
    /// the memes was read.
    read: u64,
    replaced: u64,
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
            share: 0,
            shared: 0,
            waiting: VecDeque::new(),
            cache: HashMap::new(),
            cached: 0,
            turn: 0,
            wanted: HashMap::new(),
            folders: HashMap::new(),
            traits: HashMap::new(),
            shown: HashMap::new(),
            read: 0,
            replaced: 0,
            collections: 0,
            memes: HashMap::new(),
        };
        let since = crate::chain::now();
        for (_, file, size) in out.dir.as_ref().map_or(Vec::new(), |d| files_in(d)) {
            out.used += size;
            out.held.insert(file, Held { size, data: None, since, part: Part::Draft, own: true, turn: 0 });
        }
        if let Some(d) = out.folder_of(WAITING) {
            for (time, file, _) in files_in(&d) {
                let path = format!("{}/{}", d, cid::show(&file));
                match std::fs::read(&path).ok().filter(|data| sha256(data) == file) {
                    Some(data) => out.waiting.push_back((time.min(since), file, Arc::new(data))),
                    None => {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
        }
        out
    }

    pub fn set_room(&mut self, megabytes: u64) {
        self.room = megabytes << 20;
    }

    /// Sets how much room there is for the pictures of others. Those that the disk
    /// has from before count again. Without any room they stay on the disk, but
    /// nobody gets them from there.
    pub fn set_share(&mut self, megabytes: u64) {
        self.share = megabytes << 20;
        if self.share == 0 || self.dir.is_some() {
            self.held.retain(|_, h| h.own);
            self.shared = 0;
        }
        let dir = self.folder_of(OTHERS).filter(|_| self.share > 0);
        let since = crate::chain::now();
        for (_, file, size) in dir.map_or(Vec::new(), |d| files_in(&d)) {
            if !self.held.contains_key(&file) {
                self.turn += 1;
                let part = if self.is_shown(&file) { Part::Named } else { Part::Draft };
                self.held.insert(file, Held { size, data: None, since, part, own: false, turn: self.turn });
                self.shared += size;
            }
        }
        self.make_room(0);
    }

    /// How many megabytes there can be: of uploads, and of others' pictures
    pub fn rooms(&self) -> (u64, u64) {
        (self.room >> 20, self.share >> 20)
    }

    fn folder_of(&self, which: &str) -> Option<String> {
        self.dir.as_ref().map(|d| format!("{}/{}", d, which))
    }

    fn place(&self, file: &H256, own: bool) -> Option<String> {
        let dir = if own { self.dir.clone() } else { self.folder_of(OTHERS) };
        dir.map(|d| format!("{}/{}", d, cid::show(file)))
    }

    /// Whether the chain names this file for a token.
    fn is_shown(&self, file: &H256) -> bool {
        self.shown.values().any(|f| f == file)
    }

    /// A file, if this node has it.
    pub fn get(&mut self, file: &H256) -> Option<Arc<Vec<u8>>> {
        if self.room == 0 {
            return None;
        }
        self.turn += 1;
        if let Some(h) = self.held.get_mut(file) {
            h.turn = self.turn;
        }
        if let Some((turn, data)) = self.cache.get_mut(file) {
            *turn = self.turn;
            return Some(data.clone());
        }
        if let Some((.., data)) = self.waiting.iter().find(|w| w.1 == *file) {
            return Some(data.clone());
        }
        let held = self.held.get(file)?;
        if let Some(data) = &held.data {
            return Some(data.clone());
        }
        let data = self.place(file, held.own).and_then(|p| std::fs::read(p).ok()).filter(|d| sha256(d) == *file);
        if data.is_none() {
            // The disk lost or changed it, so it has to come from others.
            self.drop(file);
        }
        data.map(Arc::new)
    }

    pub fn has(&self, file: &H256) -> bool {
        self.held.contains_key(file) || self.cache.contains_key(file) || self.waiting.iter().any(|w| w.1 == *file)
    }

    /// Whether this node keeps it for everybody: it was uploaded here, or the owner
    /// wants to keep what others uploaded. The chain has to name it, or the folder it
    /// is in.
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
            let sum = if h.own { &mut self.used } else { &mut self.shared };
            *sum = sum.saturating_sub(h.size);
            if let Some(p) = self.place(file, h.own) {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    /// Keeps a file that was uploaded here, or else one of somebody else.
    fn keep(&mut self, file: &H256, data: Arc<Vec<u8>>, part: Part, now: u64, own: bool) -> Result<(), &'static str> {
        if let Some(h) = self.held.get_mut(file) {
            if h.own || !own {
                h.since = now;
                return Ok(());
            }
            // It was somebody else's, and is the owner's now.
            self.drop(file);
        }
        let size = data.len() as u64;
        if own && self.used + size > self.room {
            return Err("this node has no more room for pictures: start it with a larger --images");
        }
        if !own && self.shared + size > self.share {
            return Err("this node has no more room for the pictures of others");
        }
        self.turn += 1;
        let mut held = Held { size, data: Some(data), since: now, part, own, turn: self.turn };
        let dir = if own { self.dir.clone() } else { self.folder_of(OTHERS) };
        if let (Some(d), Some(data)) = (dir, &held.data) {
            write(&d, file, data)?;
            held.data = None;
        }
        *(if own { &mut self.used } else { &mut self.shared }) += size;
        self.held.insert(*file, held);
        Ok(())
    }

    /// Drops those pictures of others that nobody has looked at for the longest time,
    /// until there is room for so many bytes.
    fn make_room(&mut self, size: u64) {
        while self.shared + size > self.share {
            let oldest = self.held.iter().filter(|h| !h.1.own).min_by_key(|h| h.1.turn).map(|h| *h.0);
            match oldest {
                Some(f) => self.drop(&f),
                None => break,
            }
        }
    }

    /// Keeps somebody else's picture of a token, if the owner wants that.
    fn adopt(&mut self, file: &H256, data: &Arc<Vec<u8>>, now: u64) {
        let size = data.len() as u64;
        if size <= self.share && !self.held.contains_key(file) {
            self.make_room(size);
            let _ = self.keep(file, data.clone(), Part::Named, now, false);
        }
    }

    fn check(&self, data: &[u8]) -> Result<(), &'static str> {
        if self.room == 0 {
            return Err("the picture storage of this node is off");
        }
        if data.len() > LARGEST {
            return Err("the picture is too large: it can have 256 KB");
        }
        if kind(data).is_none() { Err("only PNG, JPEG, GIF and WebP pictures work") } else { Ok(()) }
    }

    /// Takes a file that somebody wants to use as an image. The node keeps it for
    /// a day, or for good once the chain names it. If it does already, this is the
    /// file that was missing.
    pub fn offer(&mut self, data: Vec<u8>, now: u64) -> Result<H256, &'static str> {
        self.check(&data)?;
        let file = sha256(&data);
        if self.is_shown(&file) {
            self.keep(&file, Arc::new(data), Part::Named, now, true)?;
            self.wanted.remove(&file);
        } else if !self.held.contains_key(&file) && !self.waiting.iter().any(|w| w.1 == file) {
            if let Some(d) = self.folder_of(WAITING) {
                write(&d, &file, &data)?;
            }
            self.waiting.push_back((now, file, Arc::new(data)));
            self.drop_waiting(now);
        }
        Ok(file)
    }

    /// Drops the uploads that the chain hasn't named for a day, and the oldest ones if
    /// there are too many.
    fn drop_waiting(&mut self, now: u64) {
        let size = |w: &VecDeque<(u64, H256, Arc<Vec<u8>>)>| w.iter().map(|x| x.2.len()).sum::<usize>();
        while size(&self.waiting) > WAITING_BYTES || self.waiting.front().is_some_and(|w| w.0 + WAITING_TIME < now) {
            self.take_waiting(0);
        }
    }

    fn take_waiting(&mut self, at: usize) -> Option<Arc<Vec<u8>>> {
        let (_, file, data) = self.waiting.remove(at)?;
        if let Some(d) = self.folder_of(WAITING) {
            let _ = std::fs::remove_file(format!("{}/{}", d, cid::show(&file)));
        }
        Some(data)
    }

    /// Takes a picture of a collection from the node's owner.
    pub fn add(&mut self, data: Vec<u8>, now: u64) -> Result<H256, &'static str> {
        self.check(&data)?;
        if kind(&data) != Some("image/jpeg") {
            return Err("the pictures of a collection are JPEG files");
        }
        let file = sha256(&data);
        self.keep(&file, Arc::new(data), Part::Draft, now, true)?;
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
        self.keep(&hash, Arc::new(list), Part::Draft, now, true)?;
        let block = folder::block(&files);
        let root = sha256(&block);
        self.keep(&root, Arc::new(block), Part::Draft, now, true)?;
        Ok(root)
    }

    /// Reads which files the chain names, after it has changed. If this node is
    /// up to date, uploads that it hasn't named for a day go.
    pub fn follow(&mut self, world: &World, now: u64, is_late: bool) {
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
        self.read = self.follow_list(world, images, self.read, now);
        if let Some(replaced) = world.get(&NEW_IMAGES) {
            self.replaced = self.follow_list(world, replaced, self.replaced, now);
        }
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
            self.drop_waiting(now);
        }
    }

    /// Reads which pictures a contract has named since the last time, and returns how
    /// many it has named in all.
    fn follow_list(&mut self, world: &World, list: &Account, read: u64, now: u64) -> u64 {
        let count = battle::images_count(list);
        // Forks can have changed the latest ones.
        for i in read.min(count).saturating_sub(64)..count {
            let token = battle::image_token(list, i);
            if let Some(file) = battle::picture(world, &token) {
                self.shown.insert(token, file);
                if let Some(at) = self.waiting.iter().position(|w| w.1 == file) {
                    if let Some(data) = self.take_waiting(at) {
                        let _ = self.keep(&file, data, Part::Named, now, true);
                    }
                }
                self.name(&file, Part::Named);
            }
        }
        count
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
            self.adopt(file, &d, now);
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

    #[cfg(test)]
    fn is_here(&mut self, root: &H256, id: u64) -> bool {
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
        let (what, is_of_token, asked) = match self.wanted.get(&file) {
            Some(w) => (w.what, matches!(w.what, What::Picture(Codec::Raw)) && w.within.is_none(), w.asked),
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
        let data = Arc::new(data);
        self.cache.insert(file, (self.turn, data.clone()));
        if is_of_token {
            self.adopt(&file, &data, asked);
        }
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
        (self.held.values().filter(|h| h.own).count(), self.used, self.cached as u64)
    }

    /// How many pictures of others this node keeps, and how many bytes they take.
    pub fn sums_of_others(&self) -> (usize, u64) {
        (self.held.values().filter(|h| !h.own).count(), self.shared)
    }
}

/// Whether the chain names this picture for a token.
pub fn is_named(world: &World, file: &H256, token: &Address) -> bool {
    battle::picture(world, token) == Some(*file)
}

/// Whether this node can take pictures of tokens: it has room for them and is a node
/// of IPFS, so that others can get them. A local chain has no others.
pub fn can_take(node: &Node) -> bool {
    let is_alone = node.chain.lock().unwrap().config.name == "dev";
    let is_on = is_alone || node.ipfs.lock().unwrap().on;
    is_on && node.images.lock().unwrap().room > 0
}

/// Takes an upload, if it can get to others from here.
pub fn offer(node: &Node, data: Vec<u8>) -> Result<H256, &'static str> {
    if !can_take(node) {
        return Err("the picture storage of this node is off");
    }
    node.images.lock().unwrap().offer(data, crate::chain::now())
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

    fn folder(name: &str) -> String {
        format!("{}/yin-{}-{}", std::env::temp_dir().display(), name, std::process::id())
    }

    #[test]
    fn an_upload_outlives_a_restart() {
        let dir = folder("waiting");
        let world = crate::config::Config::dev(1, 12, 0).genesis_world();
        let now = crate::chain::now();
        let mut i = Images::new(Some(dir.clone()), 1);
        let file = i.offer(png(1, 3000), now).unwrap();
        let path = format!("{}/{}/{}", dir, WAITING, cid::show(&file));
        assert!(std::path::Path::new(&path).exists());
        let mut again = Images::new(Some(dir.clone()), 1);
        assert_eq!(again.get(&file), Some(Arc::new(png(1, 3000))));
        assert!(!again.is_listed(&file) && again.sums() == (0, 0, 0));
        // It goes after a day, but not while the node still loads the chain.
        again.follow(&world, now + 2 * WAITING_TIME, true);
        assert!(again.has(&file));
        again.follow(&world, now + 2 * WAITING_TIME, false);
        assert!(!again.has(&file) && !std::path::Path::new(&path).exists());
        // What isn't what its name says is nothing.
        std::fs::write(&path, b"half").unwrap();
        assert!(!Images::new(Some(dir.clone()), 1).has(&file) && !std::path::Path::new(&path).exists());
        std::fs::remove_dir(format!("{}/{}", dir, WAITING)).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn a_file_that_the_chain_names_can_come_back() {
        let mut i = Images::new(None, 1);
        let file = sha256(&png(1, 100));
        i.shown.insert([1; 20], file);
        assert_eq!(i.picture(&file, 0), Found::Loading);
        assert_eq!(i.offer(png(1, 100), 5), Ok(file));
        // It is for everybody at once, and nobody is asked for it any more.
        assert!(i.is_listed(&file) && i.listed() == [file] && i.waiting.is_empty() && i.wanted.is_empty());
    }

    #[test]
    fn the_owner_can_keep_the_pictures_of_others() {
        let dir = folder("others");
        let others = format!("{}/{}", dir, OTHERS);
        let on_disk = || std::fs::read_dir(&others).map_or(0, |d| d.count());
        let mut i = Images::new(Some(dir.clone()), 4);
        let get = |i: &mut Images, n: u8| {
            let file = sha256(&png(n, LARGEST));
            i.picture(&file, 0);
            i.receive(png(n, LARGEST));
            file
        };
        // Usually it keeps none.
        let first = get(&mut i, 1);
        assert!(i.has(&first) && !i.is_listed(&first) && on_disk() == 0);
        // From then on, it also keeps what is in memory already and is looked at.
        i.set_share(1);
        assert!(matches!(i.picture(&first, 1), Found::Here(_)));
        assert!(i.is_listed(&first) && i.listed() == [first] && on_disk() == 1);
        let rest: Vec<H256> = (2..=4).map(|n| get(&mut i, n)).collect();
        assert_eq!((i.sums_of_others(), i.sums().0), ((4, 1 << 20), 0));
        // The one that was of no use for the longest time makes room for the next.
        assert!(i.get(&first).is_some());
        let last = get(&mut i, 5);
        assert!(!i.is_listed(&rest[0]) && i.is_listed(&first) && i.is_listed(&last) && on_disk() == 4);
        // Files of a collection are never kept.
        let inside = sha256(&jpeg(9, 100));
        i.want(&inside, What::Picture(Codec::Raw), Some([9; 32]), 0);
        i.receive(jpeg(9, 100));
        assert!(i.has(&inside) && !i.is_listed(&inside));
        // If the owner uploads one of them, it is theirs.
        i.shown.insert([1; 20], last);
        i.offer(png(5, LARGEST), 2).unwrap();
        assert_eq!((i.sums().0, i.sums_of_others().0, on_disk()), (1, 3, 3));

        // After a restart they are still here, but for everybody only once the chain
        // names them, and not without room for them.
        let mut again = Images::new(Some(dir.clone()), 4);
        assert_eq!((again.sums_of_others().0, again.get(&first)), (0, None));
        again.set_share(1);
        assert!(again.sums_of_others() == (3, 3 * LARGEST as u64) && again.get(&first).is_some() && !again.is_listed(&first));
        again.name(&first, Part::Named);
        assert!(again.is_listed(&first));
        again.set_share(0);
        assert!(!again.is_listed(&first) && !again.has(&first) && on_disk() == 3);
        std::fs::remove_dir_all(&dir).unwrap();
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
