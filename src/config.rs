//! The parameters of a network.

use crate::account;
use crate::crypto::keccak::keccak256;
use crate::crypto::leansphincs::{PrivateKey, Profile};
use crate::predeploys;
use crate::stake::{self, STAKING};
use crate::state::{Account, Address, World};
use crate::u256::U256;
use crate::{battle, hex, names, timestake};
use std::sync::Arc;

/// 10^18
pub const COIN: U256 = U256::from_u64(1_000_000_000_000_000_000);

#[derive(Clone)]
pub struct Config {
    pub name: String,
    pub chain_id: u64,
    pub genesis_time: u64,
    /// The time between blocks that the chain aims for, in seconds. It is also
    /// the length of a proof-of-stake round.
    pub slot: u64,
    /// How long a day of staking is, in seconds.
    pub day: u64,
    /// How many blocks it takes to go from 100% proof of work to 50/50.
    pub transition: u64,
    pub gas_limit: u64,
    pub base_fee: u64,
    pub difficulty: u64,
    pub min_difficulty: u64,
    /// What the first blocks make on top of the yearly budget, in wei. It falls
    /// with each block, and ends with the transition. Without it, a network
    /// without a premine would never have any coins.
    pub launch: u64,
    pub alloc: Vec<(Address, U256)>,
    /// Validators that genesis registers: the operator, and the hash of its key
    /// as in `stake::key_hash`. Each one has a stake for the longest time.
    pub validators: Vec<(Address, [u8; 32])>,
    /// The amount of each of these stakes. A quarter comes on top as bond.
    pub genesis_stake: U256,
    /// Nodes that are always there, to meet others through. They have no say over
    /// the chain. Any node that others can reach will do.
    pub seeds: Vec<&'static str>,
}

/// One year of blocks at 12 seconds each.
pub const YEAR: u64 = 365 * 24 * 3600 / 12;

/// The accounts of the keys that `dev_account_seed` gives. Anyone can spend
/// from them.
const DEV_ACCOUNTS: [&str; 5] = [
    "a0beb63f796155cc46e9dea9df4b2fab625c52fa",
    "1acd9961bdcdea00e59a81eb7116a11403b32d4a",
    "7c141225f70bb32be7139d28c4776e12ea58c564",
    "1dd54ea85bee5f935e5f6b56bd7c32f69a3fb7ce",
    "242ad284deae0ffd9d5e8c311bdb1444931930a7",
];

impl Config {
    /// The main network. It has no premine: every coin is mined or minted.
    pub fn mainnet() -> Config {
        Config {
            name: String::from("mainnet"),
            // A perfect number: 1 + 2 + 4 + 8 + 16 + 31 + 62 + 124 + 248
            chain_id: 496,
            genesis_time: 1_798_761_600, // 2027-01-01T00:00:00Z
            slot: 12,
            day: 86_400,
            transition: YEAR,
            gas_limit: 30_000_000,
            base_fee: 1_000_000_000,
            // One laptop can start the chain: at half its power it makes about
            // 90,000 hashes a second. More miners raise this by themselves.
            difficulty: 1 << 20,
            min_difficulty: 1 << 12,
            launch: 4_000_000_000_000_000_000,
            alloc: Vec::new(),
            validators: Vec::new(),
            genesis_stake: U256::ZERO,
            seeds: vec!["shard.work:30946", "swaysavings.com:30946"],
        }
    }

