//! EIP-8141 frame transactions, the only kind that Yin has. An account belongs
//! to the leanSPHINCS key that its address is the hash of, until it moves to
//! another such key.
//!
//! This follows the EIP's text of December 2026 and go-ethereum's hegota-devnet
//! branch, with one difference: Yin prices state growth as Osaka does, so there
//! is no state gas (EIP-8037) and every state gas limit is zero. Creating the
//! account of a frame that carries value costs 25000 gas instead. The default
//! code has one more operation, to deploy a contract (`DEPLOY`).

use super::interpreter::{create_address, Machine};
use super::transaction::Executed;
use super::{
    address_of, is_keyed, is_protocol_verifier, precompiles, Env, Evm, Exit, FrameContext, FrameReceipt, Message,
    DEFAULT_ACCOUNT, ENTRY_POINT, LEANSPHINCS_VERIFIER, MAX_CODE,
};
use crate::crypto::leansphincs;
use crate::rules;
use crate::state::{Account, Address, State};
use crate::tx::{self, Tx, APPROVE_EXECUTION, APPROVE_MASK, APPROVE_PAYMENT, ATOMIC_BATCH};
use crate::u256::U256;

/// Where a keyed account keeps its key.
pub const KEY_SLOT: U256 = U256([0x4179b8d8c495c500, 0x6541bc1d8bea938b, 0xfdf5bfd60516d2af, 0x4cf110af0614b7ab]);
const SET_KEY: u8 = 1;
/// Yin's own operation: the rest of the data is a contract's init code. The
/// contract gets the address that a creating transaction of the same nonce
/// gives on Ethereum, and its constructor sees the account as msg.sender.
pub const DEPLOY: u8 = 0xf0;
const LEANSPHINCS_GAS: u64 = 23500;
/// How many of one account's transactions may wait. The pool takes only
/// accounts that pay for themselves, so one can't invalidate another's.
const MAX_AHEAD: u64 = 64;
/// The most that validating a transaction of the pool may use.
const MAX_VERIFY_GAS: u64 = 100_000;

/// Checks a claim natively. `input` is k || m || key || msg || proof.
pub fn verify_claim(input: &[u8]) -> bool {
    input.len() == 82 + leansphincs::SIGNATURE_SIZE
        && input[..2] == [40, 40]
        && leansphincs::verify(&input[2..42], &input[42..82], &input[82..])
}

/// Whether a frame transaction may wait in the pool and travel between nodes.
/// These are EIP-8141's rules for the public mempool, which keep a node from
/// doing much work for a transaction that then pays for nothing. On top of
/// them, the sender must use the default code. A block may hold any valid
/// frame transaction.
pub fn check_public(tx: &Tx) -> Result<(), &'static str> {
    let mut i = 0;
    let mut gas = 0u64;
    let sig_hash = sig_hash(tx);
    while i < tx.frames.len() && tx.frames[i].mode == tx::MODE_PROOF {
        let (f, target) = (&tx.frames[i], tx.target(i));
        if !is_protocol_verifier(&target) {
            return Err("the pool only takes proofs for the protocol's verifiers");
        }
        gas = gas.saturating_add(f.gas);
        let mut input = tx::resolve_claim(&f.data, &sig_hash).ok_or("a proof frame must hold a claim")?;
        let end = input.len();
        input.extend_from_slice(&f.data[end..]);
        if f.gas < 100 + LEANSPHINCS_GAS || gas > MAX_VERIFY_GAS || !verify_claim(&input) {
            return Err("a proof frame's claim does not hold");
        }
        i += 1;
    }
    if i < tx.frames.len() && tx.frames[i].is_expiry() {
        gas = gas.saturating_add(tx.frames[i].gas);
        // The contract needs a little less than this, with its cold access.
        if tx.frames[i].gas < 2700 {
            return Err("the expiry frame needs 2700 gas");
        }
        i += 1;
    }
    match tx.frames.get(i) {
        Some(f) if f.mode == tx::MODE_VERIFY && f.flags == APPROVE_MASK && tx.target(i) == tx.sender => {
            gas = gas.saturating_add(f.gas);
        }
        _ => return Err("the pool only takes transactions whose sender approves and pays in one frame"),
    }
    if tx.frames[i + 1..].iter().any(|f| f.mode == tx::MODE_VERIFY) {
        return Err("the pool takes no VERIFY frame after the sender's");
    }
    if gas > MAX_VERIFY_GAS {
        return Err("the frames that validate the transaction may use at most 100000 gas");
    }
    Ok(())
}

