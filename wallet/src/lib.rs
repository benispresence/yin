//! The wallet as WebAssembly. This file is all that touches memory by hand: it
//! takes an event as JSON text and gives back effects as JSON text. The page
//! around it (web/app.js) only draws what it says and does what it asks for.

// Much of the node's code that is shared here has no use in a wallet.
#![allow(dead_code)]

#[path = "../../src/account.rs"]
mod account;
#[path = "../../src/cid.rs"]
mod cid;
#[path = "../../src/crypto/mod.rs"]
mod crypto;
#[path = "../../src/goods.rs"]
mod goods;
#[path = "../../src/hex.rs"]
mod hex;
#[path = "../../src/html.rs"]
mod html;
#[path = "../../src/json.rs"]
mod json;
#[path = "../../src/look.rs"]
mod look;
#[path = "../../src/meme.rs"]
mod meme;
#[path = "../../src/phrase.rs"]
mod phrase;
#[path = "../../src/rlp.rs"]
mod rlp;
#[path = "../../src/trade.rs"]
mod trade;
#[path = "../../src/tx.rs"]
mod tx;
#[path = "../../src/u256.rs"]
mod u256;
#[path = "../../src/wallet.rs"]
mod wallet;
#[path = "../../src/wide.rs"]
mod wide;
#[path = "../../src/wiki.rs"]
mod wiki;

mod app;
mod memes;
mod nfts;
mod provider;
mod screens;
mod store;

use std::sync::Mutex;

static WALLET: Mutex<Option<app::App>> = Mutex::new(None);
static ANSWER: Mutex<String> = Mutex::new(String::new());

/// Room for an event of `len` bytes. `handle` takes it back.
#[unsafe(no_mangle)]
pub extern "C" fn room(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8
}

/// Handles the event in the memory that `room` gave. Returns the length of the
/// effects, which are at `effects`.
///
/// # Safety
/// `event` must come from `room(len)`, and is used up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn handle(event: *mut u8, len: usize) -> usize {
    // SAFETY: this is the boxed slice that `room` made, which nobody else has.
    let event = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(event, len)) };
    let out = app::handle(&mut WALLET.lock().unwrap(), &event);
    let mut answer = ANSWER.lock().unwrap();
    *answer = out;
    answer.len()
}

#[unsafe(no_mangle)]
pub extern "C" fn effects() -> *const u8 {
    ANSWER.lock().unwrap().as_ptr()
}
