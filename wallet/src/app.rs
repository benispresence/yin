//! The wallet's logic. It gets events (a click, an answer from the node, the
//! time) and gives back effects (a screen, a request, something to save). It
//! does nothing by itself, so a test can play every situation.

use crate::account::{address_of, Address, H256, COLLECTIONS, IMAGES, MARKET, MAX_DAYS, MEME, NAMES, NEW_IMAGES, POSITIONS, PROFILES, ROUTER, STAKING, TIME, WYIN};
use crate::crypto::keccak::keccak256;
use crate::crypto::leansphincs::{PrivateKey, Profile};
use crate::crypto::sha2::sha256;
use crate::html::{self, parse_units, units};
use crate::json::{self, abi_text, data, number, object, quantity, text, Json};
use crate::meme::{self, Act};
use crate::memes::{self, Battle, Meme};
use crate::nfts::{self, Named, Thing};
use crate::provider;
use crate::screens;
use crate::store::{Account, Network, Secret, Sent, Site, Store, Token, LIMIT};
use crate::trade::{self, Call, Part, Swap, YIN};
use crate::u256::U256;
use crate::{cid, goods, hex, phrase, wallet, wiki};

/// Where the wallet is.
#[derive(Clone, PartialEq)]
pub enum Screen {
    Welcome,
    Create,
    Words,
    Check,
    Restore,
    Import,
    Unlock,
    /// Something that takes a moment.
    Wait(&'static str),
    Home,
    Tokens,
    /// The account's stakes, and starting one.
    Stakes,
    Stake,
    /// One stake, lending it to a validator, and giving it away.
    One(u64),
    Lend(u64),
    Give(u64),
    /// The battle of the memes, and one of them.
    Memes,
    Meme(u64),
    /// The owner's NFTs and those for sale, one of them, and getting a name.
    Nfts,
    Nft(Address, u64),
    Name,
    Send,
    Swap,
    Review,
    Receive,
    Accounts,
    AddToken,
    Settings,
    Networks,
    Sites,
    ShowSecret,
    Secret(String),
    Connect,
    Watch,
    /// A topic of the wiki, or all of them if it is empty.
    Wiki(&'static str),
}

/// A transaction that the owner may sign.
pub struct Draft {
    pub to: Option<Address>,
    pub value: U256,
    pub data: Vec<u8>,
    /// The token and the amount, if this sends one.
    pub token: Option<(Token, U256, Address)>,
    /// Sends all that is left after the fee.
    pub all: bool,
    pub quote: Option<Quote>,
    /// Why it can't be sent.
    pub problem: Option<String>,
    /// A swap that the owner wants. The node finds the way for it.
    pub wish: Option<Wish>,
    /// Approvals that come first, in the same transaction.
    pub before: Vec<Call>,
}

pub struct Wish {
    pub give: Token,
    pub get: Token,
    pub amount: U256,
    /// What it comes to by the node's word. The least that comes out is in the
    /// call that the owner signs.
    pub about: U256,
    pub least: U256,
    /// How much worse the price is than for a small swap, in hundredths of a
    /// percent. None if the node can't tell.
    pub impact: Option<u64>,
}

/// What the swap in the form comes to by the node's word, while the owner types.
pub struct Glimpse {
    pub give: Address,
    pub get: Address,
    pub amount: U256,
    /// None until there is an answer.
    pub got: Option<U256>,
    pub impact: Option<u64>,
    pub burned: Option<U256>,
    pub problem: Option<String>,
}

/// The YIN that stays when the owner swaps as much as there is, for the fee.
const FOR_FEES: u64 = 10_000_000_000_000_000;

/// How the node's methods for swaps name a token.
fn swap_name(a: &Address) -> Json {
    if *a == YIN { text("YIN") } else { data(a) }
}

/// By how much the price may move until a block has a swap, in hundredths of a
/// percent.
const SLIPPAGE: u64 = 50;
const SWAP_FIELDS: [&str; 3] = ["give", "get", "amount"];

impl Wish {
    /// Makes the calls for the swap from the node's answer, with the gas for
    /// each. Whatever the node says, they give no more than the amount, and get
    /// no less than what the owner sees.
    fn calls(&mut self, me: &Address, now: u64, v: &Json) -> Result<(Vec<Call>, Vec<u64>), String> {
        let incomplete = || String::from("The node's answer is not complete.");
        let part = |p: &Json| Some(Part { amount: p.get("amount")?.u256()?, path: p.get("path")?.bytes()? });
        let parts: Option<Vec<Part>> = v.get("parts").and_then(|l| l.array()).map_or(Some(Vec::new()), |l| l.iter().map(part).collect());
        let parts = parts.filter(|p| !p.is_empty() && p.len() <= 8).ok_or_else(incomplete)?;
        // Without a limit to the sizes, a sum could begin again at zero.
        let small = parts.iter().all(|p| p.amount.bits() <= 200 && p.path.len() <= 200);
        let sum = parts.iter().fold(U256::ZERO, |sum, p| sum.wadd(p.amount));
        let got = v.get("got").and_then(|g| g.u256()).filter(|g| g.bits() <= 200).ok_or_else(incomplete)?;
        if !small || sum != self.amount {
            return Err(incomplete());
        }
        if let Some(why) = v.get("problem").and_then(|p| p.str()) {
            return Err(format!("This swap would fail: {}.", why));
        }
        self.about = got;
        self.least = got.wmul(U256::from_u64(10_000 - SLIPPAGE)).div(U256::from_u64(10_000));
        self.impact = v.get("impactBps").and_then(|i| i.u64());
        let swap = Swap {
            exact_in: true,
            give: self.give.address,
            get: self.get.address,
            parts,
            limit: self.least,
            to: *me,
            deadline: now + trade::PATIENCE,
        };
        let mut calls = Vec::new();
        if self.give.address != YIN {
            let allowed = v.get("allowance").and_then(|a| a.u256()).unwrap_or(U256::ZERO);
            // As the node does it: some tokens want nothing in between.
            if allowed < self.amount {
                if !allowed.is_zero() {
                    calls.push(trade::approve(&self.give.address, &ROUTER, U256::ZERO));
                }
                calls.push(trade::approve(&self.give.address, &ROUTER, self.amount));
            }
        }
        calls.push(swap.call());
        let gas = v.get("gas").and_then(|g| g.array()).map(|l| l.iter().filter_map(|g| g.u64()).collect::<Vec<u64>>());
        let gas = gas.filter(|g| g.len() == calls.len()).ok_or_else(incomplete)?;
        Ok((calls, gas))
    }
}

pub struct Quote {
    /// The account and the network that this is for.
    pub from: Address,
    pub chain: u64,
    /// For each call.
    pub gas: Vec<u64>,
    pub tip: U256,
    pub price: U256,
    pub nonce: u64,
    pub total_gas: u64,
    pub most: U256,
    pub balance: U256,
    /// Whether the recipient has never sent anything.
    pub fresh: bool,
    pub contract: bool,
    /// The recipient's symbol and decimals, if it is a token.
    pub token: Option<(String, u8)>,
    pub time: Option<TimeNote>,
    /// The meme that this is about, and when the round ends.
    pub meme: Option<(Meme, u64)>,
    /// The NFT that this is about, or the offer: what for, and how much.
    pub thing: Option<Thing>,
    pub offer: Option<(String, U256)>,
}

/// A stake of the account that validates, or did until its bond is back.
#[derive(Clone)]
pub struct Bond {
    pub id: u64,
    pub validator: u64,
    /// The account runs this validator itself.
    pub own: bool,
    pub fee: u64,
    pub bond: U256,
    pub earned: U256,
    /// "waiting", "active", "closing", "free" or "burned".
    pub state: String,
    pub last_time: u64,
    pub free_time: u64,
}

/// A validator that a stake could be lent to.
#[derive(Clone)]
pub struct Validator {
    pub index: u64,
    pub operator: Address,
    pub fee: u64,
    pub bond: U256,
    pub state: String,
}

/// A stake of the account.
#[derive(Clone)]
pub struct Stake {
    pub id: u64,
    pub amount: U256,
    pub days: u64,
    /// When it is over.
    pub end: u64,
    /// "pending", "active", "finished" or "late".
    pub state: String,
    pub payout: U256,
    pub penalty: U256,
    /// What ending it pays now.
    pub value: U256,
    /// It has validated, so it can't end early.
    pub locked: bool,
    /// What it earns now in 365 days, in hundredths of a percent.
    pub rate: u64,
}

/// What the node says about a transaction that starts or ends a stake.
pub enum TimeNote {
    Start { days: u64, end: u64, shares: U256, bonus: u64, daily: U256, lost: u64 },
    End(Stake),
    /// Lending it to a validator.
    Join(Stake, Option<Validator>),
    /// What it earns from blocks, or its bond.
    Leave(Bond),
    Claim(Bond),
    Withdraw(Bond),
    Give(Stake, Address),
}

/// What a transaction does with a stake.
pub enum TimeCall {
    Start(u64),
    End(u64),
    /// The validator, and the stake.
    Join(u64, u64),
    Leave(u64),
    Claim(u64),
    Withdraw(u64),
    /// From whom, to whom, and the stake.
    Give(Address, Address, u64),
}

impl Draft {
    fn new(to: Option<Address>, value: U256, data: Vec<u8>) -> Draft {
        Draft { to, value, data, token: None, all: false, quote: None, problem: None, wish: None, before: Vec::new() }
    }

    /// Its calls as frames.
    fn frames(&self, key: &wallet::Public, value: U256, gas: &[u64]) -> Vec<crate::tx::Frame> {
        let mut calls: Vec<(Option<Address>, U256, Vec<u8>, u64)> = Vec::new();
        for (c, gas) in self.before.iter().zip(gas) {
            calls.push((Some(c.to), c.value, c.data.clone(), *gas));
        }
        calls.push((self.to, value, self.data.clone(), gas.last().copied().unwrap_or(0)));
        wallet::batch(key, calls)
    }

    /// Who gets what this sends. For tokens and stakes, that isn't whom
    /// the transaction calls.
    pub fn recipient(&self) -> Option<Address> {
        match (&self.token, self.time_call()) {
            (Some(t), _) => Some(t.2),
            (None, Some(TimeCall::Give(_, to, _))) => Some(to),
            _ => match self.good() {
                Some(goods::Act::Give { to, .. }) => Some(to),
                _ => self.to,
            },
        }
    }

    /// What this does with memes or pictures.
    pub fn act(&self) -> Option<Act> {
        Act::read(&Call { to: self.to?, value: self.value, data: self.data.clone() })
    }

    /// What this does with names or NFTs. If it calls a contract that is none of
    /// Yin's own, the node has to know that one as a collection.
    pub fn good(&self) -> Option<goods::Act> {
        let act = goods::Act::read(&Call { to: self.to?, value: self.value, data: self.data.clone() })?;
        // What gives stakes away is known already.
        if self.time_call().is_some() { None } else { Some(act) }
    }

    pub fn time_call(&self) -> Option<TimeCall> {
        let at = self.to.filter(|a| *a == TIME || *a == STAKING)?;
        if self.data.len() < 36 || self.data.len() % 32 != 4 {
            return None;
        }
        let words: Vec<U256> = self.data[4..].chunks(32).map(U256::from_be).collect();
        let selector = [self.data[0], self.data[1], self.data[2], self.data[3]];
        // An address has no more than 160 bits.
        let party = |w: &U256| if w.bits() <= 160 { Some(w.to_address()) } else { None };
        match (at == TIME, selector, words.as_slice()) {
            (true, STAKE_START, [v]) => Some(TimeCall::Start(v.to_u64()?)),
            (true, STAKE_END, [v]) => Some(TimeCall::End(v.to_u64()?)),
            // The safe one may carry data for the recipient.
            (true, GIVE, [from, to, id]) | (true, GIVE_SAFELY | GIVE_WITH_DATA, [from, to, id, ..]) => {
                Some(TimeCall::Give(party(from)?, party(to)?, id.to_u64()?))
            }
            (false, JOIN, [validator, id]) => Some(TimeCall::Join(validator.to_u64()?, id.to_u64()?)),
            (false, LEAVE, [id]) => Some(TimeCall::Leave(id.to_u64()?)),
            (false, CLAIM, [id]) => Some(TimeCall::Claim(id.to_u64()?)),
            (false, WITHDRAW, [id]) => Some(TimeCall::Withdraw(id.to_u64()?)),
            _ => None,
        }
    }
}

/// What a website asks for.
pub struct Ask {
    pub id: String,
    pub origin: String,
    pub method: String,
    pub params: Vec<Json>,
}

pub struct Item {
    pub hash: String,
    pub block: u64,
    pub time: u64,
    pub what: String,
    pub other: Option<Address>,
    pub amount: String,
    pub ok: bool,
}

/// NFTs: the owner's, those for sale, new ones, and the one on the screen.
pub struct Goods {
    pub mine: Vec<Thing>,
    pub sale: Vec<Thing>,
    pub new: Vec<Thing>,
    pub shown: Option<Thing>,
}

/// The picture of an NFT: when the wallet asked for it, how often, and its file.
struct Art {
    chain: u64,
    at: Address,
    id: u64,
    asked: u64,
    tries: u64,
    file: Option<H256>,
}

/// What the node said last.
#[derive(Default)]
pub struct Seen {
    pub balance: Option<U256>,
    pub block: Option<u64>,
    pub items: Vec<Item>,
    pub tokens: Vec<(Address, U256)>,
    pub stakes: Vec<Stake>,
    pub bonds: Vec<Bond>,
    pub battle: Option<Battle>,
    /// The memes that the owner has committed to, and the one on the screen.
    pub mine: Vec<Meme>,
    pub shown: Option<Meme>,
    pub goods: Option<Goods>,
    /// The name that the account goes by, and its profile picture.
    pub profile: (Option<String>, Option<(Address, u64)>),
    pub problem: Option<String>,
}

/// What an answer from the node is for.
#[derive(Clone)]
enum Purpose {
    Refresh(Address, u64),
    Quote,
    Glimpse,
    /// The battle for an account on a chain, and maybe one meme.
    Memes(Address, u64),
    /// Which pictures tokens have in the registry.
    Coins(Vec<Address>),
    Picture(H256),
    /// NFTs for an account on a chain, the picture of one, and what a name leads to.
    Goods(Address, u64),
    Art(u64, Address, u64),
    Name,
    /// The address of a name, for what the owner does with it.
    Resolve(&'static str),
    /// What was sent, and its hash.
    Submit(String, String),
    Token(Address),
    Network(Network),
    Forward(String),
}

pub struct App {
    pub now: u64,
    /// "popup", "tab", "ask", "phone" or "background".
    pub role: String,
    pub store: Store,
    secret: Option<Secret>,
    /// When the wallet locks itself.
    until: u64,
    pub screen: Screen,
    pub said: Option<(bool, String)>,
    pub seen: Seen,
    pub draft: Option<Draft>,
    pub glimpse: Option<Glimpse>,
    /// The pictures of the owner's tokens, as the registry has them.
    coins: Vec<(u64, Address, Option<H256>)>,
    /// The files that were asked for, when, and whether they came.
    pictures: Vec<(H256, u64, bool)>,
    arts: Vec<Art>,
    pub named: Option<Named>,
    /// A name that the owner sends to, and its address.
    pub resolved: Option<(String, Address)>,
    pub ask: Option<Ask>,
    /// What the fields hold when a screen comes back.
    pub fields: Vec<(String, String)>,
    /// The phrase of a wallet that is being made.
    pub fresh: Option<[u8; 32]>,
    password: String,
    waiting: Vec<(u64, Purpose)>,
    next_id: u64,
    last_refresh: u64,
    /// The screens to go back to from the wiki.
    trail: Vec<Screen>,
    out: Vec<Json>,
}

fn field<'a>(v: &'a Json, name: &str) -> &'a str {
    v.get(name).and_then(|f| f.str()).unwrap_or("")
}

fn call(method: &str, params: Vec<Json>) -> (String, Json) {
    (String::from(method), Json::Array(params))
}

/// The input of a contract's function whose arguments are addresses and numbers.
pub fn input(selector: [u8; 4], words: &[U256]) -> Vec<u8> {
    let mut out = selector.to_vec();
    for w in words {
        out.extend_from_slice(&w.to_be());
    }
    out
}

pub const TRANSFER: [u8; 4] = [0xa9, 0x05, 0x9c, 0xbb];
pub const APPROVE: [u8; 4] = [0x09, 0x5e, 0xa7, 0xb3];
pub const APPROVE_ALL: [u8; 4] = [0xa2, 0x2c, 0xb4, 0x65];
/// stakeStart(uint256) and stakeEnd(uint256) of the contract for stakes.
pub const STAKE_START: [u8; 4] = [0x67, 0x55, 0x92, 0xba];
pub const STAKE_END: [u8; 4] = [0xab, 0xd8, 0xa9, 0x00];
/// transferFrom(address,address,uint256), which gives a stake away.
pub const GIVE: [u8; 4] = [0x23, 0xb8, 0x72, 0xdd];
/// Both kinds of safeTransferFrom, which websites use.
pub const GIVE_SAFELY: [u8; 4] = [0x42, 0x84, 0x2e, 0x0e];
pub const GIVE_WITH_DATA: [u8; 4] = [0xb8, 0x8d, 0x4f, 0xde];
/// register(bytes32,uint256,uint256), which the node's own page is for.
pub const REGISTER: [u8; 4] = [0xc2, 0xd6, 0xb0, 0x20];
/// join(uint256,uint256), leave(uint256), claim(uint256) and withdraw(uint256)
/// of the contract of the validators.
pub const JOIN: [u8; 4] = [0x79, 0xe6, 0x6b, 0x46];
pub const LEAVE: [u8; 4] = [0x67, 0xdf, 0xd4, 0xc9];
pub const CLAIM: [u8; 4] = [0x37, 0x96, 0x07, 0xf5];
pub const WITHDRAW: [u8; 4] = [0x2e, 0x1a, 0x7d, 0x4d];
/// The shortest stake that can validate, in days.
pub const LEAST_DAYS: u64 = 364;
const BALANCE_OF: [u8; 4] = [0x70, 0xa0, 0x82, 0x31];
const SYMBOL: [u8; 4] = [0x95, 0xd8, 0x9b, 0x41];
const DECIMALS: [u8; 4] = [0x31, 0x3c, 0xe5, 0x67];

const TOO_LITTLE: &str = "The account has too little YIN for the amount and the fee.";

/// A quarter of the staked amount, rounded up, as contracts/YinValidating.sol asks.
pub fn least_bond(amount: U256) -> U256 {
    amount.wadd(U256::from_u64(3)).div(U256::from_u64(4))
}

fn eth_call(to: &Address, input: Vec<u8>) -> (String, Json) {
    call("eth_call", vec![object(vec![("to", data(to)), ("data", data(&input))]), text("latest")])
}

fn read_stake(v: &Json) -> Option<Stake> {
    let n = |name: &str| v.get(name).and_then(|x| x.u256());
    Some(Stake {
        id: n("id")?.to_u64()?,
        amount: n("amount")?,
        days: n("days")?.to_u64()?,
        end: n("endTime")?.to_u64()?,
        state: String::from(field(v, "state")),
        payout: n("payout")?,
        penalty: n("penalty")?,
        value: n("value")?,
        locked: v.get("lockedUntilDay").is_some_and(|d| !d.is_null()),
        rate: n("yearlyYieldBps").and_then(|r| r.to_u64()).unwrap_or(0),
    })
}

fn read_bond(v: &Json) -> Option<Bond> {
    let n = |name: &str| v.get(name).and_then(|x| x.u256());
    Some(Bond {
        id: n("id")?.to_u64()?,
        validator: n("validator")?.to_u64()?,
        own: v.get("own") == Some(&Json::Bool(true)),
        fee: n("feeBps")?.to_u64()?,
        bond: n("bond")?,
        earned: n("earned")?,
        state: String::from(field(v, "state")),
        last_time: n("lastTime")?.to_u64()?,
        free_time: n("freeTime")?.to_u64()?,
    })
}

fn read_bonds(v: &Json) -> Vec<Bond> {
    v.array().unwrap_or(&[]).iter().filter_map(read_bond).collect()
}

fn read_stakes(v: &Json) -> Vec<Stake> {
    v.array().unwrap_or(&[]).iter().filter_map(read_stake).collect()
}

fn stake_of(list: &Json, id: u64) -> Option<Stake> {
    read_stakes(list).into_iter().find(|s| s.id == id)
}

fn bond_of(list: &Json, id: u64) -> Option<Bond> {
    read_bonds(list).into_iter().find(|b| b.id == id)
}

fn read_validator(v: &Json) -> Option<Validator> {
    let n = |name: &str| v.get(name).and_then(|x| x.u256());
    let slashed = v.get("slashedDay").is_some_and(|d| !d.is_null());
    let active = v.get("active") == Some(&Json::Bool(true));
    Some(Validator {
        index: n("index")?.to_u64()?,
        operator: hex::address(field(v, "operator"))?,
        fee: n("feeBps")?.to_u64()?,
        bond: n("bond")?,
        state: String::from(if slashed { "slashed" } else if active { "active" } else { "not active" }),
    })
}

fn read_time_quote(v: &Json, days: u64) -> Option<TimeNote> {
    let n = |name: &str| v.get(name).and_then(|x| x.u256());
    Some(TimeNote::Start {
        days,
        end: n("endTime")?.to_u64()?,
        shares: n("shares")?,
        bonus: n("bonusBps")?.to_u64()?,
        daily: n("dayPayout")?,
        lost: n("penaltyDays")?.to_u64()?,
    })
}

/// Handles an event and returns the effects, both as JSON.
pub fn handle(wallet: &mut Option<App>, event: &[u8]) -> String {
    let event = match std::str::from_utf8(event).ok().and_then(json::parse) {
        Some(e) => e,
        None => return String::from("[]"),
    };
    if field(&event, "type") == "start" {
        *wallet = Some(App::start(&event));
    }
    match wallet {
        Some(app) => app.on(&event),
        None => String::from("[]"),
    }
}

impl App {
    fn start(event: &Json) -> App {
        let store = Store::read(event.get("store").unwrap_or(&Json::Null));
        let mut app = App {
            now: 0,
            role: String::from(field(event, "role")),
            store,
            secret: None,
            until: 0,
            screen: Screen::Welcome,
            said: None,
            seen: Seen::default(),
            draft: None,
            glimpse: None,
            coins: Vec::new(),
            pictures: Vec::new(),
            arts: Vec::new(),
            named: None,
            resolved: None,
            ask: None,
            fields: Vec::new(),
            fresh: None,
            password: String::new(),
            waiting: Vec::new(),
            next_id: 1,
            last_refresh: 0,
            trail: Vec::new(),
            out: Vec::new(),
        };
        let now = event.get("now").and_then(|n| n.u64()).unwrap_or(0);
        if let Some(s) = event.get("session") {
            app.until = s.get("until").and_then(|u| u.u64()).unwrap_or(0);
            if now < app.until {
                app.secret = s.get("secret").and_then(Secret::read);
            }
        }
        if let Some(a) = event.get("ask").filter(|a| !a.is_null()) {
            app.ask = Some(Ask {
                id: String::from(field(a, "id")),
                origin: String::from(field(a, "origin")),
                method: String::from(field(a, "method")),
                params: a.get("params").and_then(|p| p.array()).unwrap_or(&[]).to_vec(),
            });
        }
        app
    }

