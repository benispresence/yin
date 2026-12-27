//! Folders on IPFS. A collection of pictures is one folder, with 1.jpg, 2.jpg and
//! so on, and with collection.json, which says what each of them shows. A folder
//! is a block of its own that names its files and their hashes, so the hash of
//! that block, which the chain keeps, stands for all of them. This is what
//! `ipfs add --recursive --cid-version 1` makes of such a folder too.

use crate::account::H256;
use crate::cid::{self, Codec};
use crate::json::{self, Json};
use std::collections::{BTreeMap, HashMap};

/// The largest block of a folder, or of collection.json. IPFS moves blocks of up
/// to 2 MiB, and 10,000 pictures take less than 600 KB.
pub const LARGEST: usize = 1 << 20;
/// How many pictures a collection can have.
pub const MOST: usize = 10_000;
pub const LIST: &str = "collection.json";

/// The name of a picture in the folder.
pub fn picture(id: u64) -> String {
    format!("{}.jpg", id)
}

fn number(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put(out: &mut Vec<u8>, field: u8, data: &[u8]) {
    out.push(field << 3 | 2);
    number(out, data.len() as u64);
    out.extend_from_slice(data);
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

fn read_number(data: &[u8], at: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let b = *data.get(*at)?;
        *at += 1;
        v |= ((b & 0x7f) as u64).checked_shl(7 * i)?;
        if b < 0x80 {
            return Some(v);
        }
    }
    None
}

/// The fields of a message in Protocol Buffers' format.
fn fields(data: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    let (mut out, mut at) = (Vec::new(), 0);
    while at < data.len() {
        let key = read_number(data, &mut at)?;
        match key & 7 {
            0 => out.push((key >> 3, Value::Number(read_number(data, &mut at)?))),
            2 => {
                let len = usize::try_from(read_number(data, &mut at)?).ok()?;
                let end = at.checked_add(len)?;
                out.push((key >> 3, Value::Bytes(data.get(at..end)?)));
                at = end;
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The block of a folder with these files, each with its size.
pub fn block(files: &BTreeMap<String, (H256, usize)>) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, (file, size)) in files {
        let mut link = Vec::new();
        put(&mut link, 1, &cid::to_bytes(file, Codec::Raw));
        put(&mut link, 2, name.as_bytes());
        link.push(3 << 3);
        number(&mut link, *size as u64);
        put(&mut out, 2, &link);
    }
    // It is a folder, and nothing more.
    put(&mut out, 1, &[8, 1]);
    out
}

/// What a block says that isn't the file itself.
struct Node<'a> {
    /// 1 is a folder, 0 and 2 are files.
    kind: u64,
    /// The bytes of a small file.
    data: &'a [u8],
    links: Vec<(String, H256, Codec)>,
}

fn node(block: &[u8]) -> Option<Node<'_>> {
    let mut out = Node { kind: u64::MAX, data: &[], links: Vec::new() };
    for (field, v) in fields(block)? {
        match (field, v) {
            (1, Value::Bytes(about)) => {
                for f in fields(about)? {
                    match f {
                        (1, Value::Number(n)) => out.kind = n,
                        (2, Value::Bytes(b)) => out.data = b,
                        _ => {}
                    }
                }
            }
            (2, Value::Bytes(link)) => {
                let (mut to, mut name) = (None, "");
                for f in fields(link)? {
                    match f {
                        (1, Value::Bytes(b)) => to = Some(cid::from_bytes(b)?),
                        (2, Value::Bytes(b)) => name = std::str::from_utf8(b).ok()?,
                        _ => {}
                    }
                }
                let (file, codec) = to?;
                out.links.push((String::from(name), file, codec));
            }
            _ => {}
        }
    }
    Some(out)
}

/// The files of a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder(pub HashMap<String, (H256, Codec)>);

impl Folder {
    pub fn read(block: &[u8]) -> Option<Folder> {
        let n = node(block).filter(|n| n.kind == 1)?;
        Some(Folder(n.links.into_iter().map(|(name, file, codec)| (name, (file, codec))).collect()))
    }

    /// How many pictures there are from 1.jpg on, without a gap.
    pub fn pictures(&self) -> usize {
        (1..=MOST).take_while(|i| self.0.contains_key(&picture(*i as u64))).count()
    }
}

/// The file in a block. IPFS can wrap a small one. One of several blocks is none
/// of ours.
pub fn unwrap(block: &[u8], codec: Codec) -> Option<&[u8]> {
    match codec {
        Codec::Raw => Some(block),
        Codec::Folder => node(block).filter(|n| matches!(n.kind, 0 | 2) && n.links.is_empty()).map(|n| n.data),
    }
}

/// What describes the pictures of a collection: its elements, such as a hat, and
/// for each picture which of an element's values it has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Traits {
    pub elements: Vec<Element>,
    /// For each picture, the number of the value of each element, from 1. A 0
    /// means that it has none.
    pub items: Vec<Vec<u16>>,
    /// The place of each picture when the rarest is the first.
    pub ranks: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    /// The values, and how many pictures have each.
    pub values: Vec<(String, u32)>,
    /// How many pictures don't have this element.
    pub without: u32,
}

