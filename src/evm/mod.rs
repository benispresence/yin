//! The Ethereum Virtual Machine at the Osaka fork, with the frame instructions
//! of EIP-8141. The precompiles at 0x0a to 0x11 (KZG and BLS12-381) are not
//! there yet: a call to one acts as a call to an account without code.

pub mod frames;
pub mod interpreter;
pub mod precompiles;
pub mod transaction;

use crate::state::{Address, State};
use crate::trie::H256;
use crate::tx::{Frame, Tx};
use crate::u256::U256;
use std::collections::HashMap;
use std::sync::Arc;

/// EIP-7825's cap on the gas of a transaction.
pub const MAX_TX_GAS: u64 = 1 << 24;
pub const MAX_DEPTH: usize = 1024;
pub const MAX_CODE: usize = 0x6000;
/// The stack of threads that run transactions. 1024 nested calls fit in 24 MB.
pub const THREAD_STACK: usize = 64 << 20;

pub const ENTRY_POINT: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0xaa];
pub const LEANSPHINCS_VERIFIER: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0xa3];
/// Stands for EIP-8141's default code. An account whose code is 0xef0101
/// followed by this address is controlled by the key in its storage.
pub const DEFAULT_ACCOUNT: Address = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0x41];

/// The contract that checks a frame transaction's deadline.
pub const EXPIRY_VERIFIER: Address = [
    0x81, 0x41, 0x3f, 0x0c, 0xf1, 0x2e, 0x9b, 0x6a, 0x49, 0xb1, 0xd0, 0x43, 0x9e, 0x08, 0x1c, 0x57, 0x7d, 0x57, 0xff,
    0xff,
];

/// EIP-8141 also has a verifier for ECDSA. Yin doesn't: a proof for it fails.
pub fn is_protocol_verifier(a: &Address) -> bool {
    *a == LEANSPHINCS_VERIFIER
}

/// The address of the account that belongs to a leanSPHINCS key: the last 20
/// bytes of keccak256(verifier || key). No contract gets such an address, as
/// the hashes for those cover inputs of other lengths, nor does an ECDSA key.
pub fn address_of(public: &[u8]) -> Address {
    let mut out = [0u8; 20];
    out.copy_from_slice(&crate::crypto::keccak::keccak256_parts(&[&LEANSPHINCS_VERIFIER, public])[12..]);
    out
}

/// The block that a transaction runs in.
#[derive(Clone)]
pub struct Env {
    pub chain_id: u64,
    pub number: u64,
    pub timestamp: u64,
    pub coinbase: Address,
    pub gas_limit: u64,
    pub base_fee: U256,
    pub randomness: H256,
    pub blob_base_fee: U256,
    /// The hashes of up to 256 blocks before this one, latest first.
    pub hashes: Arc<Vec<H256>>,
    /// Follows Ethereum where Yin differs. Only Ethereum's state tests set this.
    pub ethereum: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameReceipt {
    /// 0 for a failure, 1 for a success and 2 for a skipped frame.
    pub status: u8,
    pub gas_used: u64,
    pub logs: Vec<crate::state::Log>,
}

/// What a frame transaction's instructions see.
pub struct FrameContext {
    pub sender: Address,
    pub nonce: u64,
    pub tip: U256,
    pub max_fee: U256,
    pub max_cost: U256,
    pub sig_hash: [u8; 40],
    pub frames: Vec<Frame>,
    /// The verifier and the resolved claim of each proof frame.
    pub claims: Vec<(Address, Vec<u8>)>,
    pub current: usize,
    pub receipts: Vec<FrameReceipt>,
    pub approved: bool,
    pub payer: Option<Address>,
    /// The contract that a deploy operation made.
    pub created: Option<Address>,
}

impl FrameContext {
    pub fn target(&self) -> Address {
        self.frames[self.current].target.unwrap_or(self.sender)
    }
}

/// How a call ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit {
    Success(Vec<u8>),
    Revert(Vec<u8>),
    /// An exceptional halt, which takes all of the call's gas.
    Halt(&'static str),
}

pub struct Outcome {
    pub exit: Exit,
    pub gas_left: u64,
}

pub struct Message {
    pub caller: Address,
    /// Whose storage and balance the code acts on.
    pub address: Address,
    /// Where the code comes from.
    pub code_address: Address,
    pub value: U256,
    /// Whether the value moves. It doesn't in a DELEGATECALL or a CALLCODE.
    pub transfers: bool,
    pub input: Vec<u8>,
    pub gas: u64,
    pub is_static: bool,
    pub depth: usize,
}

pub struct Evm<'a> {
    pub state: &'a mut State,
    pub env: &'a Env,
    pub origin: Address,
    pub gas_price: U256,
    pub blob_hashes: Vec<H256>,
    pub frames: Option<FrameContext>,
    /// Set in EIP-8141's pure context.
    pub pure: bool,
    jumps: HashMap<H256, Arc<Vec<u64>>>,
}

/// The delegate of an EIP-7702 or EIP-7851 delegation indicator.
pub fn delegate(code: &[u8]) -> Option<Address> {
    if code.len() == 23 && code[0] == 0xef && code[1] == 1 && code[2] <= 1 {
        let mut a = [0u8; 20];
        a.copy_from_slice(&code[3..]);
        Some(a)
    } else {
        None
    }
}

