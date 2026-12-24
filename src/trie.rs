//! Ethereum's Merkle Patricia trie, as a persistent data structure. A change
//! returns a new trie that shares every untouched node with the old one, so a
//! clone costs nothing and the state of each block stays available.

use crate::crypto::keccak::keccak256;
use crate::rlp;
use std::sync::{Arc, OnceLock};

pub use crate::account::H256;

/// The root of an empty trie, keccak256(rlp("")).
pub const EMPTY_ROOT: H256 = [
    0x56, 0xe8, 0x1f, 0x17, 0x1b, 0xcc, 0x55, 0xa6, 0xff, 0x83, 0x45, 0xe6, 0x92, 0xc0, 0xf8, 0x6e, 0x5b, 0x48, 0xe0,
    0x1b, 0x99, 0x6c, 0xad, 0xc0, 0x01, 0x62, 0x2f, 0xb5, 0xe3, 0x63, 0xb4, 0x21,
];

/// What a leaf holds.
pub trait Leaf: Clone {
    fn encode(&self) -> Vec<u8>;
}

impl Leaf for Vec<u8> {
    fn encode(&self) -> Vec<u8> {
        self.clone()
    }
}

struct Node<V> {
    kind: Kind<V>,
    /// How a parent refers to this node: its encoding if that is shorter than
    /// 32 bytes, and otherwise its hash.
    link: OnceLock<Vec<u8>>,
}

enum Kind<V> {
    Leaf { path: Vec<u8>, value: V },
    Extension { path: Vec<u8>, child: Arc<Node<V>> },
    Branch { children: Vec<Option<Arc<Node<V>>>>, value: Option<V> },
}

pub struct Trie<V> {
    root: Option<Arc<Node<V>>>,
}

impl<V> Clone for Trie<V> {
    fn clone(&self) -> Trie<V> {
        Trie { root: self.root.clone() }
    }
}

fn nibbles(key: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(key.len() * 2);
    for b in key {
        out.push(b >> 4);
        out.push(b & 15);
    }
    out
}

/// The hex-prefix encoding of a path.
fn compact(path: &[u8], leaf: bool) -> Vec<u8> {
    let odd = path.len() % 2;
    let flag = if leaf { 2u8 } else { 0 } + odd as u8;
    let mut out = vec![if odd == 1 { (flag << 4) | path[0] } else { flag << 4 }];
    for pair in path[odd..].chunks(2) {
        out.push((pair[0] << 4) | pair[1]);
    }
    out
}

fn common(a: &[u8], b: &[u8]) -> usize {
    let mut n = 0;
    while n < a.len() && n < b.len() && a[n] == b[n] {
        n += 1;
    }
    n
}

fn make<V>(kind: Kind<V>) -> Arc<Node<V>> {
    Arc::new(Node { kind, link: OnceLock::new() })
}

fn no_children<V>() -> Vec<Option<Arc<Node<V>>>> {
    let mut out = Vec::with_capacity(16);
    for _ in 0..16 {
        out.push(None);
    }
    out
}

impl<V: Leaf> Node<V> {
    fn encode(&self) -> Vec<u8> {
        let mut payload = Vec::new();
        match &self.kind {
            Kind::Leaf { path, value } => {
                rlp::put_bytes(&mut payload, &compact(path, true));
                rlp::put_bytes(&mut payload, &value.encode());
            }
            Kind::Extension { path, child } => {
                rlp::put_bytes(&mut payload, &compact(path, false));
                payload.extend_from_slice(child.link());
            }
            Kind::Branch { children, value } => {
                for c in children {
                    match c {
                        Some(c) => payload.extend_from_slice(c.link()),
                        None => payload.push(0x80),
                    }
                }
                match value {
                    Some(v) => rlp::put_bytes(&mut payload, &v.encode()),
                    None => payload.push(0x80),
                }
            }
        }
        rlp::list(&payload)
    }

