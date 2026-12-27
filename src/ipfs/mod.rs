//! Makes this node one of IPFS too, for one purpose: pictures. It gives those that
//! were uploaded to it to everybody on IPFS who asks, and tells IPFS's directory
//! that they are here. When somebody looks at a picture that no node of Yin has,
//! it gets it from IPFS.
//!
//! Every node can get pictures from there. Only one that others have reached from
//! the internet gives them, since nobody would find the way to the rest.
//!
//! Everything here is what IPFS programs speak: libp2p over TCP on the same port
//! as Yin's own protocol, the directory, and Bitswap for the files.

mod link;
mod search;
mod wire;

use crate::account::H256;
use crate::chain::now;
use crate::cid::{self, Codec};
use crate::crypto::sha2::sha256;
use crate::keys;
use crate::node::Node;
use crate::p2p::is_public;
use link::{Link, Me};
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;
use wire::{fields, framed, parts, put, put_number, Contact, Value};

/// The first byte of every connection from a program of IPFS: the length of its
/// first line. A message of Yin begins with 0 or 1.
pub const FIRST: u8 = 0x13;

const DIRECTORY: &str = "/ipfs/kad/1.0.0";
const WHO: &str = "/ipfs/id/1.0.0";
const ECHO: &str = "/ipfs/ping/1.0.0";
const FILES: &str = "/ipfs/bitswap/1.2.0";
const OLDER_FILES: &str = "/ipfs/bitswap/1.1.0";

/// How many connections others can have here, and for how long
const GUESTS: usize = 32;
const LONGEST: u64 = 600;
const QUIET: u64 = 60;
/// An entry in the directory lasts for 48 hours, and is made again after 22.
const AGAIN: u64 = 22 * 3600;
/// How often there can be a search: some at once, and then one in three minutes
const BURST: u64 = 20;
const PACE: u64 = 180;
/// The most that this node sends to IPFS in an hour, in bytes
const HOURLY: u64 = 1 << 30;
/// How many bytes wait on a connection at most, and how many files that the other
/// side has asked for
const AHEAD: usize = 512 << 10;
const OWED: usize = 20_000;
/// How many files to look for at once, how many to ask for at once, and after how
/// many seconds to try again what didn't work
const SEARCHES: usize = 4;
const TOGETHER: usize = 32;
const RETRY: u64 = 60;
/// For how long to remember who has a file, in seconds
const REMEMBERED: u64 = 3600;

struct Source {
    holders: Vec<Contact>,
    found: u64,
    /// When this node may ask them, or look for others
    next: u64,
    busy: bool,
}

/// What the other side of a connection has asked for and will still get: each file
/// under the name that it gave.
type Owed = VecDeque<(H256, Codec)>;

pub struct Ipfs {
    pub on: bool,
    me: Arc<Me>,
    /// Nodes of IPFS to begin with, if the owner named some
    beginnings: Vec<String>,
    contacts: Vec<Contact>,
    /// Somebody came here from the internet, to this port.
    reached: bool,
    /// Where others see this node, and how many said so
    seen: HashMap<IpAddr, u32>,
    guests: usize,
    /// When each file was announced last
    announced: HashMap<H256, u64>,
    /// Who has the files or folders that this node has looked for
    sources: HashMap<H256, Source>,
    sent: (u64, u64),
}

impl Ipfs {
    pub fn new(seed: &[u8; 32]) -> Ipfs {
        Ipfs {
            on: false,
            me: Arc::new(Me::new(seed)),
            beginnings: Vec::new(),
            contacts: Vec::new(),
            reached: false,
            seen: HashMap::new(),
            guests: 0,
            announced: HashMap::new(),
            sources: HashMap::new(),
            sent: (0, 0),
        }
    }

    /// Reads "on", "off" or the addresses of nodes to begin with.
    pub fn set(&mut self, how: &str) {
        self.on = how != "off";
        if self.on && how != "on" {
            self.beginnings = how.split(',').map(String::from).collect();
        }
    }

    /// The node's name on IPFS, such as 12D3KooW…
    pub fn name(&self) -> String {
        wire::show_name(&self.me.id)
    }

    /// Whether others can come here, as far as this node knows
    pub fn is_reached(&self) -> bool {
        self.reached
    }

