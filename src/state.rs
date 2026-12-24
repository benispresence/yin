//! Accounts, and the journal through which transactions change them.

use crate::crypto::keccak::keccak256;
use crate::rlp;
use crate::trie::{Leaf, Trie, H256};
use crate::u256::U256;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub use crate::account::Address;

/// keccak256 of no code.
pub const NO_CODE: H256 = [
    0xc5, 0xd2, 0x46, 0x01, 0x86, 0xf7, 0x23, 0x3c, 0x92, 0x7e, 0x7d, 0xb2, 0xdc, 0xc7, 0x03, 0xc0, 0xe5, 0x00, 0xb6,
    0x53, 0xca, 0x82, 0x27, 0x3b, 0x7b, 0xfa, 0xd8, 0x04, 0x5d, 0x85, 0xa4, 0x70,
];

impl Leaf for U256 {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        rlp::put_u256(&mut out, self);
        out
    }
}

#[derive(Clone)]
pub struct Account {
    pub nonce: u64,
    pub balance: U256,
    pub code_hash: H256,
    pub code: Arc<Vec<u8>>,
    pub storage: Trie<U256>,
}

impl Account {
    pub fn empty() -> Account {
        Account { nonce: 0, balance: U256::ZERO, code_hash: NO_CODE, code: Arc::new(Vec::new()), storage: Trie::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.nonce == 0 && self.balance.is_zero() && self.code_hash == NO_CODE
    }

    pub fn slot(&self, key: &U256) -> U256 {
        if self.storage.is_empty() {
            return U256::ZERO;
        }
        self.storage.get(&keccak256(&key.to_be())).copied().unwrap_or(U256::ZERO)
    }
}

impl Leaf for Account {
    fn encode(&self) -> Vec<u8> {
        let mut p = Vec::new();
        rlp::put_u64(&mut p, self.nonce);
        rlp::put_u256(&mut p, &self.balance);
        rlp::put_bytes(&mut p, &self.storage.root());
        rlp::put_bytes(&mut p, &self.code_hash);
        rlp::list(&p)
    }
}

/// The state after some block.
#[derive(Clone)]
pub struct World {
    pub accounts: Trie<Account>,
}

impl World {
    pub fn new() -> World {
        World { accounts: Trie::new() }
    }

    pub fn get(&self, a: &Address) -> Option<&Account> {
        self.accounts.get(&keccak256(a))
    }

    pub fn put(&mut self, a: &Address, account: Account) {
        if account.is_empty() {
            self.accounts.remove(&keccak256(a));
        } else {
            self.accounts.insert(&keccak256(a), account);
        }
    }

