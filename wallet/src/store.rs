//! What the wallet keeps. All of it but the vault can be read without the
//! password, so nothing secret may be in the rest.

use crate::account::Address;
use crate::json::{data, number, object, quantity, text, Json};
use crate::wallet::Public;
use crate::{hex, phrase};

/// How many signatures a wallet's key may make.
pub const LIMIT: u64 = 130_687;

#[derive(Clone)]
pub struct Account {
    pub name: String,
    pub address: Address,
    pub public: Public,
    /// The part of the key that takes a second to derive. It isn't secret.
    pub leaves: Vec<u8>,
    /// How many signatures the key has made.
    pub used: u64,
    /// Its number in the recovery phrase. None if it came from a key file.
    pub index: Option<u32>,
}

#[derive(Clone)]
pub struct Network {
    pub name: String,
    pub chain: u64,
    pub url: String,
}

#[derive(Clone)]
pub struct Token {
    pub chain: u64,
    pub address: Address,
    pub symbol: String,
    pub decimals: u8,
}

/// A website that may see an account and ask for transactions.
#[derive(Clone)]
pub struct Site {
    pub origin: String,
    pub account: Address,
}

/// A transaction that this wallet sent and that wasn't in a block yet.
#[derive(Clone)]
pub struct Sent {
    pub chain: u64,
    pub from: Address,
    pub hash: String,
    pub what: String,
    pub time: u64,
}

pub struct Store {
    /// The secret, encrypted with the password. Null if there is no wallet.
    pub vault: Json,
    pub has_phrase: bool,
    pub accounts: Vec<Account>,
    pub selected: usize,
    pub networks: Vec<Network>,
    pub network: usize,
    pub tokens: Vec<Token>,
    pub sites: Vec<Site>,
    pub sent: Vec<Sent>,
    /// Minutes without use after which the wallet locks itself.
    pub minutes: u64,
}

fn string(v: &Json, name: &str) -> Option<String> {
    v.get(name)?.str().map(String::from)
}

fn address(v: &Json, name: &str) -> Option<Address> {
    hex::address(v.get(name)?.str()?)
}

fn list<T>(v: &Json, name: &str, read: impl Fn(&Json) -> Option<T>) -> Vec<T> {
    v.get(name).and_then(|l| l.array()).unwrap_or(&[]).iter().filter_map(read).collect()
}

impl Store {
    pub fn new() -> Store {
        let network = |name: &str, chain: u64| Network {
            name: String::from(name),
            chain,
            url: String::from("http://127.0.0.1:8545"),
        };
        Store {
            vault: Json::Null,
            has_phrase: false,
            accounts: Vec::new(),
            selected: 0,
            networks: vec![network("Yin", 496), network("Yin dev", 94646)],
            network: 0,
            tokens: Vec::new(),
            sites: Vec::new(),
            sent: Vec::new(),
            minutes: 15,
        }
    }

    pub fn read(v: &Json) -> Store {
        let mut out = Store::new();
        out.vault = v.get("vault").cloned().unwrap_or(Json::Null);
        out.has_phrase = v.get("hasPhrase") == Some(&Json::Bool(true));
        out.accounts = list(v, "accounts", |a| {
            let mut public = [0u8; 40];
            let given = a.get("public")?.bytes()?;
            if given.len() != 40 {
                return None;
            }
            public.copy_from_slice(&given);
            Some(Account {
                name: string(a, "name")?,
                address: address(a, "address")?,
                public,
                leaves: a.get("leaves")?.bytes()?,
                used: a.get("used")?.u64()?,
                index: a.get("index").and_then(|i| i.u64()).and_then(|i| u32::try_from(i).ok()),
            })
        });
        let networks = list(v, "networks", |n| {
            // Before its launch, the main network had another ID, which older wallets saved.
            let chain = n.get("chain")?.u64().map(|c| if c == 946 { 496 } else { c })?;
            Some(Network { name: string(n, "name")?, chain, url: string(n, "url")? })
        });
        if !networks.is_empty() {
            out.networks = networks;
        }
        out.tokens = list(v, "tokens", |t| {
            Some(Token {
                chain: t.get("chain")?.u64()?,
                address: address(t, "address")?,
                symbol: string(t, "symbol")?,
                decimals: u8::try_from(t.get("decimals")?.u64()?).ok()?,
            })
        });
        out.sites = list(v, "sites", |s| Some(Site { origin: string(s, "origin")?, account: address(s, "account")? }));
        out.sent = list(v, "sent", |s| {
            Some(Sent {
                chain: s.get("chain")?.u64()?,
                from: address(s, "from")?,
                hash: string(s, "hash")?,
                what: string(s, "what")?,
                time: s.get("time")?.u64()?,
            })
        });
        let place = |name: &str, len: usize| {
            let i = v.get(name).and_then(|s| s.u64()).unwrap_or(0) as usize;
            if i < len { i } else { 0 }
        };
        out.selected = place("selected", out.accounts.len());
        out.network = place("network", out.networks.len());
        out.minutes = v.get("minutes").and_then(|m| m.u64()).unwrap_or(15).clamp(1, 24 * 60);
        out
    }

