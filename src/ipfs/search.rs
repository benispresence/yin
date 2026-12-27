//! IPFS's directory of who has which file (its Kademlia DHT). The entries for a
//! file are at the nodes whose names are closest to the file's. This asks nodes
//! that are closer and closer until it has found those. It only asks, and never
//! keeps entries for others.

use super::link::Link;
use super::wire::{framed, key, parts, put, put_number, read_contact, Contact};
use super::{greet, tend, DIRECTORY};
use crate::account::H256;
use crate::chain::now;
use crate::crypto::sha2::sha256;
use crate::node::{spawn, Node};
use std::collections::BTreeMap;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How many nodes have an entry, by IPFS's rules
const COPIES: usize = 20;
/// How many nodes to ask at a time, and in all
const AT_ONCE: usize = 8;
const MOST: usize = 120;
/// The longest time for a search, in seconds
const PATIENCE: u64 = 60;
/// How many nodes to remember for the next search
const REMEMBERED: usize = 200;

const ADD: u64 = 2;
const GET: u64 = 3;

/// Where IPFS's own nodes for beginners are, which its programs begin with too
fn beginnings() -> Vec<String> {
    let names = [
        "sv15.bootstrap.libp2p.io:4001",
        "ny5.bootstrap.libp2p.io:4001",
        "am6.bootstrap.libp2p.io:4001",
        "sg1.bootstrap.libp2p.io:4001",
        "104.131.131.82:4001",
    ];
    names.into_iter().map(String::from).collect()
}

enum State {
    New,
    Asked,
    Good(Option<Link>),
    Bad,
}

struct Spot {
    who: Contact,
    state: State,
}

#[derive(Default)]
struct Search {
    /// By how far they are from the file
    spots: BTreeMap<H256, Spot>,
    asked: usize,
    busy: usize,
    workers: usize,
    /// Those that say they have it
    holders: Vec<Contact>,
}

/// How a search ended: the closest nodes, with the connections that are still
/// open, and those that have the file.
pub struct Found {
    pub near: Vec<Link>,
    pub holders: Vec<Contact>,
}

fn distance(file: &H256, id: &[u8]) -> H256 {
    let (a, b) = (sha256(&key(file)), sha256(id));
    std::array::from_fn(|i| a[i] ^ b[i])
}

impl Search {
    fn add(&mut self, file: &H256, who: Contact) {
        self.spots.entry(distance(file, &who.id)).or_insert(Spot { who, state: State::New });
    }

    /// The closest node that nobody has asked, if it is among the closest that
    /// could answer.
    fn next(&mut self) -> Option<(H256, Contact)> {
        let could = self.spots.iter_mut().filter(|(_, s)| !matches!(s.state, State::Bad)).take(COPIES);
        for (d, s) in could {
            if matches!(s.state, State::New) && self.asked < MOST {
                s.state = State::Asked;
                self.asked += 1;
                self.busy += 1;
                return Some((*d, s.who.clone()));
            }
        }
        None
    }

    /// Lets go of the connections with nodes that are too far away by now.
    fn trim(&mut self) {
        let mut good = 0;
        for s in self.spots.values_mut() {
            if let State::Good(l) = &mut s.state {
                good += 1;
                if good > COPIES {
                    *l = None;
                }
            }
        }
    }
}

/// Asks a node for the nodes that are closer to a file, and for those that have it.
fn ask(node: &Node, link: &mut Link, file: &H256) -> Option<(Vec<Contact>, Vec<Contact>)> {
    let mut m = Vec::new();
    put_number(&mut m, 1, GET);
    put(&mut m, 2, &key(file));
    let id = link.open(DIRECTORY, &framed(&m));
    let until = now() + 8;
    loop {
        link.step(200)?;
        tend(node, link, &mut Vec::new(), &mut Default::default());
        if let Some(answer) = link.message(id) {
            link.finish(id);
            let read = |field| parts(&answer, field).into_iter().take(40).filter_map(read_contact).collect();
            return Some((read(8), read(9)));
        }
        if now() > until || !link.is_open(id) {
            return None;
        }
    }
}

