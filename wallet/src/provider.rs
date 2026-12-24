//! What a website may ask of the wallet, as EIP-1193 has it. Reading the chain
//! needs no permission. An account shows itself, and signs, only if its owner
//! says so.

use crate::app::App;
use crate::hex;
use crate::json::{data, object, quantity, text, Json};

/// Questions that go to the node as they are.
const READS: [&str; 32] = [
    "eth_blockNumber",
    "eth_call",
    "eth_createAccessList",
    "eth_estimateGas",
    "eth_feeHistory",
    "eth_gasPrice",
    "eth_getBalance",
    "eth_getBlockByHash",
    "eth_getBlockByNumber",
    "eth_getBlockReceipts",
    "eth_getBlockTransactionCountByHash",
    "eth_getBlockTransactionCountByNumber",
    "eth_getCode",
    "eth_getFilterChanges",
    "eth_getFilterLogs",
    "eth_getLogs",
    "eth_getProof",
    "eth_getStorageAt",
    "eth_getTransactionByHash",
    "eth_getTransactionCount",
    "eth_getTransactionReceipt",
    "eth_maxPriorityFeePerGas",
    "eth_newBlockFilter",
    "eth_newFilter",
    "eth_sendRawTransaction",
    "eth_syncing",
    "eth_uninstallFilter",
    "web3_clientVersion",
    "web3_sha3",
    "yin_accountKey",
    "yin_consensus",
    "yin_getTransactions",
];

/// The name of a website: its scheme, host and port. Only http and https have
/// one that can be trusted.
fn is_site(origin: &str) -> bool {
    (origin.starts_with("https://") || origin.starts_with("http://"))
        && origin.len() <= 300
        && origin.bytes().all(|b| b.is_ascii_graphic())
}

pub fn permissions(origin: &str, account: &[u8; 20]) -> Json {
    let caveat = object(vec![("type", text("restrictReturnedAccounts")), ("value", Json::Array(vec![data(account)]))]);
    Json::Array(vec![object(vec![
        ("invoker", text(origin)),
        ("parentCapability", text("eth_accounts")),
        ("caveats", Json::Array(vec![caveat])),
    ])])
}

pub fn request(app: &mut App, event: &Json) {
    let get = |n: &str| String::from(event.get(n).and_then(|v| v.str()).unwrap_or(""));
    let (id, origin, method) = (get("id"), get("origin"), get("method"));
    let params = event.get("params").and_then(|p| p.array()).unwrap_or(&[]).to_vec();
    if let Some(s) = event.get("store") {
        app.store = crate::store::Store::read(s);
    }
    if !is_site(&origin) {
        return app.answer(&id, Err((4100, String::from("only websites can use the wallet"))));
    }
    let known = app.store.site(&origin).map(|s| s.account);
    let chain = app.store.net().chain;
    let result = match method.as_str() {
        "eth_chainId" => Ok(quantity(chain)),
        "net_version" => Ok(text(&format!("{}", chain))),
        "eth_accounts" => Ok(Json::Array(known.iter().map(|a| data(a)).collect())),
        "eth_coinbase" => Ok(known.map_or(Json::Null, |a| data(&a))),
        "wallet_getPermissions" => Ok(known.map_or(Json::Array(Vec::new()), |a| permissions(&origin, &a))),
        "eth_requestAccounts" | "wallet_requestPermissions" => match known {
            Some(a) if method == "eth_requestAccounts" => Ok(Json::Array(vec![data(&a)])),
            Some(a) => Ok(permissions(&origin, &a)),
            None => return app.ask_owner(&id, &origin, &method, Vec::new()),
        },
        "wallet_revokePermissions" => {
            app.store.sites.retain(|s| s.origin != origin);
            app.save();
            Ok(Json::Null)
        }
        "eth_sendTransaction" => {
            let from = params.first().and_then(|t| t.get("from")).and_then(|f| f.str()).and_then(hex::address);
            match (known, params.first()) {
                (None, _) => Err((4100, String::from("connect to the wallet first, with eth_requestAccounts"))),
                (_, None) => Err((-32602, String::from("there is no transaction"))),
                (Some(a), Some(_)) if from.is_some_and(|f| f != a) => {
                    Err((4100, String::from("this site is connected to another account")))
                }
                (Some(_), Some(t)) => {
                    let given = t.get("chainId").filter(|c| !c.is_null());
                    if given.is_some_and(|c| c.u64() != Some(chain)) {
                        Err((4901, String::from("the transaction is for another chain")))
                    } else {
                        return app.ask_owner(&id, &origin, &method, params);
                    }
                }
            }
        }
        "wallet_watchAsset" => match known {
            Some(_) => {
                // The parameters are an object here, unlike anywhere else.
                let given = event.get("params").filter(|p| p.array().is_none()).cloned();
                let given = given.or(params.first().cloned()).unwrap_or(Json::Null);
                return app.ask_owner(&id, &origin, &method, vec![given]);
            }
            None => Err((4100, String::from("connect to the wallet first, with eth_requestAccounts"))),
        },
        "wallet_switchEthereumChain" | "wallet_addEthereumChain" => {
            match params.first().and_then(|p| p.get("chainId")).and_then(|c| c.u64()) {
                Some(c) if c == chain => Ok(Json::Null),
                Some(_) => Err((4902, String::from("choose the network in the wallet's settings"))),
                None => Err((-32602, String::from("the chain ID is missing"))),
            }
        }
        "personal_sign" | "eth_sign" | "eth_signTypedData" | "eth_signTypedData_v1" | "eth_signTypedData_v3"
        | "eth_signTypedData_v4" => {
            let why = "Yin has no ECDSA signatures, which quantum computers break, so ecrecover finds no signer. \
                       Use a transaction instead of a signed message";
            Err((4200, String::from(why)))
        }
        m if READS.contains(&m) => return app.forward(&id, m, params),
        _ => Err((4200, format!("the wallet doesn't know the method {}", method.chars().take(60).collect::<String>()))),
    };
    app.answer(&id, result);
}
