//! A connection with a node of IPFS, as libp2p defines it: Noise for secrecy
//! (Noise_XX_25519_ChaChaPoly_SHA256), Yamux for many streams on one connection,
//! and multistream-select to agree on what a stream is for.
//!
//! One thread does everything for a connection. It calls `step` again and again,
//! which reads what came and writes what can be written.

use super::wire::{self, framed, name, parts, public_key, put};
use crate::account::H256;
use crate::crypto::chacha;
use crate::crypto::curve25519::{ed25519_check, ed25519_public, ed25519_sign, x25519, x25519_public};
use crate::crypto::sha2::{hmac_sha256, sha256};
use crate::keys;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const HELLO: &str = "/multistream/1.0.0";
const NOISE: &str = "/noise";
const YAMUX: &str = "/yamux/1.0.0";
const SIGNED: &[u8] = b"noise-libp2p-static-key:";

/// How much one side may send on a stream before the other has read it
const WINDOW: u64 = 256 << 10;
/// The most that waits on a connection to be read, and the most streams it has
const MOST: usize = 2 << 20;
const STREAMS: usize = 64;
const LONGEST_NAME: u64 = 128;

const DATA: u8 = 0;
const ROOM: u8 = 1;
const PING: u8 = 2;
const SYN: u16 = 1;
const ACK: u16 = 2;
const FIN: u16 = 4;
const RST: u16 = 8;

/// This node's name on IPFS, and what proves it.
pub struct Me {
    pub key: Vec<u8>,
    pub id: Vec<u8>,
    secret: [u8; 32],
    public: [u8; 32],
    /// What others get to see in the greeting: the key and its signature
    proof: Vec<u8>,
}

impl Me {
    pub fn new(seed: &[u8; 32]) -> Me {
        let key = public_key(&ed25519_public(seed));
        let secret = sha256(&[SIGNED, &seed[..]].concat());
        let public = x25519_public(&secret);
        let mut proof = Vec::new();
        put(&mut proof, 1, &key);
        put(&mut proof, 2, &ed25519_sign(seed, &[SIGNED, &public[..]].concat()));
        Me { id: name(&key), key, secret, public, proof }
    }
}

struct Cipher {
    key: [u8; 32],
    count: u64,
}

impl Cipher {
    fn nonce(&mut self) -> [u8; 12] {
        let mut out = [0; 12];
        out[4..].copy_from_slice(&self.count.to_le_bytes());
        self.count += 1;
        out
    }

    fn seal(&mut self, extra: &[u8], data: &[u8]) -> Vec<u8> {
        let nonce = self.nonce();
        chacha::seal(&self.key, &nonce, extra, data)
    }

    fn open(&mut self, extra: &[u8], data: &[u8]) -> Option<Vec<u8>> {
        let nonce = self.nonce();
        chacha::open(&self.key, &nonce, extra, data)
    }
}

/// The state of the greeting, with the names that Noise has for it
struct Greeting {
    h: H256,
    ck: H256,
    cipher: Cipher,
}

impl Greeting {
    fn new() -> Greeting {
        let start = *b"Noise_XX_25519_ChaChaPoly_SHA256";
        let mut out = Greeting { h: start, ck: start, cipher: Cipher { key: [0; 32], count: 0 } };
        out.note(&[]);
        out
    }

    fn note(&mut self, data: &[u8]) {
        self.h = sha256(&[&self.h[..], data].concat());
    }

    fn derive(&self, input: &[u8]) -> (H256, H256) {
        let t = hmac_sha256(&self.ck, input);
        let first = hmac_sha256(&t, &[1]);
        (first, hmac_sha256(&t, &[&first[..], &[2]].concat()))
    }

    fn mix(&mut self, secret: &[u8; 32], public: &[u8; 32]) {
        let (ck, key) = self.derive(&x25519(secret, public));
        self.ck = ck;
        self.cipher = Cipher { key, count: 0 };
    }