    // Effects

    fn effect(&mut self, name: &str, value: Json) {
        self.out.push(object(vec![(name, value)]));
    }

    pub fn save(&mut self) {
        let store = self.store.show();
        self.effect("save", store);
    }

    /// Keeps the wallet open for a while from now.
    fn stay_open(&mut self) {
        let until = self.now + 60 * self.store.minutes;
        if let Some(s) = &self.secret {
            if until > self.until + 20 || until + 20 < self.until {
                self.until = until;
                let session = object(vec![("until", number(until)), ("secret", s.show())]);
                self.effect("session", session);
            }
        }
    }

    fn lock(&mut self) {
        self.secret = None;
        self.until = 0;
        self.draft = None;
        self.glimpse = None;
        self.fields = Vec::new();
        self.password = String::new();
        self.fresh = None;
        self.trail = Vec::new();
        self.effect("session", Json::Null);
        self.screen = Screen::Unlock;
    }

    fn say(&mut self, good: bool, what: &str) {
        self.said = Some((good, String::from(what)));
    }

    /// Asks the node several things at once.
    fn ask_node(&mut self, purpose: Purpose, url: &str, calls: Vec<(String, Json)>) {
        let mut list = Vec::new();
        for (i, (method, params)) in calls.into_iter().enumerate() {
            list.push(object(vec![
                ("jsonrpc", text("2.0")),
                ("id", number(i as u64)),
                ("method", text(&method)),
                ("params", params),
            ]));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.waiting.push((id, purpose));
        let body = Json::Array(list).show();
        self.effect("rpc", object(vec![("id", number(id)), ("url", text(url)), ("body", text(&body))]));
    }

    fn ask_net(&mut self, purpose: Purpose, calls: Vec<(String, Json)>) {
        let url = self.store.net().url.clone();
        self.ask_node(purpose, &url, calls);
    }

    /// Forwards a website's question to the node, for `provider`.
    pub fn forward(&mut self, id: &str, method: &str, params: Vec<Json>) {
        self.ask_net(Purpose::Forward(String::from(id)), vec![call(method, params)]);
    }

    pub fn answer(&mut self, id: &str, result: Result<Json, (i64, String)>) {
        let mut fields = vec![("id", text(id))];
        match result {
            Ok(v) => fields.push(("result", v)),
            Err((code, message)) => fields.push((
                "error",
                object(vec![("code", Json::Number(format!("{}", code))), ("message", text(&message))]),
            )),
        }
        self.effect("answer", object(fields));
    }

    pub fn ask_owner(&mut self, id: &str, origin: &str, method: &str, params: Vec<Json>) {
        let ask = object(vec![
            ("id", text(id)),
            ("origin", text(origin)),
            ("method", text(method)),
            ("params", Json::Array(params)),
        ]);
        self.effect("ask", ask);
    }

    // Events

    fn on(&mut self, event: &Json) -> String {
        self.now = event.get("now").and_then(|n| n.u64()).unwrap_or(self.now);
        let kind = field(event, "type");
        if self.role == "background" {
            match kind {
                "start" => {}
                "provider" => provider::request(self, event),
                "http" => self.on_http(event),
                "alarm" => {
                    // A wallet that nobody uses must not stay open.
                    let until = event.get("session").and_then(|s| s.get("until")).and_then(|u| u.u64());
                    if until.is_some_and(|u| u <= self.now) {
                        self.effect("session", Json::Null);
                    }
                }
                _ => {}
            }
            return Json::Array(std::mem::take(&mut self.out)).show();
        }
        let before = self.screen.clone();
        let mut draw = true;
        match kind {
            "start" => {
                self.screen = self.first_screen();
                self.enter();
            }
            "do" => {
                self.said = None;
                self.stay_open();
                self.on_do(event);
            }
            "http" => self.on_http(event),
            "sealed" => self.on_sealed(event),
            "opened" => self.on_opened(event),
            "later" => self.on_later(event),
            "locked" => self.on_sign(event),
            "store" => {
                self.store = Store::read(event.get("store").unwrap_or(&Json::Null));
                draw = matches!(
                    self.screen,
                    Screen::Home | Screen::Tokens | Screen::Stakes | Screen::One(_) | Screen::Accounts | Screen::Sites
                );
            }
            // Another window of the wallet locked or unlocked it.
            "session" => match event.get("session").and_then(|s| s.get("secret")).and_then(Secret::read) {
                Some(s) => {
                    let until = event.get("session").and_then(|s| s.get("until")).and_then(|u| u.u64());
                    self.until = until.unwrap_or(self.until);
                    self.secret = Some(s);
                    draw = self.screen == Screen::Unlock;
                    if draw {
                        self.screen = self.first_screen();
                        self.enter();
                    }
                }
                None if self.secret.is_some() => self.lock(),
                None => draw = false,
            },
            "tick" => {
                draw = false;
                // A new wallet has no deadline until its vault is made.
                if self.secret.is_some() && !self.store.vault.is_null() && self.now >= self.until {
                    self.lock();
                    draw = true;
                } else if matches!(self.screen, Screen::Home | Screen::Tokens | Screen::Swap | Screen::Memes | Screen::Meme(_) | Screen::Nfts | Screen::Nft(..)) && self.now >= self.last_refresh + 4 {
                    self.refresh();
                    if self.screen == Screen::Swap {
                        self.look();
                    }
                }
            }
            _ => draw = false,
        }
        if draw {
            let secret = matches!(self.screen, Screen::Words | Screen::Check | Screen::Restore | Screen::Secret(_));
            let page = screens::draw(self).show();
            let new = before != self.screen;
            let view = object(vec![("html", text(&page)), ("new", Json::Bool(new)), ("secret", Json::Bool(secret))]);
            self.effect("view", view);
        }
        // What takes long comes after the screen that says so.
        let (views, rest): (Vec<Json>, Vec<Json>) =
            std::mem::take(&mut self.out).into_iter().partition(|e| e.get("view").is_some());
        let mut all = views;
        all.extend(rest);
        Json::Array(all).show()
    }

    fn first_screen(&self) -> Screen {
        if self.store.vault.is_null() {
            return Screen::Welcome;
        }
        if self.secret.is_none() {
            return Screen::Unlock;
        }
        match &self.ask {
            None => Screen::Home,
            Some(a) => match a.method.as_str() {
                "eth_requestAccounts" | "wallet_requestPermissions" => Screen::Connect,
                "wallet_watchAsset" => Screen::Watch,
                _ => Screen::Review,
            },
        }
    }

    /// Asks for what a screen shows.
    fn enter(&mut self) {
        match self.screen {
            Screen::Home | Screen::Tokens | Screen::Stakes | Screen::One(_) | Screen::Memes | Screen::Meme(_) | Screen::Nfts | Screen::Nft(..) => self.refresh(),
            Screen::Review if self.ask.is_some() && self.draft.is_none() => self.read_ask(),
            Screen::Watch => {
                let token = self.ask.as_ref().and_then(|a| a.params.first()).and_then(|p| p.get("options"));
                match token.and_then(|o| hex::address(field(o, "address"))) {
                    Some(a) => self.look_up_token(a),
                    None => self.refuse(-32602, "the token's address is not valid"),
                }
            }
            _ => {}
        }
    }

    fn go(&mut self, to: Screen) {
        self.screen = to;
        self.enter();
    }

    /// Whether the wiki can open over this screen, to come back to it later. Not
    /// from one that shows a secret or waits for an answer.
    pub fn can_read(&self) -> bool {
        self.ask.is_none()
            && !matches!(
                self.screen,
                Screen::Create
                    | Screen::Words
                    | Screen::Check
                    | Screen::Restore
                    | Screen::Import
                    | Screen::Unlock
                    | Screen::Wait(_)
                    | Screen::Review
                    | Screen::ShowSecret
                    | Screen::Secret(_)
                    | Screen::Connect
                    | Screen::Watch
            )
    }

    /// Opens a topic of the wiki, or the list of all.
    fn read_wiki(&mut self, topic: &str) {
        let to = match wiki::named(topic) {
            Some(name) => Screen::Wiki(name),
            None if topic.is_empty() => Screen::Wiki(""),
            None => return,
        };
        if self.can_read() && self.screen != to && self.trail.len() < 100 {
            self.trail.push(std::mem::replace(&mut self.screen, to));
        }
    }

    fn me(&self) -> Option<Address> {
        match (&self.ask, &self.draft) {
            // A website's transaction comes from the account that it knows.
            (Some(a), _) if a.method == "eth_sendTransaction" => self.store.site(&a.origin).map(|s| s.account),
            _ => self.store.account().map(|a| a.address),
        }
    }

    pub fn sender(&self) -> Option<&Account> {
        let me = self.me()?;
        self.store.accounts.iter().find(|a| a.address == me)
    }

    fn refuse(&mut self, code: i64, why: &str) {
        if let Some(a) = self.ask.take() {
            self.answer(&a.id, Err((code, String::from(why))));
            self.effect("close", Json::Bool(true));
        }
    }

    fn on_do(&mut self, event: &Json) {
        let (name, value) = (field(event, "name"), field(event, "value"));
        let given = event.get("fields").unwrap_or(&Json::Null);
        let f = |n: &str| String::from(field(given, n).trim());
        // Without the password, only these do anything.
        let always = ["create", "wrote", "check", "restore", "import", "unlock", "go", "refuse", "tab"];
        if self.secret.is_none() && !always.contains(&name) {
            return;
        }
        match name {
            "go" if value == "wiki" => self.read_wiki(""),
            "go" if value.starts_with("wiki:") => self.read_wiki(value.trim_start_matches("wiki:")),
            // Back from the wiki, to where it was opened.
            "go" if value == "back" => {
                if matches!(self.screen, Screen::Wiki(_)) {
                    let to = self.trail.pop().unwrap_or_else(|| self.first_screen());
                    self.go(to);
                }
            }
            "go" => {
                self.trail = Vec::new();
                let to = match value {
                    "welcome" => Screen::Welcome,
                    "create" => Screen::Create,
                    "restore" => Screen::Restore,
                    "import" => Screen::Import,
                    "home" => Screen::Home,
                    "tokens" => Screen::Tokens,
                    "stakes" => Screen::Stakes,
                    "stake" => Screen::Stake,
                    "memes" => Screen::Memes,
                    "nfts" => Screen::Nfts,
                    "name" => Screen::Name,
                    "send" => Screen::Send,
                    "swap" => Screen::Swap,
                    "receive" => Screen::Receive,
                    "accounts" => Screen::Accounts,
                    "token" => Screen::AddToken,
                    "settings" => Screen::Settings,
                    "networks" => Screen::Networks,
                    "sites" => Screen::Sites,
                    "show" => Screen::ShowSecret,
                    _ => return,
                };
                let open = matches!(to, Screen::Welcome | Screen::Create | Screen::Restore | Screen::Import);
                // A wallet that exists can't be replaced by starting over.
                if (open && to != Screen::Import && !self.store.vault.is_null())
                    || (self.secret.is_none() && !(open && self.store.vault.is_null()))
                {
                    return;
                }
                // Back from its review, a swap is as it was.
                let same = to == Screen::Swap && self.screen == Screen::Review;
                if matches!(to, Screen::Send | Screen::Swap | Screen::Home | Screen::Stakes | Screen::Stake | Screen::Memes | Screen::Nfts | Screen::Name) {
                    self.named = None;
                    self.resolved = None;
                    self.draft = None;
                    if !same {
                        self.fields = Vec::new();
                        self.glimpse = None;
                    }
                }
                self.fresh = None;
                self.go(to);
            }
            "tab" => self.effect("tab", Json::Bool(true)),
            "create" => self.on_create(event, &f),
            "wrote" if self.fresh.is_some() => self.screen = Screen::Check,
            "words" if self.fresh.is_some() => self.screen = Screen::Words,
            "check" => {
                let entropy = match self.fresh {
                    Some(e) => e,
                    None => return,
                };
                let words = phrase::encode(&entropy);
                let right = |i: usize| f(&format!("word{}", i)).to_ascii_lowercase() == words[i];
                if self.asked_words().iter().all(|i| right(*i)) {
                    self.make("Making your key");
                } else {
                    self.say(false, "Those are not the right words. Look at what you wrote down.");
                }
            }
            "restore" => {
                if !self.store.vault.is_null() || !self.set_password(&f("password"), &f("again")) {
                    return;
                }
                match phrase::decode(&f("words")) {
                    Ok(e) => {
                        self.fresh = Some(e);
                        self.make("Finding your account");
                    }
                    Err(e) => self.say(false, &format!("This phrase can't be right: {}.", e)),
                }
            }
            "import" => self.on_import(&f),
            "unlock" => {
                self.password = f("password");
                let blob = self.store.vault.clone();
                let password = self.password.clone();
                self.effect("open", object(vec![("password", text(&password)), ("blob", blob), ("for", text("unlock"))]));
                self.screen = Screen::Wait("Unlocking");
            }
            "lock" => self.lock(),
            "refuse" => self.refuse(4001, "the owner of the wallet refused"),
            "connect" => {
                let account = hex::address(value).filter(|a| self.store.accounts.iter().any(|x| x.address == *a));
                if let (Some(account), Some(ask)) = (account, self.ask.take()) {
                    self.store.sites.retain(|s| s.origin != ask.origin);
                    self.store.sites.push(Site { origin: ask.origin.clone(), account });
                    self.save();
                    let result = match ask.method.as_str() {
                        "wallet_requestPermissions" => provider::permissions(&ask.origin, &account),
                        _ => Json::Array(vec![data(&account)]),
                    };
                    self.answer(&ask.id, Ok(result));
                    self.effect("close", Json::Bool(true));
                }
            }
            "watch" => {
                if let Some((token, ask)) = self.found_token().zip(self.ask.take()) {
                    self.add_token(token);
                    self.answer(&ask.id, Ok(Json::Bool(true)));
                    self.effect("close", Json::Bool(true));
                }
            }
            "disconnect" => {
                self.store.sites.retain(|s| s.origin != value);
                self.save();
            }
            "select" => {
                if let Some(i) = value.parse::<usize>().ok().filter(|i| *i < self.store.accounts.len()) {
                    self.store.selected = i;
                    self.seen = Seen::default();
                    self.save();
                    self.go(Screen::Home);
                }
            }
            "rename" => {
                let (i, name) = (self.store.selected, f("name"));
                if let Some(a) = self.store.accounts.get_mut(i).filter(|_| !name.is_empty() && name.len() <= 60) {
                    a.name = name;
                    self.save();
                }
            }
            "account" if self.store.has_phrase => {
                self.effect("later", text("account"));
                self.screen = Screen::Wait("Making the next account");
            }
            "send" => self.on_send(&f),
            "swap" => self.on_swap(&f),
            "swapping" if self.screen == Screen::Swap => {
                self.fields = SWAP_FIELDS.map(|n| (String::from(n), f(n))).to_vec();
                self.look();
            }
            "pick" | "flip" | "part" if self.screen == Screen::Swap => {
                self.change_swap(name, value);
                self.look();
            }
            "stake" => self.on_stake(&f),
            "unstake" => {
                if let Some(s) = self.held(value) {
                    self.call_stake(TIME, U256::ZERO, STAKE_END, &[U256::from_u64(s)]);
                }
            }
            "one" | "lend" | "give" => {
                if let Some(s) = self.held(value) {
                    self.draft = None;
                    self.fields = Vec::new();
                    self.go(match name {
                        "one" => Screen::One(s),
                        "lend" => Screen::Lend(s),
                        _ => Screen::Give(s),
                    });
                }
            }
            "meme" => {
                if let Ok(id) = value.parse::<u64>() {
                    self.draft = None;
                    self.seen.shown = None;
                    self.go(Screen::Meme(id));
                }
            }
            "commit" => {
                if let Screen::Meme(id) = self.screen {
                    match parse_units(&f("amount"), 18).filter(|v| !v.is_zero() && v.bits() <= 128) {
                        Some(amount) => self.call_meme(Act::Commit { id, amount }),
                        None => self.say(false, "The amount must be a number such as 1.5, with up to 18 decimal places."),
                    }
                }
            }
            "back" => {
                if let Screen::Meme(id) = self.screen {
                    if let Some(amount) = self.meme(id).map(|m| m.mine).filter(|v| !v.is_zero()) {
                        self.call_meme(Act::TakeBack { id, amount });
                    }
                }
            }
            "keep" => {
                if let Screen::Meme(id) = self.screen {
                    let found = self.meme(id).map(|m| (m.token, m.symbol.clone()));
                    if let Some((address, symbol)) = found {
                        self.add_token(Token { chain: self.store.net().chain, address, symbol: trade::symbol(&address, &symbol), decimals: 18 });
                        self.go(Screen::Tokens);
                    }
                }
            }
            "thing" => {
                if let Some((at, id)) = nfts::read_key(value) {
                    self.draft = None;
                    self.fields = Vec::new();
                    self.resolved = None;
                    self.go(Screen::Nft(at, id));
                }
            }
            "look-up" => {
                self.fields = vec![(String::from("name"), f("name"))];
                self.named = None;
                match goods::label(&f("name")) {
                    Ok(l) => self.ask_net(Purpose::Name, vec![call("eth_chainId", Vec::new()), call("yin_resolveName", vec![text(&l)])]),
                    Err(why) => self.say(false, &format!("{}.", why)),
                }
            }
            "register" => {
                let label = self.named.as_ref().filter(|n| n.is_free).and_then(|n| goods::label(&n.name).ok());
                if let Some((label, years)) = label.zip(value.parse().ok().filter(|y| (1..=goods::YEARS).contains(y))) {
                    self.call_good(Vec::new(), goods::Act::Register { label, years });
                }
            }
            _ if matches!(self.screen, Screen::Nft(..)) => self.on_thing(name, value, &f),
            "claim" | "leave" | "withdraw" => {
                if let Some(s) = self.held(value) {
                    let function = match name {
                        "claim" => CLAIM,
                        "leave" => LEAVE,
                        _ => WITHDRAW,
                    };
                    self.call_stake(STAKING, U256::ZERO, function, &[U256::from_u64(s)]);
                }
            }
            "join" => self.on_join(&f),
            "hand" => self.on_hand(&f),
            "sign" => {
                let ready = self.draft.as_ref().is_some_and(|d| d.quote.is_some() && d.problem.is_none());
                if ready && self.screen == Screen::Review {
                    self.effect("locked", text("sign"));
                    self.screen = Screen::Wait("Signing");
                }
            }
            "copy" => {
                self.effect("copy", text(value));
                self.say(true, "Copied.");
            }
            "token" => match hex::address(&f("address")) {
                Some(a) => self.look_up_token(a),
                None => self.say(false, "An address has 0x and 40 hexadecimal digits."),
            },
            "hide" => {
                if let Some(a) = hex::address(value) {
                    let chain = self.store.net().chain;
                    self.store.tokens.retain(|t| t.chain != chain || t.address != a);
                    self.save();
                }
            }
            "network" => {
                if let Some(i) = value.parse::<usize>().ok().filter(|i| *i < self.store.networks.len()) {
                    self.store.network = i;
                    self.seen = Seen::default();
                    self.save();
                }
            }
            "node" => {
                let url = String::from(f("url").trim_end_matches('/'));
                if !(url.starts_with("http://") || url.starts_with("https://")) || url.contains(char::is_whitespace) {
                    self.say(false, "A node's address starts with http:// or https://.");
                    return;
                }
                let name = if f("name").is_empty() { String::from("My network") } else { f("name") };
                let network = Network { name, chain: 0, url: url.clone() };
                self.ask_node(Purpose::Network(network), &url, vec![call("eth_chainId", Vec::new())]);
                self.say(true, "Asking the node…");
            }
            "minutes" => {
                if let Some(m) = f("minutes").parse::<u64>().ok().filter(|m| (1..=1440).contains(m)) {
                    self.store.minutes = m;
                    self.save();
                    self.stay_open();
                    self.say(true, "Saved.");
                }
            }
            "reveal" => {
                self.password = f("password");
                let (blob, password) = (self.store.vault.clone(), self.password.clone());
                let what = if f("what") == "key" { "key" } else { "phrase" };
                self.effect("open", object(vec![("password", text(&password)), ("blob", blob), ("for", text(what))]));
                self.screen = Screen::Wait("Checking the password");
            }
            _ => {}
        }
    }

    // Making a wallet

    fn set_password(&mut self, password: &str, again: &str) -> bool {
        if password.chars().count() < 8 {
            self.say(false, "The password needs at least 8 characters.");
        } else if password != again {
            self.say(false, "The two passwords are not the same.");
        } else {
            self.password = String::from(password);
            return true;
        }
        false
    }

    fn on_create(&mut self, event: &Json, f: &impl Fn(&str) -> String) {
        if !self.store.vault.is_null() || !self.set_password(&f("password"), &f("again")) {
            return;
        }
        match hex::hash(field(event, "random")) {
            Some(e) if e != [0; 32] => {
                self.fresh = Some(e);
                self.screen = Screen::Words;
            }
            _ => self.say(false, "This device gave no random numbers."),
        }
    }

    /// Which words of a new phrase the owner has to type again.
    pub fn asked_words(&self) -> [usize; 3] {
        let h = keccak256(&self.fresh.unwrap_or([0; 32]));
        [h[0] as usize % 8, 8 + h[1] as usize % 8, 16 + h[2] as usize % 8]
    }

    fn make(&mut self, what: &'static str) {
        self.effect("later", text("first"));
        self.screen = Screen::Wait(what);
    }

    /// Derives a key, which takes a moment, and what the wallet keeps of it.
    fn derive(seed: &[u8; 32], name: &str, index: Option<u32>) -> Account {
        let key = PrivateKey::generate(seed, Profile::Standard, 1);
        Account {
            name: String::from(name),
            address: address_of(&key.public()),
            public: key.public(),
            leaves: key.leaves(),
            used: 0,
            index,
        }
    }

    fn seal(&mut self) {
        let password = std::mem::take(&mut self.password);
        if let Some(s) = &self.secret {
            let plain = s.show().show();
            self.effect("seal", object(vec![("password", text(&password)), ("text", text(&plain))]));
        }
    }

    fn on_later(&mut self, event: &Json) {
        match field(event, "name") {
            "first" => {
                let entropy = match self.fresh.take() {
                    Some(e) if self.store.vault.is_null() => e,
                    _ => return,
                };
                self.store.accounts = vec![App::derive(&phrase::seed(&entropy, 0), "Account 1", Some(0))];
                self.store.selected = 0;
                self.store.has_phrase = true;
                self.secret = Some(Secret { entropy: Some(entropy), seeds: Vec::new() });
                self.seal();
            }
            "account" => {
                let entropy = match self.secret.as_ref().and_then(|s| s.entropy) {
                    Some(e) => e,
                    None => return,
                };
                let next = self.store.accounts.iter().filter_map(|a| a.index).max().map_or(0, |i| i + 1);
                let name = format!("Account {}", self.store.accounts.len() + 1);
                self.store.accounts.push(App::derive(&phrase::seed(&entropy, next), &name, Some(next)));
                self.store.selected = self.store.accounts.len() - 1;
                self.seen = Seen::default();
                self.save();
                self.go(Screen::Home);
            }
            _ => {}
        }
    }

    /// Takes a key file of `yin key new`, as the first account or as another.
    fn on_import(&mut self, f: &impl Fn(&str) -> String) {
        let first = self.store.vault.is_null();
        if (first && !self.set_password(&f("password"), &f("again"))) || (!first && self.secret.is_none()) {
            return;
        }
        let file = match json::parse(&f("file")) {
            Some(v) if field(&v, "kind") == "yin leansphincs key" => v,
            _ => return self.say(false, "This is not a Yin key file. It is a text that starts with a curly bracket."),
        };
        if field(&file, "profile") != "standard" {
            return self.say(false, "This is a validator's key. It belongs in a node, not in a wallet.");
        }
        let seed = match hex::hash(field(&file, "seed")) {
            Some(s) => s,
            None => return self.say(false, "The key file has no seed."),
        };
        let mut account = App::derive(&seed, "From a key file", None);
        if file.get("public").and_then(|p| p.bytes()).as_deref() != Some(&account.public[..]) {
            return self.say(false, "The key file is damaged: its seed and its public key don't match.");
        }
        account.used = file.get("used").and_then(|u| u.u64()).unwrap_or(0);
        // An account that moved to this key keeps its address.
        if let Some(a) = hex::address(field(&file, "account")) {
            account.address = a;
        }
        if self.store.accounts.iter().any(|a| a.address == account.address) {
            return self.say(false, "The wallet has this account already.");
        }
        let mut secret = self.secret.clone().unwrap_or(Secret { entropy: None, seeds: Vec::new() });
        secret.seeds.push((account.address, seed));
        if first {
            self.store.accounts.push(account);
            self.store.selected = 0;
            self.secret = Some(secret);
            self.screen = Screen::Wait("Saving");
            return self.seal();
        }
        // The password shows that the right one protects the new key too.
        self.password = f("password");
        self.fields = vec![(String::from("file"), f("file"))];
        let (blob, password) = (self.store.vault.clone(), self.password.clone());
        self.effect("open", object(vec![("password", text(&password)), ("blob", blob), ("for", text("import"))]));
        self.store.accounts.push(account);
        self.secret = Some(secret);
        self.screen = Screen::Wait("Saving");
    }

    fn on_sealed(&mut self, event: &Json) {
        self.store.vault = event.get("blob").cloned().unwrap_or(Json::Null);
        self.save();
        self.stay_open();
        self.fields = Vec::new();
        self.screen = self.first_screen();
        self.enter();
    }

    fn on_opened(&mut self, event: &Json) {
        let plain = event.get("text").and_then(|t| t.str()).and_then(json::parse);
        let secret = plain.as_ref().and_then(Secret::read);
        let what = String::from(field(event, "for"));
        let secret = match secret {
            Some(s) => s,
            None => {
                self.password = String::new();
                if what == "import" {
                    // The new key isn't in the vault, so it can't stay.
                    let lost = self.store.accounts.pop().map(|a| a.address);
                    if let Some(s) = self.secret.as_mut() {
                        s.seeds.retain(|x| Some(x.0) != lost);
                    }
                }
                self.screen = match what.as_str() {
                    "unlock" => Screen::Unlock,
                    "import" => Screen::Import,
                    _ => Screen::ShowSecret,
                };
                return self.say(false, "That is not the password.");
            }
        };
        match what.as_str() {
            "unlock" => {
                self.password = String::new();
                self.secret = Some(secret);
                self.stay_open();
                self.screen = self.first_screen();
                self.enter();
            }
            "import" => {
                self.store.selected = self.store.accounts.len() - 1;
                self.seen = Seen::default();
                self.seal();
            }
            "phrase" => {
                self.password = String::new();
                self.screen = match secret.entropy {
                    Some(e) => Screen::Secret(phrase::encode(&e).join(" ")),
                    None => Screen::ShowSecret,
                };
            }
            _ => {
                self.password = String::new();
                let file = self.store.account().and_then(|a| {
                    Some(object(vec![
                        ("kind", text("yin leansphincs key")),
                        ("profile", text("standard")),
                        ("public", data(&a.public)),
                        ("account", data(&a.address)),
                        ("seed", data(&secret.seed(a)?)),
                        ("used", quantity(a.used)),
                        ("votedSource", quantity(0)),
                        ("votedTarget", quantity(0)),
                        ("proposedHeight", quantity(0)),
                        ("proposedRound", quantity(0)),
                    ]))
                });
                self.screen = file.map_or(Screen::ShowSecret, |f| Screen::Secret(f.show()));
            }
        }
    }

    // The node

    fn refresh(&mut self) {
        let me = match self.store.account() {
            Some(a) => a.address,
            None => return,
        };
        self.last_refresh = self.now;
        // An answer that never came must not pile up.
        self.waiting.retain(|w| !matches!(w.1, Purpose::Refresh(..)));
        let mut calls = vec![
            call("eth_chainId", Vec::new()),
            call("eth_blockNumber", Vec::new()),
            call("eth_getBalance", vec![data(&me), text("latest")]),
            call("yin_getTransactions", vec![data(&me)]),
        ];
        for t in self.store.tokens_here() {
            calls.push(eth_call(&t.address, input(BALANCE_OF, &[U256::from_address(&me)])));
        }
        // Last, since a node without staking has no answer.
        calls.push(call("yin_stakes", vec![data(&me)]));
        calls.push(call("yin_bonds", vec![data(&me)]));
        calls.push(call("yin_profile", vec![data(&me)]));
        let chain = self.store.net().chain;
        self.ask_net(Purpose::Refresh(me, chain), calls);
        if let Screen::Memes | Screen::Meme(_) = self.screen {
            self.waiting.retain(|w| !matches!(w.1, Purpose::Memes(..)));
            let list = |which: &str| call("yin_memes", vec![text(which), data(&me)]);
            let mut calls = vec![call("eth_chainId", Vec::new()), list("battle"), list("mine")];
            if let Screen::Meme(id) = self.screen {
                calls.push(call("yin_meme", vec![quantity(id), data(&me)]));
            }
            self.ask_net(Purpose::Memes(me, chain), calls);
        }
        if let Screen::Nfts | Screen::Nft(..) = self.screen {
            self.waiting.retain(|w| !matches!(w.1, Purpose::Goods(..)));
            let mut calls = vec![call("eth_chainId", Vec::new()), call("yin_nfts", vec![data(&me)])];
            calls.push(call("yin_market", Vec::new()));
            calls.push(call("yin_collections", Vec::new()));
            if let Screen::Nft(at, id) = self.screen {
                calls.push(call("yin_nft", vec![data(&at), quantity(id)]));
            }
            self.ask_net(Purpose::Goods(me, chain), calls);
        }
        // Once for each token: a picture hardly ever changes.
        let new = |t: &Token| !self.coins.iter().any(|c| (c.0, c.1) == (chain, t.address));
        let new: Vec<Address> = self.store.tokens_here().iter().filter(|t| new(t)).map(|t| t.address).collect();
        if !new.is_empty() && !self.waiting.iter().any(|w| matches!(w.1, Purpose::Coins(_))) {
            let mut calls = vec![call("eth_chainId", Vec::new())];
            calls.extend(new.iter().map(|a| call("yin_image", vec![data(a)])));
            self.ask_net(Purpose::Coins(new), calls);
        }
        self.ask_pictures();
    }

    /// Asks for the files of the pictures that are on the screen or could be soon,
    /// a few at a time.
    fn ask_pictures(&mut self) {
        let known = self.seen.battle.iter().flat_map(|b| b.list.iter().take(20)).chain(&self.seen.mine).chain(&self.seen.shown);
        let signs = self.draft.iter().filter_map(|d| memes::file_of(&d.act()?));
        // With the token that has it, the node may get a file from others.
        let signs = signs.map(|f| (f, None));
        let known = known.filter_map(|m| Some((m.image?, Some(m.token))));
        let files: Vec<(H256, Option<Address>)> = signs.chain(known).chain(self.coins.iter().filter_map(|c| Some((c.2?, Some(c.1))))).collect();
        let mut some = self.waiting.iter().filter(|w| matches!(w.1, Purpose::Picture(_))).count();
        for (f, token) in files {
            // One that didn't come may be there soon after.
            if some >= 4 || self.pictures.iter().any(|p| p.0 == f && (p.2 || p.1 + 10 > self.now)) {
                continue;
            }
            self.pictures.retain(|p| p.0 != f);
            self.pictures.push((f, self.now, false));
            let mut params = vec![text(&cid::show(&f))];
            params.extend(token.map(|t| data(&t)));
            self.ask_net(Purpose::Picture(f), vec![call("eth_chainId", Vec::new()), call("yin_getImage", params)]);
            some += 1;
        }
    }

    /// Takes a picture if it is the file that the chain names, and no other.
    fn on_picture(&mut self, file: H256, answer: Option<&Result<Json, String>>) {
        let bytes = answer.and_then(|a| a.as_ref().ok()).and_then(|v| v.bytes()).filter(|b| sha256(b) == file);
        if let Some((b, kind)) = bytes.as_ref().and_then(|b| Some((b, cid::kind(b)?))) {
            if let Some(p) = self.pictures.iter_mut().find(|p| p.0 == file) {
                p.2 = true;
            }
            self.effect("picture", object(vec![("cid", text(&cid::show(&file))), ("kind", text(kind)), ("data", data(b))]));
        }
        self.ask_pictures();
    }

    pub fn has_picture(&self, file: &H256) -> bool {
        self.pictures.iter().any(|p| p.0 == *file && p.2)
    }

    /// The picture that the registry has for one of the owner's tokens.
    pub fn image_of(&self, token: &Address) -> Option<&H256> {
        let chain = self.store.net().chain;
        self.coins.iter().find(|c| (c.0, c.1) == (chain, *token)).and_then(|c| c.2.as_ref())
    }

    /// A meme that the node has told of.
    pub fn meme(&self, id: u64) -> Option<&Meme> {
        let known = self.seen.shown.iter().chain(&self.seen.mine).chain(self.seen.battle.iter().flat_map(|b| b.list.iter()));
        known.into_iter().find(|m| m.id == id)
    }

    fn call_meme(&mut self, act: Act) {
        let c = act.call();
        self.draft = Some(Draft::new(Some(c.to), c.value, c.data));
        self.ask_quote();
        self.screen = Screen::Review;
    }

    fn look_up_token(&mut self, token: Address) {
        self.fields = vec![(String::from("address"), hex::encode0x(&token))];
        self.ask_net(Purpose::Token(token), vec![
            call("eth_chainId", Vec::new()),
            eth_call(&token, SYMBOL.to_vec()),
            eth_call(&token, DECIMALS.to_vec()),
        ]);
    }

    /// The token that the node described, waiting for the owner's yes.
    pub fn found_token(&self) -> Option<Token> {
        let f = |n: &str| self.fields.iter().find(|x| x.0 == n).map(|x| x.1.as_str());
        Some(Token {
            chain: self.store.net().chain,
            address: hex::address(f("address")?)?,
            symbol: String::from(f("symbol")?),
            decimals: f("decimals")?.parse().ok()?,
        })
    }

    fn add_token(&mut self, token: Token) {
        self.store.tokens.retain(|t| t.chain != token.chain || t.address != token.address);
        self.store.tokens.push(token);
        self.fields = Vec::new();
        self.save();
    }

    fn on_http(&mut self, event: &Json) {
        let id = event.get("id").and_then(|i| i.u64()).unwrap_or(0);
        let purpose = match self.waiting.iter().position(|w| w.0 == id) {
            Some(i) => self.waiting.remove(i).1,
            None => return,
        };
        let body = event.get("body").and_then(|b| b.str()).and_then(json::parse);
        // The answers of a batch can come in any order.
        let answers: Option<Vec<Result<Json, String>>> = body.as_ref().and_then(|b| b.array()).map(|list| {
            let mut out: Vec<Result<Json, String>> = list.iter().map(|_| Err(String::from("no answer"))).collect();
            for a in list {
                let i = a.get("id").and_then(|i| i.u64()).unwrap_or(u64::MAX) as usize;
                if i < out.len() {
                    out[i] = match (a.get("result"), a.get("error")) {
                        (Some(v), None) => Ok(v.clone()),
                        (_, e) => Err(String::from(e.map_or("no answer", |e| field(e, "message")))),
                    };
                }
            }
            out
        });
        let answers = match answers {
            Some(a) if !a.is_empty() => a,
            _ => return self.on_silence(purpose),
        };
        let number = |i: usize| answers.get(i).and_then(|a| a.as_ref().ok()).and_then(|v| v.u256());
        // A node of another network must not pass for the chosen one.
        let elsewhere = number(0) != Some(U256::from_u64(self.store.net().chain));
        match purpose {
            Purpose::Forward(id) => {
                let full = body.as_ref().and_then(|b| b.array()).and_then(|l| l.first());
                let result = match full.and_then(|f| f.get("error")) {
                    Some(e) => {
                        let code = e.get("code").map(|c| c.show()).and_then(|c| c.parse().ok()).unwrap_or(-32603);
                        Err((code, String::from(field(e, "message"))))
                    }
                    None => answers[0].clone().map_err(|e| (-32603, e)),
                };
                self.answer(&id, result);
            }
            Purpose::Network(mut n) => match number(0).and_then(|c| c.to_u64()) {
                Some(chain) => {
                    n.chain = chain;
                    self.set_network(n);
                }
                None => self.say(false, "This address answers, but not as a node."),
            },
            // A submitted transaction names its chain itself.
            _ if elsewhere && !matches!(purpose, Purpose::Submit(..)) => {
                let name = self.store.net().name.clone();
                let what = format!("The node at this address isn't on the network {}.", name);
                match purpose {
                    Purpose::Quote => self.fail_quote(what),
                    Purpose::Glimpse => self.on_glimpse(&Err(what)),
                    _ => self.seen.problem = Some(what),
                }
            }
            Purpose::Refresh(me, chain) => {
                if self.store.account().map(|a| a.address) != Some(me) || self.store.net().chain != chain {
                    return;
                }
                self.seen.problem = None;
                self.seen.block = number(1).and_then(|b| b.to_u64());
                self.seen.balance = number(2);
                if let Some(Ok(h)) = answers.get(3) {
                    self.read_items(h, &me);
                }
                let mut held = Vec::new();
                for (i, t) in self.store.tokens_here().iter().enumerate() {
                    let v = answers.get(4 + i).and_then(|a| a.as_ref().ok()).and_then(|v| v.bytes());
                    held.push((t.address, v.filter(|b| b.len() == 32).map_or(U256::ZERO, |b| U256::from_be(&b))));
                }
                self.seen.stakes = match answers.get(4 + held.len()) {
                    Some(Ok(list)) => read_stakes(list),
                    _ => Vec::new(),
                };
                self.seen.bonds = match answers.get(5 + held.len()) {
                    Some(Ok(list)) => read_bonds(list),
                    _ => Vec::new(),
                };
                self.seen.profile = match answers.get(6 + held.len()) {
                    Some(Ok(p)) => nfts::read_profile(p),
                    _ => (None, None),
                };
                self.seen.tokens = held;
                self.ask_arts();
            }
            Purpose::Token(a) => {
                let bytes = |i: usize| answers.get(i).and_then(|a| a.as_ref().ok()).and_then(|v| v.bytes());
                let symbol = bytes(1).and_then(|b| abi_text(&b));
                let decimals = bytes(2).filter(|b| b.len() == 32).and_then(|b| U256::from_be(&b).to_u64());
                match (symbol, decimals.filter(|d| *d <= 36)) {
                    (Some(s), Some(d)) => {
                        let s = trade::symbol(&a, &s);
                        self.fields = vec![
                            (String::from("address"), hex::encode0x(&a)),
                            (String::from("symbol"), s),
                            (String::from("decimals"), format!("{}", d)),
                        ];
                        if self.screen == Screen::AddToken {
                            if let Some(t) = self.found_token() {
                                let what = format!("Added {}.", t.symbol);
                                self.add_token(t);
                                self.go(Screen::Tokens);
                                self.say(true, &what);
                            }
                        }
                    }
                    _ if self.screen == Screen::Watch => self.refuse(-32602, "there is no token at this address"),
                    _ => self.say(false, "There is no token at this address."),
                }
            }
            Purpose::Memes(me, chain) => {
                if self.store.account().map(|a| a.address) != Some(me) || self.store.net().chain != chain {
                    return;
                }
                let part = |i: usize| answers.get(i).and_then(|a| a.as_ref().ok());
                self.seen.battle = part(1).and_then(memes::read_battle);
                self.seen.mine = part(2).and_then(memes::read_battle).map_or(Vec::new(), |b| b.list);
                self.seen.shown = part(3).and_then(memes::read_meme);
                self.ask_pictures();
            }
            Purpose::Goods(me, chain) => {
                if self.store.account().map(|a| a.address) != Some(me) || self.store.net().chain != chain {
                    return;
                }
                let part = |i: usize| answers.get(i).and_then(|a| a.as_ref().ok());
                self.seen.goods = Some(Goods {
                    mine: part(1).map_or(Vec::new(), nfts::read_list),
                    sale: part(2).map_or(Vec::new(), nfts::read_list),
                    new: part(3).map_or(Vec::new(), nfts::read_new),
                    shown: part(4).and_then(nfts::read),
                });
                self.ask_arts();
            }
            Purpose::Art(chain, at, id) => self.on_art((chain, at, id), answers.get(1)),
            Purpose::Name => {
                self.named = answers.get(1).and_then(|a| a.as_ref().ok()).and_then(nfts::read_named);
                if self.named.is_none() {
                    self.say(false, "The node can\u{2019}t look up names.");
                }
            }
            Purpose::Resolve(action) => self.on_resolved(action, answers.get(1)),
            Purpose::Coins(tokens) => {
                let chain = self.store.net().chain;
                for (i, t) in tokens.iter().enumerate() {
                    if let Some(Ok(v)) = answers.get(i + 1) {
                        self.coins.push((chain, *t, cid::read(field(v, "cid"))));
                    }
                }
                self.ask_pictures();
            }
            Purpose::Picture(file) => self.on_picture(file, answers.get(1)),
            Purpose::Quote => self.on_quote(&answers),
            Purpose::Glimpse => self.on_glimpse(answers.get(1).unwrap_or(&Err(String::from("no answer")))),
            Purpose::Submit(what, hash) => match &answers[0] {
                Ok(_) => self.on_accepted(&hash, what),
                Err(e) => {
                    let why = format!("The node refused the transaction: {}.", e);
                    self.store.sent.retain(|s| s.hash != hash);
                    self.save();
                    self.on_rejected(why);
                }
            },
        }
    }

    fn on_silence(&mut self, purpose: Purpose) {
        let url = self.store.net().url.clone();
        let what = format!("There is no answer from the node at {}.", url);
        match purpose {
            Purpose::Forward(id) => self.answer(&id, Err((-32603, String::from("the wallet can't reach its node")))),
            Purpose::Refresh(..) => self.seen.problem = Some(what),
            Purpose::Quote => self.fail_quote(what),
            Purpose::Glimpse => self.on_glimpse(&Err(what)),
            Purpose::Memes(..) | Purpose::Coins(_) | Purpose::Picture(_) | Purpose::Goods(..) | Purpose::Art(..) => {}
            Purpose::Name | Purpose::Resolve(_) => self.say(false, &what),
            // It may have arrived all the same, so nobody should sign another.
            Purpose::Submit(..) => self.on_rejected(String::from(
                "The node did not answer, but it may have the transaction. Look at your activity before you try again.",
            )),
            Purpose::Network(n) => self.say(false, &format!("There is no answer from {}.", n.url)),
            Purpose::Token(_) => self.say(false, &what),
        }
    }

    fn set_network(&mut self, n: Network) {
        let same = self.store.networks.iter().position(|x| x.chain == n.chain);
        let i = match same {
            // The address of a network's node can change, but not its name.
            Some(i) => {
                self.store.networks[i].url = n.url;
                i
            }
            None => {
                self.store.networks.push(n);
                self.store.networks.len() - 1
            }
        };
        self.store.network = i;
        self.seen = Seen::default();
        self.save();
        let what = format!("Connected to {}, chain ID {}.", self.store.net().name, self.store.net().chain);
        self.go(Screen::Home);
        self.say(true, &what);
    }

    fn read_items(&mut self, history: &Json, me: &Address) {
        let mut items = Vec::new();
        let tokens = self.store.tokens_here();
        for t in history.get("transactions").and_then(|t| t.array()).unwrap_or(&[]) {
            let a = |n: &str| t.get(n).and_then(|v| v.str()).and_then(hex::address);
            let (from, to) = (a("from"), a("to"));
            let value = t.get("value").and_then(|v| v.u256()).unwrap_or(U256::ZERO);
            let ok = t.get("status").and_then(|s| s.u64()) == Some(1);
            let out = from == Some(*me);
            let sign = if out && to != Some(*me) { "−" } else if out { "" } else { "+" };
            let mut item = Item {
                hash: String::from(field(t, "hash")),
                block: t.get("blockNumber").and_then(|b| b.u64()).unwrap_or(0),
                time: t.get("timestamp").and_then(|b| b.u64()).unwrap_or(0),
                what: String::from(match (out, a("contractAddress").is_some(), t.get("hasData") == Some(&Json::Bool(true))) {
                    (true, true, _) => "Deployed a contract",
                    (true, _, true) => "Called a contract",
                    (true, _, _) => "Sent",
                    (false, _, _) => "Received",
                }),
                other: if out { to.or(a("contractAddress")) } else { from },
                amount: format!("{}{} YIN", if value.is_zero() { "" } else { sign }, html::about(value, 18, 5)),
                ok,
            };
            if out && (to == Some(TIME) || to == Some(STAKING)) {
                let function = t.get("function").and_then(|f| f.bytes()).and_then(|b| <[u8; 4]>::try_from(b).ok());
                let what = match (to == Some(TIME), function) {
                    (true, Some(STAKE_START)) => "Started a stake",
                    (true, Some(STAKE_END)) => "Ended a stake",
                    (true, Some(GIVE | GIVE_SAFELY | GIVE_WITH_DATA)) => "Gave a stake away",
                    (false, Some(REGISTER)) => "Began a validator",
                    (false, Some(JOIN)) => "Lent a stake",
                    (false, Some(LEAVE)) => "Stopped validating",
                    (false, Some(CLAIM)) => "Collected from blocks",
                    (false, Some(WITHDRAW)) => "Took a bond back",
                    _ => "Called a contract",
                };
                item.what = String::from(what);
            }
            let traded = out && (to == Some(ROUTER) || to == Some(POSITIONS));
            if traded {
                let function = t.get("function").and_then(|f| f.bytes()).unwrap_or_default();
                item.what = String::from(if Swap::is_one(&function) { "Swapped" } else { "Changed liquidity" });
            }
            if out && matches!(to, Some(MEME | IMAGES | NEW_IMAGES)) {
                let function = t.get("function").and_then(|f| f.bytes()).unwrap_or_default();
                item.what = String::from(meme::did(&function));
            }
            if out && matches!(to, Some(NAMES | COLLECTIONS | MARKET | PROFILES)) {
                let function = t.get("function").and_then(|f| f.bytes()).unwrap_or_default();
                item.what = String::from(goods::did(&function).unwrap_or("Called a contract"));
            }
            // A known token's transfer says more than the call behind it.
            for m in t.get("transfers").and_then(|t| t.array()).unwrap_or(&[]) {
                let b = |n: &str| m.get(n).and_then(|v| v.str()).and_then(hex::address);
                let known = tokens.iter().find(|x| Some(x.address) == b("token"));
                if let (Some(k), Some(v)) = (known, m.get("amount").and_then(|v| v.u256())) {
                    let out = b("from") == Some(*me);
                    if !traded {
                        item.what = String::from(if out { "Sent" } else { "Received" });
                        item.other = if out { b("to") } else { b("from") };
                    }
                    let sign = if out { "−" } else { "+" };
                    item.amount = format!("{}{} {}", sign, html::about(v, k.decimals as usize, 5), k.symbol);
                    break;
                }
            }
            items.push(item);
        }
        // What is in a block no longer waits.
        let before = self.store.sent.len();
        let now = self.now;
        self.store.sent.retain(|s| !items.iter().any(|i| i.hash == s.hash) && now < s.time + 86400);
        if self.store.sent.len() != before {
            self.said = None;
            self.save();
        }
        self.seen.items = items;
    }

    // Transactions

    fn on_send(&mut self, f: &impl Fn(&str) -> String) {
        self.fields = ["to", "amount", "token", "all"].map(|n| (String::from(n), f(n))).to_vec();
        let to = match self.recipient("send", &f("to")) {
            Some(a) => a,
            None => return,
        };
        if Some(to) == self.me() {
            return self.say(false, "This is your own address.");
        }
        let all = f("all") == "yes";
        let token = self.store.tokens_here().into_iter().find(|t| hex::encode0x(&t.address) == f("token"));
        let decimals = token.as_ref().map_or(18, |t| t.decimals as usize);
        let mut amount = match parse_units(&f("amount"), decimals) {
            Some(v) => v,
            None if all => U256::ZERO,
            None => {
                let what = format!("The amount must be a number such as 1.5, with up to {} decimal places.", decimals);
                return self.say(false, &what);
            }
        };
        let draft = match token {
            Some(t) => {
                if all {
                    amount = self.seen.tokens.iter().find(|x| x.0 == t.address).map_or(U256::ZERO, |x| x.1);
                }
                let input = input(TRANSFER, &[U256::from_address(&to), amount]);
                Draft { token: Some((t.clone(), amount, to)), ..Draft::new(Some(t.address), U256::ZERO, input) }
            }
            None => Draft { all, ..Draft::new(Some(to), amount, Vec::new()) },
        };
        self.draft = Some(draft);
        self.ask_quote();
        self.screen = Screen::Review;
    }

    /// What can be swapped: YIN, and the tokens that the owner has added.
    pub fn swappable(&self) -> Vec<Token> {
        let yin = Token { chain: self.store.net().chain, address: YIN, symbol: String::from("YIN"), decimals: 18 };
        std::iter::once(yin).chain(self.store.tokens_here()).collect()
    }

    /// The tokens of the form for a swap, and the amount that was typed. It begins
    /// with YIN and the first token.
    pub fn swapping(&self) -> Option<(Token, Token, String)> {
        let list = self.swappable();
        let held = |n: &str| self.fields.iter().find(|f| f.0 == n).map_or("", |f| f.1.as_str());
        let find = |n: &str| list.iter().find(|t| hex::encode0x(&t.address) == held(n));
        let give = find("give").or(list.first())?;
        let get = find("get").or(list.iter().find(|t| t.address != give.address))?;
        Some((give.clone(), get.clone(), String::from(held("amount"))))
    }

    /// How much of a token the account has, as far as the wallet knows.
    pub fn has(&self, t: &Token) -> Option<U256> {
        if t.address == YIN { self.seen.balance } else { self.seen.tokens.iter().find(|x| x.0 == t.address).map(|x| x.1) }
    }

    /// What a button in the form for a swap does.
    fn change_swap(&mut self, name: &str, value: &str) {
        let (mut give, mut get, mut amount) = match self.swapping() {
            Some(s) => s,
            None => return,
        };
        let (field, chosen) = value.split_once(':').unwrap_or(("", ""));
        let chosen = self.swappable().into_iter().find(|t| hex::encode0x(&t.address) == chosen);
        match (name, field, chosen) {
            ("flip", ..) => std::mem::swap(&mut give, &mut get),
            // The other side's token changes places with this one.
            ("pick", "give", Some(t)) if t.address == get.address => std::mem::swap(&mut give, &mut get),
            ("pick", "get", Some(t)) if t.address == give.address => std::mem::swap(&mut give, &mut get),
            ("pick", "give", Some(t)) => give = t,
            ("pick", "get", Some(t)) => get = t,
            ("part", ..) => {
                let has = self.has(&give).unwrap_or(U256::ZERO);
                let part = value.parse::<u64>().unwrap_or(100).min(100);
                let of = has.wmul(U256::from_u64(part)).div(U256::from_u64(100));
                let kept = if give.address == YIN { U256::from_u64(FOR_FEES) } else { U256::ZERO };
                let most = has.checked_sub(kept).unwrap_or(U256::ZERO);
                let of = units(if of < most { of } else { most }, give.decimals as usize);
                amount = of.chars().filter(|c| *c != '\u{202f}').collect();
            }
            _ => return,
        }
        let now = [hex::encode0x(&give.address), hex::encode0x(&get.address), amount];
        self.fields = SWAP_FIELDS.iter().zip(now).map(|(n, v)| (String::from(*n), v)).collect();
    }

    /// Asks the node what the swap in the form comes to.
    fn look(&mut self) {
        self.waiting.retain(|w| !matches!(w.1, Purpose::Glimpse));
        let wanted = self.swapping().and_then(|(give, get, typed)| {
            let amount = parse_units(&typed, give.decimals as usize).filter(|v| !v.is_zero() && v.bits() <= 200)?;
            Some((give.address, get.address, amount))
        });
        let (give, get, amount) = match wanted {
            Some(w) => w,
            None => {
                self.glimpse = None;
                return;
            }
        };
        // The same question again keeps the old answer until there is a new one.
        if self.glimpse.as_ref().is_none_or(|g| (g.give, g.get, g.amount) != (give, get, amount)) {
            self.glimpse = Some(Glimpse { give, get, amount, got: None, impact: None, burned: None, problem: None });
        }
        let ask = call("yin_quoteSwap", vec![swap_name(&give), swap_name(&get), Json::String(amount.to_hex())]);
        self.ask_net(Purpose::Glimpse, vec![call("eth_chainId", Vec::new()), ask]);
    }

    fn on_glimpse(&mut self, answer: &Result<Json, String>) {
        let g = match self.glimpse.as_mut() {
            Some(g) => g,
            None => return,
        };
        let told = match answer {
            Ok(v) => v.get("got").and_then(|x| x.u256()).filter(|x| x.bits() <= 200).map(|x| (v, x)).ok_or("The node's answer is not complete."),
            Err(why) => Err(why.as_str()),
        };
        match told {
            Ok((v, got)) => {
                g.got = Some(got);
                g.impact = v.get("impactBps").and_then(|i| i.u64());
                g.problem = None;
                // What burns of another token becomes YIN only later.
                let burned = v.get("burned").and_then(|b| b.array()).filter(|b| b.len() == 1).and_then(|b| b.first());
                let yin = burned.filter(|b| b.get("token").and_then(|t| t.bytes()).is_some_and(|t| t == WYIN));
                g.burned = yin.and_then(|b| b.get("amount")).and_then(|a| a.u256());
            }
            Err(why) => {
                g.got = None;
                g.problem = Some(String::from(why));
            }
        }
    }

    fn on_swap(&mut self, f: &impl Fn(&str) -> String) {
        self.fields = SWAP_FIELDS.map(|n| (String::from(n), f(n))).to_vec();
        let list = self.swappable();
        let find = |name: &str| list.iter().find(|t| hex::encode0x(&t.address) == f(name)).cloned();
        let (give, get) = match (find("give"), find("get")) {
            (Some(a), Some(b)) if a.address != b.address => (a, b),
            _ => return self.say(false, "Choose two different tokens."),
        };
        match parse_units(&f("amount"), give.decimals as usize).filter(|v| !v.is_zero() && v.bits() <= 200) {
            Some(amount) => {
                let zero = U256::ZERO;
                let value = if give.address == YIN { amount } else { zero };
                let wish = Wish { give, get, amount, about: zero, least: zero, impact: None };
                self.draft = Some(Draft { wish: Some(wish), ..Draft::new(Some(ROUTER), value, Vec::new()) });
                self.ask_quote();
                self.screen = Screen::Review;
            }
            None => {
                let what = format!("The amount must be a number such as 1.5, with up to {} decimal places.", give.decimals);
                self.say(false, &what);
            }
        }
    }

    fn on_stake(&mut self, f: &impl Fn(&str) -> String) {
        self.fields = ["amount", "days"].map(|n| (String::from(n), f(n))).to_vec();
        let days = match f("days").parse::<u64>().ok().filter(|d| (1..=MAX_DAYS).contains(d)) {
            Some(d) => d,
            None => return self.say(false, "A stake is for 1 to 5555 full days."),
        };
        match parse_units(&f("amount"), 18).filter(|v| !v.is_zero()) {
            Some(v) => self.call_stake(TIME, v, STAKE_START, &[U256::from_u64(days)]),
            None => self.say(false, "The amount must be a number such as 1.5, with up to 18 decimal places."),
        }
    }

    /// The number of a stake that the account has.
    fn held(&self, value: &str) -> Option<u64> {
        value.parse::<u64>().ok().filter(|id| self.seen.stakes.iter().any(|s| s.id == *id))
    }

    fn on_join(&mut self, f: &impl Fn(&str) -> String) {
        let id = match self.screen {
            Screen::Lend(id) => id,
            _ => return,
        };
        self.fields = ["validator", "bond"].map(|n| (String::from(n), f(n))).to_vec();
        let least = match self.seen.stakes.iter().find(|s| s.id == id) {
            Some(s) => least_bond(s.amount),
            None => return,
        };
        let validator = match f("validator").parse::<u32>() {
            Ok(v) => U256::from_u64(v as u64),
            Err(_) => return self.say(false, "Which validator? Its number is in the list of validators."),
        };
        let bond = if f("bond").is_empty() { Some(least) } else { parse_units(&f("bond"), 18) };
        match bond.filter(|b| *b >= least) {
            Some(b) => self.call_stake(STAKING, b, JOIN, &[validator, U256::from_u64(id)]),
            None => self.say(false, &format!("The bond must be at least {} YIN.", html::units(least, 18))),
        }
    }

    fn on_hand(&mut self, f: &impl Fn(&str) -> String) {
        let id = match self.screen {
            Screen::Give(id) => id,
            _ => return,
        };
        self.fields = vec![(String::from("to"), f("to"))];
        match (self.recipient("hand", &f("to")), self.me()) {
            (Some(to), Some(me)) if to != me => {
                self.call_stake(TIME, U256::ZERO, GIVE, &[U256::from_address(&me), U256::from_address(&to), U256::from_u64(id)]);
            }
            (Some(_), _) => self.say(false, "This is your own address."),
            (None, _) => {}
        }
    }

    /// Reads whom something goes to. For a name, the wallet has to ask the node
    /// first, and does the same again with the answer.
    fn recipient(&mut self, action: &'static str, typed: &str) -> Option<Address> {
        if let Some(a) = hex::address(typed) {
            if self.resolved.as_ref().is_some_and(|r| r.1 != a) {
                self.resolved = None;
            }
            return Some(a);
        }
        match goods::label(typed) {
            Ok(l) if !typed.starts_with("0x") => {
                self.ask_net(Purpose::Resolve(action), vec![call("eth_chainId", Vec::new()), call("yin_resolveName", vec![text(&l)])]);
            }
            _ => self.say(false, "This is no address and no name. An address has 0x and 40 hexadecimal digits."),
        }
        None
    }

    fn on_resolved(&mut self, action: &'static str, answer: Option<&Result<Json, String>>) {
        let found = answer.and_then(|a| a.as_ref().ok()).and_then(nfts::read_named);
        let fits = match action {
            "send" => self.screen == Screen::Send,
            "hand" => matches!(self.screen, Screen::Give(_)),
            _ => matches!(self.screen, Screen::Nft(..)),
        };
        let (name, address) = match found {
            _ if !fits => return,
            Some(Named { name, address: Some(a), .. }) => (name, a),
            Some(n) => return self.say(false, &format!("{} stands for no address.", n.name)),
            None => return self.say(false, "The node can\u{2019}t look up names."),
        };
        if let Some(to) = self.fields.iter_mut().find(|x| x.0 == "to") {
            to.1 = hex::encode0x(&address);
        }
        self.resolved = Some((name, address));
        let fields = self.fields.clone();
        let f = |n: &str| fields.iter().find(|x| x.0 == n).map_or(String::new(), |x| x.1.clone());
        match action {
            "send" => self.on_send(&f),
            "hand" => self.on_hand(&f),
            _ => self.on_thing("give-thing", "", &f),
        }
    }

    // NFTs

    /// An NFT that the node has told of.
    pub fn thing(&self, at: &Address, id: u64) -> Option<&Thing> {
        let g = self.seen.goods.as_ref()?;
        g.shown.iter().chain(&g.mine).chain(&g.sale).chain(&g.new).find(|t| t.at == *at && t.id == id)
    }

    pub fn art_of(&self, at: &Address, id: u64) -> Option<H256> {
        let chain = self.store.net().chain;
        self.arts.iter().find(|a| (a.chain, a.at, a.id) == (chain, *at, id)).and_then(|a| a.file)
    }

    /// Asks for the pictures of NFTs that are on the screen, a few at a time. The
    /// node may first have to get them from others.
    fn ask_arts(&mut self) {
        let chain = self.store.net().chain;
        let mut wanted: Vec<(Address, u64)> = self.seen.profile.1.into_iter().collect();
        let shown = |t: &Thing| if t.is_picture() { Some((t.at, t.id)) } else { None };
        wanted.extend(self.draft.iter().filter_map(|d| shown(d.quote.as_ref()?.thing.as_ref()?)));
        if let (Some(g), Screen::Nfts | Screen::Nft(..)) = (&self.seen.goods, &self.screen) {
            wanted.extend(g.shown.iter().chain(&g.mine).chain(&g.new).chain(&g.sale).filter_map(shown));
        }
        let mut some = self.waiting.iter().filter(|w| matches!(w.1, Purpose::Art(..))).count();
        for (at, id) in wanted {
            let known = self.arts.iter().position(|a| (a.chain, a.at, a.id) == (chain, at, id));
            // At first again soon, and then less often.
            let wait = known.is_some_and(|i| self.arts[i].file.is_some() || self.now < self.arts[i].asked + 2 * self.arts[i].tries);
            if some >= 4 || wait {
                continue;
            }
            match known {
                Some(i) => (self.arts[i].asked, self.arts[i].tries) = (self.now, self.arts[i].tries + 1),
                None => self.arts.push(Art { chain, at, id, asked: self.now, tries: 1, file: None }),
            }
            self.ask_net(Purpose::Art(chain, at, id), vec![call("eth_chainId", Vec::new()), call("yin_getPicture", vec![data(&at), quantity(id)])]);
            some += 1;
        }
    }

    fn on_art(&mut self, place: (u64, Address, u64), answer: Option<&Result<Json, String>>) {
        let bytes = answer.and_then(|a| a.as_ref().ok()).and_then(|v| v.bytes()).filter(|b| b.len() <= 1 << 20);
        if let Some((b, kind)) = bytes.as_ref().and_then(|b| Some((b, cid::kind(b)?))) {
            let file = sha256(b);
            if let Some(a) = self.arts.iter_mut().find(|a| (a.chain, a.at, a.id) == place) {
                a.file = Some(file);
            }
            self.effect("picture", object(vec![("cid", text(&cid::show(&file))), ("kind", text(kind)), ("data", data(b))]));
        }
        self.ask_arts();
    }

    /// Prepares a call, with others that have to come before it.
    fn call_good(&mut self, before: Vec<goods::Act>, act: goods::Act) {
        let c = act.call();
        let before = before.iter().map(|a| a.call()).collect();
        self.draft = Some(Draft { before, ..Draft::new(Some(c.to), c.value, c.data) });
        self.ask_quote();
        self.screen = Screen::Review;
    }

    fn on_thing(&mut self, name: &str, value: &str, f: &impl Fn(&str) -> String) {
        let (nft, id) = match self.screen {
            Screen::Nft(at, id) => (at, id),
            _ => return,
        };
        let (me, t) = match (self.me(), self.thing(&nft, id)) {
            (Some(me), Some(t)) => (me, t),
            _ => return,
        };
        let (price, is_listed, is_new) = (t.price, t.owner.is_some() && t.price.is_some(), t.owner.is_none());
        let label = goods::label(&t.title).unwrap_or_default();
        // What is for sale already, the market may move already.
        let leave = if is_listed { Vec::new() } else { vec![goods::Act::Allow { nft, id }] };
        let amount = parse_units(&f("amount"), 18).filter(|v| !v.is_zero() && v.bits() < 96);
        let act = match (name, amount) {
            ("buy", _) => match price {
                Some(price) if is_new => goods::Act::First { nft, id, price },
                Some(price) => goods::Act::Buy { nft, id, price },
                None => return,
            },
            ("offer" | "offer-for-sale", None) => return self.say(false, "The amount must be a number such as 1.5, with up to 18 decimal places."),
            ("offer", Some(amount)) => goods::Act::Offer { nft, id, amount, until: self.now + nfts::STANDS },
            ("offer-for-sale", Some(price)) => return self.call_good(leave, goods::Act::List { nft, id, price }),
            ("unlist", _) => goods::Act::Unlist { nft, id },
            ("accept" | "unoffer", _) => match value.parse::<u64>() {
                Ok(offer) if name == "accept" => return self.call_good(leave, goods::Act::Accept { offer }),
                Ok(offer) => goods::Act::TakeBack { offer },
                Err(_) => return,
            },
            ("show-picture", _) => goods::Act::Show { nft, id },
            ("hide-picture", _) => goods::Act::ShowNone,
            ("renew", _) => goods::Act::Renew { id, years: 1, price: goods::price_of(&label) },
            ("go-by", _) => goods::Act::Choose { id },
            ("give-thing", _) => {
                self.fields = vec![(String::from("to"), f("to"))];
                match self.recipient("give-thing", &f("to")) {
                    Some(to) if to == me => return self.say(false, "This is your own address."),
                    Some(to) => goods::Act::Give { nft, from: me, to, id },
                    None => return,
                }
            }
            _ => return,
        };
        self.call_good(Vec::new(), act);
    }

    /// Prepares a call to one of the two contracts for staking.
    fn call_stake(&mut self, to: Address, value: U256, function: [u8; 4], words: &[U256]) {
        let data = input(function, words);
        self.draft = Some(Draft::new(Some(to), value, data));
        self.ask_quote();
        self.screen = Screen::Review;
    }

    /// Reads the transaction that a website asks for.
    fn read_ask(&mut self) {
        let given = match self.ask.as_ref().and_then(|a| a.params.first()) {
            Some(g) => g.clone(),
            None => return self.refuse(-32602, "there is no transaction"),
        };
        let has = |n: &str| given.get(n).filter(|v| !v.is_null());
        let to = match has("to") {
            None => None,
            Some(t) => match t.str().and_then(hex::address) {
                Some(a) => Some(a),
                None => return self.refuse(-32602, "the recipient is not an address"),
            },
        };
        if has("chainId").is_some_and(|c| c.u64() != Some(self.store.net().chain)) {
            return self.refuse(4901, "the transaction is for another chain");
        }
        let value = has("value").map_or(Some(U256::ZERO), |v| v.u256());
        let data = has("input").or(has("data")).map_or(Some(Vec::new()), |d| d.bytes());
        let (value, data) = match (value, data) {
            (Some(v), Some(d)) if to.is_some() || !d.is_empty() => (v, d),
            _ => return self.refuse(-32602, "the transaction is not valid"),
        };
        if self.sender().is_none() {
            return self.refuse(4100, "this site is not connected to an account");
        }
        self.draft = Some(Draft::new(to, value, data));
        self.ask_quote();
    }

    fn ask_quote(&mut self) {
        let (me, d) = match (self.me(), &self.draft) {
            (Some(me), Some(d)) => (me, d),
            _ => return,
        };
        let mut request = vec![("from", data(&me)), ("data", data(&d.data))];
        // Sending all: how much is only known with the fee. A transfer of any
        // amount takes the same gas.
        request.push(("value", Json::String(if d.all { U256::ONE } else { d.value }.to_hex())));
        let mut calls = vec![call("eth_chainId", Vec::new())];
        let to = d.to.unwrap_or([0; 20]);
        if let Some(t) = &d.to {
            request.push(("to", data(t)));
        }
        calls.push(match &d.wish {
            Some(w) => {
                let amount = Json::String(w.amount.to_hex());
                call("yin_quoteSwap", vec![swap_name(&w.give.address), swap_name(&w.get.address), amount, text("in"), data(&me), quantity(SLIPPAGE)])
            }
            None if !d.before.is_empty() => {
                let one = |c: &Call| object(vec![("to", data(&c.to)), ("value", Json::String(c.value.to_hex())), ("data", data(&c.data))]);
                let last = Call { to, value: d.value, data: d.data.clone() };
                let all = d.before.iter().chain([&last]).map(one).collect();
                call("yin_estimateCalls", vec![data(&me), Json::Array(all)])
            }
            None => call("eth_estimateGas", vec![object(request)]),
        });
        calls.push(call("eth_maxPriorityFeePerGas", Vec::new()));
        calls.push(call("eth_gasPrice", Vec::new()));
        calls.push(call("eth_getTransactionCount", vec![data(&me), text("pending")]));
        calls.push(call("eth_getBalance", vec![data(&me), text("latest")]));
        let who = d.recipient().unwrap_or(to);
        calls.push(call("eth_getTransactionCount", vec![data(&who), text("latest")]));
        calls.push(call("eth_getCode", vec![data(&who), text("latest")]));
        if self.ask.is_some() && !d.data.is_empty() {
            calls.push(eth_call(&to, SYMBOL.to_vec()));
            calls.push(eth_call(&to, DECIMALS.to_vec()));
        }
        // Last, as `on_quote` expects.
        match d.time_call() {
            Some(TimeCall::Start(days)) => {
                calls.push(call("yin_quoteStake", vec![Json::String(d.value.to_hex()), quantity(days)]));
            }
            Some(TimeCall::End(_) | TimeCall::Give(..)) => calls.push(call("yin_stakes", vec![data(&me)])),
            Some(TimeCall::Join(validator, _)) => {
                calls.push(call("yin_stakes", vec![data(&me)]));
                calls.push(call("yin_validators", vec![quantity(validator), quantity(1)]));
            }
            Some(TimeCall::Leave(_) | TimeCall::Claim(_) | TimeCall::Withdraw(_)) => {
                calls.push(call("yin_bonds", vec![data(&me)]));
            }
            None => {}
        }
        if let Some(Act::Commit { id, .. } | Act::TakeBack { id, .. } | Act::SetImage { id, .. } | Act::Replace { id, .. }) = d.act() {
            calls.push(call("yin_meme", vec![quantity(id), data(&me)]));
        }
        match d.good() {
            Some(goods::Act::Accept { offer } | goods::Act::TakeBack { offer }) => calls.push(call("yin_offer", vec![quantity(offer)])),
            Some(act) => {
                let known = |at: &Address, id: u64| call("yin_nft", vec![data(at), quantity(id)]);
                match act {
                    goods::Act::Renew { id, .. } | goods::Act::SetTarget { id, .. } | goods::Act::Choose { id } => calls.push(known(&NAMES, id)),
                    goods::Act::First { nft, id, .. }
                    | goods::Act::Allow { nft, id }
                    | goods::Act::List { nft, id, .. }
                    | goods::Act::Unlist { nft, id }
                    | goods::Act::Buy { nft, id, .. }
                    | goods::Act::Offer { nft, id, .. }
                    | goods::Act::Give { nft, id, .. }
                    | goods::Act::Show { nft, id } => calls.push(known(&nft, id)),
                    // The collection's first picture stands for all of it.
                    goods::Act::GiveFirst { nft, .. } | goods::Act::SetSale { nft, .. } => calls.push(known(&nft, 1)),
                    _ => {}
                }
            }
            None => {}
        }
        self.waiting.retain(|w| !matches!(w.1, Purpose::Quote));
        self.ask_net(Purpose::Quote, calls);
    }

    fn fail_quote(&mut self, why: String) {
        if let Some(d) = self.draft.as_mut() {
            d.problem = Some(why);
        }
    }

    fn on_quote(&mut self, answers: &[Result<Json, String>]) {
        let number = |i: usize| answers.get(i).and_then(|a| a.as_ref().ok()).and_then(|v| v.u256());
        let bytes = |i: usize| answers.get(i).and_then(|a| a.as_ref().ok()).and_then(|v| v.bytes());
        if let Some(Err(e)) = answers.get(1) {
            let wanted = self.draft.as_ref().map(|d| d.value);
            if number(5).zip(wanted).is_some_and(|(have, want)| have < want) {
                return self.fail_quote(String::from(TOO_LITTLE));
            }
            return self.fail_quote(format!("This transaction would fail: {}.", e));
        }
        let me = self.sender().map(|a| (a.address, a.public));
        let (chain, now) = (self.store.net().chain, self.now);
        let (d, (me, public)) = match (self.draft.as_mut(), me) {
            (Some(d), Some(me)) => (d, me),
            _ => return,
        };
        let mut gas = Vec::new();
        if let Some(w) = d.wish.as_mut() {
            let told = answers.get(1).and_then(|a| a.as_ref().ok()).unwrap_or(&Json::Null);
            match w.calls(&me, now, told) {
                Ok((mut calls, each)) => {
                    if let Some(last) = calls.pop() {
                        (d.value, d.data, d.before) = (last.value, last.data, calls);
                    }
                    gas = each;
                }
                Err(why) => return self.fail_quote(why),
            }
        } else if !d.before.is_empty() {
            let told = answers.get(1).and_then(|a| a.as_ref().ok()).and_then(|v| v.array()).unwrap_or(&[]);
            gas = told.iter().filter_map(|g| g.u64()).collect();
            if gas.len() != d.before.len() + 1 {
                return self.fail_quote(String::from("The node's answer is not complete."));
            }
        } else if let Some(g) = number(1) {
            gas.push(g.sat_u64().saturating_add(wallet::EXTRA_GAS));
        }
        let known = (gas.first(), number(2), number(3), number(4), number(5));
        let (tip, price, nonce, balance) = match known {
            (Some(_), Some(t), Some(p), Some(n), Some(b)) => (t, p.wmul(U256::from_u64(2)), n.sat_u64(), b),
            _ => return self.fail_quote(String::from("The node's answer is not complete.")),
        };
        let mut value = d.value;
        let build = |value: U256| wallet::build(chain, me, nonce, tip, price, d.frames(&public, value, &gas));
        if d.all {
            // A longer amount makes a longer transaction, which costs more. None
            // is longer than the whole balance.
            let most = build(balance).fee;
            value = balance.checked_sub(most).unwrap_or(U256::ZERO);
        }
        let tx = build(value);
        let told = answers.last().and_then(|a| a.as_ref().ok());
        let time = match (d.time_call(), told) {
            (Some(TimeCall::Start(days)), Some(v)) => read_time_quote(v, days),
            (Some(TimeCall::End(id)), Some(v)) => stake_of(v, id).map(TimeNote::End),
            (Some(TimeCall::Give(from, to, id)), Some(v)) if from == me => stake_of(v, id).map(|s| TimeNote::Give(s, to)),
            (Some(TimeCall::Join(_, id)), _) => {
                // The validator is last, and the stakes are before it.
                let stakes = answers.len().checked_sub(2).and_then(|i| answers[i].as_ref().ok());
                let validator = told.and_then(|v| v.array()).and_then(|l| l.first()).and_then(read_validator);
                stakes.and_then(|v| stake_of(v, id)).map(|s| TimeNote::Join(s, validator))
            }
            (Some(TimeCall::Leave(id)), Some(v)) => bond_of(v, id).map(TimeNote::Leave),
            (Some(TimeCall::Claim(id)), Some(v)) => bond_of(v, id).map(TimeNote::Claim),
            (Some(TimeCall::Withdraw(id)), Some(v)) => bond_of(v, id).map(TimeNote::Withdraw),
            _ => None,
        };
        let about = if d.act().is_some() { told.and_then(|v| Some((memes::read_meme(v)?, v.get("roundEnd")?.u64()?))) } else { None };
        let good = d.good();
        let thing = good.as_ref().and(told).and_then(nfts::read);
        let offer = match good {
            Some(goods::Act::Accept { .. } | goods::Act::TakeBack { .. }) => told.and_then(|v| Some((String::from(field(v, "title")), v.get("amount")?.u256()?))),
            _ => None,
        };
        let symbol = bytes(8).and_then(|b| abi_text(&b)).map(|s| trade::symbol(&d.to.unwrap_or(YIN), &s));
        let decimals = bytes(9).filter(|b| b.len() == 32).and_then(|b| U256::from_be(&b).to_u64()).filter(|d| *d <= 36);
        let code = bytes(7).is_some_and(|c| !c.is_empty());
        d.value = value;
        let enough = value.checked_add(tx.fee).is_some_and(|sum| sum <= balance) && !(d.all && value.is_zero());
        d.problem = if enough { None } else { Some(String::from(TOO_LITTLE)) };
        d.quote = Some(Quote {
            from: me,
            chain,
            gas,
            tip,
            price,
            nonce,
            total_gas: tx.gas,
            most: tx.fee,
            balance,
            fresh: number(6) == Some(U256::ZERO) && !code,
            contract: code,
            token: symbol.zip(decimals.map(|d| d as u8)),
            time,
            meme: about,
            thing,
            offer,
        });
        self.ask_pictures();
        self.ask_arts();
    }

    /// Signs the draft. The page calls this while no other page can, and gives
    /// what is saved now, so that no signature goes uncounted.
    fn on_sign(&mut self, event: &Json) {
        if let Some(s) = event.get("store").filter(|s| !s.is_null()) {
            self.store = Store::read(s);
        }
        match self.sign() {
            Ok((raw, what, hash)) => {
                self.save();
                self.ask_net(Purpose::Submit(what, hash), vec![call("eth_sendRawTransaction", vec![data(&raw)])]);
                self.screen = Screen::Wait("Sending");
            }
            Err(why) => {
                self.screen = Screen::Review;
                self.fail_quote(why);
            }
        }
    }

    fn sign(&mut self) -> Result<(Vec<u8>, String, String), String> {
        let me = self.me().ok_or("There is no account.")?;
        let chain = self.store.net().chain;
        let secret = self.secret.as_ref().ok_or("The wallet is locked.")?;
        let account = self.store.accounts.iter_mut().find(|a| a.address == me).ok_or("There is no account.")?;
        let d = self.draft.as_ref().ok_or("There is nothing to sign.")?;
        let q = d.quote.as_ref().ok_or("The fee is not known.")?;
        if (q.from, q.chain) != (me, chain) {
            // Another window of the wallet changed it since the owner saw this.
            return Err(String::from("The account or the network has changed. Go back and start again."));
        }
        let seed = secret.seed(account).ok_or("The key of this account is missing.")?;
        let key = PrivateKey::restore(&seed, Profile::Standard, &account.leaves)
            .filter(|k| k.public() == account.public)
            .unwrap_or_else(|| PrivateKey::generate(&seed, Profile::Standard, 1));
        if key.public() != account.public {
            return Err(String::from("The key of this account is damaged. Restore the wallet from its phrase."));
        }
        // On another device the same phrase signs too. The nonce tells of that.
        let used = account.used.max(q.nonce);
        if used >= LIMIT {
            return Err(String::from("This key has made all the signatures that are safe. Move to another account."));
        }
        let frames = d.frames(&account.public, d.value, &q.gas);
        let mut tx = wallet::build(chain, me, q.nonce, q.tip, q.price, frames);
        let signature = key.sign(&tx.frame_sig_hash()).ok_or("Signing failed.")?;
        account.used = used + 1;
        let tx = wallet::attach(&mut tx, &[signature])?;
        let what = match (&d.token, d.to) {
            _ if d.wish.is_some() => d.wish.as_ref().map_or(String::new(), |w| {
                format!("{} {} for {}", html::about(w.amount, w.give.decimals as usize, 5), w.give.symbol, w.get.symbol)
            }),
            (Some((t, v, _)), _) => format!("−{} {}", html::about(*v, t.decimals as usize, 5), t.symbol),
            (None, None) => String::from("New contract"),
            (None, Some(_)) if d.value.is_zero() && d.act().is_some() => String::from(match d.act() {
                Some(Act::TakeBack { .. }) => "YIN back from a meme",
                _ => "A picture for a token",
            }),
            (None, Some(_)) if d.value.is_zero() && d.time_call().is_some() => String::from(match d.time_call() {
                Some(TimeCall::Give(..)) => "A stake given away",
                Some(TimeCall::Leave(_)) => "End of validating",
                Some(TimeCall::Claim(_)) => "Pay from blocks",
                Some(TimeCall::Withdraw(_)) => "Bond taken back",
                _ => "End of a stake",
            }),
            (None, Some(_)) => format!("−{} YIN", html::about(d.value, 18, 5)),
        };
        let hash = hex::encode0x(&tx.hash);
        self.store.sent.push(Sent { chain, from: me, hash: hash.clone(), what: what.clone(), time: self.now });
        Ok((tx.raw, what, hash))
    }

    fn on_accepted(&mut self, hash: &str, what: String) {
        self.draft = None;
        self.fields = Vec::new();
        match self.ask.take() {
            Some(a) => {
                self.answer(&a.id, Ok(text(hash)));
                self.effect("close", Json::Bool(true));
            }
            None => {
                self.go(Screen::Home);
                self.say(true, &format!("On its way: {}", what));
            }
        }
    }

    fn on_rejected(&mut self, why: String) {
        self.screen = Screen::Review;
        self.fail_quote(why);
    }
}