    /// How many files IPFS's directory has from here
    pub fn announced(&self) -> usize {
        let now = now();
        self.announced.values().filter(|t| **t + 2 * AGAIN > now).count()
    }

    fn address(&self) -> Option<IpAddr> {
        self.seen.iter().max_by_key(|s| *s.1).map(|s| *s.0)
    }

    /// Notes that somebody came over the internet.
    pub fn reach(&mut self, stream: &TcpStream) {
        if stream.peer_addr().is_ok_and(|a| is_public(&a.ip())) {
            self.reached = true;
            // On a server, this is the address that everybody uses.
            if let Some(ip) = stream.local_addr().ok().map(|a| a.ip()).filter(is_public) {
                *self.seen.entry(ip).or_insert(0) += 1;
            }
        }
    }

    /// Whether so many bytes can go out now
    fn spend(&mut self, bytes: usize) -> bool {
        let hour = now() / 3600;
        if self.sent.0 != hour {
            self.sent = (hour, 0);
        }
        self.sent.1 += bytes as u64;
        self.sent.1 <= HOURLY
    }
}

/// Calls a node of IPFS.
fn greet(node: &Node, at: &SocketAddr) -> Option<Link> {
    let me = node.ipfs.lock().unwrap().me.clone();
    let stream = TcpStream::connect_timeout(at, Duration::from_secs(3)).ok()?;
    let mut link = Link::new(stream, &me, true, offers())?;
    if link.id == me.id {
        return None;
    }
    if node.ipfs.lock().unwrap().address().is_none() {
        // The others can tell what this node's address is.
        let id = link.open(WHO, &[]);
        let until = now() + 3;
        while now() <= until && link.is_open(id) {
            if let Some(m) = link.message(id) {
                let seen = parts(&m, 4).first().and_then(|a| wire::read_address(a));
                if let Some(a) = seen {
                    *node.ipfs.lock().unwrap().seen.entry(a.ip()).or_insert(0) += 1;
                }
                break;
            }
            link.step(100)?;
        }
        link.finish(id);
    }
    Some(link)
}

/// What others can ask this node for
fn offers() -> Vec<&'static str> {
    vec![WHO, ECHO, FILES, OLDER_FILES]
}

/// Serves a connection that a program of IPFS made.
pub fn serve(node: &Node, stream: TcpStream) {
    let from = stream.peer_addr();
    let me = {
        let mut ipfs = node.ipfs.lock().unwrap();
        ipfs.reach(&stream);
        if !ipfs.on || ipfs.guests >= GUESTS || from.is_err() {
            return;
        }
        ipfs.guests += 1;
        ipfs.me.clone()
    };
    if let Some(mut link) = Link::new(stream, &me, false, offers()) {
        let (start, mut last, mut owed) = (now(), now(), Owed::new());
        while link.step(if owed.is_empty() { 1000 } else { 20 }).is_some() {
            if tend(node, &mut link, &mut Vec::new(), &mut owed) {
                last = now();
            }
            if now() > last + QUIET || now() > start + LONGEST {
                break;
            }
        }
    }
    node.ipfs.lock().unwrap().guests -= 1;
}

/// Answers what the other side of a connection asks. Files that come are added to
/// `got`. Returns whether there was anything.
fn tend(node: &Node, link: &mut Link, got: &mut Vec<Vec<u8>>, owed: &mut Owed) -> bool {
    let mut any = false;
    for (id, what) in link.guests() {
        if what == WHO {
            any = true;
            let m = about(node);
            link.say(id, &framed(&m));
            link.finish(id);
        } else if what == ECHO {
            while let Some(b) = link.take(id, 32) {
                link.say(id, &b);
            }
        } else {
            while let Some(m) = link.message(id) {
                any = true;
                files(node, link, what, &m, got, owed);
            }
        }
        if !link.is_open(id) {
            link.finish(id);
        }
    }
    any | pay(node, link, owed)
}