    fn seal(&mut self, data: &[u8]) -> Vec<u8> {
        let out = self.cipher.seal(&self.h, data);
        self.note(&out);
        out
    }

    fn open(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        let out = self.cipher.open(&self.h, data)?;
        self.note(data);
        Some(out)
    }
}

fn send_short(stream: &mut TcpStream, data: &[u8]) -> Option<()> {
    let mut out = (data.len() as u16).to_be_bytes().to_vec();
    out.extend_from_slice(data);
    stream.write_all(&out).ok()
}

fn read_short(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut len = [0; 2];
    stream.read_exact(&mut len).ok()?;
    let mut out = vec![0; u16::from_be_bytes(len) as usize];
    stream.read_exact(&mut out).ok()?;
    Some(out)
}

/// Whom a greeting's proof belongs to. Only keys of the usual kind are checked.
/// Nothing depends on who the others are, since a file is what its hash says.
fn whose(proof: &[u8], public: &[u8; 32]) -> Option<Vec<u8>> {
    let key = *parts(proof, 1).first()?;
    let signature = *parts(proof, 2).first()?;
    if let ([0x08, 0x01, 0x12, 0x20, rest @ ..], Ok(s)) = (key, <&[u8; 64]>::try_from(signature)) {
        let own = <&[u8; 32]>::try_from(rest).ok()?;
        if !ed25519_check(own, &[SIGNED, &public[..]].concat(), s) {
            return None;
        }
    }
    Some(name(key))
}

/// Takes the 32 bytes at the beginning.
fn first(data: &[u8]) -> Option<([u8; 32], &[u8])> {
    Some((data.get(..32)?.try_into().ok()?, &data[32..]))
}

fn line(text: &str) -> Vec<u8> {
    framed(format!("{}\n", text).as_bytes())
}

/// Reads a line from a connection without secrecy, and nothing after it.
fn read_line(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut len = [0];
    stream.read_exact(&mut len).ok()?;
    if len[0] as u64 >= LONGEST_NAME {
        return None;
    }
    let mut out = vec![0; len[0] as usize];
    stream.read_exact(&mut out).ok()?;
    if out.pop() == Some(b'\n') { Some(out) } else { None }
}

/// One stream of a connection
struct Talk {
    /// This side began it.
    own: bool,
    /// What it is for: what this side asked for, or what both agreed on.
    kind: &'static str,
    greeted: bool,
    agreed: bool,
    inbox: Vec<u8>,
    outbox: Vec<u8>,
    room: u64,
    /// Read, but the other side doesn't know yet
    read: u32,
    /// What the next frame says besides its data
    flags: u16,
    /// The other side sends no more, and this one won't once its outbox is empty.
    ended: bool,
    ending: bool,
    finished: bool,
}

pub struct Link {
    stream: TcpStream,
    seals: Cipher,
    opens: Cipher,
    raw: Vec<u8>,
    plain: Vec<u8>,
    pub id: Vec<u8>,
    next: u32,
    talks: HashMap<u32, Talk>,
    /// What others may use streams for here
    offers: Vec<&'static str>,
}

