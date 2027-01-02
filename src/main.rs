//! Yin: an Ethereum fork that moves from proof of work to an even mix of proof
//! of work and proof of stake, with post-quantum accounts and validators. This
//! one program is the whole node.

mod account;
mod battle;
mod block;
mod chain;
#[cfg(test)]
mod chain_tests;
mod cid;
mod client;
mod config;
#[cfg(feature = "ethereum")]
mod conformance;
mod crypto;
mod ethash;
mod evm;
mod exchange;
#[cfg(test)]
mod exchange_tests;
mod folder;
mod goods;
mod hex;
mod history;
mod html;
mod images;
mod ipfs;
mod json;
mod keys;
mod ledger;
mod look;
mod market;
mod meme;
#[cfg(test)]
mod meme_tests;
mod names;
mod nft;
#[cfg(test)]
mod nft_tests;
mod node;
mod os;
mod p2p;
mod phrase;
mod pool;
mod predeploys;
mod rlp;
mod router;
mod rpc;
mod rules;
mod schedule;
mod settings;
mod shares;
mod stake;
mod state;
mod store;
mod term;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod time_tests;
mod ticks;
mod timestake;
mod trade;
mod trie;
mod tx;
mod u256;
mod ui;
mod wallet;
mod wide;
mod wiki;
#[cfg(test)]
mod wiki_tests;

use crate::account::Address;
use crate::crypto::leansphincs::Profile;
use crate::json::Json;
use crate::keys::Signer;
use crate::node::{Owned, Running};
use crate::u256::U256;
use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const USAGE: &str = "\
yin - the client of the Yin blockchain

  yin run [options]                 run a node, and print the address of its pages: a block
                                    explorer, and controls for its owner
    --dev                           a local chain with funded accounts and validators
    --data DIR                      where to keep blocks (default ./data, or memory with --dev)
    --mine ADDRESS                  prepare proof-of-work blocks that pay this address, which must
                                    be a Yin key's: a MetaMask address can never spend
    --threads N                     mine with N threads (default 1 with --mine)
    --dag                           use the full Ethash dataset (over 1 GB) for faster mining
    --validator KEYFILE             propose and vote with this key (can be repeated)
    --fees ADDRESS                  where the tips of a validator's blocks go (default: the --mine
                                    address)
    --account KEYFILE               let programs on this computer spend from this key's account
                                    with eth_sendTransaction (can be repeated)
    --rpc HOST:PORT                 JSON-RPC (default 127.0.0.1:8545)
    --p2p HOST:PORT                 peers (default 0.0.0.0:30946, or 127.0.0.1:30946 with --dev)
    --peer HOST:PORT                connect to this node (can be repeated)
    --no-seeds                      don't look for others at the addresses that are built in
    --max-peers N                   how many connections to have (default 32)
    --archive                       keep the state of every block, and the signatures of old ones
    --disk GB                       stop when the files of blocks take that much (default: no limit)
    --images MB                     how much room your own uploads can take (default 2048). Pictures of others
                                    are only in memory, while somebody looks at them. With 0, the node has
                                    nothing to do with pictures
    --share-images MB               also keep the pictures of memes and other tokens that you look at, up to
                                    this much, and give them to IPFS and other nodes (default 0: none)
    --ipfs on|off|HOST:PORT         get pictures from IPFS, and give IPFS your uploads if others can reach
                                    this node (default on, or off with --dev). HOST:PORT is a node of IPFS
                                    to begin with
    --router on|off                 ask the router at home to let other nodes in at the port of --p2p
                                    (default on, or off with --dev)
    --quiet                         print no line for each block
  options for --dev
    --transition N                  blocks from 100% proof of work to 50/50 (default 100)
    --slot SECONDS                  time between blocks (default 12)
    --day SECONDS                   length of a day of staking (default 60)
    --validators N                  validators in genesis (default 4)
    --run-validators LIST           which of them this node runs, as 0,1,2 (default all)

  yin key new FILE [--validator]    make a post-quantum key: for an account (up to 130,687
                                    signatures), or for a validator (up to 33,981,680, and
                                    takes some minutes to make)
  yin key restore FILE [--account N]
                                    make the key file of an account of the wallet app, from the
                                    recovery phrase on standard input (N counts from 1)
  yin key show FILE [--operator ADDRESS]
                                    show its address, what it has left, and the hash with which
                                    this account can register it as a validator's key
  yin send --key FILE --to ADDRESS [--value WEI] [--data HEX] [--gas N] [--rpc URL]
                                    send coins or call a contract
  yin send --key FILE --create HEX [--value WEI] [--gas N] [--rpc URL]
                                    deploy a contract from its init code
  yin rotate --key OLD --new NEW [--rpc URL]
                                    hand the old key's account to a new key

  yin schedule HEIGHT [TRANSITION]  how a block is made
  yin version
