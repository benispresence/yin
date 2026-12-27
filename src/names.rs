//! Reads the names, such as alice.yin, from their contract at `NAMES`
//! (contracts/nft/YinNames.sol). A name stands for an address, and an address can
//! go by one of the names that stand for it.

use crate::account::{Address, NAMES};
use crate::battle::{part, text_at};
use crate::config::Config;
use crate::crypto::keccak::keccak256;
use crate::state::{Account, World};
use crate::timestake::{entry, first_of, slot};
use crate::u256::U256;

// The slots of YinNames.sol
const YEAR: u64 = 2;
#[cfg(test)]
const COUNT: u64 = 3;
const ID_OF: u64 = 4;
const ENTRIES: u64 = 5;
const LISTS: u64 = 6;
const CHOSEN: u64 = 7;

/// How many days a year has.
const DAYS: u64 = 365;

/// What genesis writes into the contract. Where days are short, years are too.
pub fn genesis(config: &Config) -> Vec<(U256, U256)> {
    vec![(slot(YEAR), slot(DAYS * config.day))]
}

/// A name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub id: u64,
    /// Without its .yin
    pub label: String,
    pub owner: Address,
    pub target: Address,
    pub since: u64,
    /// Paid up to this time.
    pub until: u64,
}

impl Name {
    /// Whether it stands for its address, and can be sold.
    pub fn is_valid(&self, now: u64) -> bool {
        now < self.until
    }

    pub fn show(&self) -> String {
        format!("{}.yin", self.label)
    }
}

/// How long a year is, in seconds.
pub fn year(world: &World) -> u64 {
    world.get(&NAMES).map_or(0, |a| a.slot(&slot(YEAR)).sat_u64())
}

#[cfg(test)]
pub fn count(world: &World) -> u64 {
    world.get(&NAMES).map_or(0, |a| a.slot(&slot(COUNT)).sat_u64())
}

fn read(a: &Account, id: u64) -> Option<Name> {
    let at = entry(slot(ENTRIES), slot(id));
    let (first, second) = (a.slot(&at), a.slot(&at.wadd(U256::ONE)));
    if id == 0 || first.is_zero() {
        return None;
    }
    Some(Name {
        id,
        label: text_at(a, at.wadd(slot(2))),
        owner: first.to_address(),
        target: second.to_address(),
        since: part(second, 160, 40).sat_u64(),
        until: part(first, 160, 40).sat_u64(),
    })
}

/// The name with a number, also if its time is over.
pub fn name(world: &World, id: u64) -> Option<Name> {
    read(world.get(&NAMES)?, id)
}

/// A name by its label, also if its time is over.
pub fn find(world: &World, label: &str) -> Option<Name> {
    let a = world.get(&NAMES)?;
    let key = U256::from_be(&keccak256(label.as_bytes()));
    read(a, a.slot(&entry(slot(ID_OF), key)).to_u64()?)
}

/// Until when only its owner can renew a name whose time is over.
pub fn free_from(world: &World, n: &Name) -> u64 {
    n.until + year(world) / 12
}

/// The address that a name stands for now.
pub fn resolve(world: &World, label: &str, now: u64) -> Option<Address> {
    find(world, label).filter(|n| n.is_valid(now) && n.target != [0; 20]).map(|n| n.target)
}

/// The name that an address goes by, without its .yin.
pub fn of(world: &World, who: &Address, now: u64) -> Option<String> {
    let a = world.get(&NAMES)?;
    let id = a.slot(&entry(slot(CHOSEN), U256::from_address(who))).to_u64().filter(|id| *id != 0)?;
    read(a, id).filter(|n| n.target == *who && n.is_valid(now)).map(|n| n.label)
}

/// Up to `most` names of an owner, also those whose time is over.
pub fn owned(world: &World, who: &Address, most: u64) -> Vec<Name> {
    let a = match world.get(&NAMES) {
        Some(a) => a,
        None => return Vec::new(),
    };
    let list = entry(slot(LISTS), U256::from_address(who));
    let count = a.slot(&list).sat_u64().min(most);
    (0..count).filter_map(|i| read(a, a.slot(&first_of(list).wadd(slot(i))).sat_u64())).collect()
}
