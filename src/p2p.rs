//! How nodes talk to each other: length-prefixed messages over TCP. Nothing in
//! them is secret, and every block, vote and transaction carries its own proof
//! or signature, so the connection needs no encryption that a quantum computer
//! could break.
//!
//! A message is its length (4 bytes, big endian), a kind (1 byte) and RLP.

use crate::block::{Block, Vote};
use crate::chain::{now, Refused, TOO_OLD};
use crate::images;
use crate::ipfs;
use crate::node::{spawn, Node};
use crate::rlp::{self, Item};
use crate::term;
use crate::trie::H256;
use crate::tx::Tx;
use crate::u256::U256;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const VERSION: u64 = 3;
const STATUS: u8 = 0;
const GET_BLOCKS: u8 = 1;
const BLOCKS: u8 = 2;
const NEW_BLOCK: u8 = 3;
const TXS: u8 = 4;
const VOTES: u8 = 5;
const PEERS: u8 = 6;
const GET_IMAGES: u8 = 7;
const IMAGE: u8 = 8;

const MAX_MESSAGE: usize = 24 << 20;
const MAX_QUEUE: usize = 64 << 20;
/// How many nodes to stay connected with, unless the owner says otherwise.
pub const MAX_PEERS: u64 = 32;
/// How many connections to look for. Others may come on top.
const WANTED: usize = 16;
/// With so many connections, there is no need for the built-in addresses.
const ENOUGH: usize = 3;
/// How many connections one address can have, so that nobody takes all places.
const PER_ADDRESS: usize = 4;
const BATCH: usize = 256;

/// The address of another node, and how it went with it.
#[derive(Clone, Default)]
pub struct Known {
    /// Someone answered there, so it is worth telling others.
    pub open: bool,
    /// It stays, whether it answers or not: the owner named it, or it is built in.
    pub kept: bool,
    pub seed: bool,
    pub fails: u32,
    /// When to try it again.
    pub next: u64,
}

/// Whether an address is one of the whole internet, not of a home or a computer.
pub fn is_public(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [x, y, ..] = a.octets();
            // 100.64/10 is for the inside of providers, and 198.18/15 for tests.
            let inner = (x == 100 && y & 0xc0 == 64) || (x == 198 && y & 0xfe == 18) || x == 0 || x >= 240;
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_multicast() || inner)
        }
        IpAddr::V6(a) => a.segments()[0] & 0xe000 == 0x2000,
    }
}

/// Whether to believe an address from someone at `from`: addresses inside a
/// network mean something only there.
fn is_plausible(at: &SocketAddr, from: &IpAddr) -> bool {
    at.port() != 0 && (is_public(&at.ip()) || !is_public(from))
}

struct Outbox {
    messages: VecDeque<Vec<u8>>,
    bytes: usize,
    closed: bool,
}

pub struct Peer {
    pub id: u64,
    pub address: String,
    /// The random number that the other node drew at its start.
    pub node_id: u64,
    ip: IpAddr,
    outbox: Mutex<Outbox>,
    ready: Condvar,
    stream: TcpStream,
}

impl Peer {
    pub fn send(&self, message: Vec<u8>) {
        let mut out = self.outbox.lock().unwrap();
        out.bytes += message.len();
        if out.bytes > MAX_QUEUE {
            // Too slow to keep.
            out.closed = true;
            let _ = self.stream.shutdown(Shutdown::Both);
        } else {
            out.messages.push_back(message);
        }
        self.ready.notify_all();
    }

    pub fn close(&self) {
        self.outbox.lock().unwrap().closed = true;
        let _ = self.stream.shutdown(Shutdown::Both);
        self.ready.notify_all();
    }
}

fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    let body = rlp::list(payload);
    let mut out = ((body.len() + 1) as u32).to_be_bytes().to_vec();
    out.push(kind);
    out.extend_from_slice(&body);
    out
}

pub fn new_block(block: &Block) -> Vec<u8> {
    frame(NEW_BLOCK, &block.encode())
}

pub fn transactions(txs: &[Arc<Tx>]) -> Vec<u8> {
    let mut p = Vec::new();
    for t in txs {
        rlp::put_bytes(&mut p, &t.raw);
    }
    frame(TXS, &p)
}

pub fn votes(votes: &[Vote]) -> Vec<u8> {
    let mut p = Vec::new();
    for v in votes {
        p.extend_from_slice(&v.encode());
    }
    frame(VOTES, &p)
}