";

/// Reads `--name value` options.
struct Options {
    args: Vec<String>,
}

impl Options {
    fn flag(&mut self, name: &str) -> bool {
        match self.args.iter().position(|a| a == name) {
            Some(i) => {
                self.args.remove(i);
                true
            }
            None => false,
        }
    }

    fn value(&mut self, name: &str) -> Result<Option<String>, String> {
        match self.args.iter().position(|a| a == name) {
            None => Ok(None),
            Some(i) if i + 1 < self.args.len() => {
                self.args.remove(i);
                Ok(Some(self.args.remove(i)))
            }
            Some(_) => Err(format!("{} needs a value", name)),
        }
    }

    fn values(&mut self, name: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        while let Some(v) = self.value(name)? {
            out.push(v);
        }
        Ok(out)
    }

    fn number(&mut self, name: &str, default: u64) -> Result<u64, String> {
        match self.value(name)? {
            None => Ok(default),
            Some(v) => v.parse().map_err(|_| format!("{} needs a number", name)),
        }
    }

    fn address(&mut self, name: &str) -> Result<Option<state::Address>, String> {
        match self.value(name)? {
            None => Ok(None),
            Some(v) => hex::address(&v).map(Some).ok_or(format!("{} needs an address", name)),
        }
    }

    fn end(&self) -> Result<(), String> {
        match self.args.first() {
            None => Ok(()),
            Some(a) => Err(format!("unknown argument: {}", a)),
        }
    }
}