    pub fn show(&self) -> Json {
        let mut accounts = Vec::new();
        for a in &self.accounts {
            accounts.push(object(vec![
                ("name", text(&a.name)),
                ("address", data(&a.address)),
                ("public", data(&a.public)),
                ("leaves", data(&a.leaves)),
                ("used", quantity(a.used)),
                ("index", a.index.map_or(Json::Null, |i| quantity(i as u64))),
            ]));
        }
        let mut networks = Vec::new();
        for n in &self.networks {
            networks.push(object(vec![("name", text(&n.name)), ("chain", quantity(n.chain)), ("url", text(&n.url))]));
        }
        let mut tokens = Vec::new();
        for t in &self.tokens {
            tokens.push(object(vec![
                ("chain", quantity(t.chain)),
                ("address", data(&t.address)),
                ("symbol", text(&t.symbol)),
                ("decimals", quantity(t.decimals as u64)),
            ]));
        }
        let mut sites = Vec::new();
        for s in &self.sites {
            sites.push(object(vec![("origin", text(&s.origin)), ("account", data(&s.account))]));
        }
        let mut sent = Vec::new();
        for s in &self.sent {
            sent.push(object(vec![
                ("chain", quantity(s.chain)),
                ("from", data(&s.from)),
                ("hash", text(&s.hash)),
                ("what", text(&s.what)),
                ("time", quantity(s.time)),
            ]));
        }
        object(vec![
            ("vault", self.vault.clone()),
            ("hasPhrase", Json::Bool(self.has_phrase)),
            ("accounts", Json::Array(accounts)),
            ("selected", number(self.selected as u64)),
            ("networks", Json::Array(networks)),
            ("network", number(self.network as u64)),
            ("tokens", Json::Array(tokens)),
            ("sites", Json::Array(sites)),
            ("sent", Json::Array(sent)),
            ("minutes", number(self.minutes)),
        ])
    }

    pub fn account(&self) -> Option<&Account> {
        self.accounts.get(self.selected)
    }

    pub fn net(&self) -> &Network {
        &self.networks[self.network]
    }

    pub fn site(&self, origin: &str) -> Option<&Site> {
        self.sites.iter().find(|s| s.origin == origin && self.accounts.iter().any(|a| a.address == s.account))
    }

    pub fn tokens_here(&self) -> Vec<Token> {
        let chain = self.net().chain;
        self.tokens.iter().filter(|t| t.chain == chain).cloned().collect()
    }
}

/// What the password protects: the recovery phrase and the keys from files.
#[derive(Clone)]
pub struct Secret {
    pub entropy: Option<[u8; 32]>,
    pub seeds: Vec<(Address, [u8; 32])>,
}

impl Secret {
    pub fn read(v: &Json) -> Option<Secret> {
        let entropy = match v.get("entropy") {
            Some(Json::Null) | None => None,
            Some(e) => Some(hex::hash(e.str()?)?),
        };
        let mut seeds = Vec::new();
        for (a, s) in v.get("seeds")?.fields()? {
            seeds.push((hex::address(a)?, hex::hash(s.str()?)?));
        }
        Some(Secret { entropy, seeds })
    }

    pub fn show(&self) -> Json {
        let mut seeds = Vec::new();
        for (a, s) in &self.seeds {
            seeds.push((hex::encode0x(a), data(s)));
        }
        object(vec![
            ("entropy", self.entropy.as_ref().map_or(Json::Null, |e| data(e))),
            ("seeds", Json::Object(seeds)),
        ])
    }

    pub fn seed(&self, a: &Account) -> Option<[u8; 32]> {
        match a.index {
            Some(i) => Some(phrase::seed(self.entropy.as_ref()?, i)),
            None => self.seeds.iter().find(|s| s.0 == a.address).map(|s| s.1),
        }
    }
}
