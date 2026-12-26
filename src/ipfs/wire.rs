//! How IPFS nodes write things down: numbers, messages (protocol buffers), the
//! names of nodes and their addresses.

use crate::account::H256;
use crate::p2p::is_public;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

const IP4: u64 = 4;
const TCP: u64 = 6;
const IP6: u64 = 41;
const NODE: u64 = 421;

pub fn number(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Reads a number, and how many bytes it takes.
pub fn read_number(data: &[u8]) -> Option<(u64, usize)> {
    let mut out = 0;
    for (i, b) in data.iter().take(9).enumerate() {
        out |= ((b & 0x7f) as u64) << (7 * i);
        if b & 0x80 == 0 {
            return Some((out, i + 1));
        }
    }
    None
}

/// `data` with its length before it
pub fn framed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 4);
    number(&mut out, data.len() as u64);
    out.extend_from_slice(data);
    out
}

/// Adds a field with bytes to a message.
pub fn put(out: &mut Vec<u8>, field: u64, data: &[u8]) {
    number(out, field << 3 | 2);
    number(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Adds a field with a number to a message.
pub fn put_number(out: &mut Vec<u8>, field: u64, v: u64) {
    number(out, field << 3);
    number(out, v);
}

pub enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// The fields of a message, up to its end or to the first thing that makes no sense.
pub fn fields(data: &[u8]) -> Vec<(u64, Value<'_>)> {
    let (mut out, mut rest) = (Vec::new(), data);
    while let Some((tag, n)) = read_number(rest) {
        rest = &rest[n..];
        let value = match tag & 7 {
            0 => match read_number(rest) {
                Some((v, n)) => {
                    rest = &rest[n..];
                    Value::Number(v)
                }
                None => break,
            },
            2 => match read_number(rest) {
                Some((len, n)) if len <= (rest.len() - n) as u64 => {
                    let (part, after) = rest[n..].split_at(len as usize);
                    rest = after;
                    Value::Bytes(part)
                }
                _ => break,
            },
            // Numbers of a fixed size, which nothing here needs
            1 if rest.len() >= 8 => {
                rest = &rest[8..];
                continue;
            }
            5 if rest.len() >= 4 => {
                rest = &rest[4..];
                continue;
            }
            _ => break,
        };
        out.push((tag >> 3, value));
    }
    out
}

/// The parts of a message that are in this field
pub fn parts(data: &[u8], field: u64) -> Vec<&[u8]> {
    let all = fields(data).into_iter();
    all.filter_map(|(f, v)| match v {
        Value::Bytes(b) if f == field => Some(b),
        _ => None,
    })
    .collect()
}

/// A node of IPFS: its name, and where it could be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub id: Vec<u8>,
    pub at: Vec<SocketAddr>,
}

pub fn address(at: &SocketAddr) -> Vec<u8> {
    let mut out = Vec::new();
    match at.ip() {
        IpAddr::V4(a) => {
            number(&mut out, IP4);
            out.extend_from_slice(&a.octets());
        }
        IpAddr::V6(a) => {
            number(&mut out, IP6);
            out.extend_from_slice(&a.octets());
        }
    }
    number(&mut out, TCP);
    out.extend_from_slice(&at.port().to_be_bytes());
    out
}

/// Reads an address on the internet with plain TCP. The other kinds are of no use here.
pub fn read_address(data: &[u8]) -> Option<SocketAddr> {
    let (kind, n) = read_number(data)?;
    let (ip, rest) = match kind {
        IP4 => {
            let b: [u8; 4] = data.get(n..n + 4)?.try_into().ok()?;
            (IpAddr::V4(Ipv4Addr::from(b)), &data[n + 4..])
        }
        IP6 => {
            let b: [u8; 16] = data.get(n..n + 16)?.try_into().ok()?;
            (IpAddr::V6(Ipv6Addr::from(b)), &data[n + 16..])
        }
        _ => return None,
    };
    let (kind, n) = read_number(rest)?;
    let port: [u8; 2] = rest.get(n..n + 2)?.try_into().ok()?;
    // Behind it, there can only be the name of the node.
    let more = &rest[n + 2..];
    let ends = more.is_empty() || read_number(more).is_some_and(|m| m.0 == NODE);
    let at = SocketAddr::new(ip, u16::from_be_bytes(port));
    if kind == TCP && ends && at.port() != 0 && is_public(&ip) { Some(at) } else { None }
}

/// Reads a node as it is in the messages of the directory.
pub fn read_contact(data: &[u8]) -> Option<Contact> {
    let id = parts(data, 1).first()?.to_vec();
    let at: Vec<SocketAddr> = parts(data, 2).into_iter().filter_map(read_address).take(4).collect();
    if id.is_empty() || id.len() > 64 || at.is_empty() { None } else { Some(Contact { id, at }) }
}

/// A public key of the kind Ed25519 as a message
pub fn public_key(key: &[u8; 32]) -> Vec<u8> {
    let mut out = Vec::new();
    put_number(&mut out, 1, 1);
    put(&mut out, 2, key);
    out
}

/// The name of the node with this public key, which is a message. A short key is
/// its own name, and a long one has its hash.
pub fn name(key: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    if key.len() <= 42 {
        out.push(0);
        out.push(key.len() as u8);
        out.extend_from_slice(key);
    } else {
        out.extend_from_slice(&[0x12, 0x20]);
        out.extend_from_slice(&crate::crypto::sha2::sha256(key));
    }
    out
}

/// A name as people see it, such as 12D3KooW…
pub fn show_name(id: &[u8]) -> String {
    const DIGITS: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits: Vec<u32> = Vec::new();
    for b in id {
        let mut carry = *b as u32;
        for d in digits.iter_mut() {
            carry += *d << 8;
            *d = carry % 58;
            carry /= 58;
        }
        while carry > 0 {
            digits.push(carry % 58);
            carry /= 58;
        }
    }
    let zeros = id.iter().take_while(|b| **b == 0).count();
    let all = std::iter::repeat(0).take(zeros).chain(digits.into_iter().rev());
    all.map(|d| DIGITS[d as usize] as char).collect()
}

/// What IPFS calls a file in its directory: the kind of the hash, and the hash
pub fn key(file: &H256) -> Vec<u8> {
    let mut out = vec![0x12, 0x20];
    out.extend_from_slice(file);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_messages_come_back() {
        for v in [0, 1, 127, 128, 300, 1 << 32, (1 << 63) - 1] {
            let mut out = Vec::new();
            number(&mut out, v);
            assert_eq!(read_number(&out), Some((v, out.len())));
            assert_eq!(read_number(&out[..out.len() - 1]), None);
        }
        let mut m = Vec::new();
        put_number(&mut m, 1, 150);
        put(&mut m, 2, b"testing");
        assert_eq!(&m[..5], &[0x08, 0x96, 0x01, 0x12, 0x07]);
        assert_eq!(parts(&m, 2), vec![b"testing"]);
        assert!(matches!(fields(&m)[..], [(1, Value::Number(150)), (2, Value::Bytes(_))]));
        // Cut off anywhere, or with a false length, it gives less but never fails.
        for n in 0..m.len() {
            assert!(fields(&m[..n]).len() < 2);
        }
        assert!(fields(&[0x12, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 1]).is_empty());
    }

    #[test]
    fn only_public_tcp_addresses_count() {
        let at: SocketAddr = "44.0.0.2:4001".parse().unwrap();
        let mut b = address(&at);
        assert_eq!(b, [4, 44, 0, 0, 2, 6, 0x0f, 0xa1]);
        assert_eq!(read_address(&b), Some(at));
        // With a name behind it, or a relay
        let mut relay = b.clone();
        number(&mut relay, 290);
        assert_eq!(read_address(&relay), None);
        number(&mut b, NODE);
        b.extend_from_slice(&[1, 0]);
        assert_eq!(read_address(&b), Some(at));
        assert_eq!(read_address(&address(&"192.168.1.2:4001".parse().unwrap())), None);
        assert_eq!(read_address(&[4, 44, 0]), None);
        let six: SocketAddr = "[2a01:4f8::1]:30946".parse().unwrap();
        assert_eq!(read_address(&address(&six)), Some(six));
    }

    #[test]
    fn names_look_as_they_do_elsewhere() {
        // The key of the first test of RFC 8032
        let key = crate::hex::decode("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a").unwrap();
        let shown = show_name(&name(&public_key(&key.try_into().unwrap())));
        assert!(shown.starts_with("12D3KooW") && shown.len() == 52);
        assert_eq!(show_name(&[0, 0, 1]), "112");
    }
}
