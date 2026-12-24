//! The instruction loop.

use super::{delegate, precompiles, Evm, Exit, Message, Outcome, MAX_CODE, MAX_DEPTH};
use crate::crypto::keccak::{keccak256, keccak256_parts};
use crate::rlp;
use crate::state::{Address, Log};
use crate::trie::H256;
use crate::u256::U256;
use std::sync::Arc;

type Step<T> = Result<T, &'static str>;

const OUT_OF_GAS: &str = "out of gas";
const UNDERFLOW: &str = "stack underflow";
const OVERFLOW: &str = "stack limit reached 1024";
const STATIC: &str = "write protection";
const NOT_A_FRAME: &str = "no frame transaction context";
const BAD_PARAM: &str = "invalid tx parameter";

pub struct Machine {
    pub stack: Vec<U256>,
    pub memory: Vec<u8>,
    pub gas: u64,
    pub returned: Vec<u8>,
}

impl Machine {
    pub fn charge(&mut self, cost: u64) -> Step<()> {
        if self.gas < cost {
            return Err(OUT_OF_GAS);
        }
        self.gas -= cost;
        Ok(())
    }

    pub fn pop(&mut self) -> Step<U256> {
        self.stack.pop().ok_or(UNDERFLOW)
    }

    pub fn push(&mut self, v: U256) -> Step<()> {
        if self.stack.len() >= 1024 {
            return Err(OVERFLOW);
        }
        self.stack.push(v);
        Ok(())
    }

    /// Charges for and makes room for a range of memory. A length of zero
    /// needs none, wherever it starts.
    pub fn grow(&mut self, offset: U256, len: U256) -> Step<(usize, usize)> {
        if len.is_zero() {
            return Ok((0, 0));
        }
        let (offset, len) = match (offset.to_u64(), len.to_u64()) {
            (Some(o), Some(l)) if o < 1 << 32 && l < 1 << 32 => (o, l),
            _ => return Err(OUT_OF_GAS),
        };
        let words = (offset + len).div_ceil(32);
        let now = self.memory.len() as u64 / 32;
        if words > now {
            let price = |w: u64| 3 * w + w * w / 512;
            self.charge(price(words) - price(now))?;
            self.memory.resize(words as usize * 32, 0);
        }
        Ok((offset as usize, len as usize))
    }

    /// Copies from `source`, which reads as zeros past its end.
    fn copy(&mut self, to: usize, len: usize, source: &[u8], from: U256) {
        let from = from.sat_u64().min(source.len() as u64) as usize;
        let n = len.min(source.len() - from);
        self.memory[to..to + n].copy_from_slice(&source[from..from + n]);
        for b in &mut self.memory[to + n..to + len] {
            *b = 0;
        }
    }

    fn read(&self, at: usize, len: usize) -> Vec<u8> {
        self.memory[at..at + len].to_vec()
    }
}

/// A word of `data`, which reads as zeros past its end.
fn word_at(data: &[u8], at: U256) -> U256 {
    let mut out = [0u8; 32];
    if let Some(at) = at.to_u64() {
        if (at as usize) < data.len() {
            let rest = &data[at as usize..];
            let n = rest.len().min(32);
            out[..n].copy_from_slice(&rest[..n]);
        }
    }
    U256::from_be(&out)
}

fn valid_jumps(code: &[u8]) -> Vec<u64> {
    let mut out = vec![0u64; code.len() / 64 + 1];
    let mut i = 0;
    while i < code.len() {
        let op = code[i];
        if op == 0x5b {
            out[i / 64] |= 1 << (i % 64);
        }
        i += if (0x60..=0x7f).contains(&op) { op as usize - 0x5e } else { 1 };
    }
    out
}