    fn link(&self) -> &[u8] {
        self.link.get_or_init(|| {
            let full = self.encode();
            if full.len() < 32 {
                full
            } else {
                let mut out = Vec::with_capacity(33);
                rlp::put_bytes(&mut out, &keccak256(&full));
                out
            }
        })
    }
}

fn insert<V: Leaf>(node: Option<&Arc<Node<V>>>, path: &[u8], value: V) -> Arc<Node<V>> {
    let node = match node {
        None => return make(Kind::Leaf { path: path.to_vec(), value }),
        Some(n) => n,
    };
    match &node.kind {
        Kind::Leaf { path: own, value: old } => {
            let n = common(own, path);
            if n == own.len() && n == path.len() {
                return make(Kind::Leaf { path: path.to_vec(), value });
            }
            let mut children = no_children();
            let mut here = None;
            if n == own.len() {
                here = Some(old.clone());
            } else {
                children[own[n] as usize] = Some(make(Kind::Leaf { path: own[n + 1..].to_vec(), value: old.clone() }));
            }
            if n == path.len() {
                here = Some(value);
            } else {
                children[path[n] as usize] = Some(make(Kind::Leaf { path: path[n + 1..].to_vec(), value }));
            }
            extend(&path[..n], make(Kind::Branch { children, value: here }))
        }
        Kind::Extension { path: own, child } => {
            let n = common(own, path);
            if n == own.len() {
                let child = insert(Some(child), &path[n..], value);
                return make(Kind::Extension { path: own.clone(), child });
            }
            let mut children = no_children();
            children[own[n] as usize] = Some(extend(&own[n + 1..], child.clone()));
            let mut here = None;
            if n == path.len() {
                here = Some(value);
            } else {
                children[path[n] as usize] = Some(make(Kind::Leaf { path: path[n + 1..].to_vec(), value }));
            }
            extend(&path[..n], make(Kind::Branch { children, value: here }))
        }
        Kind::Branch { children, value: old } => {
            if path.is_empty() {
                return make(Kind::Branch { children: children.clone(), value: Some(value) });
            }
            let mut children = children.clone();
            let slot = path[0] as usize;
            children[slot] = Some(insert(children[slot].as_ref(), &path[1..], value));
            make(Kind::Branch { children, value: old.clone() })
        }
    }
}

/// Puts a path before a node, merging it with a leaf's or an extension's own.
fn extend<V: Leaf>(path: &[u8], node: Arc<Node<V>>) -> Arc<Node<V>> {
    if path.is_empty() {
        return node;
    }
    let mut full = path.to_vec();
    match &node.kind {
        Kind::Leaf { path: own, value } => {
            full.extend_from_slice(own);
            make(Kind::Leaf { path: full, value: value.clone() })
        }
        Kind::Extension { path: own, child } => {
            full.extend_from_slice(own);
            make(Kind::Extension { path: full, child: child.clone() })
        }
        Kind::Branch { .. } => make(Kind::Extension { path: full, child: node.clone() }),
    }
}

fn remove<V: Leaf>(node: &Arc<Node<V>>, path: &[u8]) -> Option<Arc<Node<V>>> {
    match &node.kind {
        Kind::Leaf { path: own, .. } => {
            if own[..] == *path { None } else { Some(node.clone()) }
        }
        Kind::Extension { path: own, child } => {
            if !path.starts_with(own) {
                return Some(node.clone());
            }
            remove(child, &path[own.len()..]).map(|c| extend(own, c))
        }
        Kind::Branch { children, value } => {
            let mut children = children.clone();
            let mut value = value.clone();
            if path.is_empty() {
                value = None;
            } else {
                let slot = path[0] as usize;
                let kept = match &children[slot] {
                    None => return Some(node.clone()),
                    Some(c) => remove(c, &path[1..]),
                };
                children[slot] = kept;
            }
            let mut only = None;
            let mut count = 0;
            for i in 0..16 {
                if children[i].is_some() {
                    count += 1;
                    only = Some(i);
                }
            }
            match (count, only, value) {
                (0, _, None) => None,
                (0, _, Some(v)) => Some(make(Kind::Leaf { path: Vec::new(), value: v })),
                (1, Some(i), None) => children[i].take().map(|c| extend(&[i as u8], c)),
                (_, _, value) => Some(make(Kind::Branch { children, value })),
            }
        }
    }
}