impl Link {
    /// Greets the other side of a fresh connection. `calls` is the side that made it.
    pub fn new(mut stream: TcpStream, me: &Me, calls: bool, offers: Vec<&'static str>) -> Option<Link> {
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
        let s = &mut stream;
        if calls {
            s.write_all(&[line(HELLO), line(NOISE)].concat()).ok()?;
            if read_line(s)? != HELLO.as_bytes() || read_line(s)? != NOISE.as_bytes() {
                return None;
            }
        } else {
            for turn in 0.. {
                let said = read_line(s)?;
                let good = said == HELLO.as_bytes() || said == NOISE.as_bytes();
                s.write_all(&if good { framed(&[&said[..], b"\n"].concat()) } else { line("na") }).ok()?;
                if said == NOISE.as_bytes() {
                    break;
                }
                if turn > 5 {
                    return None;
                }
            }
        }
        let secret = keys::random().ok()?;
        let public = x25519_public(&secret);
        let mut g = Greeting::new();
        let (id, theirs) = if calls {
            g.note(&public);
            g.note(&[]);
            send_short(s, &public)?;
            let message = read_short(s)?;
            let (other, rest) = first(&message)?;
            g.note(&other);
            g.mix(&secret, &other);
            let fixed: [u8; 32] = g.open(rest.get(..48)?)?.try_into().ok()?;
            g.mix(&secret, &fixed);
            let id = whose(&g.open(&rest[48..])?, &fixed)?;
            let mut out = g.seal(&me.public);
            g.mix(&me.secret, &other);
            out.extend_from_slice(&g.seal(&me.proof));
            send_short(s, &out)?;
            (id, 1)
        } else {
            let message = read_short(s)?;
            let (other, rest) = first(&message)?;
            g.note(&other);
            g.note(rest);
            let mut out = public.to_vec();
            g.note(&public);
            g.mix(&secret, &other);
            out.extend_from_slice(&g.seal(&me.public));
            g.mix(&me.secret, &other);
            out.extend_from_slice(&g.seal(&me.proof));
            send_short(s, &out)?;
            let message = read_short(s)?;
            let fixed: [u8; 32] = g.open(message.get(..48)?)?.try_into().ok()?;
            g.mix(&secret, &fixed);
            (whose(&g.open(&message[48..])?, &fixed)?, 0)
        };
        let (a, b) = g.derive(&[]);
        let (seals, opens) = if theirs == 1 { (a, b) } else { (b, a) };
        let mut out = Link {
            stream,
            seals: Cipher { key: seals, count: 0 },
            opens: Cipher { key: opens, count: 0 },
            raw: Vec::new(),
            plain: Vec::new(),
            id,
            next: if calls { 1 } else { 2 },
            talks: HashMap::new(),
            offers,
        };
        out.agree(calls)?;
        Some(out)
    }

    /// Agrees on Yamux, the same way as on Noise.
    fn agree(&mut self, calls: bool) -> Option<()> {
        if calls {
            self.write(&[line(HELLO), line(YAMUX)].concat())?;
        }
        for _ in 0..200 {
            while let Some(said) = pop_line(&mut self.plain)? {
                let good = said == HELLO.as_bytes() || said == YAMUX.as_bytes();
                if !calls {
                    self.write(&if good { framed(&[&said[..], b"\n"].concat()) } else { line("na") })?;
                } else if !good {
                    return None;
                }
                if said == YAMUX.as_bytes() {
                    return Some(());
                }
            }
            self.more(50)?;
        }
        None
    }

    fn write(&mut self, data: &[u8]) -> Option<()> {
        for part in data.chunks(65_000) {
            let sealed = self.seals.seal(&[], part);
            send_short(&mut self.stream, &sealed)?;
        }
        Some(())
    }