/// The gas of an instruction whose price is fixed.
fn fixed_cost(op: u8) -> u64 {
    match op {
        0x01 | 0x03 | 0x10..=0x1d | 0x35 | 0x37 | 0x39 | 0x3e | 0x51..=0x53 | 0x5e | 0x60..=0x9f => 3,
        0x02 | 0x04..=0x07 | 0x0b | 0x1e | 0x47 => 5,
        0x08 | 0x09 | 0x56 => 8,
        0x0a | 0x57 => 10,
        0x20 => 30,
        0x30 | 0x32..=0x34 | 0x36 | 0x38 | 0x3a | 0x3d | 0x41..=0x46 | 0x48 | 0x4a | 0x50 | 0x58..=0x5a | 0x5f => 2,
        0x40 => 20,
        0x49 => 3,
        0x5b => 1,
        0x5c | 0x5d => 100,
        0xb0 | 0xb3 => 2,
        0xb1 | 0xb2 | 0xb4 => 3,
        _ => 0,
    }
}

/// Instructions that read anything but their own input (EIP-8141).
fn impure(op: u8) -> bool {
    matches!(op, 0x30..=0x33 | 0x3a..=0x3c | 0x3f..=0x4b | 0x54 | 0x5c | 0xaa | 0xb0..=0xb4 | 0xf1 | 0xf2 | 0xf4)
}

pub fn create_address(caller: &Address, nonce: u64) -> Address {
    let mut p = Vec::new();
    rlp::put_bytes(&mut p, caller);
    rlp::put_u64(&mut p, nonce);
    last20(keccak256(&rlp::list(&p)))
}

fn last20(h: H256) -> Address {
    let mut out = [0u8; 20];
    out.copy_from_slice(&h[12..]);
    out
}

impl<'a> Evm<'a> {
    pub(super) fn interpret(&mut self, m: Message, code: Arc<Vec<u8>>, hash: Option<H256>) -> Outcome {
        let jumps = match hash {
            None => Arc::new(valid_jumps(&code)),
            Some(h) => match self.jumps.get(&h) {
                Some(j) => j.clone(),
                None => {
                    let j = Arc::new(valid_jumps(&code));
                    self.jumps.insert(h, j.clone());
                    j
                }
            },
        };
        let mut vm =
            Machine { stack: Vec::with_capacity(32), memory: Vec::new(), gas: m.gas, returned: Vec::new() };
        match self.run(&m, &code, &jumps, &mut vm) {
            Ok(exit) => Outcome { exit, gas_left: vm.gas },
            Err(why) => Outcome { exit: Exit::Halt(why), gas_left: 0 },
        }
    }

    fn access(&mut self, a: &Address) -> u64 {
        if self.state.touch(a) { 2600 } else { 100 }
    }