/// Shows every value to `f`.
#[cfg(test)]
fn visit<V: Leaf>(node: &Node<V>, f: &mut dyn FnMut(&V)) {
    match &node.kind {
        Kind::Leaf { value, .. } => f(value),
        Kind::Extension { child, .. } => visit(child, f),
        Kind::Branch { children, value } => {
            value.iter().for_each(&mut *f);
            children.iter().flatten().for_each(|c| visit(c, f));
        }
    }
}

impl<V: Leaf> Trie<V> {
    #[cfg(test)]
    pub fn each(&self, mut f: impl FnMut(&V)) {
        self.root.iter().for_each(|n| visit(n, &mut f));
    }

    pub fn new() -> Trie<V> {
        Trie { root: None }
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn get(&self, key: &[u8]) -> Option<&V> {
        let path = nibbles(key);
        let mut rest = &path[..];
        let mut node = self.root.as_ref()?;
        loop {
            match &node.kind {
                Kind::Leaf { path, value } => return if path[..] == *rest { Some(value) } else { None },
                Kind::Extension { path, child } => {
                    if !rest.starts_with(path) {
                        return None;
                    }
                    rest = &rest[path.len()..];
                    node = child;
                }
                Kind::Branch { children, value } => {
                    if rest.is_empty() {
                        return value.as_ref();
                    }
                    node = children[rest[0] as usize].as_ref()?;
                    rest = &rest[1..];
                }
            }
        }
    }

    pub fn insert(&mut self, key: &[u8], value: V) {
        self.root = Some(insert(self.root.as_ref(), &nibbles(key), value));
    }

    pub fn remove(&mut self, key: &[u8]) {
        let next = match &self.root {
            None => None,
            Some(root) => remove(root, &nibbles(key)),
        };
        self.root = next;
    }

    pub fn root(&self) -> H256 {
        match &self.root {
            None => EMPTY_ROOT,
            Some(n) => {
                let link = n.link();
                if link.len() == 33 {
                    let mut out = [0u8; 32];
                    out.copy_from_slice(&link[1..]);
                    out
                } else {
                    keccak256(link)
                }
            }
        }
    }

    /// The encoded nodes from the root to `key`, as eth_getProof returns them.
    pub fn proof(&self, key: &[u8]) -> Vec<Vec<u8>> {
        let path = nibbles(key);
        let mut rest = &path[..];
        let mut out = Vec::new();
        let mut next = self.root.as_ref();
        while let Some(node) = next {
            let full = node.encode();
            if full.len() >= 32 || out.is_empty() {
                out.push(full);
            }
            next = match &node.kind {
                Kind::Leaf { .. } => None,
                Kind::Extension { path, child } => {
                    if rest.starts_with(path) {
                        rest = &rest[path.len()..];
                        Some(child)
                    } else {
                        None
                    }
                }
                Kind::Branch { children, .. } => {
                    if rest.is_empty() {
                        None
                    } else {
                        let child = children[rest[0] as usize].as_ref();
                        rest = &rest[1..];
                        child
                    }
                }
            };
        }
        out
    }
}

/// The root of the trie that maps rlp(index) to each item, as block headers
/// commit to transactions and receipts.
pub fn list_root(items: &[Vec<u8>]) -> H256 {
    let mut t: Trie<Vec<u8>> = Trie::new();
    for (i, item) in items.iter().enumerate() {
        let mut key = Vec::new();
        rlp::put_u64(&mut key, i as u64);
        t.insert(&key, item.clone());
    }
    t.root()
}