/// Asks for the files of images by their hashes.
pub fn ask_images(files: &[H256]) -> Vec<u8> {
    let mut p = Vec::new();
    for f in files {
        rlp::put_bytes(&mut p, f);
    }
    frame(GET_IMAGES, &p)
}

fn image(data: &[u8]) -> Vec<u8> {
    let mut p = Vec::new();
    rlp::put_bytes(&mut p, data);
    frame(IMAGE, &p)
}

fn status(node: &Node) -> Vec<u8> {
    let chain = node.chain.lock().unwrap();
    let head = chain.head();
    let mut p = Vec::new();
    rlp::put_u64(&mut p, VERSION);
    rlp::put_u64(&mut p, chain.config.chain_id);
    rlp::put_bytes(&mut p, &chain.genesis_hash());
    rlp::put_u256(&mut p, &head.total_difficulty);
    rlp::put_bytes(&mut p, &head.hash);
    rlp::put_u64(&mut p, node.p2p_port as u64);
    rlp::put_u64(&mut p, node.id);
    frame(STATUS, &p)
}

struct Status {
    total_difficulty: U256,
    head: H256,
    port: u16,
    node_id: u64,
}

/// Reads a status, if the other node is on the same chain.
fn read_status(node: &Node, item: &Item) -> Option<Status> {
    let i = item.list()?;
    let chain = node.chain.lock().unwrap();
    let same = i.len() == 7
        && i[0].u64()? == VERSION
        && i[1].u64()? == chain.config.chain_id
        && i[2].array::<32>()? == chain.genesis_hash();
    if !same {
        return None;
    }
    Some(Status {
        total_difficulty: i[3].u256()?,
        head: i[4].array()?,
        port: u16::try_from(i[5].u64()?).ok()?,
        node_id: i[6].u64()?,
    })
}

/// Asks for the blocks after what this node has. `last` is the latest block
/// that came from the peer, which may be on a side chain here.
fn ask_blocks(node: &Node, peer: &Peer, last: Option<H256>) {
    let mut p = Vec::new();
    if let Some(h) = last {
        rlp::put_bytes(&mut p, &h);
    }
    for h in node.chain.lock().unwrap().locator() {
        rlp::put_bytes(&mut p, &h);
    }
    peer.send(frame(GET_BLOCKS, &p));
}

fn read_message(stream: &mut TcpStream) -> Option<(u8, Item)> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).ok()?;
    let len = u32::from_be_bytes(len) as usize;
    if len < 2 || len > MAX_MESSAGE {
        return None;
    }
    // Grows as the bytes come in, so a false length costs nothing.
    let mut data = Vec::new();
    stream.take(len as u64).read_to_end(&mut data).ok()?;
    if data.len() != len {
        return None;
    }
    Some((data[0], rlp::decode(&data[1..])?))
}

fn write_all(peer: Arc<Peer>, node: Arc<Node>) {
    let mut stream = match peer.stream.try_clone() {
        Ok(s) => s,
        Err(_) => return peer.close(),
    };
    loop {
        let next = {
            let mut out = peer.outbox.lock().unwrap();
            if out.messages.is_empty() && !out.closed {
                out = peer.ready.wait_timeout(out, Duration::from_secs(20)).unwrap().0;
            }
            if out.closed {
                return;
            }
            let m = out.messages.pop_front();
            out.bytes -= m.as_ref().map_or(0, |m| m.len());
            m
        };
        // A status in every quiet moment keeps the connection open, and tells
        // the peer if it is behind.
        let message = match next {
            Some(m) => m,
            None => status(&node),
        };
        if stream.write_all(&message).is_err() {
            return peer.close();
        }
    }
}

/// How a connection went.
enum End {
    /// It is this node itself, or one of another chain.
    Useless,
    /// The two are connected already.
    Twice,
    /// No answer, or none that makes sense.
    Failed,
    /// It lasted so many seconds.
    Served(u64),
}