/// Whether the sender's frame would approve a transaction that `check_public`
/// has let through, given the sender's account.
pub fn check_sender(tx: &Tx, account: &Account, time: u64) -> Result<(), &'static str> {
    if tx.nonce < account.nonce {
        return Err("nonce too low");
    }
    if tx.nonce > account.nonce + MAX_AHEAD {
        return Err("nonce too high");
    }
    if account.balance < tx.fee {
        return Err("insufficient funds for the maximum fee");
    }
    if tx.deadline().is_some_and(|d| d < time) {
        return Err("the transaction has expired");
    }
    let mut key = None;
    let mut cost = 100;
    if is_keyed(&account.code) {
        let mut data = Vec::new();
        for i in 0..2 {
            data.extend_from_slice(&account.slot(&KEY_SLOT.wadd(U256::from_u64(i))).to_be());
        }
        if data[..20] != LEANSPHINCS_VERIFIER || data[20] != 40 {
            return Err("the sender's account has no key that the pool knows");
        }
        cost += 4200;
        key = Some(data[21..61].to_vec());
    } else if !account.code.is_empty() {
        return Err("the pool only takes frame transactions from accounts without code");
    }
    let sig_hash = sig_hash(tx);
    let mut proven = false;
    for (i, f) in tx.frames.iter().enumerate() {
        if f.mode == tx::MODE_PROOF && tx.target(i) == LEANSPHINCS_VERIFIER {
            let claim = tx::resolve_claim(&f.data, &sig_hash).unwrap_or_default();
            proven = proven
                || match &key {
                    Some(k) => signs(&claim, k, &sig_hash),
                    None => signs_for(&claim, &tx.sender, &sig_hash),
                };
        }
        if f.mode == tx::MODE_VERIFY && !f.is_expiry() && f.gas < cost {
            return Err("the sender's VERIFY frame needs more gas");
        }
    }
    if proven { Ok(()) } else { Err("the sender's key did not sign the transaction") }
}

/// Whether a claim says that the leanSPHINCS key of the address `who` signed
/// the transaction.
fn signs_for(claim: &[u8], who: &Address, sig_hash: &[u8; 40]) -> bool {
    claim.len() == 82 && address_of(&claim[2..42]) == *who && signs(claim, &claim[2..42], sig_hash)
}

/// Whether a claim says that `key` signed the transaction.
fn signs(claim: &[u8], key: &[u8], sig_hash: &[u8; 40]) -> bool {
    [32usize, 40].iter().any(|m| {
        claim.len() == 2 + key.len() + m
            && claim[..2] == [key.len() as u8, *m as u8]
            && claim[2..2 + key.len()] == *key
            && claim[2 + key.len()..] == sig_hash[..*m]
    })
}

fn sig_hash(tx: &Tx) -> [u8; 40] {
    let mut out = [0u8; 40];
    if tx.sig_hash.len() == 40 {
        out.copy_from_slice(&tx.sig_hash);
    }
    out
}