fn run(mut o: Options) -> Result<(), String> {
    let dev = o.flag("--dev");
    let transition = o.number("--transition", 100)?;
    let day = o.number("--day", 60)?;
    let slot = o.number("--slot", 12)?;
    let count = o.number("--validators", 4)? as usize;
    let own = o.value("--run-validators")?;
    if slot == 0 || transition == 0 || day == 0 || count > 64 {
        return Err(String::from("--slot, --transition and --day must be positive, and --validators at most 64"));
    }
    let config = if dev { config::Config { day, ..config::Config::dev(transition, slot, count) } } else { config::Config::mainnet() };
    let mut dir = o.value("--data")?;
    if dir.is_none() && !dev {
        dir = Some(String::from("data"));
    }
    let mut coinbase = o.address("--mine")?;
    if dev && coinbase.is_none() {
        coinbase = config.alloc.first().map(|a| a.0);
    }
    let threads = o.number("--threads", coinbase.is_some() as u64)?;
    let dag = o.flag("--dag");
    let fees = o.address("--fees")?.or(coinbase);
    let rpc_at = o.value("--rpc")?.unwrap_or(String::from("127.0.0.1:8545"));
    let p2p_at = o.value("--p2p")?.unwrap_or(String::from(if dev { "127.0.0.1:30946" } else { "0.0.0.0:30946" }));
    let peers = o.values("--peer")?;
    let seeds = !o.flag("--no-seeds");
    let max_peers = o.number("--max-peers", p2p::MAX_PEERS)?.clamp(1, 1000);
    let files = o.values("--validator")?;
    let accounts = o.values("--account")?;
    let archive = o.flag("--archive") || dev;
    let disk = o.number("--disk", 0)?;
    let number = |v: Option<String>, name: &str| {
        v.map(|v| v.parse::<u64>().map_err(|_| format!("{} needs a number", name))).transpose()
    };
    let room = number(o.value("--images")?, "--images")?;
    let share = number(o.value("--share-images")?, "--share-images")?;
    let ipfs_how = o.value("--ipfs")?;
    let ask_router = match o.value("--router")?.as_deref() {
        None => !dev,
        Some("on") => true,
        Some("off") => false,
        Some(_) => return Err(String::from("--router is on or off")),
    };
    let quiet = o.flag("--quiet");
    o.end()?;

    let here = rpc_at.rsplit_once(':').is_some_and(|(h, _)| matches!(h, "127.0.0.1" | "localhost" | "[::1]"));
    if !accounts.is_empty() && !here {
        return Err(String::from("--account would let others on the network spend: keep --rpc on 127.0.0.1"));
    }
    let name = |path: &str| String::from(path.rsplit(['/', '\\']).next().unwrap_or(path).trim_end_matches(".key"));
    let mut unlocked = Vec::new();
    for f in &accounts {
        unlocked.push(Owned { signer: Signer::open(f)?, name: name(f), open: true });
    }
    let mut validators = Vec::new();
    for f in &files {
        validators.push(Running::new(&name(f), Signer::open(f)?));
    }
    if let Some(d) = &dir {
        std::fs::create_dir_all(d).map_err(|e| format!("can't make {}: {}", d, e))?;
    }
    if dev {
        let chosen: Vec<usize> = match own {
            None => (0..count).collect(),
            Some(list) => list.split(',').filter_map(|n| n.trim().parse().ok()).filter(|n| *n < count).collect(),
        };
        for i in chosen {
            let seed = config::dev_seed(i);
            let signer = match &dir {
                None => Signer::from_seed(seed, Profile::Standard),
                Some(d) => {
                    // The file remembers what this key has signed.
                    let path = format!("{}/dev-validator-{}.key", d, i);
                    if std::path::Path::new(&path).exists() {
                        Signer::open(&path)?
                    } else {
                        Signer::create(&path, seed, Profile::Standard)?
                    }
                }
            };
            validators.push(Running::new(&format!("dev-validator-{}", i), signer));
        }
    }
    let saved = dir.as_ref().and_then(|d| settings::read(d));
    let fees = match fees {
        Some(a) => a,
        None if validators.is_empty() || saved.is_some() => [0; 20],
        None => return Err(String::from("a validator needs --fees ADDRESS")),
    };

    let listen = |at: &str| {
        TcpListener::bind(at).map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse => format!("can't listen on {}: the port is in use. Maybe Yin already runs in another window", at),
            _ => format!("can't listen on {}: {}", at, e),
        })
    };
    let (rpc_listener, p2p_listener) = (listen(&rpc_at)?, listen(&p2p_at)?);
    let port = p2p_listener.local_addr().map_or(0, |a| a.port());
    let ask_router = ask_router && p2p_listener.local_addr().is_ok_and(|a| !a.ip().is_loopback());
    let mut chain = chain::Chain::new(config.clone(), archive);
    term::banner(rpc::VERSION, &config.name, config.chain_id, &chain.genesis_hash());
    if let Some(d) = &dir {
        let path = format!("{}/blocks.rlp", d);
        let most = if disk == 0 { u64::MAX } else { disk.saturating_mul(1 << 30) };
        let height = chain.open_with(&path, most).map_err(|e| format!("can't open {}: {}", path, e))?;
        term::fact(&format!("loaded blocks up to {}", height), "Blocks", &format!("{}, in {}", height, d));
    }
    let mut id = [0u8; 8];
    id.copy_from_slice(&os::random().map_err(|e| format!("no randomness: {}", e))?[..8]);
    if dev {
        for i in 0..config.alloc.len() {
            let signer = Signer::from_seed(config::dev_account_seed(i), Profile::Standard);
            unlocked.push(Owned { signer, name: format!("Dev account {}", i + 1), open: here });
        }
    }
    let mut open = 0;
    for a in unlocked.iter().filter(|a| a.open) {
        open += 1;
        if !term::fancy() {
            println!("unlocked account {}", hex::encode0x(&a.signer.account()));
        }
    }
    let control = if here { Some(settings::secret(saved.as_ref())?) } else { None };
    let setup = node::Setup { dir, rpc: rpc_at.clone(), p2p: p2p_at.clone(), control };
    let node = Arc::new(node::Node::new(chain, u64::from_be_bytes(id), port, quiet, setup));
    node.stop_when_full.store(disk > 0, Ordering::SeqCst);
    // What the command line doesn't say is what the owner chose on the pages.
    let chosen = saved.as_ref().and_then(|s| s.get("pictures"));
    let kept = |name: &str| chosen.and_then(|c| c.get(name)).and_then(|n| n.u64());
    {
        let mut images = node.images.lock().unwrap();
        images.set_room(room.or(kept("own")).unwrap_or(images::ROOM).min(1 << 20));
        images.set_share(share.or(kept("others")).unwrap_or(0).min(1 << 20));
    }
    let usual = match chosen.and_then(|c| c.get("ipfs")) {
        Some(on) => *on == Json::Bool(true),
        None => !dev,
    };
    node.ipfs.lock().unwrap().set(&ipfs_how.unwrap_or(String::from(if usual { "on" } else { "off" })));
    *node.accounts.lock().unwrap() = unlocked;
    *node.validators.lock().unwrap() = validators;
    *node.fees.lock().unwrap() = fees;
    for p in peers {
        if !node.name_peer(&p) {
            return Err(format!("--peer needs HOST:PORT, not {}", p));
        }
    }
    node.max_peers.store(max_peers, Ordering::SeqCst);
    node.load_addresses();
    for s in config.seeds.iter().filter(|_| seeds) {
        node.add_seed(s);
    }
    if let Some(s) = &saved {
        settings::restore(&node, s, coinbase.is_some(), here);
    }
    if node.setup.dir.is_some() {
        settings::save(&node)?;
    }
    if !node.validators.lock().unwrap().is_empty() && *node.fees.lock().unwrap() == [0; 20] {
        return Err(String::from("a validator needs --fees ADDRESS"));
    }
    let url = format!("http://{}/", rpc_at);
    if term::fancy() {
        if let Some(c) = &node.setup.control {
            term::address("", "My node", &format!("{}ui/{}", url, c));
        }
        term::address("", "Explorer", &url);
        term::fact("", "For nodes", &p2p_at);
        if open > 0 {
            term::fact("", "Accounts", &format!("{} open to programs on this computer", open));
        }
    } else {
        println!("JSON-RPC on http://{}, peers on {}", rpc_at, p2p_at);
        println!("block explorer: {}", url);
        if let Some(c) = &node.setup.control {
            println!("control this node: {}ui/{}", url, c);
        }
    }
    if config.genesis_time > chain::now() {
        let plain = format!("genesis is in the future: the first block can be mined in {} s", config.genesis_time - chain::now());
        term::fact(&plain, "First block", &html::date(config.genesis_time));
    }

    if let Some(a) = coinbase {
        *node.coinbase.lock().unwrap() = Some(a);
        node.dag.store(dag, Ordering::SeqCst);
        node::set_threads(&node, threads);
    }
    let n = node.clone();
    node::spawn(move || node::prepare_work(n, b"yin".to_vec()));
    let n = node.clone();
    node::spawn(move || node::measure(n));
    let n = node.clone();
    node::spawn(move || node::keep_dataset(n));
    let running = node.validators.lock().unwrap().len();
    if running > 0 {
        term::fact(&format!("running {} validators", running), "Validators", &format!("{} running", running));
    }
    if term::fancy() {
        println!();
    }
    let n = node.clone();
    node::spawn(move || node::validate(n, b"yin".to_vec()));
    let n = node.clone();
    node::spawn(move || p2p::listen(n, p2p_listener));
    let n = node.clone();
    node::spawn(move || p2p::dial(n));
    let n = node.clone();
    node::spawn(move || images::keep(n));
    let n = node.clone();
    node::spawn(move || ipfs::keep(n));
    if ask_router {
        let n = node.clone();
        node::spawn(move || router::keep(n));
    }
    rpc::listen(node, rpc_listener);
    Ok(())
}

