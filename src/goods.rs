//! Calls to the contracts of names, collections, the market for both, and profile
//! pictures, which the node and the wallet share. The contracts are in
//! contracts/nft.

use crate::account::{Address, COLLECTIONS, H256, MARKET, NAMES, PROFILES};
use crate::trade::{input, Call};
use crate::u256::U256;

const COIN: u64 = 1_000_000_000_000_000_000;
/// What a collection costs, and what choosing a profile picture costs. Both burn.
pub const COLLECTION_PRICE: U256 = U256::from_u64(COIN);
pub const PROFILE_PRICE: U256 = U256::from_u64(COIN / 10);
/// The part of each sale that burns, in 10000ths.
pub const SALE_FEE: u64 = 100;
/// The longest name without its .yin, and the most years at a time.
pub const LONGEST: usize = 31;
pub const YEARS: u64 = 10;
/// The most bytes of a collection's name, its symbol and its description.
pub const TEXTS: [usize; 3] = [32, 10, 500];
/// The largest part of a later sale that a creator can get, in 10000ths, and how
/// many pictures they can have at once with a new collection.
pub const ROYALTY: u64 = 1000;
pub const KEPT: u64 = 100;

const REGISTER: &str = "register(string,uint256)";
const RENEW: &str = "renew(uint256,uint256)";
const SET_TARGET: &str = "setTarget(uint256,address)";
const CHOOSE: &str = "choose(uint256)";
const CREATE: &str = "create((string,string,string,bytes32,uint256,uint256,uint256,bool,bool))";
const FIRST: &str = "buy(uint256)";
const GIVE_FIRST: &str = "give(address,uint256[])";
const SET_SALE: &str = "setSale(uint256,bool)";
const APPROVE: &str = "approve(address,uint256)";
const LIST: &str = "list(address,uint256,uint256)";
const UNLIST: &str = "unlist(address,uint256)";
const BUY: &str = "buy(address,uint256)";
const OFFER: &str = "offer(address,uint256,uint256)";
const ACCEPT: &str = "accept(uint256)";
const TAKE_BACK: &str = "takeBack(uint256)";
const GIVE: &str = "safeTransferFrom(address,address,uint256)";
const SHOW: &str = "set(address,uint256)";
const SHOW_NONE: &str = "clear()";

/// What a creator says about a new collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The name, the symbol and a description.
    pub texts: [String; 3],
    /// The folder on IPFS with the pictures.
    pub folder: H256,
    pub supply: u64,
    pub price: U256,
    /// The creator's part of later sales, in 10000ths.
    pub royalty: u64,
    pub open: bool,
    /// Whether the creator gets all of them at once.
    pub keep: bool,
}

/// Something that a person does with names, NFTs or their profile picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Register { label: String, years: u64 },
    Renew { id: u64, years: u64, price: U256 },
    SetTarget { id: u64, target: Address },
    Choose { id: u64 },
    Create(Plan),
    /// Buys a picture that nobody has yet from its creator.
    First { nft: Address, id: u64, price: U256 },
    GiveFirst { nft: Address, to: Address, ids: Vec<u64> },
    SetSale { nft: Address, price: U256, open: bool },
    /// Lets the market move an NFT, which comes before `List` and `Accept`.
    Allow { nft: Address, id: u64 },
    List { nft: Address, id: u64, price: U256 },
    Unlist { nft: Address, id: u64 },
    Buy { nft: Address, id: u64, price: U256 },
    Offer { nft: Address, id: u64, amount: U256, until: u64 },
    Accept { offer: u64 },
    TakeBack { offer: u64 },
    Give { nft: Address, from: Address, to: Address, id: u64 },
    Show { nft: Address, id: u64 },
    ShowNone,
}

/// Reads a name as a person types it, with or without .yin. The error says what is
/// wrong with it.
pub fn label(text: &str) -> Result<String, &'static str> {
    let low = text.trim().to_lowercase();
    let l = low.strip_suffix(".yin").unwrap_or(&low);
    if l.len() < 3 {
        return Err("A name has at least 3 letters");
    }
    if l.len() > LONGEST {
        return Err("A name has at most 31 letters");
    }
    if !l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return Err("Only the letters a to z, digits and hyphens");
    }
    if l.starts_with('-') || l.ends_with('-') || l.contains("--") {
        return Err("Hyphens only stand alone between letters");
    }
    Ok(String::from(l))
}