    pub fn root(&self) -> H256 {
        self.accounts.root()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Log {
    pub address: Address,
    pub topics: Vec<H256>,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Slot {
    /// At the start of the block.
    base: U256,
    /// At the start of the transaction.
    original: U256,
    current: U256,
}

struct Live {
    account: Account,
    slots: HashMap<U256, Slot>,
    /// Created by the current transaction.
    created: bool,
    destructed: bool,
}

enum Undo {
    Balance(Address, U256),
    Nonce(Address, u64),
    Code(Address, H256, Arc<Vec<u8>>),
    Slot(Address, U256, U256),
    Transient(Address, U256, U256),
    WarmAddress(Address),
    WarmSlot(Address, U256),
    Created(Address),
    Destructed(Address),
    Refund(i64),
    Destroyed(U256),
}

/// A point that changes can be rolled back to.
#[derive(Clone, Copy)]
pub struct Checkpoint {
    undo: usize,
    logs: usize,
}

pub struct State {
    world: World,
    live: HashMap<Address, Live>,
    undo: Vec<Undo>,
    warm: HashSet<Address>,
    warm_slots: HashSet<(Address, U256)>,
    transient: HashMap<(Address, U256), U256>,
    pub refund: i64,
    pub logs: Vec<Log>,
    /// Coins that were lost in contracts that destroyed themselves.
    pub destroyed: U256,
}

impl State {
    pub fn new(world: World) -> State {
        State {
            world,
            live: HashMap::new(),
            undo: Vec::new(),
            warm: HashSet::new(),
            warm_slots: HashSet::new(),
            transient: HashMap::new(),
            refund: 0,
            logs: Vec::new(),
            destroyed: U256::ZERO,
        }
    }

    fn load(&mut self, a: &Address) -> &mut Live {
        if !self.live.contains_key(a) {
            let account = self.world.get(a).cloned().unwrap_or_else(Account::empty);
            self.live.insert(*a, Live { account, slots: HashMap::new(), created: false, destructed: false });
        }
        self.live.get_mut(a).expect("the account was just loaded")
    }

    pub fn balance(&mut self, a: &Address) -> U256 {
        self.load(a).account.balance
    }

    pub fn nonce(&mut self, a: &Address) -> u64 {
        self.load(a).account.nonce
    }

    pub fn code(&mut self, a: &Address) -> Arc<Vec<u8>> {
        self.load(a).account.code.clone()
    }

    pub fn code_hash(&mut self, a: &Address) -> H256 {
        self.load(a).account.code_hash
    }

    /// Whether the account is empty, which since EIP-161 is the same as not
    /// existing.
    pub fn is_empty(&mut self, a: &Address) -> bool {
        self.load(a).account.is_empty()
    }

    /// Whether a contract can't be created here (EIP-684 and EIP-7610).
    pub fn is_taken(&mut self, a: &Address) -> bool {
        let live = self.load(a);
        live.account.nonce != 0 || live.account.code_hash != NO_CODE || !live.account.storage.is_empty()
    }

    pub fn set_balance(&mut self, a: &Address, v: U256) {
        let live = self.load(a);
        let old = live.account.balance;
        live.account.balance = v;
        self.undo.push(Undo::Balance(*a, old));
    }

    pub fn credit(&mut self, a: &Address, v: U256) {
        let sum = self.balance(a).wadd(v);
        self.set_balance(a, sum);
    }

    /// Takes `v` from an account, or returns false if it has less.
    pub fn debit(&mut self, a: &Address, v: U256) -> bool {
        match self.balance(a).checked_sub(v) {
            Some(rest) => {
                self.set_balance(a, rest);
                true
            }
            None => false,
        }
    }

    pub fn set_nonce(&mut self, a: &Address, v: u64) {
        let live = self.load(a);
        let old = live.account.nonce;
        live.account.nonce = v;
        self.undo.push(Undo::Nonce(*a, old));
    }

    pub fn set_code(&mut self, a: &Address, code: Vec<u8>) {
        let hash = if code.is_empty() { NO_CODE } else { keccak256(&code) };
        let live = self.load(a);
        let old = Undo::Code(*a, live.account.code_hash, live.account.code.clone());
        live.account.code_hash = hash;
        live.account.code = Arc::new(code);
        self.undo.push(old);
    }

    fn slot(&mut self, a: &Address, key: &U256) -> &mut Slot {
        let live = self.load(a);
        if !live.slots.contains_key(key) {
            let v = live.account.slot(key);
            live.slots.insert(*key, Slot { base: v, original: v, current: v });
        }
        live.slots.get_mut(key).expect("the slot was just loaded")
    }

    pub fn sload(&mut self, a: &Address, key: &U256) -> U256 {
        self.slot(a, key).current
    }

    /// The slot's value when the transaction began.
    pub fn original(&mut self, a: &Address, key: &U256) -> U256 {
        self.slot(a, key).original
    }

    pub fn sstore(&mut self, a: &Address, key: &U256, v: U256) {
        let slot = self.slot(a, key);
        let old = slot.current;
        slot.current = v;
        self.undo.push(Undo::Slot(*a, *key, old));
    }

    pub fn tload(&self, a: &Address, key: &U256) -> U256 {
        self.transient.get(&(*a, *key)).copied().unwrap_or(U256::ZERO)
    }

    pub fn tstore(&mut self, a: &Address, key: &U256, v: U256) {
        let old = self.transient.insert((*a, *key), v).unwrap_or(U256::ZERO);
        self.undo.push(Undo::Transient(*a, *key, old));
    }

    pub fn clear_transient(&mut self) {
        self.transient.clear();
    }

    /// Marks an address as accessed, and returns whether it was cold.
    pub fn touch(&mut self, a: &Address) -> bool {
        let cold = self.warm.insert(*a);
        if cold {
            self.undo.push(Undo::WarmAddress(*a));
        }
        cold
    }

    pub fn touch_slot(&mut self, a: &Address, key: &U256) -> bool {
        let cold = self.warm_slots.insert((*a, *key));
        if cold {
            self.undo.push(Undo::WarmSlot(*a, *key));
        }
        cold
    }

    pub fn add_refund(&mut self, v: i64) {
        self.undo.push(Undo::Refund(self.refund));
        self.refund += v;
    }

    pub fn mark_created(&mut self, a: &Address) {
        self.load(a).created = true;
        self.undo.push(Undo::Created(*a));
    }

    pub fn was_created(&mut self, a: &Address) -> bool {
        self.load(a).created
    }

    pub fn destruct(&mut self, a: &Address) {
        let live = self.load(a);
        if !live.destructed {
            live.destructed = true;
            self.undo.push(Undo::Destructed(*a));
        }
    }

    /// Takes all coins of an account out of the world.
    pub fn destroy_balance(&mut self, a: &Address) {
        self.undo.push(Undo::Destroyed(self.destroyed));
        self.destroyed = self.destroyed.wadd(self.balance(a));
        self.set_balance(a, U256::ZERO);
    }

    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint { undo: self.undo.len(), logs: self.logs.len() }
    }

    pub fn revert(&mut self, to: Checkpoint) {
        while self.undo.len() > to.undo {
            match self.undo.pop() {
                None => break,
                Some(Undo::Balance(a, v)) => self.load(&a).account.balance = v,
                Some(Undo::Nonce(a, v)) => self.load(&a).account.nonce = v,
                Some(Undo::Code(a, hash, code)) => {
                    let live = self.load(&a);
                    live.account.code_hash = hash;
                    live.account.code = code;
                }
                Some(Undo::Slot(a, k, v)) => self.slot(&a, &k).current = v,
                Some(Undo::Transient(a, k, v)) => {
                    self.transient.insert((a, k), v);
                }
                Some(Undo::WarmAddress(a)) => {
                    self.warm.remove(&a);
                }
                Some(Undo::WarmSlot(a, k)) => {
                    self.warm_slots.remove(&(a, k));
                }
                Some(Undo::Created(a)) => self.load(&a).created = false,
                Some(Undo::Destructed(a)) => self.load(&a).destructed = false,
                Some(Undo::Refund(v)) => self.refund = v,
                Some(Undo::Destroyed(v)) => self.destroyed = v,
            }
        }
        self.logs.truncate(to.logs);
    }

    /// Ends a transaction: removes what it destroyed and forgets what only
    /// lasts for a transaction. Returns its logs.
    pub fn end_transaction(&mut self) -> Vec<Log> {
        for live in self.live.values_mut() {
            if live.destructed {
                // Only contracts that this transaction created get here
                // (EIP-6780), so there is no storage from before the block
                // to clear.
                self.destroyed = self.destroyed.wadd(live.account.balance);
                live.account = Account::empty();
                live.slots.clear();
            }
            for slot in live.slots.values_mut() {
                slot.original = slot.current;
            }
            live.created = false;
            live.destructed = false;
        }
        self.undo.clear();
        self.warm.clear();
        self.warm_slots.clear();
        self.transient.clear();
        self.refund = 0;
        std::mem::take(&mut self.logs)
    }

    /// The world with every change applied.
    pub fn commit(self) -> World {
        let mut world = self.world;
        for (address, live) in self.live {
            let mut account = live.account;
            for (key, slot) in &live.slots {
                if slot.current == slot.base {
                    continue;
                }
                let key = keccak256(&key.to_be());
                if slot.current.is_zero() {
                    account.storage.remove(&key);
                } else {
                    account.storage.insert(&key, slot.current);
                }
            }
            world.put(&address, account);
        }
        world
    }
}
