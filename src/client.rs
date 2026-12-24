//! The command line's side of JSON-RPC, and how it makes post-quantum
//! transactions.

use crate::crypto::secp256k1;
use crate::evm::{LEANSPHINCS_VERIFIER, SECP256K1_VERIFIER};
use crate::json::{self, data, object, quantity, text, Json};
use crate::keys::Signer;
use crate::state::Address;
use crate::tx::{Frame, Tx, APPROVE_EXECUTION, APPROVE_PAYMENT, FRAME_TYPE, MODE_PROOF, MODE_SENDER, MODE_VERIFY};
use crate::u256::U256;
use std::io::{Read, Write};
use std::net::TcpStream;

pub struct Client {
    host: String,
}

impl Client {
    pub fn new(url: &str) -> Result<Client, String> {
        let rest = url.strip_prefix("http://").ok_or("the RPC address must start with http://")?;
        let host = rest.trim_end_matches('/');
        Ok(Client { host: if host.contains(':') { String::from(host) } else { format!("{}:80", host) } })
    }

    pub fn call(&self, method: &str, params: Vec<Json>) -> Result<Json, String> {
        let body = object(vec![
            ("jsonrpc", text("2.0")),
            ("id", json::number(1)),
            ("method", text(method)),
            ("params", Json::Array(params)),
        ])
        .show();
        let request = format!(
            "POST / HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            self.host,
            body.len(),
            body
        );
        let fail = |e: std::io::Error| format!("can't reach the node at {}: {}", self.host, e);
        let mut stream = TcpStream::connect(self.host.as_str()).map_err(fail)?;
        stream.write_all(request.as_bytes()).map_err(fail)?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).map_err(fail)?;
        let answer = String::from_utf8(answer).map_err(|_| "the node's answer is not text")?;
        let start = answer.find("\r\n\r\n").ok_or("the node's answer is not HTTP")? + 4;
        let answer = json::parse(&answer[start..]).ok_or("the node's answer is not JSON")?;
        if let Some(e) = answer.get("error") {
            return Err(String::from(e.get("message").and_then(|m| m.str()).unwrap_or("unknown error")));
        }
        answer.get("result").cloned().ok_or(String::from("the node's answer has no result"))
    }

    fn number(&self, method: &str, params: Vec<Json>) -> Result<U256, String> {
        self.call(method, params)?.u256().ok_or(format!("{} did not return a number", method))
    }
}

fn frame(mode: u8, flags: u8, target: Option<Address>, gas: u64, value: U256, data: Vec<u8>) -> Frame {
    Frame { mode, flags, target, gas, state_gas: 0, value, data }
}

/// A proof frame for a signature of this transaction: the zero message stands
/// for the signature hash, and the zero proof makes room for the signature.
fn proof(verifier: Address, gas: u64, key: &[u8], message: usize, signature: usize) -> Frame {
    let mut d = vec![key.len() as u8, message as u8];
    d.extend_from_slice(key);
    d.resize(d.len() + message + signature, 0);
    frame(MODE_PROOF, 0, Some(verifier), gas, U256::ZERO, d)
}

fn lean_proof(signer: &Signer) -> Frame {
    proof(LEANSPHINCS_VERIFIER, 23600, &signer.public(), 40, crate::crypto::leansphincs::SIGNATURE_SIZE)
}

/// Fills in the chain ID, the nonce and the fees.
fn complete(client: &Client, sender: Address, frames: Vec<Frame>) -> Result<Tx, String> {
    let chain_id = client.number("eth_chainId", vec![])?.sat_u64();
    let nonce = client.number("eth_getTransactionCount", vec![data(&sender), text("latest")])?.sat_u64();
    let tip = client.number("eth_maxPriorityFeePerGas", vec![])?;
    let price = client.number("eth_gasPrice", vec![])?;
    let mut tx = Tx { kind: FRAME_TYPE, chain_id: Some(chain_id), nonce, sender, frames, tip, ..Tx::default() };
    // Room for the base fee to double. What is left over comes back.
    tx.fee = price.wmul(U256::from_u64(2)).wmul(U256::from_u64(tx.frame_gas().2));
    Ok(tx)
}

fn send(client: &Client, tx: &Tx) -> Result<Json, String> {
    let raw = tx.encode_frame_tx();
    Tx::decode(&raw)?;
    client.call("eth_sendRawTransaction", vec![data(&raw)])
}

/// Hands an ordinary account to a post-quantum key. Its ECDSA key then stops
/// working, for good.
pub fn migrate(client: &Client, secret: &[u8; 32], signer: &mut Signer) -> Result<Json, String> {
    let public = secp256k1::public_key(secret).ok_or("the ECDSA key is not valid")?;
    let sender = secp256k1::address_of(&public);
    let mut old = vec![0u8; 12];
    old.extend_from_slice(&sender);
    let mut set_key = vec![1u8];
    set_key.extend_from_slice(&LEANSPHINCS_VERIFIER);
    set_key.extend_from_slice(&signer.public());
    let frames = vec![
        proof(SECP256K1_VERIFIER, 3100, &old, 32, 65),
        lean_proof(signer),
        frame(MODE_VERIFY, APPROVE_PAYMENT | APPROVE_EXECUTION, None, 1000, U256::ZERO, Vec::new()),
        frame(MODE_SENDER, 0, None, 60000, U256::ZERO, set_key),
    ];
    let mut tx = complete(client, sender, frames)?;
    let hash = tx.frame_sig_hash();
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&hash[..32]);
    let (odd, r, s) = secp256k1::sign(secret, &digest).ok_or("signing failed")?;
    let d = &mut tx.frames[0].data;
    d[66] = odd as u8;
    d[67..99].copy_from_slice(&r.to_be());
    d[99..131].copy_from_slice(&s.to_be());
    tx.frames[1].data[82..].copy_from_slice(&signer.sign(&hash)?);
    send(client, &tx)
}

/// Makes a call from an account that a post-quantum key controls.
pub fn send_from(
    client: &Client,
    signer: &mut Signer,
    sender: Address,
    to: Address,
    value: U256,
    input: Vec<u8>,
    gas: Option<u64>,
) -> Result<Json, String> {
    let gas = match gas {
        Some(g) => g,
        None => {
            let call = object(vec![
                ("from", data(&sender)),
                ("to", data(&to)),
                ("value", Json::String(value.to_hex())),
                ("data", data(&input)),
            ]);
            // The estimate includes what a transaction costs before it runs.
            // That is more than a frame's access to its target and the
            // creation of an account.
            client.number("eth_estimateGas", vec![call])?.sat_u64() + 30000
        }
    };
    let frames = vec![
        lean_proof(signer),
        frame(MODE_VERIFY, APPROVE_PAYMENT | APPROVE_EXECUTION, None, 6000, U256::ZERO, Vec::new()),
        frame(MODE_SENDER, 0, Some(to), gas, value, input),
    ];
    let mut tx = complete(client, sender, frames)?;
    let hash = tx.frame_sig_hash();
    tx.frames[0].data[82..].copy_from_slice(&signer.sign(&hash)?);
    send(client, &tx)
}

/// Waits for a receipt, for up to `seconds`.
pub fn wait(client: &Client, hash: &Json, seconds: u64) -> Result<Json, String> {
    for _ in 0..seconds * 2 {
        let r = client.call("eth_getTransactionReceipt", vec![hash.clone()])?;
        if !r.is_null() {
            return Ok(r);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Err(format!("no receipt after {} s", quantity(seconds).u64().unwrap_or(seconds)))
}