    /// Reads what there is, or waits so many milliseconds. None at the end of the
    /// connection.
    fn more(&mut self, wait: u64) -> Option<()> {
        let mut room = [0; 16 << 10];
        self.stream.set_read_timeout(Some(Duration::from_millis(wait.max(1)))).ok()?;
        match self.stream.read(&mut room) {
            Ok(0) => return None,
            Ok(n) => self.raw.extend_from_slice(&room[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => return None,
        }
        let mut at = 0;
        while let Some(len) = self.raw.get(at..at + 2).map(|l| u16::from_be_bytes([l[0], l[1]]) as usize) {
            let part = match self.raw.get(at + 2..at + 2 + len) {
                Some(p) => p,
                None => break,
            };
            self.plain.extend_from_slice(&self.opens.open(&[], part)?);
            at += 2 + len;
        }
        self.raw.drain(..at);
        Some(())
    }

    fn frame(&mut self, kind: u8, flags: u16, id: u32, len: u32, data: &[u8]) -> Option<()> {
        let mut out = vec![0, kind];
        out.extend_from_slice(&flags.to_be_bytes());
        out.extend_from_slice(&id.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(data);
        self.write(&out)
    }

    /// Does what there is to do, or waits for it so many milliseconds. None at the
    /// end of the connection.
    pub fn step(&mut self, wait: u64) -> Option<()> {
        self.flush()?;
        self.more(wait)?;
        let mut at = 0;
        while let Some(head) = self.plain.get(at..at + 12) {
            let word = |i: usize| u32::from_be_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            let (kind, flags, id, len) = (head[1], word(0) as u16, word(4), word(8));
            if head[0] != 0 || kind > PING || (kind == DATA && len as usize > MOST) {
                return None;
            }
            let end = at + 12 + if kind == DATA { len as usize } else { 0 };
            if self.plain.len() < end {
                break;
            }
            let data = self.plain[at + 12..end].to_vec();
            at = end;
            if kind == PING {
                if flags & SYN != 0 {
                    self.frame(PING, ACK, 0, len, &[])?;
                }
                continue;
            }
            if flags & SYN != 0 {
                if self.talks.len() >= STREAMS || id % 2 == self.next % 2 || self.talks.contains_key(&id) {
                    self.frame(ROOM, RST, id, 0, &[])?;
                    continue;
                }
                self.talks.insert(id, Talk::new(false, "", ACK));
            }
            if flags & RST != 0 {
                self.talks.remove(&id);
            }
            // Something may still come for a stream that is gone.
            if let Some(t) = self.talks.get_mut(&id) {
                if kind == ROOM {
                    t.room += len as u64;
                } else {
                    t.inbox.extend_from_slice(&data);
                    t.read += len;
                }
                t.ended |= flags & FIN != 0;
                if !t.agreed && t.agree(&self.offers).is_none() {
                    // Only this stream makes no sense.
                    self.talks.remove(&id);
                    self.frame(ROOM, RST, id, 0, &[])?;
                }
            }
        }
        self.plain.drain(..at);
        if self.talks.values().map(|t| t.inbox.len()).sum::<usize>() > MOST {
            return None;
        }
        self.flush()?;
        self.talks.retain(|_, t| !(t.finished && t.ended && t.inbox.is_empty()));
        Some(())
    }

    /// Writes what the other side has room for.
    fn flush(&mut self) -> Option<()> {
        let ids: Vec<u32> = self.talks.keys().copied().collect();
        for id in ids {
            let mut frames = Vec::new();
            if let Some(t) = self.talks.get_mut(&id) {
                if t.flags != 0 || t.read >= (WINDOW / 4) as u32 {
                    frames.push((ROOM, t.flags, t.read, Vec::new()));
                    (t.flags, t.read) = (0, 0);
                }
                while !t.outbox.is_empty() && t.room > 0 {
                    let n = t.outbox.len().min(t.room as usize).min(32 << 10);
                    let rest = t.outbox.split_off(n);
                    let part = std::mem::replace(&mut t.outbox, rest);
                    t.room -= n as u64;
                    frames.push((DATA, 0, n as u32, part));
                }
                if t.ending && !t.finished && t.outbox.is_empty() {
                    t.finished = true;
                    frames.push((DATA, FIN, 0, Vec::new()));
                }
            }
            for (kind, flags, len, data) in frames {
                self.frame(kind, flags, id, len, &data)?;
            }
        }
        Some(())
    }

    /// Begins a stream, and says something on it without waiting for the answer.
    pub fn open(&mut self, kind: &'static str, data: &[u8]) -> u32 {
        let id = self.next;
        self.next += 2;
        let mut t = Talk::new(true, kind, SYN);
        t.outbox = [&line(HELLO)[..], &line(kind), data].concat();
        self.talks.insert(id, t);
        id
    }

    pub fn say(&mut self, id: u32, data: &[u8]) {
        if let Some(t) = self.talks.get_mut(&id) {
            t.outbox.extend_from_slice(data);
        }
    }

    /// Says no more on a stream.
    pub fn finish(&mut self, id: u32) {
        if let Some(t) = self.talks.get_mut(&id) {
            t.ending = true;
        }
    }

    /// The streams that others began, and what for. Those where this side has
    /// finished are not among them.
    pub fn guests(&self) -> Vec<(u32, &'static str)> {
        self.talks.iter().filter(|(_, t)| t.agreed && !t.own && !t.ending).map(|(i, t)| (*i, t.kind)).collect()
    }

    /// Whether more can come on a stream.
    pub fn is_open(&self, id: u32) -> bool {
        self.talks.get(&id).is_some_and(|t| !t.ended || !t.inbox.is_empty())
    }

    /// How much waits to be sent
    pub fn waiting(&self) -> usize {
        self.talks.values().map(|t| t.outbox.len()).sum()
    }

    /// Takes so many bytes from a stream, if they are there.
    pub fn take(&mut self, id: u32, n: usize) -> Option<Vec<u8>> {
        let t = self.talks.get_mut(&id).filter(|t| t.agreed && t.inbox.len() >= n)?;
        Some(t.inbox.drain(..n).collect())
    }

    /// Takes the next message with its length before it, once all of it is there.
    pub fn message(&mut self, id: u32) -> Option<Vec<u8>> {
        let t = self.talks.get(&id).filter(|t| t.agreed)?;
        let (len, n) = wire::read_number(&t.inbox)?;
        if len > MOST as u64 || t.inbox.len() < n + len as usize {
            return None;
        }
        self.take(id, n)?;
        self.take(id, len as usize)
    }
}

/// Takes a line from the beginning of `data`. The outer None is one that nobody
/// should send, and the inner one means that it isn't complete.
fn pop_line(data: &mut Vec<u8>) -> Option<Option<Vec<u8>>> {
    let (len, n) = match wire::read_number(data) {
        Some((len, _)) if len == 0 || len > LONGEST_NAME => return None,
        Some((len, n)) if data.len() >= n + len as usize => (len as usize, n),
        _ => return Some(None),
    };
    let text = data[n..n + len].strip_suffix(b"\n")?.to_vec();
    data.drain(..n + len);
    Some(Some(text))
}

impl Talk {
    fn new(own: bool, kind: &'static str, flags: u16) -> Talk {
        Talk {
            own,
            kind,
            greeted: false,
            agreed: false,
            inbox: Vec::new(),
            outbox: Vec::new(),
            room: WINDOW,
            read: 0,
            flags,
            ended: false,
            ending: false,
            finished: false,
        }
    }

    /// Goes on with agreeing what the stream is for. None if that can't work.
    fn agree(&mut self, offers: &[&'static str]) -> Option<()> {
        while !self.agreed {
            let said = match pop_line(&mut self.inbox)? {
                Some(s) => s,
                None => return Some(()),
            };
            if !self.greeted {
                if said != HELLO.as_bytes() {
                    return None;
                }
                self.greeted = true;
                if !self.own {
                    self.outbox.extend_from_slice(&line(HELLO));
                }
            } else if self.own {
                self.agreed = said == self.kind.as_bytes();
                if !self.agreed {
                    // They don't do that.
                    (self.ended, self.ending) = (true, true);
                    self.inbox.clear();
                    self.outbox.clear();
                    return Some(());
                }
            } else if let Some(o) = offers.iter().find(|o| o.as_bytes() == said) {
                (self.kind, self.agreed) = (*o, true);
                self.outbox.extend_from_slice(&line(o));
            } else {
                self.outbox.extend_from_slice(&line("na"));
            }
        }
        Some(())
    }
}