/// `operator` is the account that is to register the key as a validator's.
fn show_key(signer: &Signer, operator: Address) {
    term::row("address", &hex::encode0x(&signer.account()));
    term::row("public key", &hex::encode0x(&signer.public()));
    term::row("key hash", &format!("{} for operator {}", hex::encode0x(&signer.key_hash(&operator)), hex::encode0x(&operator)));
    term::row("signatures", &format!("{} left", signer.remaining()));
}

fn key(mut o: Options) -> Result<(), String> {
    let validator = o.flag("--validator");
    let number = o.number("--account", 1)?;
    let operator = match o.value("--operator")? {
        Some(a) => Some(hex::address(&a).ok_or("--operator needs an address")?),
        None => None,
    };
    let show = |signer: &Signer| show_key(signer, operator.unwrap_or(signer.account()));
    let command: Vec<&str> = o.args.iter().map(|a| a.as_str()).collect();
    match command[..] {
        ["new", path] => {
            let seed = os::random().map_err(|e| format!("no randomness: {}", e))?;
            let profile = if validator { Profile::Automated } else { Profile::Standard };
            show(&Signer::create(path, seed, profile)?);
            term::note("Keep one copy in use only: the file counts signatures, and two copies would lose count.");
            Ok(())
        }
        ["restore", path] => {
            let mut words = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut words).map_err(|e| format!("no words: {}", e))?;
            let entropy = phrase::decode(&words)?;
            let index = number.checked_sub(1).and_then(|i| u32::try_from(i).ok()).ok_or("accounts count from 1")?;
            show(&Signer::create(path, phrase::seed(&entropy, index), Profile::Standard)?);
            Ok(())
        }
        ["show", path] => {
            show(&Signer::open(path)?);
            Ok(())
        }
        _ => Err(String::from(USAGE)),
    }
}