pub fn execute(state: &mut State, env: &Env, tx: &Tx) -> Result<Executed, &'static str> {
    if state.nonce(&tx.sender) != tx.nonce {
        return Err(if tx.nonce < state.nonce(&tx.sender) { "nonce too low" } else { "nonce too high" });
    }
    let (intrinsic, floor, max_gas) = tx.frame_gas();
    let gas = U256::from_u64(max_gas);
    let base_cost = env.base_fee.checked_mul(gas).ok_or("max fee too low")?;
    let spare = tx.fee.checked_sub(base_cost).ok_or("max fee less than the cost at the block base fee")?;
    let max_tip = tx.tip.checked_mul(gas).unwrap_or(U256::MAX).min(spare);
    let max_cost = base_cost.wadd(max_tip);
    let price = env.base_fee.wadd(max_tip.div(gas));

    let start = state.checkpoint();
    state.touch(&tx.sender);
    state.touch(&env.coinbase);
    for p in precompiles::all(env.ethereum) {
        state.touch(&p);
    }
    let mut evm = Evm::new(state, env, tx, price);
    evm.frames = Some(FrameContext {
        sender: tx.sender,
        nonce: tx.nonce,
        tip: tx.tip,
        max_fee: tx.fee,
        max_cost,
        sig_hash: sig_hash(tx),
        frames: tx.frames.clone(),
        claims: Vec::new(),
        current: 0,
        receipts: Vec::new(),
        approved: false,
        payer: None,
        created: None,
    });
    let run = evm.run_frames(tx);
    let context = evm.frames.take();
    let context = match (run, context) {
        (Ok(()), Some(c)) => c,
        (Err(why), _) => {
            state.revert(start);
            state.end_transaction();
            return Err(why);
        }
        (Ok(()), None) => return Err("no frame transaction context"),
    };
    let payer = match context.payer {
        Some(p) => p,
        None => {
            state.revert(start);
            state.end_transaction();
            return Err("no frame approved payment");
        }
    };

    let mut used = intrinsic;
    for r in &context.receipts {
        used += r.gas_used;
    }
    let refund = state.refund.max(0) as u64;
    let used = rules::charge(used, refund, floor, max_gas);
    let paid = env.base_fee.wmul(U256::from_u64(used));
    let tip = tx.tip.checked_mul(U256::from_u64(used)).unwrap_or(U256::MAX).min(max_cost.wsub(paid));
    state.credit(&payer, max_cost.wsub(paid).wsub(tip));
    state.credit(&env.coinbase, tip);
    state.end_transaction();
    let mut logs = Vec::new();
    let mut success = true;
    for r in &context.receipts {
        logs.extend(r.logs.iter().cloned());
        success &= r.status == 1;
    }
    Ok(Executed {
        success,
        gas_used: used,
        gas_price: price,
        logs,
        output: Vec::new(),
        error: if success { None } else { Some("a frame failed") },
        // A batch may have undone it.
        created: context.created.filter(|a| state.nonce(a) != 0),
        payer,
        frames: context.receipts,
    })
}

impl<'a> Evm<'a> {
    fn context(&mut self) -> &mut FrameContext {
        self.frames.as_mut().expect("only frame transactions run frames")
    }

