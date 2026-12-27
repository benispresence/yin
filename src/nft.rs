//! Reads NFTs from the contracts that keep them: collections of pictures
//! (contracts/nft/YinCollections.sol), the market where they, names and stakes are
//! sold (YinMarket.sol), and which picture an address shows (YinProfiles.sol).
//! The node has no index of its own. It reads what a page needs when it needs it.

use crate::account::{Address, COLLECTIONS, H256, MARKET, NAMES, PROFILES};
use crate::battle::{part, text_at};
use crate::names;
use crate::state::{Account, World};
use crate::timestake::{self, entry, first_of, slot, TIME};
use crate::u256::U256;

/// The most listings and offers that somebody can look through at once.
const LOOKED: u64 = 20_000;

/// A number in an array of the contract, or how long it is.
fn length(a: &Account, list: U256) -> u64 {
    a.slot(&list).sat_u64()
}

fn of_nft(mapping: u64, nft: &Address, id: u64) -> U256 {
    entry(entry(slot(mapping), U256::from_address(nft)), slot(id))
}

// Collections

/// How many collections there are.
pub fn count(world: &World) -> u64 {
    world.get(&COLLECTIONS).map_or(0, |a| length(a, U256::ZERO))
}

/// The collection that was made as the i-th, from 0.
pub fn nth(world: &World, i: u64) -> Option<Address> {
    let at = world.get(&COLLECTIONS)?.slot(&first_of(U256::ZERO).wadd(slot(i)));
    if at.is_zero() { None } else { Some(at.to_address()) }
}

/// Whether Yin's own contract made this collection, so that its code is known.
pub fn is_collection(world: &World, at: &Address) -> bool {
    world.get(&COLLECTIONS).is_some_and(|a| !a.slot(&entry(U256::ONE, U256::from_address(at))).is_zero())
}

/// Whether the market takes this NFT.
pub fn is_known(world: &World, nft: &Address) -> bool {
    *nft == NAMES || *nft == TIME || is_collection(world, nft)
}

#[derive(Clone, Debug)]
pub struct Collection {
    pub at: Address,
    pub creator: Address,
    pub supply: u64,
    /// How many have an owner.
    pub sold: u64,
    /// In 10000ths
    pub royalty: u64,
    /// Whether anybody can buy those that nobody has yet, and for how much.
    pub open: bool,
    pub price: U256,
    pub folder: H256,
    pub name: String,
    pub symbol: String,
    pub about: String,
}

pub fn collection(world: &World, at: &Address) -> Option<Collection> {
    if !is_collection(world, at) {
        return None;
    }
    let a = world.get(at)?;
    let first = a.slot(&slot(2));
    Some(Collection {
        at: *at,
        creator: first.to_address(),
        supply: part(first, 160, 16).sat_u64(),
        sold: part(first, 176, 16).sat_u64(),
        royalty: part(first, 192, 16).sat_u64(),
        open: !part(first, 208, 8).is_zero(),
        price: a.slot(&slot(3)),
        folder: a.slot(&slot(4)).to_be(),
        name: text_at(a, slot(5)),
        symbol: text_at(a, slot(6)),
        about: text_at(a, slot(7)),
    })
}

/// The folder with the pictures of a collection, without the rest of it.
pub fn folder_of(world: &World, at: &Address) -> Option<H256> {
    let folder = world.get(at)?.slot(&slot(4));
    if folder.is_zero() { None } else { Some(folder.to_be()) }
}

/// Who has a picture of a collection. None if nobody does yet.
pub fn holder(a: &Account, id: u64) -> Option<Address> {
    let who = a.slot(&entry(slot(8), slot(id)));
    if who.is_zero() { None } else { Some(who.to_address()) }
}

/// How many pictures of a collection somebody has.
pub fn held(world: &World, at: &Address, who: &Address) -> u64 {
    world.get(at).map_or(0, |a| a.slot(&entry(slot(9), U256::from_address(who))).sat_u64())
}

/// The first pictures of a collection that somebody has, up to `most`.
pub fn held_ids(world: &World, c: &Collection, who: &Address, most: u64) -> Vec<u64> {
    let left = held(world, &c.at, who).min(most) as usize;
    match world.get(&c.at) {
        Some(a) if left > 0 => (1..=c.supply).filter(|id| holder(a, *id) == Some(*who)).take(left).collect(),
        _ => Vec::new(),
    }
}

/// The pictures that somebody has, by collection, up to `most` of them.
pub fn owned(world: &World, who: &Address, most: u64) -> Vec<(Collection, Vec<u64>)> {
    let (mut out, mut left) = (Vec::new(), most);
    for at in (0..count(world).min(LOOKED)).rev().filter_map(|i| nth(world, i)) {
        if left == 0 {
            break;
        }
        if held(world, &at, who) > 0 {
            if let Some(c) = collection(world, &at) {
                let ids = held_ids(world, &c, who, left);
                left -= ids.len() as u64;
                out.push((c, ids));
            }
        }
    }
    out
}

/// Who owns any NFT that the market takes.
pub fn owner_of(world: &World, nft: &Address, id: u64, now: u64) -> Option<Address> {
    if *nft == NAMES {
        names::name(world, id).filter(|n| n.is_valid(now)).map(|n| n.owner)
    } else if *nft == TIME {
        timestake::stake(world.get(&TIME)?, id).map(|s| s.owner)
    } else if is_collection(world, nft) {
        holder(world.get(nft)?, id)
    } else {
        None
    }
}