fn finish(client: &client::Client, hash: &json::Json) -> Result<(), String> {
    term::row("transaction", hash.str().unwrap_or(""));
    let receipt = client::wait(client, hash, 120)?;
    term::row("block", &format!("{}", receipt.get("blockNumber").and_then(|n| n.u64()).unwrap_or(0)));
    term::row("gas used", &format!("{}", receipt.get("gasUsed").and_then(|n| n.u64()).unwrap_or(0)));
    if let Some(a) = receipt.get("contractAddress").and_then(|a| a.str()) {
        term::row("contract", a);
    }
    let ok = receipt.get("status").and_then(|s| s.u64()) == Some(1);
    if ok { Ok(()) } else { Err(String::from("the transaction failed")) }
}

fn connect(o: &mut Options) -> Result<client::Client, String> {
    client::Client::new(&o.value("--rpc")?.unwrap_or(String::from("http://127.0.0.1:8545")))
}

fn send(mut o: Options) -> Result<(), String> {
    let client = connect(&mut o)?;
    let path = o.value("--key")?.ok_or("--key FILE is missing")?;
    let from = o.address("--from")?;
    let to = o.address("--to")?;
    let value = match o.value("--value")? {
        Some(v) => U256::parse(&v).ok_or("--value needs a number of wei")?,
        None => U256::ZERO,
    };
    let input = |v: Option<String>| match v {
        Some(d) => hex::decode(&d).ok_or("contract data must be hexadecimal"),
        None => Ok(Vec::new()),
    };
    let (data, init) = (input(o.value("--data")?)?, input(o.value("--create")?)?);
    let gas = match o.number("--gas", 0)? {
        0 => None,
        g => Some(g),
    };
    o.end()?;
    if to.is_some() != init.is_empty() || (to.is_none() && !data.is_empty()) {
        return Err(String::from("give either --to ADDRESS, with or without --data, or --create HEX"));
    }
    let mut key = Signer::open(&path)?;
    let from = from.unwrap_or(key.account());
    let input = if to.is_some() { data } else { init };
    let hash = client::send_from(&client, &mut key, from, to, value, input, gas)?;
    finish(&client, &hash)
}

fn rotate(mut o: Options) -> Result<(), String> {
    let client = connect(&mut o)?;
    let old = o.value("--key")?.ok_or("--key FILE is missing")?;
    let new = o.value("--new")?.ok_or("--new FILE is missing")?;
    o.end()?;
    let (mut old, mut new) = (Signer::open(&old)?, Signer::open(&new)?);
    let account = old.account();
    let hash = client::rotate(&client, &mut old, &mut new)?;
    finish(&client, &hash)?;
    new.take_over(account)?;
    term::note(&format!("{} now belongs to the new key", hex::encode0x(&account)));
    Ok(())
}

fn show_schedule(args: &[String]) -> Result<(), String> {
    let number = |i: usize| args.get(i).map(|a| a.parse::<u64>().map_err(|_| format!("not a number: {}", a)));
    let height = number(0).ok_or("a height is missing")??;
    let transition = number(1).unwrap_or(Ok(config::YEAR))?;
    if height >= 1 << 48 || transition == 0 || transition >= 1 << 48 {
        return Err(String::from("heights must be below 2^48"));
    }
    let ppm = schedule::stake_share_ppm(height, transition);
    println!("block {}: proof of {}", height, if schedule::is_stake(height, transition) { "stake" } else { "work" });
    println!("share of proof of stake here: {}.{:04}%", ppm / 10000, ppm % 10000);
    println!("proof-of-stake blocks so far: {}", schedule::stake_blocks(height, transition));
    Ok(())
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let command = if args.is_empty() { String::from("help") } else { args.remove(0) };
    let result = match command.as_str() {
        "run" => {
            // Loading blocks executes them, so this needs a large stack too.
            let worker = std::thread::Builder::new().stack_size(evm::THREAD_STACK).spawn(move || run(Options { args }));
            match worker.map(|w| w.join()) {
                Ok(Ok(r)) => r,
                _ => Err(String::from("the node stopped")),
            }
        }
        "key" => key(Options { args }),
        "send" => send(Options { args }),
        "rotate" => rotate(Options { args }),
        "schedule" => show_schedule(&args),
        #[cfg(feature = "ethereum")]
        "statetest" => std::process::exit(conformance::run(&args)),
        "version" => {
            println!("{}", rpc::VERSION);
            Ok(())
        }
        "help" | "--help" | "-h" => {
            term::help(USAGE);
            Ok(())
        }
        other => Err(format!("unknown command: {}\n\n{}", other, USAGE)),
    };
    if let Err(e) = result {
        term::failed(&e);
        std::process::exit(1);
    }
}