fn work(node: &Node, search: &Mutex<Search>, file: &H256, until: u64) {
    loop {
        let next = {
            let mut s = search.lock().unwrap();
            match s.next() {
                Some(n) => Some(n),
                None if s.busy == 0 => return,
                None => None,
            }
        };
        if now() > until {
            return;
        }
        let (d, who) = match next {
            Some(n) => n,
            None => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let mut link = who.at.iter().take(2).find_map(|a| greet(node, a));
        let answer = link.as_mut().and_then(|l| ask(node, l, file));
        let mut s = search.lock().unwrap();
        s.busy -= 1;
        let state = match answer {
            Some((closer, holders)) => {
                for c in closer {
                    s.add(file, c);
                }
                for h in holders {
                    if s.holders.len() < 20 && !s.holders.contains(&h) {
                        s.holders.push(h);
                    }
                }
                State::Good(link)
            }
            None => State::Bad,
        };
        if let Some(spot) = s.spots.get_mut(&d) {
            spot.state = state;
        }
        s.trim();
    }
}

/// Looks for a file in the directory.
pub fn find(node: &Arc<Node>, file: &H256) -> Found {
    let mut s = Search::default();
    for c in node.ipfs.lock().unwrap().contacts.iter() {
        s.add(file, c.clone());
    }
    if s.spots.len() < COPIES {
        let own = node.ipfs.lock().unwrap().beginnings.clone();
        let names: Vec<String> = if own.is_empty() { beginnings() } else { own };
        for at in names.iter().filter_map(|b| b.to_socket_addrs().ok()?.next()) {
            let closer = greet(node, &at).and_then(|mut l| {
                s.add(file, Contact { id: l.id.clone(), at: vec![at] });
                ask(node, &mut l, file)
            });
            for c in closer.into_iter().flat_map(|a| a.0) {
                s.add(file, c);
            }
            if s.spots.len() >= COPIES {
                break;
            }
        }
    }
    s.workers = AT_ONCE;
    let search = Arc::new(Mutex::new(s));
    let until = now() + PATIENCE;
    for _ in 0..AT_ONCE {
        let (search_too, node, file) = (search.clone(), node.clone(), *file);
        let started = spawn(move || {
            work(&node, &search_too, &file, until);
            search_too.lock().unwrap().workers -= 1;
        });
        if !started {
            search.lock().unwrap().workers -= 1;
        }
    }
    while search.lock().unwrap().workers > 0 {
        std::thread::sleep(Duration::from_millis(100));
    }
    let done = std::mem::take(&mut *search.lock().unwrap());
    let (mut near, mut good) = (Vec::new(), Vec::new());
    for spot in done.spots.into_values() {
        if let State::Good(link) = spot.state {
            near.extend(link);
            good.push(spot.who);
        }
    }
    // Far ones are good to begin with, wherever the next file is.
    let mut state = node.ipfs.lock().unwrap();
    good.retain(|c| !state.contacts.contains(c));
    state.contacts.extend(good);
    let extra = state.contacts.len().saturating_sub(REMEMBERED);
    state.contacts.drain(..extra);
    Found { near, holders: done.holders }
}

/// Tells the nodes closest to a file that this one has it. Returns how many got it.
pub fn announce(node: &Arc<Node>, file: &H256, at: &SocketAddr) -> usize {
    let mut me = Vec::new();
    put(&mut me, 1, &node.ipfs.lock().unwrap().me.id);
    put(&mut me, 2, &super::wire::address(at));
    put_number(&mut me, 3, 1);
    let mut m = Vec::new();
    put_number(&mut m, 1, ADD);
    put(&mut m, 2, &key(file));
    put(&mut m, 9, &me);
    let m = framed(&m);
    let mut told = 0;
    for mut link in find(node, file).near {
        let id = link.open(DIRECTORY, &m);
        link.finish(id);
        // There is no answer, only the end of the stream.
        let until = now() + 2;
        while now() <= until && link.is_open(id) && link.step(50).is_some() {}
        if !link.is_open(id) {
            told += 1;
        }
    }
    told
}