/// Whether an NFT can change hands now. A stake can't while it validates.
pub fn is_free(world: &World, nft: &Address, id: u64) -> bool {
    // The contract counts days, and slot 0 has today's.
    let is_open = |a: &Account| timestake::stake(a, id).is_some_and(|s| s.locked_until <= a.slot(&U256::ZERO).sat_u64());
    *nft != TIME || world.get(&TIME).is_some_and(is_open)
}

// The market

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub nft: Address,
    pub id: u64,
    pub price: U256,
    pub seller: Address,
    pub since: u64,
}

fn listing_at(a: &Account, i: u64) -> Listing {
    let at = first_of(U256::ZERO).wadd(slot(3 * i));
    let (first, last) = (a.slot(&at), a.slot(&at.wadd(slot(2))));
    Listing {
        nft: first.to_address(),
        id: a.slot(&at.wadd(U256::ONE)).sat_u64(),
        price: first.shr(160),
        seller: last.to_address(),
        since: part(last, 160, 40).sat_u64(),
    }
}

/// Whether the market may still move what is listed.
fn stands(world: &World, l: &Listing, now: u64) -> bool {
    let approvals = |a: &Account| {
        let (one, all) = approval_slots(&l.nft);
        let given = a.slot(&entry(slot(one), slot(l.id)));
        let any = entry(entry(slot(all), U256::from_address(&l.seller)), U256::from_address(&MARKET));
        given.to_address() == MARKET || !a.slot(&any).is_zero()
    };
    owner_of(world, &l.nft, l.id, now) == Some(l.seller) && is_free(world, &l.nft, l.id) && world.get(&l.nft).is_some_and(approvals)
}

/// Where a contract keeps who may move an NFT, and who may move all of an owner's.
fn approval_slots(nft: &Address) -> (u64, u64) {
    if *nft == TIME { timestake::APPROVALS } else { (0, 1) }
}

/// What is for sale, of one contract or of all, from the latest.
pub fn listings(world: &World, nft: Option<&Address>, now: u64) -> Vec<Listing> {
    let a = match world.get(&MARKET) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let all = (0..length(a, U256::ZERO).min(LOOKED)).map(|i| listing_at(a, i));
    let mut out: Vec<Listing> = all.filter(|l| nft.is_none_or(|n| l.nft == *n) && stands(world, l, now)).collect();
    out.sort_by(|x, y| y.since.cmp(&x.since).then(y.id.cmp(&x.id)));
    out
}

pub fn listing(world: &World, nft: &Address, id: u64, now: u64) -> Option<Listing> {
    let a = world.get(&MARKET)?;
    let place = a.slot(&of_nft(1, nft, id)).to_u64().filter(|p| *p != 0)?;
    Some(listing_at(a, place - 1)).filter(|l| stands(world, l, now))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub number: u64,
    pub nft: Address,
    pub id: u64,
    pub amount: U256,
    pub from: Address,
    pub until: u64,
}

pub fn offer(world: &World, number: u64) -> Option<Offer> {
    let a = world.get(&MARKET)?;
    let at = entry(slot(3), slot(number));
    let (first, last) = (a.slot(&at), a.slot(&at.wadd(slot(2))));
    if first.is_zero() {
        return None;
    }
    let id = a.slot(&at.wadd(U256::ONE)).sat_u64();
    let until = part(last, 160, 40).sat_u64();
    Some(Offer { number, nft: first.to_address(), id, amount: first.shr(160), from: last.to_address(), until })
}

fn offers(world: &World, list: U256) -> Vec<Offer> {
    let a = match world.get(&MARKET) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let numbers = (0..length(a, list).min(LOOKED)).map(|i| a.slot(&first_of(list).wadd(slot(i))).sat_u64());
    let mut out: Vec<Offer> = numbers.filter_map(|n| offer(world, n)).collect();
    out.sort_by(|x, y| y.amount.cmp(&x.amount).then(x.number.cmp(&y.number)));
    out
}

/// The offers for an NFT that still stand, from the highest.
pub fn offers_on(world: &World, nft: &Address, id: u64, now: u64) -> Vec<Offer> {
    let mut out = offers(world, of_nft(4, nft, id));
    out.retain(|o| o.until >= now);
    out
}

/// The offers that somebody made, also those whose time is over: their YIN waits
/// to be taken back.
pub fn offers_by(world: &World, who: &Address) -> Vec<Offer> {
    offers(world, entry(slot(5), U256::from_address(who)))
}

/// What an NFT was sold for last, and when.
pub fn last_sale(world: &World, nft: &Address, id: u64) -> Option<(U256, u64)> {
    let sale = world.get(&MARKET)?.slot(&of_nft(6, nft, id));
    if sale.is_zero() { None } else { Some((part(sale, 0, 128), sale.shr(128).sat_u64())) }
}

/// How many sales of a contract's NFTs there were, and for how much together.
pub fn totals(world: &World, nft: &Address) -> (u64, U256) {
    let t = world.get(&MARKET).map_or(U256::ZERO, |a| a.slot(&entry(slot(7), U256::from_address(nft))));
    (part(t, 0, 64).sat_u64(), t.shr(64))
}

/// The lowest price of what is listed.
pub fn floor(listings: &[Listing], nft: &Address) -> Option<U256> {
    listings.iter().filter(|l| l.nft == *nft).map(|l| l.price).min()
}

// Profile pictures

/// The picture that an address shows, if it still has it.
pub fn profile(world: &World, who: &Address) -> Option<(Address, u64)> {
    let p = world.get(&PROFILES)?.slot(&entry(U256::ZERO, U256::from_address(who)));
    if p.is_zero() {
        return None;
    }
    let (at, id) = (p.to_address(), p.shr(160).sat_u64());
    if holder(world.get(&at)?, id) == Some(*who) { Some((at, id)) } else { None }
}
