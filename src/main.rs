//! Yin: an Ethereum fork that moves from proof of work to an even mix of proof
//! of work and proof of stake, with post-quantum accounts and validators. This
//! one program is the whole node.

mod block;
mod chain;
#[cfg(test)]
mod chain_tests;
mod client;
mod config;
mod conformance;
mod crypto;
mod ethash;
mod evm;
mod hex;
mod json;
mod keys;
mod node;
mod p2p;
mod pool;
mod predeploys;
mod rlp;
mod rpc;
mod schedule;
mod stake;
mod state;
#[cfg(test)]
mod tests;
mod trie;
mod tx;
mod u256;

use crate::crypto::leansphincs::Profile;
use crate::keys::Signer;
use crate::u256::U256;
use std::net::TcpListener;
use std::sync::Arc;

const USAGE: &str = "\
yin - the client of the Yin blockchain

  yin run [options]                 run a node
    --dev                           a local chain with funded accounts and validators
    --data DIR                      where to keep blocks (default ./data, or memory with --dev)
    --mine ADDRESS                  prepare proof-of-work blocks that pay this address
    --threads N                     mine with N threads (default 1 with --mine)
    --dag                           use the full Ethash dataset (over 1 GB) for faster mining
    --validator KEYFILE             propose and vote with this key (can be repeated)
    --fees ADDRESS                  where a validator's rewards go (default: the --mine address)
    --rpc HOST:PORT                 JSON-RPC (default 127.0.0.1:8545)
    --p2p HOST:PORT                 peers (default 0.0.0.0:30946, or 127.0.0.1:30946 with --dev)
    --peer IP:PORT                  connect to this node (can be repeated)
    --archive                       keep the state of every block
    --quiet                         print no line for each block
  options for --dev
    --transition N                  blocks from 100% proof of work to 50/50 (default 100)
    --slot SECONDS                  time between blocks (default 2)
    --validators N                  validators in genesis (default 4)
    --run-validators LIST           which of them this node runs, as 0,1,2 (default all)

  yin key new FILE [--validator]    make a post-quantum key: for an account (up to 130,687
                                    signatures), or for a validator (up to 33,981,680, and
                                    takes some minutes to make)
  yin key show FILE                 show its public key, its hash for staking and what it has left

  yin pq migrate --key FILE [--rpc URL]
                                    hand an account to a post-quantum key; the account's ECDSA
                                    key comes from the environment variable YIN_ECDSA_KEY
  yin pq send --key FILE --from ADDRESS --to ADDRESS [--value WEI] [--data HEX] [--gas N] [--rpc URL]

  yin schedule HEIGHT [TRANSITION]  how a block is made
  yin statetest [--fork NAME] PATH..  run Ethereum's state tests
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
    let slot = o.number("--slot", 2)?;
    let count = o.number("--validators", 4)? as usize;
    let own = o.value("--run-validators")?;
    if slot == 0 || transition == 0 || count > 64 {
        return Err(String::from("--slot and --transition must be positive, and --validators at most 64"));
    }
    let config = if dev { config::Config::dev(transition, slot, count) } else { config::Config::mainnet() };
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
    let files = o.values("--validator")?;
    let archive = o.flag("--archive") || dev;
    let quiet = o.flag("--quiet");
    o.end()?;

    let mut signers = Vec::new();
    for f in &files {
        signers.push(Signer::open(f)?);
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
            signers.push(match &dir {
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
            });
        }
    }
    let fees = match fees {
        Some(a) => a,
        None if signers.is_empty() => [0; 20],
        None => return Err(String::from("a validator needs --fees ADDRESS")),
    };

    let rpc_listener = TcpListener::bind(rpc_at.as_str()).map_err(|e| format!("can't listen on {}: {}", rpc_at, e))?;
    let p2p_listener = TcpListener::bind(p2p_at.as_str()).map_err(|e| format!("can't listen on {}: {}", p2p_at, e))?;
    let port = p2p_listener.local_addr().map_or(0, |a| a.port());
    let mut chain = chain::Chain::new(config.clone(), archive);
    println!("{} on {} (chain ID {})", rpc::VERSION, config.name, config.chain_id);
    println!("genesis {}", hex::encode0x(&chain.genesis_hash()));
    if let Some(d) = &dir {
        let path = format!("{}/blocks.rlp", d);
        let height = chain.open(&path).map_err(|e| format!("can't open {}: {}", path, e))?;
        println!("loaded blocks up to {}", height);
    }
    let mut id = [0u8; 8];
    id.copy_from_slice(&keys::random().map_err(|e| format!("no randomness: {}", e))?[..8]);
    let node = Arc::new(node::Node::new(chain, coinbase, u64::from_be_bytes(id), port, quiet));
    for p in peers {
        let at: std::net::SocketAddr = p.parse().map_err(|_| format!("--peer needs IP:PORT, not {}", p))?;
        node.addresses.lock().unwrap().insert(at.to_string());
    }
    println!("JSON-RPC on http://{}, peers on {}", rpc_at, p2p_at);
    if config.genesis_time > chain::now() {
        println!("genesis is in the future: the first block can be mined in {} s", config.genesis_time - chain::now());
    }

    let extra = b"yin".to_vec();
    if coinbase.is_some() {
        let (n, e) = (node.clone(), extra.clone());
        node::spawn(move || node::prepare_work(n, e));
        for t in 0..threads {
            let n = node.clone();
            node::spawn(move || node::mine(n, t));
        }
        let n = node.clone();
        node::spawn(move || node::measure(n));
        if dag {
            let n = node.clone();
            node::spawn(move || node::keep_dataset(n, threads.max(1) as usize));
        }
    }
    if !signers.is_empty() {
        println!("running {} validators", signers.len());
        let n = node.clone();
        node::spawn(move || node::validate(n, signers, fees, extra));
    }
    let n = node.clone();
    node::spawn(move || p2p::listen(n, p2p_listener));
    let n = node.clone();
    node::spawn(move || p2p::dial(n));
    rpc::listen(node, rpc_listener);
    Ok(())
}

