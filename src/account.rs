//! What an account is: the few facts about addresses that the node and the
//! wallet share.

use crate::crypto::keccak::keccak256_parts;

pub type Address = [u8; 20];
pub type H256 = [u8; 32];

/// EIP-7825's cap on the gas of a transaction.
pub const MAX_TX_GAS: u64 = 1 << 24;

pub const LEANSPHINCS_VERIFIER: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0xa3];

/// The contract that keeps the time stakes: 0x..0947, next to the validators'.
pub const TIME: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0x47];

/// The contract of the validators and their bonds: 0x..0946.
pub const STAKING: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0x46];

/// The longest time stake, in days.
pub const MAX_DAYS: u64 = 5555;

/// The contract that checks a frame transaction's deadline.
pub const EXPIRY_VERIFIER: Address = [
    0x81, 0x41, 0x3f, 0x0c, 0xf1, 0x2e, 0x9b, 0x6a, 0x49, 0xb1, 0xd0, 0x43, 0x9e, 0x08, 0x1c, 0x57, 0x7d, 0x57, 0xff,
    0xff,
];

/// Yin's own operation of the default code: the rest of the data is a
/// contract's init code. The contract gets the address that a creating
/// transaction of the same nonce gives on Ethereum, and its constructor sees
/// the account as msg.sender.
pub const DEPLOY: u8 = 0xf0;

/// The address of the account that belongs to a leanSPHINCS key: the last 20
/// bytes of keccak256(verifier || key). No contract gets such an address, as
/// the hashes for those cover inputs of other lengths, nor does an ECDSA key.
pub fn address_of(public: &[u8]) -> Address {
    let mut out = [0u8; 20];
    out.copy_from_slice(&keccak256_parts(&[&LEANSPHINCS_VERIFIER, public])[12..]);
    out
}