/// Whether an account with this code is controlled by the key in its storage.
pub fn is_keyed(code: &[u8]) -> bool {
    code.len() == 23 && code[..3] == [0xef, 1, 1] && code[3..] == DEFAULT_ACCOUNT
}

impl<'a> Evm<'a> {
    pub fn new(state: &'a mut State, env: &'a Env, tx: &Tx, gas_price: U256) -> Evm<'a> {
        Evm {
            state,
            env,
            origin: tx.sender,
            gas_price,
            blob_hashes: tx.blob_hashes.clone(),
            frames: None,
            pure: false,
            jumps: HashMap::new(),
        }
    }

    /// The approvals of a frame transaction, which a revert restores.
    pub(crate) fn approvals(&self) -> (bool, Option<Address>) {
        match &self.frames {
            Some(f) => (f.approved, f.payer),
            None => (false, None),
        }
    }

    pub(crate) fn restore(&mut self, to: crate::state::Checkpoint, approvals: (bool, Option<Address>)) {
        self.state.revert(to);
        if let Some(f) = &mut self.frames {
            f.approved = approvals.0;
            f.payer = approvals.1;
        }
    }

    /// The code that a call to `a` runs, following a delegation. Also returns
    /// the delegate, whose access the caller has to charge.
    pub(crate) fn resolve_code(&mut self, a: &Address) -> (Arc<Vec<u8>>, H256, Option<Address>) {
        let code = self.state.code(a);
        match delegate(&code) {
            None => (code, self.state.code_hash(a), None),
            Some(d) => {
                let active = precompiles::exists(&d) || (self.env.ethereum && precompiles::ethereum_only(&d));
                if active || is_protocol_verifier(&d) {
                    return (Arc::new(Vec::new()), crate::state::NO_CODE, Some(d));
                }
                (self.state.code(&d), self.state.code_hash(&d), Some(d))
            }
        }
    }

    /// Runs a message call.
    pub fn call(&mut self, m: Message) -> Outcome {
        if m.depth > MAX_DEPTH {
            return Outcome { exit: Exit::Revert(Vec::new()), gas_left: m.gas };
        }
        let checkpoint = self.state.checkpoint();
        let approvals = self.approvals();
        if m.transfers && !m.value.is_zero() {
            if !self.state.debit(&m.caller, m.value) {
                return Outcome { exit: Exit::Revert(Vec::new()), gas_left: m.gas };
            }
            self.state.credit(&m.address, m.value);
        }
        let outcome = if is_protocol_verifier(&m.code_address) {
            Outcome { exit: Exit::Halt("call to protocol verifier"), gas_left: 0 }
        } else if precompiles::exists(&m.code_address) {
            precompiles::run(self, &m)
        } else {
            let (code, hash, _) = self.resolve_code(&m.code_address);
            if code.is_empty() {
                Outcome { exit: Exit::Success(Vec::new()), gas_left: m.gas }
            } else {
                self.interpret(m, code, Some(hash))
            }
        };
        match &outcome.exit {
            Exit::Success(_) => outcome,
            Exit::Revert(_) => {
                self.restore(checkpoint, approvals);
                outcome
            }
            Exit::Halt(_) => {
                self.restore(checkpoint, approvals);
                Outcome { exit: outcome.exit, gas_left: 0 }
            }
        }
    }

    /// Creates a contract at `address`, whose nonce rules the caller has
    /// already applied.
    pub fn create(&mut self, caller: Address, address: Address, value: U256, init: Vec<u8>, gas: u64, depth: usize) -> Outcome {
        self.state.touch(&address);
        if self.state.is_taken(&address) {
            return Outcome { exit: Exit::Halt("contract address collision"), gas_left: 0 };
        }
        let checkpoint = self.state.checkpoint();
        let approvals = self.approvals();
        self.state.mark_created(&address);
        self.state.set_nonce(&address, 1);
        if !value.is_zero() {
            self.state.debit(&caller, value);
            self.state.credit(&address, value);
        }
        let m = Message {
            caller,
            address,
            code_address: address,
            value,
            transfers: true,
            input: Vec::new(),
            gas,
            is_static: false,
            depth,
        };
        let outcome = self.interpret(m, Arc::new(init), None);
        let halt = |e: &mut Evm<'a>, why: &'static str| {
            e.restore(checkpoint, approvals);
            Outcome { exit: Exit::Halt(why), gas_left: 0 }
        };
        match outcome.exit {
            Exit::Success(code) => {
                if code.len() > MAX_CODE {
                    return halt(self, "max code size exceeded");
                }
                if code.first() == Some(&0xef) {
                    return halt(self, "invalid code: must not begin with 0xef");
                }
                let deposit = 200 * code.len() as u64;
                if outcome.gas_left < deposit {
                    return halt(self, "contract creation code storage out of gas");
                }
                self.state.set_code(&address, code);
                Outcome { exit: Exit::Success(Vec::new()), gas_left: outcome.gas_left - deposit }
            }
            Exit::Revert(data) => {
                self.restore(checkpoint, approvals);
                Outcome { exit: Exit::Revert(data), gas_left: outcome.gas_left }
            }
            Exit::Halt(why) => halt(self, why),
        }
    }
}
