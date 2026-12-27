//! Makes the transactions of accounts that a leanSPHINCS key controls. The
//! node and the wallet apps share this. Whoever has the key signs
//! `Tx::frame_sig_hash`, and `attach` puts the signatures in.

use crate::account::{Address, DEPLOY, LEANSPHINCS_VERIFIER, MAX_TX_GAS};
use crate::crypto::leansphincs::{PUBLIC_KEY_SIZE, SIGNATURE_SIZE};
use crate::tx::{Frame, Tx, APPROVE_EXECUTION, APPROVE_PAYMENT, ATOMIC_BATCH, FRAME_TYPE, MODE_PROOF, MODE_SENDER, MODE_VERIFY};
use crate::u256::U256;

pub type Public = [u8; PUBLIC_KEY_SIZE];

/// What a frame can cost beyond a call's estimate: a new account and the access
/// to the target. The estimate's 21000 are to spare.
pub const EXTRA_GAS: u64 = 30000;

fn frame(mode: u8, flags: u8, target: Option<Address>, gas: u64, value: U256, data: Vec<u8>) -> Frame {
    Frame { mode, flags, target, gas, state_gas: 0, value, data, dropped: None }
}

/// A proof frame for a signature of this transaction: the zero message stands
/// for the signature hash, and the zero proof makes room for the signature.
fn proof(key: &Public) -> Frame {
    let mut d = vec![40, 40];
    d.extend_from_slice(key);
    d.resize(82 + SIGNATURE_SIZE, 0);
    frame(MODE_PROOF, 0, Some(LEANSPHINCS_VERIFIER), 23600, U256::ZERO, d)
}

/// The sender approves the execution and pays.
fn approval() -> Frame {
    frame(MODE_VERIFY, APPROVE_PAYMENT | APPROVE_EXECUTION, None, 6000, U256::ZERO, Vec::new())
}

/// The frames of a call or, without a recipient, of a contract's deployment.
pub fn call(key: &Public, to: Option<Address>, value: U256, input: Vec<u8>, gas: u64) -> Vec<Frame> {
    batch(key, vec![(to, value, input, gas)])
}

/// The frames of several calls, of which either all happen or none.
pub fn batch(key: &Public, calls: Vec<(Option<Address>, U256, Vec<u8>, u64)>) -> Vec<Frame> {
    let mut out = vec![proof(key), approval()];
    let last = calls.len().saturating_sub(1);
    for (i, (to, value, mut data, gas)) in calls.into_iter().enumerate() {
        if to.is_none() {
            data.insert(0, DEPLOY);
        }
        out.push(frame(MODE_SENDER, if i < last { ATOMIC_BATCH } else { 0 }, to, gas, value, data));
    }
    out
}

/// The frames that hand the old key's account to a new key.
pub fn rotation(old: &Public, new: &Public) -> Vec<Frame> {
    let mut data = vec![1u8];
    data.extend_from_slice(&LEANSPHINCS_VERIFIER);
    data.extend_from_slice(new);
    vec![proof(old), proof(new), approval(), frame(MODE_SENDER, 0, None, 60000, U256::ZERO, data)]
}

/// Puts frames in a transaction that pays up to `price` per gas.
pub fn build(chain_id: u64, sender: Address, nonce: u64, tip: U256, price: U256, frames: Vec<Frame>) -> Tx {
    let mut tx = Tx { kind: FRAME_TYPE, chain_id: Some(chain_id), nonce, sender, frames, tip, ..Tx::default() };
    // Some tools ask for a whole block's gas. The last frame has the call.
    let over = tx.frame_gas().2.saturating_sub(MAX_TX_GAS);
    if let Some(f) = tx.frames.last_mut() {
        f.gas = f.gas.saturating_sub(over);
    }
    tx.gas = tx.frame_gas().2;
    tx.fee = price.wmul(U256::from_u64(tx.gas));
    tx
}

/// Puts in the signatures of `tx.frame_sig_hash()`, one for each proof frame.
pub fn attach(tx: &mut Tx, signatures: &[Vec<u8>]) -> Result<Tx, String> {
    let proofs = tx.frames.iter().filter(|f| f.mode == MODE_PROOF).count();
    if signatures.len() != proofs || signatures.iter().any(|s| s.len() != SIGNATURE_SIZE) {
        return Err(String::from("a transaction needs one signature for each of its keys"));
    }
    for (f, s) in tx.frames.iter_mut().zip(signatures) {
        f.data[82..].copy_from_slice(s);
    }
    Ok(Tx::decode(&tx.encode_frame_tx())?)
}