    fn run(&mut self, m: &Message, code: &[u8], jumps: &[u64], vm: &mut Machine) -> Step<Exit> {
        let mut pc = 0usize;
        loop {
            let op = if pc < code.len() { code[pc] } else { 0 };
            pc += 1;
            if self.pure && impure(op) {
                return Err("instruction not allowed in a proof frame");
            }
            vm.charge(fixed_cost(op))?;
            match op {
                0x00 => return Ok(Exit::Success(Vec::new())),
                0x01..=0x07 | 0x0b | 0x10..=0x14 | 0x16..=0x18 | 0x1a..=0x1d => {
                    let a = vm.pop()?;
                    let b = vm.pop()?;
                    let flag = |v: bool| U256::from_u64(v as u64);
                    let v = match op {
                        0x01 => a.wadd(b),
                        0x02 => a.wmul(b),
                        0x03 => a.wsub(b),
                        0x04 => a.div(b),
                        0x05 => a.sdiv(b),
                        0x06 => a.rem(b),
                        0x07 => a.smod(b),
                        0x0b => b.sign_extend(a),
                        0x10 => flag(a < b),
                        0x11 => flag(a > b),
                        0x12 => flag(a.slt(b)),
                        0x13 => flag(b.slt(a)),
                        0x14 => flag(a == b),
                        0x16 => a.and(b),
                        0x17 => a.or(b),
                        0x18 => a.xor(b),
                        0x1a => match a.to_u64() {
                            Some(i) if i < 32 => U256::from_u64(b.to_be()[i as usize] as u64),
                            _ => U256::ZERO,
                        },
                        0x1b => b.shl(a.sat_u64()),
                        0x1c => b.shr(a.sat_u64()),
                        _ => b.sar(a.sat_u64()),
                    };
                    vm.push(v)?;
                }
                0x08 | 0x09 => {
                    let a = vm.pop()?;
                    let b = vm.pop()?;
                    let n = vm.pop()?;
                    vm.push(if op == 0x08 { a.add_mod(b, n) } else { a.mul_mod(b, n) })?;
                }
                0x0a => {
                    let a = vm.pop()?;
                    let e = vm.pop()?;
                    vm.charge(50 * (e.bits() as u64).div_ceil(8))?;
                    vm.push(a.wpow(e))?;
                }
                0x15 => {
                    let a = vm.pop()?;
                    vm.push(U256::from_u64(a.is_zero() as u64))?;
                }
                0x19 => {
                    let a = vm.pop()?;
                    vm.push(a.not())?;
                }
                0x1e => {
                    let a = vm.pop()?;
                    vm.push(U256::from_u64(256 - a.bits() as u64))?;
                }
                0x20 => {
                    let (at, len) = (vm.pop()?, vm.pop()?);
                    let (at, len) = vm.grow(at, len)?;
                    vm.charge(6 * (len as u64).div_ceil(32))?;
                    let h = keccak256(&vm.memory[at..at + len]);
                    vm.push(U256::from_be(&h))?;
                }
                0x30 => vm.push(U256::from_address(&m.address))?,
                0x31 | 0x3b | 0x3f => {
                    let a = vm.pop()?.to_address();
                    vm.charge(self.access(&a))?;
                    let v = match op {
                        0x31 => self.state.balance(&a),
                        0x3b => U256::from_u64(self.state.code(&a).len() as u64),
                        _ if self.state.is_empty(&a) => U256::ZERO,
                        _ => U256::from_be(&self.state.code_hash(&a)),
                    };
                    vm.push(v)?;
                }
                0x32 => vm.push(U256::from_address(&self.origin))?,
                0x33 => vm.push(U256::from_address(&m.caller))?,
                0x34 => vm.push(m.value)?,
                0x35 => {
                    let at = vm.pop()?;
                    vm.push(word_at(&m.input, at))?;
                }
                0x36 => vm.push(U256::from_u64(m.input.len() as u64))?,
                0x37 | 0x39 => {
                    let (to, from, len) = (vm.pop()?, vm.pop()?, vm.pop()?);
                    let (to, len) = vm.grow(to, len)?;
                    vm.charge(3 * (len as u64).div_ceil(32))?;
                    vm.copy(to, len, if op == 0x37 { &m.input } else { code }, from);
                }
                0x38 => vm.push(U256::from_u64(code.len() as u64))?,
                0x3a => vm.push(self.gas_price)?,
                0x3c => {
                    let a = vm.pop()?.to_address();
                    let (to, from, len) = (vm.pop()?, vm.pop()?, vm.pop()?);
                    vm.charge(self.access(&a))?;
                    let (to, len) = vm.grow(to, len)?;
                    vm.charge(3 * (len as u64).div_ceil(32))?;
                    let source = self.state.code(&a);
                    vm.copy(to, len, &source, from);
                }
                0x3d => vm.push(U256::from_u64(vm.returned.len() as u64))?,
                0x3e => {
                    let (to, from, len) = (vm.pop()?, vm.pop()?, vm.pop()?);
                    let end = from.checked_add(len).and_then(|e| e.to_u64());
                    if end.is_none_or(|e| e > vm.returned.len() as u64) {
                        return Err("return data out of bounds");
                    }
                    let (to, len) = vm.grow(to, len)?;
                    vm.charge(3 * (len as u64).div_ceil(32))?;
                    let from = from.sat_u64() as usize;
                    if len > 0 {
                        let Machine { memory, returned, .. } = &mut *vm;
                        memory[to..to + len].copy_from_slice(&returned[from..from + len]);
                    }
                }
                0x40 => {
                    let n = vm.pop()?;
                    let v = match n.to_u64() {
                        Some(n) if n < self.env.number => {
                            let back = (self.env.number - 1 - n) as usize;
                            self.env.hashes.get(back).map_or(U256::ZERO, |h| U256::from_be(h))
                        }
                        _ => U256::ZERO,
                    };
                    vm.push(v)?;
                }
                0x41 => vm.push(U256::from_address(&self.env.coinbase))?,
                0x42 => vm.push(U256::from_u64(self.env.timestamp))?,
                0x43 => vm.push(U256::from_u64(self.env.number))?,
                0x44 => vm.push(U256::from_be(&self.env.randomness))?,
                0x45 => vm.push(U256::from_u64(self.env.gas_limit))?,
                0x46 => vm.push(U256::from_u64(self.env.chain_id))?,
                0x47 => {
                    let v = self.state.balance(&m.address);
                    vm.push(v)?;
                }
                0x48 => vm.push(self.env.base_fee)?,
                0x49 => {
                    let i = vm.pop()?.sat_u64();
                    let v = if i < self.blob_hashes.len() as u64 {
                        U256::from_be(&self.blob_hashes[i as usize])
                    } else {
                        U256::ZERO
                    };
                    vm.push(v)?;
                }
                0x4a => vm.push(self.env.blob_base_fee)?,
                0x50 => {
                    vm.pop()?;
                }
                0x51 => {
                    let at = vm.pop()?;
                    let (at, _) = vm.grow(at, U256::from_u64(32))?;
                    let v = U256::from_be(&vm.memory[at..at + 32]);
                    vm.push(v)?;
                }
                0x52 => {
                    let (at, v) = (vm.pop()?, vm.pop()?);
                    let (at, _) = vm.grow(at, U256::from_u64(32))?;
                    vm.memory[at..at + 32].copy_from_slice(&v.to_be());
                }
                0x53 => {
                    let (at, v) = (vm.pop()?, vm.pop()?);
                    let (at, _) = vm.grow(at, U256::ONE)?;
                    vm.memory[at] = (v.0[0] & 0xff) as u8;
                }
                0x54 => {
                    let key = vm.pop()?;
                    let cold = self.state.touch_slot(&m.address, &key);
                    vm.charge(if cold { 2100 } else { 100 })?;
                    let v = self.state.sload(&m.address, &key);
                    vm.push(v)?;
                }
                0x55 => {
                    if m.is_static {
                        return Err(STATIC);
                    }
                    let (key, v) = (vm.pop()?, vm.pop()?);
                    self.sstore(&m.address, key, v, vm)?;
                }
                0x56 | 0x57 => {
                    let to = vm.pop()?;
                    let taken = op == 0x56 || !vm.pop()?.is_zero();
                    if taken {
                        let to = to.sat_u64();
                        if to >= code.len() as u64 || (jumps[to as usize / 64] >> (to % 64)) & 1 == 0 {
                            return Err("invalid jump destination");
                        }
                        pc = to as usize;
                    }
                }
                0x58 => vm.push(U256::from_u64(pc as u64 - 1))?,
                0x59 => vm.push(U256::from_u64(vm.memory.len() as u64))?,
                0x5a => vm.push(U256::from_u64(vm.gas))?,
                0x5b => {}
                0x5c => {
                    let key = vm.pop()?;
                    vm.push(self.state.tload(&m.address, &key))?;
                }
                0x5d => {
                    if m.is_static {
                        return Err(STATIC);
                    }
                    let (key, v) = (vm.pop()?, vm.pop()?);
                    self.state.tstore(&m.address, &key, v);
                }
                0x5e => {
                    let (to, from, len) = (vm.pop()?, vm.pop()?, vm.pop()?);
                    let far = if to > from { to } else { from };
                    vm.charge(3 * len.sat_u64().div_ceil(32).min(1 << 40))?;
                    let (_, len) = vm.grow(far, len)?;
                    if len > 0 {
                        let (to, from) = (to.sat_u64() as usize, from.sat_u64() as usize);
                        vm.memory.copy_within(from..from + len, to);
                    }
                }
                0x5f => vm.push(U256::ZERO)?,
                0x60..=0x7f => {
                    let n = op as usize - 0x5f;
                    let end = (pc + n).min(code.len());
                    let mut v = [0u8; 32];
                    if pc < end {
                        v[32 - n..32 - n + (end - pc)].copy_from_slice(&code[pc..end]);
                    }
                    pc += n;
                    vm.push(U256::from_be(&v))?;
                }
                0x80..=0x8f => {
                    let n = op as usize - 0x7f;
                    if vm.stack.len() < n {
                        return Err(UNDERFLOW);
                    }
                    let v = vm.stack[vm.stack.len() - n];
                    vm.push(v)?;
                }
                0x90..=0x9f => {
                    let n = op as usize - 0x8f;
                    let top = vm.stack.len();
                    if top < n + 1 {
                        return Err(UNDERFLOW);
                    }
                    vm.stack.swap(top - 1, top - 1 - n);
                }
                0xa0..=0xa4 => {
                    if m.is_static {
                        return Err(STATIC);
                    }
                    let (at, len) = (vm.pop()?, vm.pop()?);
                    let mut topics = Vec::new();
                    for _ in 0..op - 0xa0 {
                        topics.push(vm.pop()?.to_be());
                    }
                    let (at, len) = vm.grow(at, len)?;
                    vm.charge(375 * (topics.len() as u64 + 1) + 8 * len as u64)?;
                    let data = vm.read(at, len);
                    self.state.logs.push(Log { address: m.address, topics, data });
                }
                0xaa => {
                    let (at, len, scope) = (vm.pop()?, vm.pop()?, vm.pop()?);
                    let verify = match &self.frames {
                        None => return Err(NOT_A_FRAME),
                        Some(f) => f.frames[f.current].mode == crate::tx::MODE_VERIFY,
                    };
                    if m.is_static && !verify {
                        return Err(STATIC);
                    }
                    let (at, len) = vm.grow(at, len)?;
                    let scope = u8::try_from(scope.sat_u64()).unwrap_or(0);
                    if !self.approve(&m.address, scope)? {
                        return Ok(Exit::Revert(Vec::new()));
                    }
                    return Ok(Exit::Success(vm.read(at, len)));
                }
                0xb0..=0xb4 => self.introspect(op, vm)?,
                0xf0 | 0xf5 => {
                    if m.is_static {
                        return Err(STATIC);
                    }
                    let (value, at, len) = (vm.pop()?, vm.pop()?, vm.pop()?);
                    let salt = if op == 0xf5 { Some(vm.pop()?) } else { None };
                    if len > U256::from_u64(2 * MAX_CODE as u64) {
                        return Err("max initcode size exceeded");
                    }
                    let (at, len) = vm.grow(at, len)?;
                    let per_word = if salt.is_some() { 8 } else { 2 };
                    vm.charge(32000 + per_word * (len as u64).div_ceil(32))?;
                    let init = vm.read(at, len);
                    vm.returned.clear();
                    let nonce = self.state.nonce(&m.address);
                    if m.depth >= MAX_DEPTH || self.state.balance(&m.address) < value || nonce == u64::MAX {
                        vm.push(U256::ZERO)?;
                        continue;
                    }
                    let gas = vm.gas - vm.gas / 64;
                    vm.gas -= gas;
                    self.state.set_nonce(&m.address, nonce + 1);
                    let address = match salt {
                        None => create_address(&m.address, nonce),
                        Some(salt) => last20(keccak256_parts(&[&[0xff], &m.address, &salt.to_be(), &keccak256(&init)])),
                    };
                    let done = self.create(m.address, address, value, init, gas, m.depth + 1);
                    vm.gas += done.gas_left;
                    match done.exit {
                        Exit::Success(_) => vm.push(U256::from_address(&address))?,
                        Exit::Revert(data) => {
                            vm.returned = data;
                            vm.push(U256::ZERO)?;
                        }
                        Exit::Halt(_) => vm.push(U256::ZERO)?,
                    }
                }
                0xf1 | 0xf2 | 0xf4 | 0xfa => self.call_instruction(op, m, vm)?,
                0xf3 | 0xfd => {
                    let (at, len) = (vm.pop()?, vm.pop()?);
                    let (at, len) = vm.grow(at, len)?;
                    let data = vm.read(at, len);
                    return Ok(if op == 0xf3 { Exit::Success(data) } else { Exit::Revert(data) });
                }
                0xff => {
                    if m.is_static {
                        return Err(STATIC);
                    }
                    let heir = vm.pop()?.to_address();
                    let mut cost = 5000;
                    if self.state.touch(&heir) {
                        cost += 2600;
                    }
                    let balance = self.state.balance(&m.address);
                    if !balance.is_zero() && self.state.is_empty(&heir) {
                        cost += 25000;
                    }
                    vm.charge(cost)?;
                    let created = self.state.was_created(&m.address);
                    if heir != m.address {
                        self.state.set_balance(&m.address, U256::ZERO);
                        self.state.credit(&heir, balance);
                    } else if created {
                        self.state.set_balance(&m.address, U256::ZERO);
                    }
                    if created {
                        self.state.destruct(&m.address);
                    }
                    return Ok(Exit::Success(Vec::new()));
                }
                _ => return Err("invalid opcode"),
            }
        }
    }

