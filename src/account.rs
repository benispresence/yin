//! What an account is: the few facts about addresses that the node and the
//! wallet share.

use crate::crypto::keccak::keccak256_parts;

pub type Address = [u8; 20];
pub type H256 = [u8; 32];

/// EIP-7825's cap on the gas of a transaction.
pub const MAX_TX_GAS: u64 = 1 << 24;

pub const LEANSPHINCS_VERIFIER: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0xa3];

/// The contract that keeps the stakes: 0x..0947, next to the validators'.
pub const TIME: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0x47];

/// The contract of the validators and their bonds: 0x..0946.
pub const STAKING: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, 0x46];

/// A contract that genesis places at 0x..09 and this byte.
const fn native(last: u8) -> Address {
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x09, last]
}

/// Every block burns the YIN that this contract has.
pub const BURN: Address = native(0x48);
/// YIN as a token, for the pools.
pub const WYIN: Address = native(0x49);
/// The factories of the pools, and what people use to reach them.
pub const SYMMETRICAL: Address = native(0x4a);
pub const ASYMMETRICAL: Address = native(0x4b);
pub const ROUTER: Address = native(0x4c);
pub const POSITIONS: Address = native(0x4d);
pub const QUOTER: Address = native(0x4e);
/// Where memes are proposed and launched, and the registry of tokens' images.
pub const MEME: Address = native(0x4f);
pub const IMAGES: Address = native(0x50);
/// Where the creators of memes replace those before the launch. It isn't part of
/// genesis: its code decides its address (see `meme::NEW_IMAGES_CODE`).
pub const NEW_IMAGES: Address = [
    0xfe, 0xd4, 0x70, 0xe6, 0x8f, 0xb8, 0xee, 0x9d, 0xeb, 0x95, 0xae, 0x7f, 0xb3, 0x95, 0x41, 0x75, 0x36, 0x70, 0x7e,
    0x87,
];
/// The contract that creates others with CREATE2, as on most chains.
pub const CREATE2_FACTORY: Address = [
    0x4e, 0x59, 0xb4, 0x48, 0x47, 0xb3, 0x79, 0x57, 0x85, 0x88, 0x92, 0x0c, 0xa7, 0x8f, 0xbf, 0x26, 0xc0, 0xb4, 0x95,
    0x6c,
];
/// Names such as alice.yin, collections of pictures, where NFTs are sold, and
/// which picture an address shows. All collections run the code of the last one.
pub const NAMES: Address = native(0x51);
pub const COLLECTIONS: Address = native(0x52);
pub const MARKET: Address = native(0x53);
pub const PROFILES: Address = native(0x54);
pub const COLLECTION: Address = native(0x55);

/// The longest stake, in days.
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
