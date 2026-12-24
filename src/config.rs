//! The parameters of a network.

use crate::crypto::keccak::keccak256;
use crate::crypto::leansphincs::{PrivateKey, Profile};
use crate::predeploys;
use crate::stake::{validator_slot, STAKING};
use crate::state::{Account, Address, World};
use crate::u256::U256;
use crate::hex;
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
    /// How many blocks it takes to go from 100% proof of work to 50/50.
    pub transition: u64,
    pub gas_limit: u64,
    pub base_fee: u64,
    pub difficulty: u64,
    pub min_difficulty: u64,
    /// What the maker of a block earns, besides tips.
    pub reward: U256,
    pub alloc: Vec<(Address, U256)>,
    /// Validators that genesis registers: the owner and the key's hash.
    pub validators: Vec<(Address, [u8; 32])>,
}

/// One year of blocks at 12 seconds each.
pub const YEAR: u64 = 365 * 24 * 3600 / 12;

/// The first accounts of the mnemonic "test test test test test test test test
/// test test test junk", which every Ethereum development tool knows. Their
/// keys are public.
const DEV_ACCOUNTS: [&str; 5] = [
    "f39fd6e51aad88f6f4ce6ab8827279cfffb92266",
    "70997970c51812dc3a010c7d01b50e0d17dc79c8",
    "3c44cdddb6a900fa2b585dd299e03d12fa4293bc",
    "90f79bf6eb2c4f870365e785982e1f101e93b906",
    "15d34aaf54267db7d7c367839aaf71a00a2c6a65",
];

impl Config {
    /// The main network. It has no premine: every coin is mined or minted.
    pub fn mainnet() -> Config {
        Config {
            name: String::from("mainnet"),
            chain_id: 946,
            genesis_time: 1_798_761_600, // 2027-01-01T00:00:00Z
            slot: 12,
            transition: YEAR,
            gas_limit: 30_000_000,
            base_fee: 1_000_000_000,
            difficulty: 1 << 24,
            min_difficulty: 1 << 17,
            reward: COIN.wmul(U256::from_u64(2)),
            alloc: Vec::new(),
            validators: Vec::new(),
        }
    }

    /// A local network with funded accounts whose keys are public, and with
    /// `validators` validators whose keys derive from their numbers.
    pub fn dev(transition: u64, slot: u64, validators: usize) -> Config {
        let accounts: Vec<Address> = DEV_ACCOUNTS.iter().filter_map(|a| hex::address(a)).collect();
        let mut registered = Vec::new();
        for i in 0..validators {
            let key = PrivateKey::generate(&dev_seed(i), Profile::Standard, 4);
            registered.push((accounts[i % accounts.len()], keccak256(&key.public())));
        }
        Config {
            name: String::from("dev"),
            chain_id: 94646,
            genesis_time: 1_766_534_400,
            slot,
            transition,
            gas_limit: 30_000_000,
            base_fee: 1_000_000_000,
            difficulty: 64,
            min_difficulty: 16,
            reward: COIN.wmul(U256::from_u64(2)),
            alloc: accounts.iter().map(|a| (*a, COIN.wmul(U256::from_u64(1_000_000)))).collect(),
            validators: registered,
        }
    }

    pub fn genesis_world(&self) -> World {
        let mut world = World::new();
        for (a, v) in &self.alloc {
            let mut account = Account::empty();
            account.balance = *v;
            world.put(a, account);
        }
        let mut deploy = |at: Address, code: &str| {
            let code = hex::decode(code).expect("a predeploy's code is hexadecimal");
            let mut account = Account::empty();
            account.nonce = 1;
            account.code_hash = keccak256(&code);
            account.code = Arc::new(code);
            if at == STAKING {
                let stake = COIN.wmul(U256::from_u64(32));
                let mut put = |slot: U256, v: U256| account.storage.insert(&keccak256(&slot.to_be()), v);
                for (i, (owner, key_hash)) in self.validators.iter().enumerate() {
                    put(validator_slot(i as u32, 0), U256::from_address(owner));
                    put(validator_slot(i as u32, 1), stake);
                    put(validator_slot(i as u32, 2), U256::from_be(key_hash));
                }
                if !self.validators.is_empty() {
                    let n = U256::from_u64(self.validators.len() as u64);
                    put(U256::ZERO, n);
                    account.balance = stake.wmul(n);
                }
            }
            world.put(&at, account);
        };
        deploy(STAKING, predeploys::STAKING);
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