    /// Writes a slot at the prices of EIP-2200, EIP-2929 and EIP-3529.
    pub(super) fn sstore(&mut self, a: &Address, key: U256, v: U256, vm: &mut Machine) -> Step<()> {
        if vm.gas <= 2300 {
            return Err("not enough gas for reentrancy sentry");
        }
        let mut cost = if self.state.touch_slot(a, &key) { 2100 } else { 0 };
        let current = self.state.sload(a, &key);
        let original = self.state.original(a, &key);
        cost += if current == v || original != current {
            100
        } else if original.is_zero() {
            20000
        } else {
            2900
        };
        vm.charge(cost)?;
        if current != v {
            let mut refund = 0i64;
            if original == current {
                if !original.is_zero() && v.is_zero() {
                    refund += 4800;
                }
            } else {
                if !original.is_zero() {
                    if current.is_zero() {
                        refund -= 4800;
                    } else if v.is_zero() {
                        refund += 4800;
                    }
                }
                if original == v {
                    refund += if original.is_zero() { 19900 } else { 2800 };
                }
            }
            if refund != 0 {
                self.state.add_refund(refund);
            }
            self.state.sstore(a, &key, v);
        }
        Ok(())
    }

    fn call_instruction(&mut self, op: u8, m: &Message, vm: &mut Machine) -> Step<()> {
        let gas = vm.pop()?;
        let to = vm.pop()?.to_address();
        let value = if op == 0xf1 || op == 0xf2 { vm.pop()? } else { U256::ZERO };
        let (in_at, in_len) = (vm.pop()?, vm.pop()?);
        let (out_at, out_len) = (vm.pop()?, vm.pop()?);
        if op == 0xf1 && m.is_static && !value.is_zero() {
            return Err(STATIC);
        }
        let (in_at, in_len) = vm.grow(in_at, in_len)?;
        let (out_at, out_len) = vm.grow(out_at, out_len)?;
        if self.pure && (!precompiles::exists(&to) || to[19] == 1 && to[18] == 0) {
            return Err("call not allowed in a proof frame");
        }
        let mut cost = self.access(&to);
        if !value.is_zero() {
            cost += 9000;
            if op == 0xf1 && self.state.is_empty(&to) {
                cost += 25000;
            }
        }
        vm.charge(cost)?;
        if let Some(d) = delegate(&self.state.code(&to)) {
            if d != super::DEFAULT_ACCOUNT || self.state.code(&to)[2] == 0 {
                let cost = self.access(&d);
                vm.charge(cost)?;
            } else {
                vm.charge(100)?;
            }
        }
        let most = vm.gas - vm.gas / 64;
        let mut given = gas.sat_u64().min(most);
        vm.gas -= given;
        if !value.is_zero() {
            given += 2300;
        }
        vm.returned.clear();
        if m.depth >= MAX_DEPTH || (!value.is_zero() && self.state.balance(&m.address) < value) {
            vm.gas += given;
            return vm.push(U256::ZERO);
        }
        let input = vm.read(in_at, in_len);
        let depth = m.depth + 1;
        let message = match op {
            0xf1 | 0xfa => Message {
                caller: m.address,
                address: to,
                code_address: to,
                value,
                transfers: true,
                input,
                gas: given,
                is_static: m.is_static || op == 0xfa,
                depth,
            },
            0xf2 => Message {
                caller: m.address,
                address: m.address,
                code_address: to,
                value,
                transfers: false,
                input,
                gas: given,
                is_static: m.is_static,
                depth,
            },
            _ => Message {
                caller: m.caller,
                address: m.address,
                code_address: to,
                value: m.value,
                transfers: false,
                input,
                gas: given,
                is_static: m.is_static,
                depth,
            },
        };
        let done = self.call(message);
        vm.gas += done.gas_left;
        let (ok, data) = match done.exit {
            Exit::Success(d) => (true, d),
            Exit::Revert(d) => (false, d),
            Exit::Halt(_) => (false, Vec::new()),
        };
        let n = out_len.min(data.len());
        if n > 0 {
            vm.memory[out_at..out_at + n].copy_from_slice(&data[..n]);
        }
        vm.returned = data;
        vm.push(U256::from_u64(ok as u64))
    }