/// Sends some of what the other side has asked for, once it has read enough of
/// what came before.
fn pay(node: &Node, link: &mut Link, owed: &mut Owed) -> bool {
    let (mut out, mut any) = (Vec::new(), false);
    while link.waiting() + out.len() < AHEAD {
        let (file, codec) = match owed.pop_front() {
            Some(x) => x,
            None => break,
        };
        let data = node.images.lock().unwrap().get(&file);
        if let Some(d) = data.filter(|d| node.ipfs.lock().unwrap().spend(d.len())) {
            let mut block = Vec::with_capacity(d.len() + 16);
            put(&mut block, 1, &codec.prefix());
            put(&mut block, 2, &d);
            put(&mut out, 3, &block);
        }
        any = true;
    }
    if !out.is_empty() {
        let id = link.open(FILES, &framed(&out));
        link.finish(id);
    }
    any
}

/// What this node says about itself
fn about(node: &Node) -> Vec<u8> {
    let ipfs = node.ipfs.lock().unwrap();
    let mut out = Vec::new();
    put(&mut out, 1, &ipfs.me.key);
    if let Some(ip) = ipfs.address() {
        put(&mut out, 2, &wire::address(&SocketAddr::new(ip, node.p2p_port)));
    }
    for o in offers() {
        put(&mut out, 3, o.as_bytes());
    }
    put(&mut out, 5, b"ipfs/0.1.0");
    out
}

/// Reads a message of Bitswap: which files the other side wants, and files that it
/// sends. The answer goes over a stream of this side's own, as is the custom.
fn files(node: &Node, link: &mut Link, kind: &'static str, m: &[u8], got: &mut Vec<Vec<u8>>, owed: &mut Owed) {
    for block in parts(m, 3) {
        got.extend(parts(block, 2).first().filter(|b| b.len() <= crate::folder::LARGEST).map(|b| b.to_vec()));
    }
    let mut out = Vec::new();
    for wish in parts(m, 1).into_iter().flat_map(|list| parts(list, 1)).take(4096) {
        let (mut name, mut cancel, mut only_ask, mut tell) = (&[][..], false, false, false);
        for (field, v) in fields(wish) {
            match (field, v) {
                (1, Value::Bytes(b)) => name = b,
                (3, Value::Number(n)) => cancel = n != 0,
                (4, Value::Number(n)) => only_ask = n == 1,
                (5, Value::Number(n)) => tell = n != 0,
                _ => {}
            }
        }
        let file = cid::from_bytes(name);
        if cancel {
            owed.retain(|o| Some(*o) != file);
            continue;
        }
        let here = file.filter(|f| node.images.lock().unwrap().is_listed(&f.0));
        let is_here = here.is_some();
        if let (Some(f), false) = (here, only_ask) {
            if owed.len() < OWED && !owed.contains(&f) {
                owed.push_back(f);
            }
        } else if is_here || tell {
            let mut there = Vec::new();
            put(&mut there, 1, name);
            put_number(&mut there, 2, if is_here { 0 } else { 1 });
            put(&mut out, 4, &there);
        }
    }
    if !out.is_empty() {
        let id = link.open(kind, &framed(&out));
        link.finish(id);
    }
}

/// Gets files from a node that says it has them, and hands each one on. Returns
/// how many came.
fn fetch(node: &Node, from: &Contact, files: &[(H256, Codec)], take: &mut dyn FnMut(Vec<u8>)) -> usize {
    let mut link = match from.at.iter().find_map(|a| greet(node, a)) {
        Some(l) => l,
        None => return 0,
    };
    let (mut list, mut m) = (Vec::new(), Vec::new());
    for (file, codec) in files {
        let mut wish = Vec::new();
        put(&mut wish, 1, &cid::to_bytes(file, *codec));
        put_number(&mut wish, 2, 1);
        put_number(&mut wish, 5, 1);
        put(&mut list, 1, &wish);
    }
    put_number(&mut list, 2, 1);
    put(&mut m, 1, &list);
    let id = link.open(FILES, &framed(&m));
    let (mut last, mut got, mut left) = (now(), Vec::new(), files.to_vec());
    while now() <= last + 20 && link.step(100).is_some() {
        tend(node, &mut link, &mut got, &mut Owed::new());
        for data in got.drain(..) {
            let hash = sha256(&data);
            if let Some(at) = left.iter().position(|f| f.0 == hash) {
                left.swap_remove(at);
                last = now();
                take(data);
            }
        }
        if left.is_empty() {
            break;
        }
    }
    link.finish(id);
    let _ = link.step(1);
    files.len() - left.len()
}

