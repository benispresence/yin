//! Runs Ethereum's official state tests (ethereum/execution-spec-tests) and
//! compares the state root and the logs that each one expects at Osaka.

use crate::crypto::keccak::keccak256;
use crate::evm::transaction::{execute, Checks};
use crate::evm::{Env, THREAD_STACK};
use crate::json::Json;
use crate::state::{Account, Address, Log, State, World};
use crate::trie::H256;
use crate::tx::{Authorization, Tx};
use crate::u256::U256;
use crate::{hex, json, rlp};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const DEFAULT_FORK: &str = "Osaka";

fn address(v: Option<&Json>) -> Option<Address> {
    hex::address(v?.str()?)
}

fn number(v: Option<&Json>) -> U256 {
    v.and_then(|v| v.u256()).unwrap_or(U256::ZERO)
}

fn small(v: Option<&Json>) -> u64 {
    number(v).sat_u64()
}

/// EIP-4844's price of blob gas, at Osaka's update fraction.
fn blob_price(excess: u64) -> U256 {
    let fraction = U256::from_u64(5007716);
    let (mut i, mut sum, mut term) = (1u64, U256::ZERO, fraction);
    while !term.is_zero() {
        sum = sum.wadd(term);
        term = term.wmul(U256::from_u64(excess)).div(fraction.wmul(U256::from_u64(i)));
        i += 1;
    }
    sum.div(fraction)
}

fn read_world(pre: &Json) -> Option<World> {
    let mut world = World::new();
    for (a, v) in pre.fields()? {
        let mut account = Account::empty();
        account.nonce = small(v.get("nonce"));
        account.balance = number(v.get("balance"));
        let code = v.get("code")?.bytes()?;
        if !code.is_empty() {
            account.code_hash = keccak256(&code);
            account.code = Arc::new(code);
        }
        for (k, x) in v.get("storage")?.fields()? {
            let x = x.u256()?;
            if !x.is_zero() {
                account.storage.insert(&keccak256(&U256::parse(k)?.to_be()), x);
            }
        }
        world.put(&hex::address(a)?, account);
    }
    Some(world)
}

fn read_tx(t: &Json, indexes: &Json) -> Option<Tx> {
    let pick = |key: &str, index: &str| t.get(key)?.at(small(indexes.get(index)) as usize);
    let mut tx = Tx {
        nonce: small(t.get("nonce")),
        gas: small(pick("gasLimit", "gas")),
        value: number(pick("value", "value")),
        data: pick("data", "data")?.bytes()?,
        to: address(t.get("to")),
        sender: address(t.get("sender"))?,
        ..Tx::default()
    };
    if t.get("gasPrice").is_some() {
        tx.fee = number(t.get("gasPrice"));
        tx.tip = tx.fee;
    } else {
        tx.kind = 2;
        tx.fee = number(t.get("maxFeePerGas"));
        tx.tip = number(t.get("maxPriorityFeePerGas"));
    }
    if let Some(Json::Array(list)) = pick("accessLists", "data") {
        for entry in list {
            let mut keys = Vec::new();
            for k in entry.get("storageKeys")?.array()? {
                keys.push(k.u256()?.to_be());
            }
            tx.access.push((address(entry.get("address"))?, keys));
        }
    }
    if let Some(Json::Array(list)) = t.get("blobVersionedHashes") {
        tx.kind = 3;
        tx.blob_fee = number(t.get("maxFeePerBlobGas"));
        for h in list {
            tx.blob_hashes.push(hex::hash(h.str()?)?);
        }
    }
    if let Some(Json::Array(list)) = t.get("authorizationList") {
        tx.kind = 4;
        for a in list {
            tx.auths.push(Authorization {
                chain_id: number(a.get("chainId")),
                address: address(a.get("address"))?,
                nonce: small(a.get("nonce")),
                odd: number(a.get("yParity").or(a.get("v"))).sat_u64().min(255) as u8,
                r: number(a.get("r")),
                s: number(a.get("s")),
            });
        }
    }
    Some(tx)
}

/// Rules that the chain's decoder applies before execution.
fn decodes(tx: &Tx) -> bool {
    let blobs = tx.kind != 3 || (tx.blob_hashes.len() <= 6 && tx.blob_hashes.iter().all(|h| h[0] == 1));
    blobs && (tx.kind != 4 || (!tx.auths.is_empty() && tx.to.is_some()))
}

fn logs_hash(logs: &[Log]) -> H256 {
    let mut all = Vec::new();
    for l in logs {
        all.extend_from_slice(&encode_log(l));
    }
    keccak256(&rlp::list(&all))
}

pub fn encode_log(l: &Log) -> Vec<u8> {
    let mut p = Vec::new();
    rlp::put_bytes(&mut p, &l.address);
    let mut topics = Vec::new();
    for t in &l.topics {
        rlp::put_bytes(&mut topics, t);
    }
    p.extend_from_slice(&rlp::list(&topics));
    rlp::put_bytes(&mut p, &l.data);
    rlp::list(&p)
}