/// What a year of a name costs. All of it burns.
pub fn price_of(label: &str) -> U256 {
    let coins = match label.len() {
        0..=3 => 100,
        4 => 25,
        _ => 1,
    };
    U256::from_u64(coins).wmul(U256::from_u64(COIN))
}

/// Whether the contract takes these texts of a collection. If not, why.
pub fn check(texts: &[String; 3]) -> Result<(), &'static str> {
    if texts[0].is_empty() {
        return Err("It needs a name.");
    }
    if texts[1].is_empty() || !texts[1].bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("The symbol needs 1 to 10 letters or digits.");
    }
    if texts[0].len() > TEXTS[0] {
        return Err("The name is too long: it can have 32 letters, or fewer if they are special ones.");
    }
    if texts[1].len() > TEXTS[1] {
        return Err("The symbol is too long: it can have 10 letters.");
    }
    if texts[2].len() > TEXTS[2] {
        return Err("The description is too long: it can have 500 letters, or fewer if they are special ones.");
    }
    if texts.iter().any(|t| t.bytes().any(|b| b < 0x20 || b == 0x7f || b == b'"' || b == b'\\')) {
        return Err("The texts can't have line breaks, \" or \\.");
    }
    Ok(())
}

/// What a call with this function did, for a list of transactions.
pub fn did(function: &[u8]) -> Option<&'static str> {
    let list = [
        (REGISTER, "Registered a name"),
        (RENEW, "Renewed a name"),
        (SET_TARGET, "Changed a name's address"),
        (CHOOSE, "Chose a name"),
        (CREATE, "Created a collection"),
        (FIRST, "Bought an NFT"),
        (GIVE_FIRST, "Gave NFTs away"),
        (SET_SALE, "Changed a sale"),
        (APPROVE, "Allowed a sale"),
        (LIST, "Offered an NFT for sale"),
        (UNLIST, "Ended a sale"),
        (BUY, "Bought an NFT"),
        (OFFER, "Made an offer for an NFT"),
        (ACCEPT, "Sold an NFT"),
        (TAKE_BACK, "Took back an offer"),
        (GIVE, "Gave an NFT away"),
        (SHOW, "Chose a profile picture"),
        (SHOW_NONE, "Removed a profile picture"),
    ];
    for (f, words) in list {
        if function == &input(f, &[])[..] {
            return Some(words);
        }
    }
    None
}

/// Adds a text with its length, as calls have them after all other arguments.
fn put_text(tail: &mut Vec<u8>, text: &str) {
    tail.extend_from_slice(&U256::from_u64(text.len() as u64).to_be());
    tail.extend_from_slice(text.as_bytes());
    tail.resize(tail.len().next_multiple_of(32), 0);
}

