//! How a transaction changes the state: checks, fees, execution and refunds.

use super::{delegate, precompiles, Env, Evm, Exit, FrameReceipt, Message, MAX_CODE, MAX_TX_GAS};
use crate::state::{Address, Log, State};
use crate::tx::{Tx, FRAME_TYPE};
use crate::u256::U256;

pub struct Executed {
    pub success: bool,
    pub gas_used: u64,
    pub gas_price: U256,
    pub logs: Vec<Log>,
    pub output: Vec<u8>,
    /// Why it failed, for eth_call's errors.
    pub error: Option<&'static str>,
    pub created: Option<Address>,
    pub payer: Address,
    pub frames: Vec<FrameReceipt>,
}

/// What eth_call skips.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    Full,
    /// No nonce, balance or fee checks, and any sender.
    Simulate,
}

fn tokens(data: &[u8]) -> u64 {
    let zeros = data.iter().filter(|b| **b == 0).count() as u64;
    zeros + 4 * (data.len() as u64 - zeros)
}

/// The intrinsic gas and the calldata floor of EIP-7623.
pub fn intrinsic_gas(tx: &Tx) -> (u64, u64) {
    let tokens = tokens(&tx.data);
    let mut gas = 21000 + 4 * tokens;
    if tx.to.is_none() {
        gas += 32000 + 2 * (tx.data.len() as u64).div_ceil(32);
    }
    for (_, keys) in &tx.access {
        gas += 2400 + 1900 * keys.len() as u64;
    }
    #[cfg(feature = "ethereum")]
    {
        gas += 25000 * tx.auths.len() as u64;
    }
    (gas, 21000 + 10 * tokens)
}

/// Runs a transaction. An error means that it is invalid and has changed
/// nothing, so no block can hold it.
pub fn execute(state: &mut State, env: &Env, tx: &Tx, checks: Checks) -> Result<Executed, &'static str> {
    if tx.kind == FRAME_TYPE {
        return super::frames::execute(state, env, tx);
    }
    let full = checks == Checks::Full;
    if full && !env.ethereum {
        return Err("only frame transactions can be in a block");
    }
    let sender = tx.sender;
    if full {
        if tx.tip > tx.fee {
            return Err("max priority fee per gas higher than max fee per gas");
        }
        let nonce = state.nonce(&sender);
        if tx.nonce < nonce {
            return Err("nonce too low");
        }
        if tx.nonce > nonce {
            return Err("nonce too high");
        }
        if nonce == u64::MAX {
            return Err("nonce has max value");
        }
        let code = state.code(&sender);
        if !code.is_empty() && delegate(&code).is_none() {
            return Err("sender not an eoa");
        }
        if tx.gas > MAX_TX_GAS {
            return Err("transaction gas limit too high");
        }
    }
    if tx.to.is_none() && tx.data.len() > 2 * MAX_CODE {
        return Err("max initcode size exceeded");
    }
    let (intrinsic, floor) = intrinsic_gas(tx);
    if tx.gas < intrinsic {
        return Err("intrinsic gas too low");
    }
    if tx.gas < floor {
        return Err("insufficient gas for floor data gas cost");
    }
    let price = match tx.price(env.base_fee) {
        Some(p) => p,
        None if full => return Err("max fee per gas less than block base fee"),
        None => tx.fee,
    };
    let gas = U256::from_u64(tx.gas);
    let blob_gas = U256::from_u64(131072 * tx.blob_hashes.len() as u64);
    if tx.kind == 3 && (tx.blob_fee < env.blob_base_fee || tx.blob_hashes.is_empty() || tx.to.is_none()) {
        return Err("invalid blob transaction");
    }
    let worst = tx
        .fee
        .checked_mul(gas)
        .and_then(|c| c.checked_add(tx.value))
        .and_then(|c| c.checked_add(blob_gas.checked_mul(tx.blob_fee)?))
        .ok_or("insufficient funds for gas * price + value")?;
    if full && state.balance(&sender) < worst {
        return Err("insufficient funds for gas * price + value");
    }

    if full {
        let cost = price.wmul(gas).wadd(blob_gas.wmul(env.blob_base_fee));
        state.debit(&sender, cost);
    }
    let start_nonce = state.nonce(&sender);
    if tx.to.is_some() || full {
        state.set_nonce(&sender, start_nonce.wrapping_add(1));
    }
    state.touch(&sender);
    state.touch(&env.coinbase);
    for p in precompiles::all(env.ethereum) {
        state.touch(&p);
    }
    for (a, keys) in &tx.access {
        state.touch(a);
        for k in keys {
            state.touch_slot(a, &U256::from_be(k));
        }
    }
    #[cfg(feature = "ethereum")]
    for auth in &tx.auths {
        authorize(state, env, auth);
    }

    let mut evm = Evm::new(state, env, tx, price);
    let left = tx.gas - intrinsic;
    let mut created = None;
    let done = match tx.to {
        Some(to) => {
            evm.state.touch(&to);
            if let Some(d) = delegate(&evm.state.code(&to)) {
                evm.state.touch(&d);
            }
            evm.call(Message {
                caller: sender,
                address: to,
                code_address: to,
                value: tx.value,
                transfers: true,
                input: tx.data.clone(),
                gas: left,
                is_static: false,
                depth: 0,
            })
        }
        None => {
            let nonce = if full { tx.nonce } else { start_nonce };
            let address = super::interpreter::create_address(&sender, nonce);
            created = Some(address);
            evm.create(sender, address, tx.value, tx.data.clone(), left, 0)
        }
    };

    let mut used = tx.gas - done.gas_left;
    let refund = state.refund.max(0) as u64;
    used -= refund.min(used / 5);
    used = used.max(floor);
    if full {
        state.credit(&sender, price.wmul(U256::from_u64(tx.gas - used)));
        state.credit(&env.coinbase, price.wsub(env.base_fee).wmul(U256::from_u64(used)));
    }
    let (success, output, error) = match done.exit {
        Exit::Success(d) => (true, d, None),
        Exit::Revert(d) => (false, d, Some("execution reverted")),
        Exit::Halt(why) => (false, Vec::new(), Some(why)),
    };
    let logs = state.end_transaction();
    let created = if success { created } else { None };
    Ok(Executed { success, gas_used: used, gas_price: price, logs, output, error, created, payer: sender, frames: Vec::new() })
}

/// Applies an EIP-7702 authorization. An invalid one is skipped.
#[cfg(feature = "ethereum")]
fn authorize(state: &mut State, env: &Env, auth: &crate::tx::Authorization) {
    if !(auth.chain_id.is_zero() || auth.chain_id == U256::from_u64(env.chain_id)) || auth.nonce == u64::MAX {
        return;
    }
    let who = match auth.authority() {
        Some(a) => a,
        None => return,
    };
    state.touch(&who);
    let code = state.code(&who);
    if super::is_keyed(&code) || (!code.is_empty() && delegate(&code).is_none()) {
        return;
    }
    if state.nonce(&who) != auth.nonce {
        return;
    }
    if !state.is_empty(&who) {
        state.add_refund(12500);
    }
    let code = if auth.address == [0; 20] {
        Vec::new()
    } else {
        let mut c = vec![0xef, 1, 0];
        c.extend_from_slice(&auth.address);
        c
    };
    state.set_code(&who, code);
    state.set_nonce(&who, auth.nonce + 1);
}