    fn run_frames(&mut self, tx: &Tx) -> Result<(), &'static str> {
        let mut batch = None;
        let mut i = 0;
        while i < tx.frames.len() {
            let f = &tx.frames[i];
            self.context().current = i;
            let opens = f.flags & ATOMIC_BATCH != 0;
            if opens && batch.is_none() {
                batch = Some((self.state.checkpoint(), i));
            }
            let first_log = self.state.logs.len();
            let (ok, used) = self.run_frame(tx, i)?;
            self.state.clear_transient();
            let logs = self.state.logs[first_log..].to_vec();
            self.context().receipts.push(FrameReceipt { status: ok as u8, gas_used: used, logs });
            if !ok {
                if f.mode == tx::MODE_VERIFY {
                    return Err("a VERIFY frame failed");
                }
                if f.mode == tx::MODE_PROOF {
                    return Err("a proof frame's claim does not hold");
                }
                if let Some((checkpoint, from)) = batch {
                    // Undo the whole batch and skip the rest of it.
                    self.state.revert(checkpoint);
                    for r in &mut self.context().receipts[from..] {
                        r.logs.clear();
                    }
                    while tx.frames[i].flags & ATOMIC_BATCH != 0 {
                        i += 1;
                        self.context().receipts.push(FrameReceipt { status: 2, gas_used: 0, logs: Vec::new() });
                    }
                }
            }
            if tx.frames[i].flags & ATOMIC_BATCH == 0 {
                batch = None;
            }
            i += 1;
        }
        Ok(())
    }

    /// Runs one frame, and returns whether it succeeded and the gas it used.
    fn run_frame(&mut self, tx: &Tx, i: usize) -> Result<(bool, u64), &'static str> {
        let f = &tx.frames[i];
        let target = tx.target(i);
        if f.mode == tx::MODE_PROOF {
            return Ok((self.run_proof(f, target), f.gas));
        }
        if f.mode == tx::MODE_SENDER && !self.context().approved {
            return Err("a SENDER frame ran before the sender approved execution");
        }
        let caller = if f.mode == tx::MODE_SENDER { tx.sender } else { ENTRY_POINT };
        self.origin = caller;
        let checkpoint = self.state.checkpoint();
        let approvals = self.approvals();
        let mut vm = Machine { stack: Vec::new(), memory: Vec::new(), gas: f.gas, returned: Vec::new() };
        let access = if self.state.touch(&target) { 2600 } else { 100 };
        let halted = (false, f.gas);
        if vm.charge(access).is_err() {
            self.restore(checkpoint, approvals);
            return Ok(halted);
        }
        if !f.value.is_zero() {
            if self.state.balance(&caller) < f.value {
                self.restore(checkpoint, approvals);
                return Ok((false, f.gas - vm.gas));
            }
            if self.state.is_empty(&target) && vm.charge(25000).is_err() {
                self.restore(checkpoint, approvals);
                return Ok(halted);
            }
        }
        let code = self.state.code(&target);
        let plain = code.is_empty() && !precompiles::exists(&target) && !is_protocol_verifier(&target);
        if plain || is_keyed(&code) {
            if !f.value.is_zero() {
                self.state.debit(&caller, f.value);
                self.state.credit(&target, f.value);
            }
            return Ok(match self.default_code(f, &target, &mut vm) {
                Ok(true) => (true, f.gas - vm.gas),
                Ok(false) => {
                    self.restore(checkpoint, approvals);
                    (false, f.gas - vm.gas)
                }
                Err(_) => {
                    self.restore(checkpoint, approvals);
                    halted
                }
            });
        }
        if let Some(d) = super::delegate(&code) {
            let access = if self.state.touch(&d) { 2600 } else { 100 };
            if vm.charge(access).is_err() {
                self.restore(checkpoint, approvals);
                return Ok(halted);
            }
        }
        let done = self.call(Message {
            caller,
            address: target,
            code_address: target,
            value: f.value,
            transfers: true,
            input: f.data.clone(),
            gas: vm.gas,
            is_static: f.mode == tx::MODE_VERIFY,
            depth: 0,
        });
        let ok = matches!(done.exit, Exit::Success(_));
        if !ok {
            self.restore(checkpoint, approvals);
        }
        Ok((ok, f.gas - done.gas_left))
    }

    fn run_proof(&mut self, f: &tx::Frame, target: Address) -> bool {
        let sig_hash = self.context().sig_hash;
        let claim = match tx::resolve_claim(&f.data, &sig_hash) {
            Some(c) => c,
            None => return false,
        };
        let mut input = claim.clone();
        input.extend_from_slice(&f.data[claim.len()..]);
        // A verifier is always cold, except for the protocol's own.
        let ok = if is_protocol_verifier(&target) {
            f.gas >= 100 + LEANSPHINCS_GAS && verify_claim(&input)
        } else {
            let code = self.state.code(&target);
            if f.gas < 2600 || code.is_empty() || super::delegate(&code).is_some() || precompiles::exists(&target) {
                return false;
            }
            let checkpoint = self.state.checkpoint();
            self.pure = true;
            let done = self.call(Message {
                caller: ENTRY_POINT,
                address: target,
                code_address: target,
                value: U256::ZERO,
                transfers: false,
                input,
                gas: f.gas - 2600,
                is_static: true,
                depth: 0,
            });
            self.pure = false;
            self.state.revert(checkpoint);
            matches!(done.exit, Exit::Success(_))
        };
        if ok {
            self.context().claims.push((target, claim));
        }
        ok
    }

    /// The verifier and the key that an account has moved to.
    fn stored_key(&mut self, a: &Address, vm: &mut Machine) -> Result<Option<(Address, Vec<u8>)>, &'static str> {
        let mut data = Vec::new();
        for i in 0..3u64 {
            if i == 2 && data[20] <= 43 {
                break;
            }
            let slot = KEY_SLOT.wadd(U256::from_u64(i));
            let cold = self.state.touch_slot(a, &slot);
            vm.charge(if cold { 2100 } else { 100 })?;
            data.extend_from_slice(&self.state.sload(a, &slot).to_be());
        }
        let k = data[20] as usize;
        if !(32..=64).contains(&k) {
            return Ok(None);
        }
        let mut verifier = [0u8; 20];
        verifier.copy_from_slice(&data[..20]);
        Ok(Some((verifier, data[21..21 + k].to_vec())))
    }

    /// Whether the key that controls an account has signed this transaction:
    /// the one in its storage or, until there is one, the one that its address
    /// is the hash of.
    fn signed_by(&mut self, a: &Address, vm: &mut Machine) -> Result<bool, &'static str> {
        if is_keyed(&self.state.code(a)) {
            return Ok(match self.stored_key(a, vm)? {
                Some((verifier, key)) => self.proves(&verifier, &key),
                None => false,
            });
        }
        let c = self.context();
        Ok(c.claims.iter().any(|(v, claim)| *v == LEANSPHINCS_VERIFIER && signs_for(claim, a, &c.sig_hash)))
    }

    /// Whether a proof frame proves that `key` signed this transaction.
    fn proves(&mut self, verifier: &Address, key: &[u8]) -> bool {
        let c = self.context();
        let sig_hash = c.sig_hash;
        c.claims.iter().any(|(v, claim)| v == verifier && signs(claim, key, &sig_hash))
    }

    /// The default code of accounts that have none. Returns false to revert.
    fn default_code(&mut self, f: &tx::Frame, target: &Address, vm: &mut Machine) -> Result<bool, &'static str> {
        let sender = self.context().sender;
        if f.mode == tx::MODE_VERIFY {
            if f.flags & APPROVE_MASK == 0 || !f.data.is_empty() {
                return Ok(false);
            }
            return if self.signed_by(target, vm)? { self.approve(target, f.flags & APPROVE_MASK) } else { Ok(false) };
        }
        if f.mode != tx::MODE_SENDER || *target != sender || f.data.is_empty() {
            return Ok(true);
        }
        match f.data[0] {
            SET_KEY => self.set_key(&sender, &f.data, vm),
            DEPLOY => self.deploy(&sender, f, vm),
            // Set-delegate (0) and vouch (2) need EIP-7851 and EIP-8565.
            0 | 2 => Ok(false),
            _ => Ok(true),
        }
    }

    /// Hands the sender's account to a new key, which has to sign too.
    fn set_key(&mut self, sender: &Address, data: &[u8], vm: &mut Machine) -> Result<bool, &'static str> {
        if data.len() < 53 || data.len() > 85 {
            return Ok(false);
        }
        let mut next = [0u8; 20];
        next.copy_from_slice(&data[1..21]);
        if next != LEANSPHINCS_VERIFIER || !self.signed_by(sender, vm)? || !self.proves(&next, &data[21..]) {
            return Ok(false);
        }
        if !is_keyed(&self.state.code(sender)) {
            vm.charge(9000)?;
            let mut code = vec![0xef, 1, 1];
            code.extend_from_slice(&DEFAULT_ACCOUNT);
            self.state.set_code(sender, code);
        }
        let mut packed = data[1..21].to_vec();
        packed.push((data.len() - 21) as u8);
        packed.extend_from_slice(&data[21..]);
        for (i, word) in packed.chunks(32).enumerate() {
            let mut w = [0u8; 32];
            w[..word.len()].copy_from_slice(word);
            self.sstore(sender, KEY_SLOT.wadd(U256::from_u64(i as u64)), U256::from_be(&w), vm)?;
        }
        Ok(true)
    }

    /// Deploys a contract from the sender's account, for what a creating
    /// transaction costs on Ethereum.
    fn deploy(&mut self, sender: &Address, f: &tx::Frame, vm: &mut Machine) -> Result<bool, &'static str> {
        let init = f.data[1..].to_vec();
        if init.len() > 2 * MAX_CODE {
            return Err("max initcode size exceeded");
        }
        vm.charge(32000 + 2 * (init.len() as u64).div_ceil(32))?;
        // Approving the payment has used this nonce up, so nothing else can
        // get this address, except a second deployment here, which then fails.
        let address = create_address(sender, self.context().nonce);
        let done = self.create(*sender, address, f.value, init, vm.gas, 0);
        vm.gas = done.gas_left;
        match done.exit {
            Exit::Success(_) => {
                self.context().created = Some(address);
                Ok(true)
            }
            Exit::Revert(_) => Ok(false),
            Exit::Halt(why) => Err(why),
        }
    }

    /// The APPROVE instruction. Returns false to revert.
    pub(super) fn approve(&mut self, address: &Address, scope: u8) -> Result<bool, &'static str> {
        let c = self.context();
        let target = c.target();
        let allowed = c.frames[c.current].flags & APPROVE_MASK;
        if *address != target || scope == 0 || scope & !allowed != 0 {
            return Ok(false);
        }
        let (sender, max_cost) = (c.sender, c.max_cost);
        let (mut approved, mut payer) = (c.approved, c.payer);
        if scope & APPROVE_EXECUTION != 0 {
            if approved || target != sender {
                return Ok(false);
            }
            approved = true;
        }
        if scope & APPROVE_PAYMENT != 0 {
            if payer.is_some() || !approved || self.state.balance(&target) < max_cost {
                return Ok(false);
            }
            let nonce = self.state.nonce(&sender);
            if nonce == u64::MAX {
                return Err("nonce has max value");
            }
            self.state.set_nonce(&sender, nonce + 1);
            self.state.debit(&target, max_cost);
            payer = Some(target);
        }
        let c = self.context();
        c.approved = approved;
        c.payer = payer;
        Ok(true)
    }
}