impl Act {
    pub fn call(&self) -> Call {
        let n = U256::from_u64;
        let a = U256::from_address;
        let (to, value, data) = match self {
            Act::Register { label, years } => {
                let (mut data, mut tail) = (input(REGISTER, &[n(64), n(*years)]), Vec::new());
                put_text(&mut tail, label);
                data.extend_from_slice(&tail);
                (NAMES, price_of(label).wmul(n(*years)), data)
            }
            Act::Renew { id, years, price } => (NAMES, *price, input(RENEW, &[n(*id), n(*years)])),
            Act::SetTarget { id, target } => (NAMES, U256::ZERO, input(SET_TARGET, &[n(*id), a(target)])),
            Act::Choose { id } => (NAMES, U256::ZERO, input(CHOOSE, &[n(*id)])),
            Act::Create(p) => {
                let (mut head, mut tail) = (Vec::new(), Vec::new());
                for t in &p.texts {
                    head.push(n((9 * 32 + tail.len()) as u64));
                    put_text(&mut tail, t);
                }
                head.push(U256::from_be(&p.folder));
                head.extend([n(p.supply), p.price, n(p.royalty), n(p.open as u64), n(p.keep as u64)]);
                let mut data = input(CREATE, &[n(32)]);
                for w in head {
                    data.extend_from_slice(&w.to_be());
                }
                data.extend_from_slice(&tail);
                (COLLECTIONS, COLLECTION_PRICE, data)
            }
            Act::First { nft, id, price } => (*nft, *price, input(FIRST, &[n(*id)])),
            Act::GiveFirst { nft, to, ids } => {
                let mut words = vec![a(to), n(64), n(ids.len() as u64)];
                words.extend(ids.iter().map(|i| n(*i)));
                (*nft, U256::ZERO, input(GIVE_FIRST, &words))
            }
            Act::SetSale { nft, price, open } => (*nft, U256::ZERO, input(SET_SALE, &[*price, n(*open as u64)])),
            Act::Allow { nft, id } => (*nft, U256::ZERO, input(APPROVE, &[a(&MARKET), n(*id)])),
            Act::List { nft, id, price } => (MARKET, U256::ZERO, input(LIST, &[a(nft), n(*id), *price])),
            Act::Unlist { nft, id } => (MARKET, U256::ZERO, input(UNLIST, &[a(nft), n(*id)])),
            Act::Buy { nft, id, price } => (MARKET, *price, input(BUY, &[a(nft), n(*id)])),
            Act::Offer { nft, id, amount, until } => (MARKET, *amount, input(OFFER, &[a(nft), n(*id), n(*until)])),
            Act::Accept { offer } => (MARKET, U256::ZERO, input(ACCEPT, &[n(*offer)])),
            Act::TakeBack { offer } => (MARKET, U256::ZERO, input(TAKE_BACK, &[n(*offer)])),
            Act::Give { nft, from, to, id } => (*nft, U256::ZERO, input(GIVE, &[a(from), a(to), n(*id)])),
            Act::Show { nft, id } => (PROFILES, PROFILE_PRICE, input(SHOW, &[a(nft), n(*id)])),
            Act::ShowNone => (PROFILES, U256::ZERO, input(SHOW_NONE, &[])),
        };
        Call { to, value, data }
    }

    /// Reads what `call` writes. None for everything else. What goes to a contract
    /// that isn't one of Yin's own is only what it seems to be if that contract is
    /// a collection, which the caller has to know.
    pub fn read(call: &Call) -> Option<Act> {
        let is = |f: &str| call.data.get(..4) == Some(&input(f, &[])[..]);
        let data = call.data.get(4..)?;
        let word = |i: usize| data.get(32 * i..32 * i + 32).map(U256::from_be);
        let small = |i: usize| word(i)?.to_u64();
        let who = |i: usize| word(i).filter(|w| w.bits() <= 160).map(|w| w.to_address());
        let text = |from: usize, i: usize| {
            let at = from + word(from / 32 + i)?.to_u64().filter(|v| *v < 1 << 16)? as usize;
            let len = data.get(at..at + 32).map(U256::from_be)?.to_u64().filter(|v| *v < 1 << 16)? as usize;
            String::from_utf8(data.get(at + 32..at + 32 + len)?.to_vec()).ok()
        };
        let act = if call.to == NAMES && is(REGISTER) {
            Act::Register { label: text(0, 0)?, years: small(1)? }
        } else if call.to == NAMES && is(RENEW) {
            Act::Renew { id: small(0)?, years: small(1)?, price: call.value }
        } else if call.to == NAMES && is(SET_TARGET) {
            Act::SetTarget { id: small(0)?, target: who(1)? }
        } else if call.to == NAMES && is(CHOOSE) {
            Act::Choose { id: small(0)? }
        } else if call.to == COLLECTIONS && is(CREATE) {
            Act::Create(Plan {
                texts: [text(32, 0)?, text(32, 1)?, text(32, 2)?],
                folder: word(4)?.to_be(),
                supply: small(5)?,
                price: word(6)?,
                royalty: small(7)?,
                open: small(8)? != 0,
                keep: small(9)? != 0,
            })
        } else if call.to == MARKET && is(LIST) {
            Act::List { nft: who(0)?, id: small(1)?, price: word(2)? }
        } else if call.to == MARKET && is(UNLIST) {
            Act::Unlist { nft: who(0)?, id: small(1)? }
        } else if call.to == MARKET && is(BUY) {
            Act::Buy { nft: who(0)?, id: small(1)?, price: call.value }
        } else if call.to == MARKET && is(OFFER) {
            Act::Offer { nft: who(0)?, id: small(1)?, amount: call.value, until: small(2)? }
        } else if call.to == MARKET && is(ACCEPT) {
            Act::Accept { offer: small(0)? }
        } else if call.to == MARKET && is(TAKE_BACK) {
            Act::TakeBack { offer: small(0)? }
        } else if call.to == PROFILES && is(SHOW) {
            Act::Show { nft: who(0)?, id: small(1)? }
        } else if call.to == PROFILES && is(SHOW_NONE) {
            Act::ShowNone
        } else if is(FIRST) {
            Act::First { nft: call.to, id: small(0)?, price: call.value }
        } else if is(GIVE_FIRST) {
            let count = small(2).filter(|c| *c <= 10_000)? as usize;
            Act::GiveFirst { nft: call.to, to: who(0)?, ids: (0..count).map(|i| small(3 + i)).collect::<Option<Vec<u64>>>()? }
        } else if is(SET_SALE) {
            Act::SetSale { nft: call.to, price: word(0)?, open: small(1)? != 0 }
        } else if is(APPROVE) && who(0) == Some(MARKET) {
            Act::Allow { nft: call.to, id: small(1)? }
        } else if is(GIVE) {
            Act::Give { nft: call.to, from: who(0)?, to: who(1)?, id: small(2)? }
        } else {
            return None;
        };
        // Another way to write the same could hide something.
        if act.call() == *call { Some(act) } else { None }
    }