/// Serves a connection until it ends.
fn serve(node: &Arc<Node>, mut stream: TcpStream, dialed: Option<String>) -> End {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    if stream.write_all(&status(node)).is_err() {
        return End::Failed;
    }
    let hello = match read_message(&mut stream) {
        Some((STATUS, item)) => match read_status(node, &item) {
            Some(s) if s.node_id != node.id => s,
            _ => return End::Useless,
        },
        _ => return End::Failed,
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let (from, own) = match (stream.peer_addr(), stream.try_clone()) {
        (Ok(a), Ok(s)) => (a.ip(), s),
        _ => return End::Failed,
    };
    let back = SocketAddr::new(from, hello.port);
    let calls = dialed.is_none();
    let address = dialed.unwrap_or_else(|| back.to_string());
    let peer = Arc::new(Peer {
        id: node.peer_id.fetch_add(1, Ordering::SeqCst),
        address: address.clone(),
        node_id: hello.node_id,
        ip: from,
        outbox: Mutex::new(Outbox { messages: VecDeque::new(), bytes: 0, closed: false }),
        ready: Condvar::new(),
        stream: own,
    });
    {
        let mut peers = node.peers.lock().unwrap();
        if peers.iter().any(|p| p.node_id == hello.node_id) {
            return End::Twice;
        }
        let same = peers.iter().filter(|p| p.ip == from).count();
        if peers.len() as u64 >= node.max_peers.load(Ordering::SeqCst) || (is_public(&from) && same >= PER_ADDRESS) {
            drop(peers);
            // There is no room, but it can still meet others here. It may have
            // sent something already. Ending without reading that would take back
            // what is on the way to it.
            let _ = stream.write_all(&introductions(node));
            let _ = stream.shutdown(Shutdown::Write);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let (until, mut rest) = (now() + 5, [0; 4096]);
            while now() < until && stream.read(&mut rest).is_ok_and(|n| n > 0) {}
            return End::Served(0);
        }
        peers.push(peer.clone());
    }
    let start = now();
    term::event(&format!("peer {} connected", address));
    if !calls {
        if let Some(k) = node.addresses.lock().unwrap().get_mut(&address) {
            k.open = true;
        }
    }
    if calls && hello.port != 0 {
        // Whether others can reach it too shows only when someone tries.
        let node = node.clone();
        spawn(move || {
            if TcpStream::connect_timeout(&back, Duration::from_secs(3)).is_ok() {
                remember(&node, back, true);
            }
        });
    }
    let (writer, writer_node) = (peer.clone(), node.clone());
    spawn(move || write_all(writer, writer_node));
    greet(node, &peer, &hello);
    while let Some((kind, item)) = read_message(&mut stream) {
        if handle(node, &peer, kind, &item).is_none() {
            term::event(&format!("peer {} broke the protocol", address));
            break;
        }
    }
    peer.close();
    node.peers.lock().unwrap().retain(|p| p.id != peer.id);
    term::event(&format!("peer {} disconnected", address));
    End::Served(now().saturating_sub(start))
}

fn remember(node: &Node, address: SocketAddr, open: bool) {
    let mut known = node.addresses.lock().unwrap();
    if known.len() < 1000 || known.contains_key(&address.to_string()) {
        known.entry(address.to_string()).or_default().open |= open;
    }
}

/// Some addresses where nodes answered.
fn introductions(node: &Node) -> Vec<u8> {
    let mut p = Vec::new();
    let known = node.addresses.lock().unwrap();
    // Built-in ones have names, and everybody has them.
    for (a, _) in known.iter().filter(|(a, k)| k.open && a.parse::<SocketAddr>().is_ok()).take(64) {
        rlp::put_bytes(&mut p, a.as_bytes());
    }
    frame(PEERS, &p)
}

fn greet(node: &Node, peer: &Peer, hello: &Status) {
    peer.send(introductions(node));
    let (txs, pending) = {
        let chain = node.chain.lock().unwrap();
        (chain.pool.all(), chain.pending_votes())
    };
    for some in txs.chunks(BATCH) {
        peer.send(transactions(some));
    }
    for some in pending.chunks(BATCH) {
        peer.send(votes(some));
    }
    follow(node, peer, hello);
}

/// Asks a peer for its blocks if it is ahead.
fn follow(node: &Node, peer: &Peer, theirs: &Status) {
    let behind = {
        let chain = node.chain.lock().unwrap();
        theirs.total_difficulty > chain.head().total_difficulty && chain.entry(&theirs.head).is_none()
    };
    if behind {
        ask_blocks(node, peer, None);
    }
}

/// Acts on a message. None means that the peer broke the rules.
fn handle(node: &Node, peer: &Peer, kind: u8, item: &Item) -> Option<()> {
    let list = item.list()?;
    match kind {
        STATUS => {
            let theirs = read_status(node, item)?;
            follow(node, peer, &theirs);
        }
        GET_BLOCKS => {
            let mut locator = Vec::new();
            for h in list.iter().take(128) {
                locator.push(h.array::<32>()?);
            }
            let found = node.chain.lock().unwrap().after(&locator, BATCH);
            let mut p = Vec::new();
            for e in found {
                p.extend_from_slice(&e.block.encode());
            }
            peer.send(frame(BLOCKS, &p));
        }
        BLOCKS => {
            let mut last = None;
            let mut fresh = false;
            for b in list {
                let block = Block::from_item(b)?;
                let hash = block.header.hash();
                let outcome = node.chain.lock().unwrap().import(block, false);
                match outcome {
                    Ok(_) => fresh = true,
                    Err(Refused::Known) => {}
                    Err(Refused::UnknownParent) => return Some(()),
                    Err(Refused::Invalid(why)) => return tolerate(node, peer, why),
                }
                last = Some(hash);
            }
            if fresh {
                let height = node.chain.lock().unwrap().head().block.header.number;
                term::event(&format!("synced to block {}", height));
            }
            // A batch may hold only blocks that are known already, if this node
            // has seen the peer's fork before, and big blocks make it short. So
            // only an empty one is the end.
            if last.is_some() {
                ask_blocks(node, peer, last);
            }
        }
        NEW_BLOCK => {
            match node.add_block(Block::from_item(list.first()?)?, Some(peer.id)) {
                Ok(_) | Err(Refused::Known) => {}
                Err(Refused::UnknownParent) => ask_blocks(node, peer, None),
                Err(Refused::Invalid(why)) => return tolerate(node, peer, why),
            }
        }
        TXS => {
            for t in list.iter().take(BATCH) {
                let tx = Tx::decode(t.bytes()?).ok()?;
                let _ = node.add_tx(tx, Some(peer.id));
            }
        }
        VOTES => {
            for v in list.iter().take(BATCH) {
                let vote = Vote::decode(v)?;
                if node.chain.lock().unwrap().add_vote(vote.clone()) {
                    node.broadcast(&votes(&[vote]), Some(peer.id));
                }
            }
        }
        PEERS => {
            for a in list.iter().take(64) {
                let text = std::str::from_utf8(a.bytes()?).ok()?;
                let address: SocketAddr = text.parse().ok()?;
                if is_plausible(&address, &peer.ip) {
                    remember(node, address, false);
                }
            }
        }
        GET_IMAGES => {
            for f in list.iter().take(images::ASKED) {
                let found = node.images.lock().unwrap().get(&f.array::<32>()?);
                if let Some(data) = found {
                    peer.send(image(&data));
                }
            }
        }
        IMAGE => {
            let data = list.first()?.bytes()?.to_vec();
            let world = node.chain.lock().unwrap().head_world().clone();
            node.images.lock().unwrap().receive(data, &world, now());
        }
        _ => return None,
    }
    Some(())
}

/// An invalid block ends the connection, unless the clocks may be to blame.
fn tolerate(node: &Node, peer: &Peer, why: &str) -> Option<()> {
    term::event(&format!("peer {} sent a block that was refused: {}", peer.address, why));
    if why == TOO_OLD && !node.is_astray.swap(true, Ordering::SeqCst) {
        node.note(String::from(
            "Another node has a heavier chain that left this one's more than 1,024 blocks ago, so this node can't change \
             over to it. If that is the chain that others are on, stop this node, move its file blocks.rlp away, and start again.",
        ));
    }
    if why == "block in the future" { Some(()) } else { None }
}

pub fn listen(node: Arc<Node>, listener: TcpListener) {
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            // Some more than there are places, to introduce those that find none.
            if node.callers.fetch_add(1, Ordering::SeqCst) >= node.max_peers.load(Ordering::SeqCst) + 32 {
                node.callers.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let served = node.clone();
            let started = spawn(move || {
                // A program of IPFS speaks first, and so does a node of Yin.
                let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
                let mut first = [0];
                if stream.peek(&mut first).is_ok_and(|n| n == 1) {
                    if first[0] == ipfs::FIRST {
                        ipfs::serve(&served, stream);
                    } else {
                        served.ipfs.lock().unwrap().reach(&stream);
                        serve(&served, stream, None);
                    }
                }
                served.callers.fetch_sub(1, Ordering::SeqCst);
            });
            if !started {
                node.callers.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}

/// Connects to an address, which can have a name, and serves the connection.
fn call(node: &Arc<Node>, address: &str) -> End {
    let targets = match address.to_socket_addrs() {
        Ok(t) => t,
        Err(_) => return End::Failed,
    };
    for t in targets.take(4) {
        if let Ok(stream) = TcpStream::connect_timeout(&t, Duration::from_secs(3)) {
            return serve(node, stream, Some(String::from(address)));
        }
    }
    End::Failed
}

/// Notes how a call went, and when to try that address again.
fn learn(known: &mut HashMap<String, Known>, address: &str, end: End) {
    let k = match known.get_mut(address) {
        Some(k) => k,
        None => return,
    };
    let wait = match end {
        End::Useless if k.kept && !k.seed => 60,
        End::Useless => {
            known.remove(address);
            return;
        }
        End::Twice => 600,
        // A node without room ends the connection at once.
        End::Served(s) if s >= 30 => {
            (k.open, k.fails) = (true, 0);
            5
        }
        End::Served(_) | End::Failed => {
            k.open = k.open && k.fails < 3;
            k.fails += 1;
            if k.fails > 8 && !k.kept {
                known.remove(address);
                return;
            }
            (5 << k.fails.min(10)).min(if k.kept { 60 } else { 3600 })
        }
    };
    k.next = now() + wait;
}

/// Keeps connections to other nodes, and tells the owner if there are none.
pub fn dial(node: Arc<Node>) {
    let (mut met, mut told, mut saved) = (now(), false, Vec::new());
    loop {
        let time = now();
        let connected: Vec<String> = node.peers.lock().unwrap().iter().map(|p| p.address.clone()).collect();
        let mut room = WANTED.saturating_sub(connected.len()).min(8);
        let mut calls = Vec::new();
        let mut open = Vec::new();
        for (a, k) in node.addresses.lock().unwrap().iter_mut() {
            if k.open && !k.kept {
                open.push(a.clone());
            }
            if room > 0 && k.next <= time && !connected.contains(a) && !(k.seed && connected.len() >= ENOUGH) {
                // Until the call is over.
                k.next = u64::MAX;
                calls.push(a.clone());
                room -= 1;
            }
        }
        for a in calls {
            let caller = node.clone();
            let address = a.clone();
            let started = spawn(move || {
                let end = call(&caller, &address);
                learn(&mut caller.addresses.lock().unwrap(), &address, end);
            });
            if !started {
                learn(&mut node.addresses.lock().unwrap(), &a, End::Failed);
            }
        }
        if !connected.is_empty() {
            (met, told) = (time, false);
        } else if !told && time > met + 60 && node.expects_others() {
            told = true;
            node.note(String::from(
                "No other node is connected. Blocks that this node makes alone are lost if the others have a heavier chain.",
            ));
        }
        open.sort();
        if open != saved {
            node.save_addresses(&open);
            saved = open;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plausible_addresses_count() {
        let ip = |a: &str| a.parse::<IpAddr>().unwrap();
        for a in ["8.8.8.8", "88.99.37.162", "2a01:4f8:c17:38f8::1", "100.128.0.1", "172.32.0.1"] {
            assert!(is_public(&ip(a)), "{}", a);
        }
        for a in ["127.0.0.1", "10.0.0.1", "192.168.1.1", "172.17.0.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "224.0.0.1",
            "255.255.255.255", "::1", "fe80::1", "fd00::1", "::ffff:10.0.0.1"] {
            assert!(!is_public(&ip(a)), "{}", a);
        }
        let at = |a: &str| a.parse::<SocketAddr>().unwrap();
        // Someone on the internet can't send this node into its own network.
        assert!(!is_plausible(&at("10.0.0.1:80"), &ip("8.8.8.8")));
        assert!(is_plausible(&at("10.0.0.1:80"), &ip("10.0.0.2")));
        assert!(is_plausible(&at("8.8.4.4:30946"), &ip("8.8.8.8")));
        assert!(!is_plausible(&at("8.8.4.4:0"), &ip("8.8.8.8")));
    }

    #[test]
    fn addresses_that_fail_are_forgotten() {
        let mut known = HashMap::new();
        for (a, kept, seed) in [("1.1.1.1:1", false, false), ("named:1", true, false), ("seed:1", true, true)] {
            known.insert(String::from(a), Known { kept, seed, ..Known::default() });
        }
        for n in 1..=9 {
            for a in ["1.1.1.1:1", "named:1", "seed:1"] {
                learn(&mut known, a, End::Failed);
            }
            assert_eq!(known.contains_key("1.1.1.1:1"), n < 9);
        }
        assert!(known.values().all(|k| k.next <= now() + 60));
        learn(&mut known, "named:1", End::Served(100));
        assert!(known["named:1"].open && known["named:1"].fails == 0);
        // A built-in address that is this node itself.
        learn(&mut known, "seed:1", End::Useless);
        learn(&mut known, "named:1", End::Useless);
        assert_eq!(known.len(), 1);
    }
}
