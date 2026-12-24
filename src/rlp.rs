//! Recursive length prefix encoding. Decoding is strict: it refuses every
//! encoding that the encoder would not produce.

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Item {
    Bytes(Vec<u8>),
    List(Vec<Item>),
}

const MAX_DEPTH: usize = 32;

fn push_header(out: &mut Vec<u8>, len: usize, base: u8) {
    if len < 56 {
        out.push(base + len as u8);
    } else {
        let be = (len as u64).to_be_bytes();
        let skip = be.iter().take_while(|b| **b == 0).count();
        out.push(base + 55 + (8 - skip) as u8);
        out.extend_from_slice(&be[skip..]);
    }
}

pub fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    if bytes.len() == 1 && bytes[0] < 0x80 {
        out.push(bytes[0]);
    } else {
        push_header(out, bytes.len(), 0x80);
        out.extend_from_slice(bytes);
    }
}

pub fn put_u64(out: &mut Vec<u8>, v: u64) {
    let be = v.to_be_bytes();
    let skip = be.iter().take_while(|b| **b == 0).count();
    put_bytes(out, &be[skip..]);
}

pub fn put_u256(out: &mut Vec<u8>, v: &crate::u256::U256) {
    put_bytes(out, &v.to_be_trimmed());
}

/// Wraps already encoded items in a list.
pub fn list(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 9);
    push_header(&mut out, payload.len(), 0xc0);
    out.extend_from_slice(payload);
    out
}

#[cfg(test)]
pub fn encode(item: &Item) -> Vec<u8> {
    let mut out = Vec::new();
    put_item(&mut out, item);
    out
}

#[cfg(test)]
pub fn put_item(out: &mut Vec<u8>, item: &Item) {
    match item {
        Item::Bytes(b) => put_bytes(out, b),
        Item::List(items) => {
            let mut payload = Vec::new();
            for i in items {
                put_item(&mut payload, i);
            }
            push_header(out, payload.len(), 0xc0);
            out.extend_from_slice(&payload);
        }
    }
}

struct Header {
    is_list: bool,
    start: usize,
    end: usize,
}

fn header(data: &[u8]) -> Option<Header> {
    let first = *data.first()?;
    if first < 0x80 {
        return Some(Header { is_list: false, start: 0, end: 1 });
    }
    let is_list = first >= 0xc0;
    let short = if is_list { first - 0xc0 } else { first - 0x80 } as usize;
    let (start, len) = if short < 56 {
        (1, short)
    } else {
        let size = short - 55;
        let digits = data.get(1..1 + size)?;
        if digits[0] == 0 {
            return None;
        }
        let mut len = 0u64;
        for d in digits {
            if len >> 56 != 0 {
                return None;
            }
            len = (len << 8) | *d as u64;
        }
        if len < 56 {
            return None;
        }
        (1 + size, usize::try_from(len).ok()?)
    };
    let end = start.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    if !is_list && len == 1 && data[start] < 0x80 {
        return None;
    }
    Some(Header { is_list, start, end })
}

fn decode_at(data: &[u8], depth: usize) -> Option<(Item, usize)> {
    if depth > MAX_DEPTH {
        return None;
    }
    let h = header(data)?;
    if !h.is_list {
        return Some((Item::Bytes(data[h.start..h.end].to_vec()), h.end));
    }
    let mut items = Vec::new();
    let mut at = h.start;
    while at < h.end {
        let (item, used) = decode_at(&data[at..h.end], depth + 1)?;
        items.push(item);
        at += used;
    }
    Some((Item::List(items), h.end))
}

/// Decodes exactly one item that spans all of `data`.
pub fn decode(data: &[u8]) -> Option<Item> {
    let (item, used) = decode_at(data, 0)?;
    if used == data.len() { Some(item) } else { None }
}

impl Item {
    pub fn list(&self) -> Option<&[Item]> {
        match self {
            Item::List(items) => Some(items),
            Item::Bytes(_) => None,
        }
    }

    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Item::Bytes(b) => Some(b),
            Item::List(_) => None,
        }
    }

    pub fn u64(&self) -> Option<u64> {
        let b = self.bytes()?;
        if b.len() > 8 || b.first() == Some(&0) {
            return None;
        }
        let mut v = 0u64;
        for x in b {
            v = (v << 8) | *x as u64;
        }
        Some(v)
    }

    pub fn u256(&self) -> Option<crate::u256::U256> {
        let b = self.bytes()?;
        if b.len() > 32 || b.first() == Some(&0) {
            return None;
        }
        Some(crate::u256::U256::from_be(b))
    }

    pub fn array<const N: usize>(&self) -> Option<[u8; N]> {
        let b = self.bytes()?;
        if b.len() != N {
            return None;
        }
        let mut out = [0u8; N];
        out.copy_from_slice(b);
        Some(out)
    }
}
