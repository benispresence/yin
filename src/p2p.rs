//! How nodes talk to each other: length-prefixed messages over TCP. Nothing in
//! them is secret, and every block, vote and transaction carries its own proof
//! or signature, so the connection needs no encryption that a quantum computer
//! could break.
//!
//! A message is its length (4 bytes, big endian), a kind (1 byte) and RLP.

use crate::block::{Block, Vote};
use crate::chain::Refused;
use crate::node::{spawn, Node};
use crate::rlp::{self, Item};
use crate::trie::H256;
use crate::tx::Tx;
use crate::u256::U256;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const VERSION: u64 = 2;
const STATUS: u8 = 0;
const GET_BLOCKS: u8 = 1;
const BLOCKS: u8 = 2;
const NEW_BLOCK: u8 = 3;
const TXS: u8 = 4;
const VOTES: u8 = 5;
const PEERS: u8 = 6;

const MAX_MESSAGE: usize = 24 << 20;
const MAX_QUEUE: usize = 64 << 20;
const MAX_PEERS: usize = 32;
const BATCH: usize = 256;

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

/// Serves a connection until it ends.
fn serve(node: Arc<Node>, mut stream: TcpStream, dialed: Option<String>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    if stream.write_all(&status(&node)).is_err() {
        return;
    }
    let hello = match read_message(&mut stream) {
        Some((STATUS, item)) => read_status(&node, &item),
        _ => None,
    };
    let hello = match hello {
        Some(s) if s.node_id != node.id => s,
        _ => {
            // Another chain, or this node itself.
            if let Some(a) = dialed {
                node.addresses.lock().unwrap().remove(&a);
            }
            return;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let address = match (dialed, stream.peer_addr()) {
        (Some(a), _) => a,
        (None, Ok(from)) => SocketAddr::new(from.ip(), hello.port).to_string(),
        (None, Err(_)) => return,
    };
    let own = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let peer = Arc::new(Peer {
        id: node.peer_id.fetch_add(1, Ordering::SeqCst),
        address: address.clone(),
        node_id: hello.node_id,
        outbox: Mutex::new(Outbox { messages: VecDeque::new(), bytes: 0, closed: false }),
        ready: Condvar::new(),
        stream: own,
    });
    {
        let mut peers = node.peers.lock().unwrap();
        if peers.len() >= MAX_PEERS || peers.iter().any(|p| p.node_id == hello.node_id) {
            return;
        }
        peers.push(peer.clone());
    }
    if hello.port != 0 {
        remember(&node, &address);
    }
    println!("peer {} connected", address);
    let (writer, writer_node) = (peer.clone(), node.clone());
    spawn(move || write_all(writer, writer_node));
    greet(&node, &peer, &hello);
    while let Some((kind, item)) = read_message(&mut stream) {
        if handle(&node, &peer, kind, &item).is_none() {
            println!("peer {} broke the protocol", address);
            break;
        }
    }
    peer.close();
    node.peers.lock().unwrap().retain(|p| p.id != peer.id);
    println!("peer {} disconnected", address);
}

fn remember(node: &Node, address: &str) {
    let mut known = node.addresses.lock().unwrap();
    if known.len() < 1000 {
        known.insert(String::from(address));
    }
}

fn greet(node: &Node, peer: &Peer, hello: &Status) {
    let mut p = Vec::new();
    for a in node.addresses.lock().unwrap().iter().take(64) {
        rlp::put_bytes(&mut p, a.as_bytes());
    }
    peer.send(frame(PEERS, &p));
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
                    Err(Refused::Invalid(why)) => return tolerate(peer, why),
                }
                last = Some(hash);
            }
            if fresh {
                let height = node.chain.lock().unwrap().head().block.header.number;
                println!("synced to block {}", height);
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
                Err(Refused::Invalid(why)) => return tolerate(peer, why),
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
                remember(node, &address.to_string());
            }
        }
        _ => return None,
    }
    Some(())
}

/// An invalid block ends the connection, unless the clocks may be to blame.
fn tolerate(peer: &Peer, why: &str) -> Option<()> {
    println!("peer {} sent a block that was refused: {}", peer.address, why);
    if why == "block in the future" { Some(()) } else { None }
}

pub fn listen(node: Arc<Node>, listener: TcpListener) {
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            if node.peers.lock().unwrap().len() < MAX_PEERS {
                let node = node.clone();
                spawn(move || serve(node, stream, None));
            }
        }
    }
}

pub fn dial(node: Arc<Node>) {
    loop {
        let connected: Vec<String> = node.peers.lock().unwrap().iter().map(|p| p.address.clone()).collect();
        let known: Vec<String> = node.addresses.lock().unwrap().iter().cloned().collect();
        let mut room = (MAX_PEERS / 2).saturating_sub(connected.len());
        for a in known {
            if room == 0 || connected.contains(&a) {
                continue;
            }
            let target: SocketAddr = match a.parse() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if let Ok(stream) = TcpStream::connect_timeout(&target, Duration::from_secs(3)) {
                let node = node.clone();
                spawn(move || serve(node, stream, Some(a)));
                room -= 1;
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}