/// Gets the files that belong together, such as those of one folder, from whoever
/// has them.
fn get(node: &Arc<Node>, look: &H256, files: &[(H256, Codec)]) {
    let known = {
        let ipfs = node.ipfs.lock().unwrap();
        ipfs.sources.get(look).map(|s| (s.holders.clone(), s.found)).filter(|s| !s.0.is_empty() && s.1 + REMEMBERED > now())
    };
    let (mut holders, found) = known.unwrap_or_else(|| (search::find(node, look).holders, now()));
    holders.truncate(5);
    let mut take = |data: Vec<u8>| node.images.lock().unwrap().receive(data);
    let best = holders.iter().position(|h| fetch(node, h, files, &mut take) > 0);
    match best {
        // The one that has worked is the first to ask the next time.
        Some(i) => holders.swap(0, i),
        None => holders.clear(),
    }
    let next = if best.is_some() { 0 } else { now() + RETRY };
    node.ipfs.lock().unwrap().sources.insert(*look, Source { holders, found, next, busy: false });
}

/// Which search to begin, if any: what to look for, and the files.
fn choose(ipfs: &mut Ipfs, missing: Vec<(H256, H256, Codec)>, budget: &mut u64) -> Option<(H256, Vec<(H256, Codec)>)> {
    let now = now();
    ipfs.sources.retain(|_, s| s.busy || s.found.max(s.next) + REMEMBERED > now);
    if ipfs.sources.values().filter(|s| s.busy).count() >= SEARCHES {
        return None;
    }
    let is_known = |s: &Source| !s.holders.is_empty();
    let can = |look: &H256| match ipfs.sources.get(look) {
        Some(s) => !s.busy && s.next <= now && (is_known(s) || *budget > 0),
        None => *budget > 0,
    };
    let look = missing.iter().map(|m| m.0).find(can)?;
    let files = missing.iter().filter(|m| m.0 == look).map(|m| (m.1, m.2)).take(TOGETHER).collect();
    let old = ipfs.sources.remove(&look).unwrap_or(Source { holders: Vec::new(), found: 0, next: 0, busy: false });
    if !is_known(&old) {
        *budget -= 1;
    }
    ipfs.sources.insert(look, Source { busy: true, ..old });
    Some((look, files))
}

/// Announces the pictures that are here, and looks for those that somebody wants
/// to see.
pub fn keep(node: Arc<Node>) {
    let (mut budget, mut paid) = (BURST, now());
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let earned = now().saturating_sub(paid) / PACE;
        budget = (budget + earned).min(BURST);
        paid += earned * PACE;
        let (on, reached) = {
            let ipfs = node.ipfs.lock().unwrap();
            (ipfs.on, ipfs.reached)
        };
        if !on {
            continue;
        }
        let (here, missing) = {
            let images = node.images.lock().unwrap();
            (images.listed(), images.missing())
        };
        let next = choose(&mut node.ipfs.lock().unwrap(), missing, &mut budget);
        if let Some((look, files)) = next {
            let n = node.clone();
            if !crate::node::spawn(move || get(&n, &look, &files)) {
                node.ipfs.lock().unwrap().sources.remove(&look);
            }
            continue;
        }
        if !reached || budget == 0 {
            continue;
        }
        let file = {
            let mut ipfs = node.ipfs.lock().unwrap();
            let last = |f: &H256| ipfs.announced.get(f).copied().unwrap_or(0);
            let next = here.into_iter().min_by_key(last).filter(|f| last(f) + AGAIN <= now());
            next.inspect(|f| {
                ipfs.announced.insert(*f, now());
            })
        };
        if let Some(file) = file {
            budget -= 1;
            let ip = node.ipfs.lock().unwrap().address();
            let told = match ip {
                Some(ip) => search::announce(&node, &file, &SocketAddr::new(ip, node.p2p_port)),
                None => {
                    // The first search tells the address.
                    search::find(&node, &file);
                    0
                }
            };
            if told == 0 {
                // It is as if nothing had happened, but for a pause of some minutes.
                node.ipfs.lock().unwrap().announced.insert(file, (now() + 300).saturating_sub(AGAIN));
            }
        }
    }
}