    /// A local network with funded accounts whose keys are public, and with
    /// `validators` validators whose keys derive from their numbers.
    pub fn dev(transition: u64, slot: u64, validators: usize) -> Config {
        let accounts: Vec<Address> = DEV_ACCOUNTS.iter().filter_map(|a| hex::address(a)).collect();
        let mut registered = Vec::new();
        for i in 0..validators {
            let key = PrivateKey::generate(&dev_seed(i), Profile::Standard, 4);
            let operator = accounts[i % accounts.len()];
            registered.push((operator, stake::key_hash(&key.public(), &operator)));
        }
        Config {
            name: String::from("dev"),
            chain_id: 94646,
            genesis_time: 1_766_534_400,
            slot,
            day: 60,
            transition,
            gas_limit: 30_000_000,
            base_fee: 1_000_000_000,
            // About what one thread of a laptop hashes in a slot. A slot of one
            // second is for tests, so there it takes almost no work.
            difficulty: 64 + (slot - 1).min(1 << 20) * 300,
            min_difficulty: 16,
            launch: 4_000_000_000_000_000_000,
            alloc: accounts.iter().map(|a| (*a, COIN.wmul(U256::from_u64(1_000_000)))).collect(),
            validators: registered,
            genesis_stake: COIN.wmul(U256::from_u64(4000)),
            seeds: Vec::new(),
        }
    }

    /// The bond of each validator that genesis registers.
    pub fn genesis_bond(&self) -> U256 {
        self.genesis_stake.div(U256::from_u64(stake::BOND_PART))
    }

    pub fn genesis_world(&self) -> World {
        let mut world = World::new();
        for (a, v) in &self.alloc {
            let mut account = Account::empty();
            account.balance = *v;
            world.put(a, account);
        }
        let coins = self.alloc.iter().fold(U256::ZERO, |sum, a| sum.wadd(a.1));
        let stakes = self.genesis_stake.wmul(U256::from_u64(self.validators.len() as u64));
        let (staking, bonds) = stake::genesis(self);
        let time = timestake::genesis(self, coins.wadd(stakes).wadd(bonds));
        let battle = battle::genesis(self);
        let names = names::genesis(self);
        let none = Vec::new();
        let mut deploy = |at: Address, code: &str| {
            let code = hex::decode(code).expect("a predeploy's code is hexadecimal");
            let mut account = Account::empty();
            account.nonce = 1;
            account.code_hash = keccak256(&code);
            account.code = Arc::new(code);
            let slots = if at == STAKING {
                account.balance = bonds;
                &staking
            } else if at == timestake::TIME {
                account.balance = stakes;
                &time
            } else if at == account::MEME {
                &battle
            } else if at == account::NAMES {
                &names
            } else {
                &none
            };
            for (slot, v) in slots {
                if !v.is_zero() {
                    account.storage.insert(&keccak256(&slot.to_be()), *v);
                }
            }
            world.put(&at, account);
        };
        deploy(STAKING, predeploys::STAKING);
        deploy(timestake::TIME, predeploys::STAKES);
        deploy(account::BURN, predeploys::BURN);
        deploy(account::WYIN, predeploys::WYIN);
        deploy(account::SYMMETRICAL, predeploys::SYMMETRICAL);
        deploy(account::ASYMMETRICAL, predeploys::ASYMMETRICAL);
        deploy(account::ROUTER, predeploys::ROUTER);
        deploy(account::POSITIONS, predeploys::POSITIONS);
        deploy(account::QUOTER, predeploys::QUOTER);
        deploy(account::MEME, predeploys::MEME);
        deploy(account::IMAGES, predeploys::IMAGES);
        deploy(account::NAMES, predeploys::NAMES);
        deploy(account::COLLECTIONS, predeploys::COLLECTIONS);
        deploy(account::COLLECTION, predeploys::COLLECTION);
        deploy(account::MARKET, predeploys::MARKET);
        deploy(account::PROFILES, predeploys::PROFILES);
        deploy(hex::address("ca11bde05977b3631167028862be2a173976ca11").expect("an address"), predeploys::MULTICALL3);
        deploy(hex::address("4e59b44847b379578588920ca78fbf26c0b4956c").expect("an address"), predeploys::CREATE2_FACTORY);
        deploy(crate::evm::EXPIRY_VERIFIER, predeploys::EXPIRY);
        world
    }
}

/// The seed of a development validator's key.
pub fn dev_seed(index: usize) -> [u8; 32] {
    keccak256(format!("yin development validator {}", index).as_bytes())
}

/// The seed of a development account's key.
pub fn dev_account_seed(index: usize) -> [u8; 32] {
    keccak256(format!("yin development account {}", index).as_bytes())
}