    /// TXPARAM, FRAMEDATALOAD, FRAMEDATACOPY, FRAMEPARAM and HASCLAIM.
    fn introspect(&mut self, op: u8, vm: &mut Machine) -> Step<()> {
        let f = self.frames.as_ref().ok_or(NOT_A_FRAME)?;
        let small = U256::from_u64;
        // Only VERIFY, SENDER and DEFAULT frames get here, since a proof
        // frame's context is pure.
        let data_of = |i: U256| match f.frames.get(i.sat_u64().min(u32::MAX as u64) as usize) {
            Some(x) if x.mode != crate::tx::MODE_PROOF => Ok(&x.data),
            _ => Err(BAD_PARAM),
        };
        match op {
            0xb0 => {
                let v = match vm.pop()?.sat_u64() {
                    0 => small(crate::tx::FRAME_TYPE as u64),
                    1 => small(f.nonce),
                    2 => U256::from_address(&f.sender),
                    3 => f.tip,
                    4 => f.max_fee,
                    7 | 0x0b => U256::ZERO,
                    9 => small(f.frames.len() as u64),
                    0x0a => small(f.current as u64),
                    _ => return Err(BAD_PARAM),
                };
                vm.push(v)
            }
            0xb1 => {
                let (at, i) = (vm.pop()?, vm.pop()?);
                vm.push(word_at(data_of(i)?, at))
            }
            0xb2 => {
                let (to, from, len, i) = (vm.pop()?, vm.pop()?, vm.pop()?, vm.pop()?);
                let (to, len) = vm.grow(to, len)?;
                vm.charge(3 * (len as u64).div_ceil(32))?;
                vm.copy(to, len, data_of(i)?, from);
                Ok(())
            }
            0xb3 => {
                let (i, param) = (vm.pop()?.sat_u64(), vm.pop()?.sat_u64());
                if i >= f.frames.len() as u64 {
                    return Err(BAD_PARAM);
                }
                let i = i as usize;
                let x = &f.frames[i];
                if matches!(param, 5 | 0x0a | 0x0b) && i >= f.current {
                    return Err(BAD_PARAM);
                }
                let v = match param {
                    0 => U256::from_address(&x.target.unwrap_or(f.sender)),
                    1 => small(x.gas),
                    2 => small(x.mode as u64),
                    3 => small(x.flags as u64),
                    4 => small(x.data.len() as u64),
                    5 => small(f.receipts[i].status as u64),
                    6 => small((x.flags & crate::tx::APPROVE_MASK) as u64),
                    7 => small(((x.flags >> 2) & 1) as u64),
                    8 => x.value,
                    9 | 0x0b => U256::ZERO,
                    0x0a => small(f.receipts[i].gas_used),
                    _ => return Err(BAD_PARAM),
                };
                vm.push(v)
            }
            _ => {
                let (verifier, at, len) = (vm.pop()?, vm.pop()?, vm.pop()?);
                let size = len.sat_u64();
                if !(66..=130).contains(&size) {
                    return vm.push(U256::ZERO);
                }
                vm.charge(3 * size.div_ceil(32))?;
                let (at, len) = vm.grow(at, len)?;
                let slice = &vm.memory[at..at + len];
                let mut found = false;
                if crate::tx::claim_length(slice) == Some(len) && verifier == U256::from_address(&verifier.to_address()) {
                    let claim = crate::tx::resolve_claim(slice, &f.sig_hash).unwrap_or_default();
                    let who = verifier.to_address();
                    found = f.claims.iter().any(|(v, c)| *v == who && *c == claim);
                }
                vm.push(small(found as u64))
            }
        }
    }
}