/// The secret behind the node's name on IPFS. It stays the same with a folder.
pub fn seed(dir: &Option<String>) -> [u8; 32] {
    let place = dir.as_ref().map(|d| format!("{}/ipfs.key", d));
    let old = place.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| crate::hex::decode(t.trim()));
    if let Some(s) = old.and_then(|b| b.try_into().ok()) {
        return s;
    }
    let new = keys::random().unwrap_or([0; 32]);
    if let Some(p) = place {
        let _ = std::fs::write(p, crate::hex::encode0x(&new));
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// Two ends of one connection on this computer
    fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        (a, l.accept().unwrap().0)
    }

    #[test]
    fn two_links_understand_each_other() {
        let (a, b) = pair();
        let long: Vec<u8> = (0..700_000u32).map(|i| (i.wrapping_mul(i) >> 8) as u8).collect();
        let sent = framed(&long);
        let other = std::thread::spawn(move || {
            let me = Me::new(&[2; 32]);
            let mut link = Link::new(b, &me, false, offers()).unwrap();
            assert_eq!(link.id, Me::new(&[1; 32]).id);
            // Says everything back, until the other side has gone.
            while link.step(50).is_some() {
                for (id, what) in link.guests() {
                    assert_eq!(what, FILES);
                    if let Some(m) = link.message(id) {
                        link.say(id, &framed(&m));
                        link.finish(id);
                    }
                }
            }
        });
        let mut link = Link::new(a, &Me::new(&[1; 32]), true, offers()).unwrap();
        assert_eq!(link.id, Me::new(&[2; 32]).id);
        let ids = [link.open(FILES, &sent), link.open(FILES, &framed(b"short"))];
        // Nobody there does this.
        let none = link.open(DIRECTORY, &framed(b"?"));
        let mut got = HashMap::new();
        let until = now() + 20;
        while got.len() < 2 && now() < until {
            link.step(50).unwrap();
            for id in ids {
                if let Some(m) = link.message(id) {
                    got.insert(id, m);
                }
            }
        }
        assert!(got[&ids[0]] == long && got[&ids[1]] == b"short");
        // Asking for something else only ends that one stream.
        assert!(!link.is_open(none) && link.step(50).is_some());
        drop(link);
        other.join().unwrap();
    }

    #[test]
    fn nonsense_ends_a_connection() {
        for junk in [&b""[..], b"\x13/multistream/1.0.0\n", b"\x13/multistream/1.0.0\n\x07/noise\n\x00\x05hello", &[0xff; 5000]] {
            let (mut a, b) = pair();
            a.write_all(junk).unwrap();
            a.shutdown(std::net::Shutdown::Write).unwrap();
            assert!(Link::new(b, &Me::new(&[1; 32]), false, offers()).is_none());
        }
    }

    /// Reads a well-known file from the public IPFS, and tells nobody anything:
    ///   cargo test --release -- --ignored public_ipfs
    #[test]
    #[ignore]
    fn public_ipfs() {
        let chain = crate::chain::Chain::new(crate::config::Config::dev(1, 12, 0), true);
        let setup = crate::node::Setup { dir: None, rpc: String::new(), p2p: String::new(), control: None };
        let node = Arc::new(Node::new(chain, 1, 0, true, setup));
        // QmQPeNsJPyVWPFDVHb77w8G42Fvo15z4bG2X8D2GhfbSXc, which comes with IPFS's program
        let file = crate::hex::decode("1e7bbdc0fa65843fb589401c4ef41cda75020b9a0075247850e222b9ec6f3463").unwrap().try_into().unwrap();
        let found = search::find(&node, &file);
        println!("{} close nodes answer, and {} have the file", found.near.len(), found.holders.len());
        assert!(found.near.len() > 10 && !found.holders.is_empty());
        let ipfs = node.ipfs.lock().unwrap().address();
        println!("they see this node at a public address: {}", ipfs.is_some());
        let files = [(file, Codec::Raw)];
        assert!(found.holders.iter().any(|h| fetch(&node, h, &files, &mut |_| {}) == 1));
    }
}