/// The most elements, values of all elements together, and letters of a text.
const ELEMENTS: usize = 32;
const VALUES: usize = 4000;
const LETTERS: usize = 60;

impl Traits {
    /// Builds them from what is known of each picture: pairs of an element and a value.
    pub fn new(about: &[Vec<(String, String)>]) -> Result<Traits, &'static str> {
        let mut out = Traits::default();
        let mut places: HashMap<(usize, String), u16> = HashMap::new();
        for pairs in about {
            let mut item = vec![0u16; out.elements.len()];
            for (name, value) in pairs {
                let (name, value) = (name.trim(), value.trim());
                if name.is_empty() || value.is_empty() || matches!(value, "None" | "none") {
                    continue;
                }
                if [name, value].iter().any(|t| t.chars().count() > LETTERS || t.chars().any(|c| c.is_control())) {
                    return Err("an element or its value is too long");
                }
                let at = match out.elements.iter().position(|e| e.name == name) {
                    Some(at) => at,
                    None => {
                        out.elements.push(Element { name: String::from(name), ..Element::default() });
                        out.elements.len() - 1
                    }
                };
                let e = &mut out.elements[at];
                let next = e.values.len() as u16 + 1;
                let v = *places.entry((at, String::from(value))).or_insert(next);
                if v == next {
                    e.values.push((String::from(value), 0));
                }
                item.resize(out.elements.len(), 0);
                item[at] = v;
            }
            if out.elements.len() > ELEMENTS || places.len() > VALUES {
                return Err("there are too many elements or values");
            }
            out.items.push(item);
        }
        out.count();
        Ok(out)
    }

    /// Counts how often each value is there, and ranks the pictures by it.
    fn count(&mut self) {
        let all = self.items.len() as f64;
        for e in &mut self.elements {
            e.without = 0;
            for v in &mut e.values {
                v.1 = 0;
            }
        }
        for item in &mut self.items {
            item.resize(self.elements.len(), 0);
            for (e, v) in self.elements.iter_mut().zip(item) {
                match *v {
                    0 => e.without += 1,
                    v => e.values[v as usize - 1].1 += 1,
                }
            }
        }
        // The usual score: what a value counts is one over the part that has it.
        let score = |item: &Vec<u16>| -> f64 {
            let part = |(e, v): (&Element, &u16)| if *v == 0 { e.without } else { e.values[*v as usize - 1].1 };
            self.elements.iter().zip(item).map(|x| all / part(x).max(1) as f64).sum()
        };
        let scores: Vec<f64> = self.items.iter().map(score).collect();
        let mut order: Vec<usize> = (0..scores.len()).collect();
        order.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
        self.ranks = vec![0; order.len()];
        for (place, i) in order.iter().enumerate() {
            // The same score is the same place.
            let same = place > 0 && scores[order[place - 1]] == scores[*i];
            self.ranks[*i] = if same { self.ranks[order[place - 1]] } else { place as u32 + 1 };
        }
    }

    /// The elements of a picture, which counts from 1: name, value and how many
    /// pictures share it.
    pub fn of(&self, id: u64) -> Vec<(&str, &str, u32)> {
        let item = match usize::try_from(id).ok().and_then(|i| self.items.get(i.checked_sub(1)?)) {
            Some(i) => i,
            None => return Vec::new(),
        };
        let mut out = Vec::new();
        for (e, v) in self.elements.iter().zip(item) {
            if let Some((value, n)) = (*v as usize).checked_sub(1).and_then(|v| e.values.get(v)) {
                out.push((e.name.as_str(), value.as_str(), *n));
            }
        }
        out
    }

    pub fn rank(&self, id: u64) -> Option<u32> {
        if self.elements.is_empty() { None } else { self.ranks.get(usize::try_from(id).ok()?.checked_sub(1)?).copied() }
    }

    pub fn write(&self) -> String {
        let text = |s: &str| Json::String(String::from(s));
        let elements = self.elements.iter().map(|e| {
            let values = e.values.iter().map(|v| text(&v.0)).collect();
            Json::Object(vec![(String::from("name"), text(&e.name)), (String::from("values"), Json::Array(values))])
        });
        let items = self.items.iter().map(|i| Json::Array(i.iter().map(|v| json::number(*v as u64)).collect()));
        Json::Object(vec![
            (String::from("format"), text("yin collection 1")),
            (String::from("elements"), Json::Array(elements.collect())),
            (String::from("items"), Json::Array(items.collect())),
        ])
        .show()
    }

    pub fn read(data: &[u8]) -> Option<Traits> {
        let j = json::parse(std::str::from_utf8(data).ok()?)?;
        let text = |j: &Json| j.str().filter(|s| s.chars().count() <= LETTERS).map(String::from);
        let mut out = Traits::default();
        for e in j.get("elements")?.array()? {
            let mut element = Element { name: text(e.get("name")?)?, ..Element::default() };
            for v in e.get("values")?.array()? {
                element.values.push((text(v)?, 0));
            }
            out.elements.push(element);
        }
        let values: usize = out.elements.iter().map(|e| e.values.len()).sum();
        let items = j.get("items")?.array()?;
        if out.elements.len() > ELEMENTS || values > VALUES || items.len() > MOST {
            return None;
        }
        for i in items {
            let mut item = Vec::new();
            if let Json::Array(numbers) = i {
                for (n, e) in numbers.iter().zip(&out.elements) {
                    item.push(n.u64().filter(|n| *n <= e.values.len() as u64)? as u16);
                }
            }
            out.items.push(item);
        }
        out.count();
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::sha2::sha256;
    use crate::hex;

    /// What IPFS's own program makes of a folder with a.txt ("a\n") and b.txt
    /// ("bb\n"): ipfs add -r --cid-version 1. tests/ipfs.sh compares larger ones.
    #[test]
    fn folders_are_those_of_ipfs() {
        let mut files = BTreeMap::new();
        files.insert(String::from("b.txt"), (sha256(b"bb\n"), 3));
        files.insert(String::from("a.txt"), (sha256(b"a\n"), 2));
        let b = block(&files);
        assert!(hex::encode(&b).starts_with("122f0a2401551220"));
        assert!(b.ends_with(&[0x0a, 2, 8, 1]));
        let f = Folder::read(&b).unwrap();
        assert_eq!(f.0["a.txt"], (sha256(b"a\n"), Codec::Raw));
        assert_eq!((f.0.len(), f.pictures()), (2, 0));
        // An empty one is well known.
        assert_eq!(cid::show_folder(&sha256(&block(&BTreeMap::new()))), "bafybeiczsscdsbs7ffqz55asqdf3smv6klcw3gofszvwlyarci47bgf354");
        for bad in [&b[..b.len() - 4], &b[1..], &[0xff; 30], b"hello"] {
            assert_eq!(Folder::read(bad), None);
        }
    }

    #[test]
    fn ten_thousand_pictures_fit_into_a_block() {
        let files = (1..=MOST).map(|i| (picture(i as u64), (sha256(&i.to_be_bytes()), 200_000))).collect();
        let b = block(&files);
        assert!(b.len() < 600_000, "{}", b.len());
        assert_eq!(Folder::read(&b).unwrap().pictures(), MOST);
    }

    #[test]
    fn small_files_come_out_of_their_wrap() {
        // Data: a file with "hi" and its size.
        let wrapped = [0x0a, 8, 8, 2, 0x12, 2, b'h', b'i', 0x18, 2];
        assert_eq!(unwrap(&wrapped, Codec::Folder), Some(&b"hi"[..]));
        assert_eq!(unwrap(&wrapped, Codec::Raw), Some(&wrapped[..]));
        assert_eq!(unwrap(&block(&BTreeMap::new()), Codec::Folder), None);
    }

    #[test]
    fn rare_values_rank_first() {
        let pair = |a: &str, b: &str| (String::from(a), String::from(b));
        let about = vec![
            vec![pair("Fur", "Brown"), pair("Hat", "Cap")],
            vec![pair("Fur", "Brown")],
            vec![pair("Fur", "Gold"), pair("Hat", "Cap"), pair("Eyes", "None")],
            vec![pair("Hat", "Cap"), pair("Fur", " Brown ")],
        ];
        let t = Traits::new(&about).unwrap();
        assert_eq!(t.elements.len(), 2);
        assert_eq!(t.of(3), vec![("Fur", "Gold", 1), ("Hat", "Cap", 3)]);
        assert_eq!(t.of(2), vec![("Fur", "Brown", 3)]);
        assert_eq!((1..=4).map(|i| t.rank(i).unwrap()).collect::<Vec<_>>(), [3, 1, 1, 3]);
        assert!(t.of(0).is_empty() && t.of(5).is_empty() && t.rank(5).is_none() && t.rank(0).is_none());
        let text = t.write();
        assert_eq!(Traits::read(text.as_bytes()), Some(t));
        for bad in ["", "{}", "[]", "{\"elements\":[],\"items\":3}", "{\"elements\":[{\"name\":\"a\",\"values\":[\"b\"]}],\"items\":[[2]]}"] {
            assert_eq!(Traits::read(bad.as_bytes()), None, "{}", bad);
        }
        assert!(Traits::new(&[vec![pair("Fur", &"x".repeat(61))]]).is_err());
        assert_eq!(Traits::new(&[Vec::new(), Vec::new()]).unwrap().rank(1), None);
    }
}