    /// The NFT contract that has to be a collection of Yin, a name or a stake for
    /// this to be what it seems.
    pub fn nft(&self) -> Option<Address> {
        match self {
            Act::First { nft, .. }
            | Act::GiveFirst { nft, .. }
            | Act::SetSale { nft, .. }
            | Act::Allow { nft, .. }
            | Act::List { nft, .. }
            | Act::Unlist { nft, .. }
            | Act::Buy { nft, .. }
            | Act::Offer { nft, .. }
            | Act::Give { nft, .. }
            | Act::Show { nft, .. } => Some(*nft),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_rules() {
        assert_eq!(label(" Alice.YIN ").as_deref(), Ok("alice"));
        assert_eq!(label("a-1-b").as_deref(), Ok("a-1-b"));
        for bad in ["", "ab", "-abc", "abc-", "a--b", "a b c", "a.b.c", "älice", "a_b_c", ".yin", &"x".repeat(32)] {
            assert!(label(bad).is_err(), "{}", bad);
        }
        let coins = |l: &str| price_of(l).to_u128().unwrap() / COIN as u128;
        assert_eq!([coins("abc"), coins("abcd"), coins("abcde")], [100, 25, 1]);
    }

    #[test]
    fn calls_can_be_read_again() {
        let (nft, who, n) = ([7; 20], [9; 20], U256::from_u64);
        let plan = Plan {
            texts: [String::from("Bored Yin"), String::from("BYIN"), "A text of more than a word, ü. ".repeat(3)],
            folder: [5; 32],
            supply: 10_000,
            price: n(COIN),
            royalty: 500,
            open: true,
            keep: false,
        };
        for a in [
            Act::Register { label: String::from("alice"), years: 3 },
            Act::Renew { id: 4, years: 2, price: n(COIN) },
            Act::SetTarget { id: 4, target: who },
            Act::Choose { id: 0 },
            Act::Create(plan),
            Act::First { nft, id: 77, price: n(3) },
            Act::GiveFirst { nft, to: who, ids: vec![1, 2, 99] },
            Act::SetSale { nft, price: n(1), open: false },
            Act::Allow { nft, id: 3 },
            Act::List { nft, id: 3, price: n(COIN) },
            Act::Unlist { nft, id: 3 },
            Act::Buy { nft, id: 3, price: n(COIN) },
            Act::Offer { nft, id: 3, amount: n(5), until: 1_800_000_000 },
            Act::Accept { offer: 12 },
            Act::TakeBack { offer: 12 },
            Act::Give { nft, from: who, to: [3; 20], id: 8 },
            Act::Show { nft, id: 8 },
            Act::ShowNone,
        ] {
            let mut call = a.call();
            assert!(did(&call.data[..4]).is_some());
            assert_eq!(Act::read(&call), Some(a));
            // With anything more or less it could be something else.
            call.data.push(0);
            assert_eq!(Act::read(&call), None);
            call.data.truncate(5);
            assert_eq!(Act::read(&call), None);
        }
        let alice = Act::Register { label: String::from("alice"), years: 3 }.call();
        assert_eq!((alice.value, alice.data.len()), (n(3).wmul(n(COIN)), 4 + 4 * 32));
    }
}