/// Runs one post-state of a test. An error says how it differs.
fn check(test: &Json, post: &Json) -> Option<Result<(), String>> {
    let e = test.get("env")?;
    let mut hashes = Vec::new();
    let height = small(e.get("currentNumber"));
    for back in 1..=256.min(height) {
        hashes.push(keccak256(format!("{}", height - back).as_bytes()));
    }
    let env = Env {
        chain_id: test.get("config").and_then(|c| c.get("chainid")).map_or(1, |c| c.u64().unwrap_or(1)),
        number: height,
        timestamp: small(e.get("currentTimestamp")),
        coinbase: address(e.get("currentCoinbase"))?,
        gas_limit: small(e.get("currentGasLimit")),
        base_fee: number(e.get("currentBaseFee")),
        randomness: number(e.get("currentRandom")).to_be(),
        blob_base_fee: blob_price(small(e.get("currentExcessBlobGas"))),
        hashes: Arc::new(hashes),
        ethereum: true,
    };
    let world = read_world(test.get("pre")?)?;
    let before = world.root();
    let tx = read_tx(test.get("transaction")?, post.get("indexes")?)?;
    let want_error = post.get("expectException").is_some();
    let mut state = State::new(world);
    let ran = if !decodes(&tx) {
        Err("does not decode")
    } else if tx.gas > env.gas_limit {
        Err("gas limit reached")
    } else {
        execute(&mut state, &env, &tx, Checks::Full)
    };
    let (root, logs) = match &ran {
        Ok(done) => (state.commit().root(), logs_hash(&done.logs)),
        Err(_) => (before, logs_hash(&[])),
    };
    let status = match &ran {
        Ok(done) => format!("ran, gas {}, error {:?}", done.gas_used, done.error),
        Err(why) => format!("invalid: {}", why),
    };
    if ran.is_err() != want_error {
        return Some(Err(format!("expected exception: {}, but it {}", want_error, status)));
    }
    if root != hex::hash(post.get("hash")?.str()?)? {
        return Some(Err(format!("state root differs ({})", status)));
    }
    if logs != hex::hash(post.get("logs")?.str()?)? {
        return Some(Err(format!("logs differ ({})", status)));
    }
    Some(Ok(()))
}

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        if let Ok(entries) = std::fs::read_dir(path) {
            for e in entries.flatten() {
                collect(&e.path(), out);
            }
        }
    } else if path.extension().is_some_and(|x| x == "json") {
        out.push(path.to_path_buf());
    }
}

/// `--fork NAME` picks another fork's expectations. The rules stay Osaka's.
pub fn run(args: &[String]) -> i32 {
    let mut files = Vec::new();
    let (fork, paths) = match args {
        [flag, name, rest @ ..] if flag.as_str() == "--fork" => (name.clone(), rest),
        _ => (String::from(DEFAULT_FORK), args),
    };
    for p in paths {
        collect(Path::new(p), &mut files);
    }
    files.sort();
    let files = Arc::new(files);
    let next = Arc::new(AtomicUsize::new(0));
    let passed = Arc::new(AtomicUsize::new(0));
    let failures: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mut workers = Vec::new();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    for _ in 0..threads {
        let (files, next, fork) = (files.clone(), next.clone(), fork.clone());
        let (passed, failures) = (passed.clone(), failures.clone());
        let work = move || loop {
            let i = next.fetch_add(1, Ordering::SeqCst);
            if i >= files.len() {
                return;
            }
            let shown = format!("{}", files[i].display());
            let suite = std::fs::read_to_string(&files[i]).ok().and_then(|t| json::parse(&t));
            let suite = match &suite {
                Some(Json::Object(tests)) => tests,
                _ => {
                    failures.lock().unwrap().push(format!("{}: unreadable", shown));
                    continue;
                }
            };
            for (name, test) in suite {
                let posts = match test.get("post").and_then(|p| p.get(&fork)).and_then(|p| p.array()) {
                    Some(p) => p,
                    None => continue,
                };
                for post in posts {
                    match check(test, post) {
                        Some(Ok(())) => {
                            passed.fetch_add(1, Ordering::SeqCst);
                        }
                        Some(Err(why)) => failures.lock().unwrap().push(format!("{}: {}: {}", shown, name, why)),
                        None => failures.lock().unwrap().push(format!("{}: {}: malformed", shown, name)),
                    }
                }
            }
        };
        workers.push(std::thread::Builder::new().stack_size(THREAD_STACK).spawn(work).expect("can't start a thread"));
    }
    for w in workers {
        let _ = w.join();
    }
    let failures = failures.lock().unwrap();
    for f in failures.iter() {
        println!("FAIL {}", f);
    }
    println!("{} passed, {} failed", passed.load(Ordering::SeqCst), failures.len());
    if failures.is_empty() { 0 } else { 1 }
}
