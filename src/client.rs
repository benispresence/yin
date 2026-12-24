//! The command line's side of JSON-RPC.

use crate::json::{self, data, object, quantity, text, Json};
use crate::keys::Signer;
use crate::state::Address;
use crate::tx::Frame;
use crate::u256::U256;
use crate::{keys, wallet};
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

/// Fills in the chain ID, the nonce and the fees, signs and sends.
fn send(client: &Client, sender: Address, frames: Vec<Frame>, keys: &mut [&mut Signer]) -> Result<Json, String> {
    let chain_id = client.number("eth_chainId", vec![])?.sat_u64();
    let nonce = client.number("eth_getTransactionCount", vec![data(&sender), text("pending")])?.sat_u64();
    let tip = client.number("eth_maxPriorityFeePerGas", vec![])?;
    // Room for the base fee to double. What is left over comes back.
    let price = client.number("eth_gasPrice", vec![])?.wmul(U256::from_u64(2));
    let tx = keys::sign_tx(&mut wallet::build(chain_id, sender, nonce, tip, price, frames), keys)?;
    client.call("eth_sendRawTransaction", vec![data(&tx.raw)])
}

/// Hands an account to a new key. The old key then stops working, for good.
pub fn rotate(client: &Client, old: &mut Signer, new: &mut Signer) -> Result<Json, String> {
    let frames = wallet::rotation(&old.public(), &new.public());
    send(client, old.account(), frames, &mut [old, new])
}

/// Makes a call or, without a recipient, deploys a contract.
pub fn send_from(
    client: &Client,
    signer: &mut Signer,
    sender: Address,
    to: Option<Address>,
    value: U256,
    input: Vec<u8>,
    gas: Option<u64>,
) -> Result<Json, String> {
    let gas = match gas {
        Some(g) => g,
        None => {
            let mut call = vec![
                ("from", data(&sender)),
                ("value", Json::String(value.to_hex())),
                ("data", data(&input)),
            ];
            if let Some(a) = &to {
                call.push(("to", data(a)));
            }
            client.number("eth_estimateGas", vec![object(call)])?.sat_u64() + wallet::EXTRA_GAS
        }
    };
    let frames = wallet::call(&signer.public(), to, value, input, gas);
    send(client, sender, frames, &mut [signer])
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