fn show_key(signer: &Signer) {
    println!("public key  {}", hex::encode0x(&signer.public()));
    println!("key hash    {}", hex::encode0x(&signer.key_hash()));
    println!("signatures  {} left", signer.remaining());
}

fn key(mut o: Options) -> Result<(), String> {
    let validator = o.flag("--validator");
    let command: Vec<&str> = o.args.iter().map(|a| a.as_str()).collect();
    match command[..] {
        ["new", path] => {
            let seed = keys::random().map_err(|e| format!("no randomness: {}", e))?;
            let profile = if validator { Profile::Automated } else { Profile::Standard };
            show_key(&Signer::create(path, seed, profile)?);
            println!("Keep one copy in use only: the file counts signatures, and two copies would lose count.");
            Ok(())
        }
        ["show", path] => {
            show_key(&Signer::open(path)?);
            Ok(())
        }
        _ => Err(String::from(USAGE)),
    }
}

fn pq(mut o: Options) -> Result<(), String> {
    if o.args.is_empty() {
        return Err(String::from(USAGE));
    }
    let command = o.args.remove(0);
    let url = o.value("--rpc")?.unwrap_or(String::from("http://127.0.0.1:8545"));
    let client = client::Client::new(&url)?;
    let path = o.value("--key")?.ok_or("--key FILE is missing")?;
    let hash = match command.as_str() {
        "migrate" => {
            o.end()?;
            let secret = std::env::var("YIN_ECDSA_KEY").map_err(|_| "set YIN_ECDSA_KEY to the account's private key")?;
            let secret = hex::hash(secret.trim()).ok_or("YIN_ECDSA_KEY must be 32 bytes in hexadecimal")?;
            client::migrate(&client, &secret, &mut Signer::open(&path)?)?
        }
        "send" => {
            let from = o.address("--from")?.ok_or("--from ADDRESS is missing")?;
            let to = o.address("--to")?.ok_or("--to ADDRESS is missing")?;
            let value = match o.value("--value")? {
                Some(v) => U256::parse(&v).ok_or("--value needs a number of wei")?,
                None => U256::ZERO,
            };
            let data = match o.value("--data")? {
                Some(d) => hex::decode(&d).ok_or("--data needs hexadecimal")?,
                None => Vec::new(),
            };
            let gas = match o.number("--gas", 0)? {
                0 => None,
                g => Some(g),
            };
            o.end()?;
            client::send_from(&client, &mut Signer::open(&path)?, from, to, value, data, gas)?
        }
        _ => return Err(String::from(USAGE)),
    };
    println!("transaction {}", hash.str().unwrap_or(""));
    let receipt = client::wait(&client, &hash, 120)?;
    let ok = receipt.get("status").and_then(|s| s.u64()) == Some(1);
    println!("block       {}", receipt.get("blockNumber").and_then(|n| n.u64()).unwrap_or(0));
    println!("gas used    {}", receipt.get("gasUsed").and_then(|n| n.u64()).unwrap_or(0));
    if ok { Ok(()) } else { Err(String::from("the transaction failed")) }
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
        "pq" => pq(Options { args }),
        "schedule" => show_schedule(&args),
        "statetest" => std::process::exit(conformance::run(&args)),
        "version" => {
            println!("{}", rpc::VERSION);
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print!("{}", USAGE);
            Ok(())
        }
        other => Err(format!("unknown command: {}\n\n{}", other, USAGE)),
    };
    if let Err(e) = result {
        eprintln!("{}", e);
        std::process::exit(1);
    }
}
