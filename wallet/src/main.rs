//! The wallet as a program: each line of input is an event, and each line of
//! output has its effects. The tests use it, and Rattle proves it.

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

use std::io::{BufRead, Write};

fn main() {
    let mut wallet = None;
    for line in std::io::stdin().lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => return,
        };
        let out = app::handle(&mut wallet, line.as_bytes());
        if writeln!(std::io::stdout(), "{}", out).is_err() {
            return;
        }
    }
}
