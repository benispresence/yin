//! The control pages: what the command line can do, for the node's owner.

use super::{explorer, meme, pools, stakes, swap, validating, Fields, Page, View};
use crate::account::Address;
use crate::crypto::leansphincs::Profile;
use crate::html::{about, ago, count, parse_units, position, units, Html};
use crate::keys::{self, Signer};
use crate::node::{self, spawn, Node, Owned, Running};
use crate::u256::U256;
use crate::{hex, json, rpc, settings};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

pub enum Done {
    /// Shows a page, such as a question before something is final.
    Page(String, Html),
    /// Goes to a page and says what was done.
    Go(&'static str, String),
    /// Goes to a page with fields, one of which is the transaction that was sent.
    Sent(String, Fields),
    /// Goes to a page and says what went wrong.
    Failed(&'static str, String),
    /// The same, with the form as it was filled in.
    Again(String, String),
}

pub fn page(v: &View, path: &str, q: &Fields) -> Page {
    Some(match path {
        "/node" => (String::from("My node"), overview(v)),
        "/accounts" => (String::from("Accounts"), accounts(v)),
        "/send" => (String::from("Send"), send_form(v, q.get("from"))),
        "/deploy" => (String::from("Deploy a contract"), deploy_form(v, q.get("from"))),
        "/mining" => (String::from("Mining"), mining(v)),
        "/validating" => (String::from("Validating"), validating::page(v)),
        "/network" => (String::from("Network"), network(v)),
        _ => return None,
    })
}

// What the node has

pub struct Held {
    pub account: Address,
    name: String,
    open: bool,
    left: u64,
    file: Option<String>,
    balance: U256,
}

pub fn held(v: &View) -> Vec<Held> {
    let mut out = Vec::new();
    for a in v.node.accounts.lock().unwrap().iter() {
        out.push(Held {
            account: a.signer.account(),
            name: a.name.clone(),
            open: a.open,
            left: a.signer.remaining(),
            file: a.signer.path().map(String::from),
            balance: U256::ZERO,
        });
    }
    let chain = v.node.chain.lock().unwrap();
    for h in out.iter_mut() {
        h.balance = chain.head_world().get(&h.account).map_or(U256::ZERO, |a| a.balance);
    }
    out
}

/// A choice between the owner's accounts.
pub fn choose(out: &mut Html, field: &'static str, label: &'static str, list: &[Held], chosen: &str) {
    out.fill("<label for=\"{}\">{}</label><select id=\"{}\" name=\"{}\">", &[field, label, field, field]);
    options(out, list, chosen);
    out.raw("</select>");
}

pub fn options(out: &mut Html, list: &[Held], chosen: &str) {
    for h in list {
        let a = hex::encode0x(&h.account);
        if a == chosen {
            out.fill("<option value=\"{}\" selected>", &[&a]);
        } else {
            out.fill("<option value=\"{}\">", &[&a]);
        }
        out.fill("{}: {} YIN ({})</option>", &[&h.name, &about(h.balance, 18, 4), &crate::html::short(&h.account)]);
    }
}

pub fn form(out: &mut Html, v: &View, to: &str) {
    out.fill("<form method=\"post\" action=\"{}{}\">", &[&v.base, to]);
}

pub fn button(v: &View, to: &str, field: &str, value: &str, label: &str, class: &str) -> Html {
    let mut out = Html::new();
    out.fill("<form class=\"inline\" method=\"post\" action=\"{}{}\">", &[&v.base, to]);
    out.fill("<input type=\"hidden\" name=\"{}\" value=\"{}\">", &[field, value]);
    out.fill("<button class=\"{}\">{}</button></form>", &[class, label]);
    out
}

/// A warning if there should be other nodes, but none is connected.
fn alone(v: &View) -> Html {
    let mut out = Html::new();
    out.raw("<div data-live=\"alone\">");
    if v.node.peers.lock().unwrap().is_empty() && v.node.expects_others() {
        out.raw("<p class=\"warn alone\"><b>No other node is connected.</b> This node keeps trying. Until it finds one, ");
        out.raw("it can't tell which chain the others have, and blocks that it makes alone may be lost.</p>");
    }
    out.raw("</div>");
    out
}

fn overview(v: &View) -> Html {
    let mut out = explorer::hero(v);
    let list = held(v);
    let mut sum = U256::ZERO;
    for h in &list {
        sum = sum.wadd(h.balance);
    }
    let coinbase = *v.node.coinbase.lock().unwrap();
    let threads = v.node.threads.load(Ordering::SeqCst);
    let running = v.node.validators.lock().unwrap().len();
    let peers = v.node.peers.lock().unwrap().len();
    out.raw("<div class=\"in\">").add(&alone(v)).raw("<div class=\"cards\" data-live=\"cards\">");
    let mut card = |to: &str, title: &str, big: String, small: String| {
        out.fill("<a class=\"card\" href=\"{}/{}\"><h2>{}</h2>", &[&v.base, to, title]);
        out.fill("<p class=\"big\">{}</p><p>{}</p></a>", &[&big, &small]);
    };
    card("accounts", "Accounts", format!("{} YIN", about(sum, 18, 2)), match list.len() {
        0 => String::from("Make your first account"),
        1 => String::from("In 1 account"),
        n => format!("In {} accounts", n),
    });
    let rate = v.node.hash_rate.load(Ordering::Relaxed);
    match coinbase {
        None => card("mining", "Mining", String::from("Off"), String::from("Start to earn new blocks")),
        Some(_) if threads == 0 => card("mining", "Mining", String::from("On"), String::from("For external miners")),
        Some(_) => card("mining", "Mining", String::from("On"), format!("{} hashes per second", count(rate))),
    }
    let mut locked = U256::ZERO;
    let mut stakes = 0;
    for h in &list {
        for x in rpc::time_stakes_of(v.node, &h.account) {
            locked = locked.wadd(x.stake.amount);
            stakes += 1;
        }
    }
    card("stakes", "Stake", format!("{} YIN", about(locked, 18, 2)), match stakes {
        0 => String::from("Lock YIN, and earn more the longer"),
        1 => String::from("In 1 stake"),
        n => format!("In {} stakes", n),
    });
    card("validating", "Validating", if running == 0 { String::from("Off") } else { format!("{} running", running) }, {
        if running == 0 { String::from("Earn more with a stake") } else { String::from("Validators on this node") }
    });
    let (leader, how) = meme::card(v);
    card("meme", "Meme", leader, how);
    card("network", "Peers", count(peers as u64), {
        if peers == 0 && v.node.expects_others() {
            String::from("Looking for others")
        } else if peers == 0 {
            String::from("Name another node to join it")
        } else { String::from("Connected nodes") }
    });
    out.raw("</div><section data-live=\"notes\"><h2>What happened here</h2>");
    let notes: Vec<(u64, String)> = v.node.notes.lock().unwrap().iter().rev().take(12).cloned().collect();
    if notes.is_empty() {
        out.raw("<p class=\"empty\">Nothing to report yet.</p>");
    }
    out.raw("<ul class=\"notes\">");
    for (time, what) in &notes {
        out.fill("<li><time>{}</time><span>{}</span></li>", &[&ago(*time, v.now), what]);
    }
    out.raw("</ul></section></div>");
    out
}

// Accounts

fn accounts(v: &View) -> Html {
    let list = held(v);
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>Accounts</h1>");
    if list.is_empty() {
        out.raw("<p class=\"lead\">This node has no account yet. Make one below, then mine to it or have coins sent.</p>");
    }
    out.raw("<ul class=\"accounts\">");
    for h in &list {
        let a = hex::encode0x(&h.account);
        out.raw("<li>").add(&position(&h.account, "seat big")).fill("<div class=\"grow\"><h2>{}</h2>", &[&h.name]);
        out.fill("<a class=\"address\" href=\"{}/address/{}\"><code>{}</code></a>", &[&v.base, &a, &a]);
        out.fill("<p class=\"balance\">{} YIN</p>", &[&units(h.balance, 18)]);
        out.fill("<p class=\"dim\">{} signatures left. ", &[&count(h.left)]);
        match &h.file {
            Some(f) => out.fill("Key file: <code>{}</code></p>", &[f]),
            None => out.raw("The key is only in memory.</p>"),
        };
        if h.open {
            out.raw("<p class=\"dim\">Programs on this computer can spend from it.</p>");
        }
        out.fill("</div><div class=\"acts\"><a class=\"button\" href=\"{}/send?from={}\">Send</a>", &[&v.base, &a]);
        out.fill("<a class=\"button plain\" href=\"{}/deploy?from={}\">Deploy</a>", &[&v.base, &a]);
        if h.open {
            out.add(&button(v, "/accounts/close", "account", &a, "Stop programs", "plain"));
        } else {
            out.add(&button(v, "/accounts/share", "account", &a, "Let programs spend", "plain"));
        }
        out.add(&button(v, "/accounts/rotate", "account", &a, "Change key", "plain")).raw("</div></li>");
    }
    out.raw("</ul><div class=\"two\"><section><h2>Make an account</h2>");
    form(&mut out, v, "/accounts/new");
    out.raw("<label for=\"name\">Name</label><input id=\"name\" name=\"name\" value=\"\" placeholder=\"savings\" ");
    out.raw("maxlength=\"40\" autocomplete=\"off\"><button>Make account</button></form>");
    out.raw(match v.node.setup.dir {
        Some(_) => "<p class=\"dim\">Its key goes in a file. Back that file up: without it, the coins are lost.</p>",
        None => "<p class=\"dim\">This node keeps nothing on disk, so the key is gone when it stops.</p>",
    });
    out.raw("</section><section><h2>Open a key file</h2>");
    form(&mut out, v, "/accounts/open");
    out.raw("<label for=\"file\">Path of the file on this computer</label><input id=\"file\" name=\"file\" ");
    out.raw("placeholder=\"/home/me/savings.key\" autocomplete=\"off\" spellcheck=\"false\"><button>Open key</button></form>");
    out.raw("<p class=\"dim\">Use each key in one place only: the file counts its signatures.</p></section></div></section>");
    out
}

/// Where a key named `name` goes. None if this node keeps nothing.
fn key_path(node: &Node, name: &str) -> Result<Option<String>, String> {
    let plain: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(40).collect();
    let plain = plain.trim_matches('-');
    if plain.is_empty() {
        return Err(String::from("The name needs a letter or a digit."));
    }
    let dir = match &node.setup.dir {
        Some(d) => format!("{}/keys", d),
        None => return Ok(None),
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("Can't make {}: {}", dir, e))?;
    let mut path = format!("{}/{}.key", dir, plain);
    let mut n = 2;
    while std::path::Path::new(&path).exists() {
        path = format!("{}/{}-{}.key", dir, plain, n);
        n += 1;
    }
    Ok(Some(path))
}

fn make_key(node: &Node, name: &str, profile: Profile) -> Result<Signer, String> {
    let seed = keys::random().map_err(|e| format!("No randomness: {}", e))?;
    match key_path(node, name)? {
        Some(path) => Signer::create(&path, seed, profile),
        None => Ok(Signer::from_seed(seed, profile)),
    }
}

fn remember(node: &Node) {
    if let Err(e) = settings::save(node) {
        node.note(e);
    }
}

fn new_account(v: &View, q: &Fields) -> Result<String, String> {
    let name = if q.get("name").is_empty() { "account" } else { q.get("name") };
    let signer = make_key(v.node, name, Profile::Standard)?;
    let a = hex::encode0x(&signer.account());
    v.node.accounts.lock().unwrap().push(Owned { signer, name: String::from(name), open: false });
    remember(v.node);
    Ok(format!("{} is ready: {}", name, a))
}

/// The name that a key file gets when it is opened.
fn file_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    String::from(name.strip_suffix(".key").unwrap_or(name))
}

fn open_account(v: &View, q: &Fields) -> Result<String, String> {
    let signer = Signer::open(q.get("file"))?;
    let mut accounts = v.node.accounts.lock().unwrap();
    if accounts.iter().any(|a| a.signer.public() == signer.public()) {
        return Err(String::from("This node has that key already."));
    }
    let name = file_name(q.get("file"));
    accounts.push(Owned { signer, name: name.clone(), open: false });
    drop(accounts);
    remember(v.node);
    Ok(format!("Opened {}.", name))
}

fn set_open(v: &View, q: &Fields, open: bool) -> Result<String, String> {
    let a = hex::address(q.get("account")).ok_or("Which account?")?;
    let mut accounts = v.node.accounts.lock().unwrap();
    let mut name = None;
    for k in accounts.iter_mut().filter(|k| k.signer.account() == a) {
        k.open = open;
        name = Some(k.name.clone());
    }
    drop(accounts);
    remember(v.node);
    let name = name.ok_or("This node doesn't have that account.")?;
    Ok(if open {
        format!("Programs on this computer can now spend from {} with eth_sendTransaction.", name)
    } else {
        format!("Only these pages can spend from {} now.", name)
    })
}

/// Moves an account to a new key, and swaps the keys once a block has it.
fn rotate(v: &View, q: &Fields) -> Result<String, String> {
    let a = hex::address(q.get("account")).ok_or("Which account?")?;
    let mut accounts = v.node.accounts.lock().unwrap();
    let key = accounts.iter_mut().find(|k| k.signer.account() == a).ok_or("This node doesn't have that account.")?;
    let mut new = make_key(v.node, &key.name, Profile::Standard)?;
    let hash = rpc::rotate(v.node, &mut key.signer, &mut new)?;
    new.take_over(a)?;
    let (node, name) = (v.node.clone(), key.name.clone());
    drop(accounts);
    spawn(move || {
        for _ in 0..3600 {
            let done = node.chain.lock().unwrap().find_tx(&hash).map(|(e, i)| e.receipts[i].success);
            match done {
                Some(true) => {
                    for k in node.accounts.lock().unwrap().iter_mut().filter(|k| k.signer.account() == a) {
                        if k.signer.public() != new.public() {
                            k.signer = new;
                            break;
                        }
                    }
                    remember(&node);
                    return node.note(format!("{} has its new key. The old key file is of no use any more.", name));
                }
                Some(false) => return node.note(format!("{} keeps its old key: the change failed.", name)),
                None => std::thread::sleep(Duration::from_secs(1)),
            }
        }
        node.note(format!("The new key of {} is not in a block after an hour. Both key files are kept.", name));
    });
    Ok(String::from("The new key takes over with one of the next blocks. Keep both key files until then."))
}

// Sending

fn send_form(v: &View, from: &str) -> Html {
    let mut out = Html::new();
    out.raw("<section class=\"band narrow\"><h1>Send</h1>");
    let list = held(v);
    if list.is_empty() {
        out.fill("<p>First <a href=\"{}/accounts\">make an account</a>.</p></section>", &[&v.base]);
        return out;
    }
    form(&mut out, v, "/send");
    choose(&mut out, "from", "From", &list, from);
    out.raw("<label for=\"to\">To</label><input id=\"to\" name=\"to\" placeholder=\"0x…\" autocomplete=\"off\" ");
    out.raw("spellcheck=\"false\" required><label for=\"amount\">Amount in YIN</label><input id=\"amount\" ");
    out.raw("name=\"amount\" inputmode=\"decimal\" value=\"0\" autocomplete=\"off\"><details><summary>Call a contract");
    out.raw("</summary><label for=\"data\">Data in hexadecimal</label><textarea id=\"data\" name=\"data\" rows=\"4\" ");
    out.raw("spellcheck=\"false\"></textarea></details><button>Review</button></form>");
    out.raw("<p class=\"dim\">Only send to addresses that a Yin wallet or this node made. An address from MetaMask, ");
    out.raw("Ledger or Trezor looks the same, but nobody can ever spend from it on Yin.</p></section>");
    out
}

fn deploy_form(v: &View, from: &str) -> Html {
    let mut out = Html::new();
    out.raw("<section class=\"band narrow\"><h1>Deploy a contract</h1>");
    let list = held(v);
    if list.is_empty() {
        out.fill("<p>First <a href=\"{}/accounts\">make an account</a>.</p></section>", &[&v.base]);
        return out;
    }
    form(&mut out, v, "/deploy");
    choose(&mut out, "from", "From", &list, from);
    out.raw("<label for=\"code\">Bytecode, or the JSON file that Foundry or Hardhat made</label><textarea id=\"code\" ");
    out.raw("name=\"code\" rows=\"8\" spellcheck=\"false\" required></textarea><label for=\"args\">Constructor ");
    out.raw("arguments, encoded in hexadecimal</label><input id=\"args\" name=\"args\" autocomplete=\"off\" ");
    out.raw("spellcheck=\"false\"><label for=\"amount\">Amount in YIN for the constructor</label><input id=\"amount\" ");
    out.raw("name=\"amount\" inputmode=\"decimal\" value=\"0\" autocomplete=\"off\"><button>Review</button></form></section>");
    out
}

/// Bytecode in hexadecimal, or from a compiler's JSON.
fn read_code(text: &str) -> Option<Vec<u8>> {
    if !text.starts_with('{') {
        return hex::decode(text);
    }
    let file = json::parse(text)?;
    let code = file.get("bytecode")?;
    hex::decode(code.get("object").unwrap_or(code).str()?)
}

pub fn amount(q: &Fields) -> Result<U256, String> {
    let given = q.get("amount");
    let given = if given.is_empty() { "0" } else { given };
    parse_units(given, 18).ok_or(String::from("The amount must be a number such as 1.5, with up to 18 decimal places."))
}

pub fn hidden(out: &mut Html, name: &str, value: &str) {
    out.fill("<input type=\"hidden\" name=\"{}\" value=\"{}\">", &[name, value]);
}

fn line(out: &mut Html, label: &'static str, value: &str) {
    out.fill("<div><dt>{}</dt><dd>{}</dd></div>", &[label, value]);
}

/// Shows what a transaction does and costs, before anything is signed.
fn review(v: &View, title: &str, to: &str, call: &crate::tx::Tx, fields: &[(&str, &str)]) -> Result<Done, String> {
    review_with(v, title, to, std::slice::from_ref(call), fields, &Html::new(), &Html::new())
}

/// The same with more facts about the transaction, and a warning.
pub fn review_with(
    v: &View,
    title: &str,
    to: &str,
    calls: &[crate::tx::Tx],
    fields: &[(&str, &str)],
    facts: &Html,
    warning: &Html,
) -> Result<Done, String> {
    // Approvals can come before the call that matters.
    let call = calls.last().ok_or("There is nothing to do.")?;
    let q = rpc::quote(v.node, calls).map_err(|e| format!("This would fail: {}.", e))?;
    let target = {
        let chain = v.node.chain.lock().unwrap();
        call.to.and_then(|t| chain.head_world().get(&t).cloned())
    };
    let mut out = Html::new();
    out.fill("<section class=\"band narrow\"><h1>{}</h1><dl class=\"facts\">", &[title]);
    out.raw("<div><dt>From</dt><dd>").add(&v.account(&call.sender)).raw("</dd></div>");
    if let Some(t) = &call.to {
        out.raw("<div><dt>To</dt><dd>").add(&v.account(t));
        out.fill("<code>{}</code></dd></div>", &[&hex::encode0x(t)]);
    }
    line(&mut out, "Amount", &format!("{} YIN", units(call.value, 18)));
    out.add(facts);
    if !call.data.is_empty() {
        line(&mut out, "Data", &format!("{} bytes", count(call.data.len() as u64)));
    }
    line(&mut out, "Fee", &format!(
        "about {} YIN, and never more than {}",
        about(q.likely, 18, 6).trim_start_matches('~'),
        about(q.most, 18, 6).trim_start_matches('~'),
    ));
    line(&mut out, "Gas", &count(q.gas));
    out.raw("</dl>").add(warning);
    let is_new = target.is_none_or(|a| a.nonce == 0 && a.code.is_empty());
    let own = call.to.is_some_and(|t| v.own.iter().any(|o| o.0 == t));
    if call.to.is_some() && is_new && !own {
        out.raw("<p class=\"warn\">This address has never sent anything, so nobody has shown that they hold its key. ");
        out.raw("If MetaMask, Ledger or Trezor made it, the coins are lost for good.</p>");
    }
    if affordable(&mut out, v, call, &q) {
        yes(&mut out, v, to, fields, "Sign and send");
    }
    out.fill("<p><a href=\"{}/accounts\">Cancel</a></p></section>", &[&v.base]);
    Ok(Done::Page(String::from(title), out))
}

/// Whether the account has the amount and the fee. Says so if it doesn't.
fn affordable(out: &mut Html, v: &View, call: &crate::tx::Tx, q: &rpc::Quote) -> bool {
    let balance = v.node.chain.lock().unwrap().head_world().get(&call.sender).map_or(U256::ZERO, |a| a.balance);
    let enough = call.value.wadd(q.most) <= balance;
    if !enough {
        out.fill("<p class=\"warn bad\">The account has {} YIN. That is too little for the amount and the fee.</p>", &[
            &units(balance, 18),
        ]);
    }
    enough
}

/// The button that signs, with what the review was about.
fn yes(out: &mut Html, v: &View, to: &str, fields: &[(&str, &str)], label: &str) {
    form(out, v, to);
    for (name, value) in fields {
        hidden(out, name, value);
    }
    hidden(out, "sure", "yes");
    out.fill("<button class=\"main\">{}</button></form>", &[label]);
}

/// What a card asks before it signs.
pub struct Question<'a> {
    pub title: &'static str,
    /// What the button says.
    pub yes: &'static str,
    /// The page to go back to, with what was filled in.
    pub back: &'a str,
    pub to: &'a str,
    pub fields: &'a [(&'a str, &'a str)],
    /// The amounts, large.
    pub top: &'a Html,
    pub facts: &'a Html,
    pub warning: &'a Html,
}

/// Like `review_with`, as a card. What only few want to know is folded away.
pub fn confirm(v: &View, calls: &[crate::tx::Tx], c: &Question) -> Result<Done, String> {
    let call = calls.last().ok_or("There is nothing to do.")?;
    let q = rpc::quote(v.node, calls).map_err(|e| format!("This would fail: {}.", e))?;
    let mut out = Html::new();
    out.fill("<section class=\"band trade\"><div class=\"desk\"><div class=\"desk-top\"><a class=\"icon\" href=\"{}{}\" ", &[&v.base, c.back]);
    out.raw("aria-label=\"Back\">").raw(BACK).fill("</a><h1>{}</h1></div>", &[c.title]);
    out.add(c.top).raw("<dl class=\"facts\">").add(c.facts);
    line(&mut out, "Network fee", &format!("about {} YIN", about(q.likely, 18, 6).trim_start_matches('~')));
    out.raw("<div><dt>Account</dt><dd>").add(&v.account(&call.sender)).raw("</dd></div></dl>").add(c.warning);
    if affordable(&mut out, v, call, &q) {
        yes(&mut out, v, c.to, c.fields, c.yes);
    }
    out.raw("<details><summary><span>Transaction</span>").raw(swap::DOWN).raw("</summary><dl class=\"facts\">");
    if let Some(t) = &call.to {
        out.raw("<div><dt>To</dt><dd>").add(&v.account(t)).raw("</dd></div>");
    }
    line(&mut out, "Amount", &format!("{} YIN", units(call.value, 18)));
    line(&mut out, "Data", &format!("{} bytes", count(call.data.len() as u64)));
    line(&mut out, "Highest fee", &format!("{} YIN", about(q.most, 18, 6).trim_start_matches('~')));
    line(&mut out, "Gas", &count(q.gas));
    out.raw("</dl></details></div></section>");
    Ok(Done::Page(String::from(c.title), out))
}

pub const BACK: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M20 12H5M11 5.5 4.5 12l6.5 6.5\"/></svg>";

pub fn sent(hash: &[u8; 32]) -> String {
    format!("Sent. The transaction is {}", hex::encode0x(hash))
}

pub fn sender(q: &Fields) -> Result<Address, String> {
    hex::address(q.get("from")).ok_or(String::from("Which account should send?"))
}

fn send(v: &View, q: &Fields) -> Result<Done, String> {
    let to = hex::address(q.get("to")).ok_or("An address has 0x and 40 hexadecimal digits.")?;
    let data = hex::decode(q.get("data")).ok_or("The data must be hexadecimal.")?;
    let call = rpc::a_call(sender(q)?, Some(to), amount(q)?, data);
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/accounts", sent(&rpc::spend(v.node, &[call])?)));
    }
    let fields = ["from", "to", "amount", "data"].map(|n| (n, q.get(n)));
    review(v, "Send this?", "/send", &call, &fields)
}

fn deploy(v: &View, q: &Fields) -> Result<Done, String> {
    let mut code = read_code(q.get("code")).ok_or("There is no bytecode in this text.")?;
    code.extend_from_slice(&hex::decode(q.get("args")).ok_or("The arguments must be hexadecimal.")?);
    if code.is_empty() {
        return Err(String::from("The bytecode is empty."));
    }
    let call = rpc::a_call(sender(q)?, None, amount(q)?, code);
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/accounts", sent(&rpc::spend(v.node, &[call])?)));
    }
    let code = hex::encode0x(&call.data);
    let fields = [("from", q.get("from")), ("code", code.as_str()), ("amount", q.get("amount"))];
    review(v, "Deploy this?", "/deploy", &call, &fields)
}

// Mining

fn cores() -> u64 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u64)
}

fn mining(v: &View) -> Html {
    let coinbase = *v.node.coinbase.lock().unwrap();
    let threads = v.node.threads.load(Ordering::SeqCst);
    let dag = v.node.dag.load(Ordering::SeqCst);
    let mut out = Html::new();
    out.raw("<section class=\"band narrow\"><h1>Mining</h1><div data-live=\"mining\">");
    match coinbase {
        None => {
            out.raw("<p class=\"lead\">Off. A mined block earns 2 YIN and the tips of its transactions.</p>");
        }
        Some(a) => {
            out.raw("<p class=\"lead\">On.</p><dl class=\"facts\"><div><dt>Rewards go to</dt><dd>").add(&v.account(&a));
            out.raw("</dd></div>");
            line(&mut out, "Threads", &count(threads));
            let rate = v.node.hash_rate.load(Ordering::Relaxed);
            line(&mut out, "Speed", &format!("{} hashes per second", count(rate)));
            let e = v.node.chain.lock().unwrap().head();
            line(&mut out, "Difficulty", &units(e.work, 0));
            if rate > 0 {
                let seconds = e.work.div(U256::from_u64(rate)).sat_u64();
                line(&mut out, "Time for a block alone", &format!("about {} s", count(seconds)));
            }
            out.raw("</dl>");
        }
    }
    out.raw("</div>");
    if coinbase.is_some() {
        out.add(&button(v, "/mining/stop", "sure", "yes", "Stop mining", "plain"));
    }
    out.fill("<h2>{}</h2>", &[if coinbase.is_some() { "Change it" } else { "Start" }]);
    let list = held(v);
    form(&mut out, v, "/mining/start");
    let chosen = coinbase.map_or(String::new(), |a| hex::encode0x(&a));
    if !list.is_empty() {
        choose(&mut out, "to", "Rewards go to", &list, &chosen);
    }
    let other = if list.iter().any(|h| hex::encode0x(&h.account) == chosen) { "" } else { &chosen };
    out.raw("<label for=\"other\">").raw(if list.is_empty() { "Rewards go to" } else { "Or to another Yin address" });
    out.fill("</label><input id=\"other\" name=\"other\" value=\"{}\" placeholder=\"0x…\" autocomplete=\"off\" ", &[other]);
    out.raw("spellcheck=\"false\"><label for=\"threads\">Threads</label>");
    let (now, most) = (format!("{}", if coinbase.is_some() { threads } else { 1 }), format!("{}", cores()));
    out.fill("<input id=\"threads\" name=\"threads\" type=\"number\" min=\"0\" max=\"{}\" value=\"{}\">", &[&most, &now]);
    out.fill("<p class=\"dim\">This computer can run {} at once. With 0, the node only serves external Ethash miners ", &[&most]);
    out.raw("through eth_getWork.</p><label class=\"check\"><input type=\"checkbox\" name=\"dag\" value=\"yes\"");
    out.raw(if dag { " checked>" } else { ">" });
    out.raw(" Mine faster with the full dataset, which needs over 1 GB of memory</label>");
    out.fill("<button>{}</button></form></section>", &[if coinbase.is_some() { "Apply" } else { "Start mining" }]);
    out
}

fn start_mining(v: &View, q: &Fields) -> Result<String, String> {
    let to = if q.get("other").is_empty() { q.get("to") } else { q.get("other") };
    let to = hex::address(to).ok_or("Where should the rewards go? Make an account first, or give an address.")?;
    let threads = q.number("threads").filter(|t| *t <= 256).ok_or("How many threads?")?;
    v.node.dag.store(q.get("dag") == "yes", Ordering::SeqCst);
    *v.node.coinbase.lock().unwrap() = Some(to);
    node::set_threads(v.node, threads);
    remember(v.node);
    Ok(String::from("Mining is on."))
}

fn stop_mining(v: &View) -> Result<String, String> {
    *v.node.coinbase.lock().unwrap() = None;
    node::set_threads(v.node, 0);
    v.node.hash_rate.store(0, Ordering::Relaxed);
    remember(v.node);
    Ok(String::from("Mining is off."))
}

// Validating

fn add_validator(node: &Node, name: &str, signer: Signer) -> Result<String, String> {
    let mut running = node.validators.lock().unwrap();
    if running.iter().any(|r| r.signer.public() == signer.public()) {
        return Err(String::from("That key is running already."));
    }
    running.push(Running::new(name, signer));
    drop(running);
    let first = node.accounts.lock().unwrap().first().map(|a| a.signer.account());
    let mut fees = node.fees.lock().unwrap();
    if *fees == [0; 20] {
        *fees = first.unwrap_or([0; 20]);
    }
    drop(fees);
    remember(node);
    Ok(format!("The key {} runs on this node.", name))
}

fn validator_key(v: &View, q: &Fields) -> Result<String, String> {
    let name = String::from(if q.get("name").is_empty() { "validator" } else { q.get("name") });
    if q.get("size") == "small" {
        return add_validator(v.node, &name, make_key(v.node, &name, Profile::Standard)?);
    }
    let node: Arc<Node> = v.node.clone();
    node.note(format!("Making the key {}. This takes some minutes.", name));
    spawn(move || {
        let done = make_key(&node, &name, Profile::Automated).and_then(|s| add_validator(&node, &name, s));
        match done {
            Ok(m) | Err(m) => node.note(m),
        }
    });
    Ok(String::from("Making the key. It takes some minutes, and then shows up here."))
}

/// Stops a validator's key here, once the owner has read what that means.
fn stop_validator(v: &View, q: &Fields) -> Result<Done, String> {
    let public = hex::decode(q.get("key")).ok_or("Which key?")?;
    let (name, file, running) = {
        let mut running = v.node.validators.lock().unwrap();
        let at = running.iter().position(|r| r.signer.public()[..] == public[..]).ok_or("That key doesn't run here.")?;
        let (name, file) = (running[at].name.clone(), running[at].signer.path().map(String::from));
        if q.get("sure") == "yes" {
            running.remove(at);
        }
        (name, file, running.len())
    };
    if q.get("sure") == "yes" {
        remember(v.node);
        return Ok(Done::Go("/validating", format!("{} no longer runs here. Its bonds are unchanged.", name)));
    }
    let mut out = Html::new();
    out.fill("<section class=\"band narrow\"><h1>Stop {}?</h1><p>It then makes no blocks and casts no votes, so its time ", &[&name]);
    out.raw("stakes earn nothing from blocks, the lent ones too. Its bonds stay as they are.</p>");
    if running <= 1 {
        out.raw("<p>It is the last validator on this node. If no other node runs one, miners soon make every block, and ");
        out.raw("nothing new becomes final until enough validators are back.</p>");
    }
    // A development key comes back with the node, any other only from its file.
    let known = (0..v.node.chain.lock().unwrap().config.validators.len()).any(|i| name == format!("dev-validator-{}", i));
    match &file {
        Some(path) => {
            out.fill("<p>To run it again, open its key file:</p><p><code>{}</code></p>", &[path]);
        }
        None if known => {
            out.raw("<p class=\"warn\">This practice key has no file. It runs again only after the node restarts, and a node ");
            out.raw("without <code>--data</code> then begins a new chain.</p>");
        }
        None => {
            out.raw("<p class=\"warn bad\">This key has no file, because the node runs without <code>--data</code>. Stopping it ");
            out.raw("loses it for good.</p>");
        }
    }
    form(&mut out, v, "/validating/remove");
    hidden(&mut out, "key", q.get("key"));
    hidden(&mut out, "sure", "yes");
    out.fill("<button>Stop it</button></form><p><a href=\"{}/validating\">Keep it running</a></p></section>", &[&v.base]);
    Ok(Done::Page(format!("Stop {}?", name), out))
}

fn set_fees(v: &View, q: &Fields) -> Result<String, String> {
    let to = hex::address(q.get("to")).ok_or("Which address?")?;
    *v.node.fees.lock().unwrap() = to;
    remember(v.node);
    Ok(String::from("Tips of your staked blocks go there from now on."))
}

// Network

fn network(v: &View) -> Html {
    let (id, genesis, blocks, name) = {
        let c = v.node.chain.lock().unwrap();
        (c.config.chain_id, c.genesis_hash(), c.head().block.header.number, c.config.name.clone())
    };
    let setup = &v.node.setup;
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>Network</h1>").add(&alone(v)).raw("<div data-live=\"peers\"><h2>Connected nodes</h2>");
    let peers: Vec<String> = v.node.peers.lock().unwrap().iter().map(|p| p.address.clone()).collect();
    if peers.is_empty() {
        out.raw(if v.node.expects_others() {
            "<p class=\"empty\">None yet. The node tries the addresses that it knows every few seconds.</p>"
        } else {
            "<p class=\"empty\">None. A practice network has only the nodes that you name below.</p>"
        });
    }
    out.raw("<ul class=\"peers\">");
    for p in &peers {
        out.fill("<li><code>{}</code>", &[p]).add(&button(v, "/network/drop", "peer", p, "Disconnect", "plain small")).raw("</li>");
    }
    out.raw("</ul></div>");
    let (mut seeds, mut open) = (Vec::new(), 0);
    for (a, k) in v.node.addresses.lock().unwrap().iter() {
        if k.seed {
            seeds.push(a.clone());
        } else if k.open {
            open += 1;
        }
    }
    seeds.sort();
    if !seeds.is_empty() {
        out.fill("<p>New nodes meet the others through {}. ", &[&seeds.join(" and ")]);
        out.fill("This node also knows {} other addresses where nodes answered, and keeps them for its next start.</p>", &[&count(open)]);
    }
    out.raw("<div class=\"two\"><section><h2>Add a node</h2>");
    form(&mut out, v, "/network/add");
    out.raw("<label for=\"peer\">Its address and port</label><input id=\"peer\" name=\"peer\" ");
    out.raw("placeholder=\"203.0.113.7:30946\" autocomplete=\"off\" spellcheck=\"false\"><button>Connect</button></form>");
    out.raw("</section><section><h2>This node</h2><dl class=\"facts\">");
    line(&mut out, "Program", crate::rpc::VERSION);
    line(&mut out, "Network", &format!("{}, chain ID {}", name, id));
    line(&mut out, "Blocks", &count(blocks));
    line(&mut out, "For wallets", &format!("http://{}", setup.rpc));
    line(&mut out, "For nodes", &setup.p2p);
    let (here, missing, bytes) = v.node.images.lock().unwrap().sums();
    let lack = if missing == 0 { String::new() } else { format!(", and {} to come", count(missing as u64)) };
    line(&mut out, "Pictures of tokens", &format!("{} files, {} MB{}", count(here as u64), units(U256::from_u64(bytes / 10_000), 2), lack));
    let (on, reached, told, id) = {
        let i = v.node.ipfs.lock().unwrap();
        (i.on, i.is_reached(), i.announced(), i.name())
    };
    line(&mut out, "On IPFS", &match (on, reached) {
        (false, _) => String::from("Off"),
        (_, false) => String::from("Nodes that others can reach do this. Nobody has come to this one over the internet yet."),
        _ => format!("Announced {} of them, as {}", count(told as u64), id),
    });
    line(&mut out, "Files", setup.dir.as_deref().unwrap_or("None: everything is in memory"));
    line(&mut out, "Genesis", &hex::encode0x(&genesis));
    out.raw("</dl></section></div><h2>Stop the node</h2><p>Mining and staking stop too. These pages work again once ");
    out.raw("you start the node.</p>").add(&button(v, "/stop", "sure", "yes", "Stop the node", "danger"));
    out.raw("</section>");
    out
}

fn add_peer(v: &View, q: &Fields) -> Result<String, String> {
    if !v.node.name_peer(q.get("peer")) {
        return Err(String::from("An address looks like 203.0.113.7:30946 or example.org:30946."));
    }
    remember(v.node);
    Ok(String::from("The node tries to connect every few seconds."))
}

fn drop_peer(v: &View, q: &Fields) -> Result<String, String> {
    let which = q.get("peer");
    v.node.addresses.lock().unwrap().remove(which);
    v.node.named.lock().unwrap().retain(|p| p != which);
    let peers = v.node.peers.lock().unwrap().clone();
    for p in peers.iter().filter(|p| p.address == which) {
        p.close();
    }
    remember(v.node);
    Ok(format!("Disconnected from {}.", which))
}

fn stop(v: &View) -> Done {
    let node = v.node.clone();
    spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        // With these locks, no key and no block is half written.
        let _validators = node.validators.lock().unwrap();
        let _accounts = node.accounts.lock().unwrap();
        let _chain = node.chain.lock().unwrap();
        println!("stopped from the control pages");
        std::process::exit(0);
    });
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>The node has stopped</h1><p class=\"lead\">Start it again to use these pages.</p>");
    out.raw("</section>");
    Done::Page(String::from("Stopped"), out)
}

pub fn act(v: &View, path: &str, q: &Fields) -> Done {
    let told = |at: &'static str, r: Result<String, String>| match r {
        Ok(what) => Done::Go(at, what),
        Err(why) => Done::Failed(at, why),
    };
    let shown = |at: &'static str, r: Result<Done, String>| r.unwrap_or_else(|why| Done::Failed(at, why));
    match path {
        "/accounts/new" => told("/accounts", new_account(v, q)),
        "/accounts/open" => told("/accounts", open_account(v, q)),
        "/accounts/share" => told("/accounts", set_open(v, q, true)),
        "/accounts/close" => told("/accounts", set_open(v, q, false)),
        "/accounts/rotate" => told("/accounts", rotate(v, q)),
        "/send" => shown("/send", send(v, q)),
        "/deploy" => shown("/deploy", deploy(v, q)),
        "/mining/start" => told("/mining", start_mining(v, q)),
        "/mining/stop" => told("/mining", stop_mining(v)),
        "/validating/key" => told("/validating", validator_key(v, q)),
        "/validating/open" => {
            told("/validating", Signer::open(q.get("file")).and_then(|s| add_validator(v.node, &file_name(q.get("file")), s)))
        }
        "/validating/begin" => shown("/validating", validating::begin(v, q)),
        "/validating/lend" => shown("/validating", validating::lend(v, q)),
        "/validating/claim" => shown("/validating", validating::collect(v, q)),
        "/validating/leave" => shown("/validating", validating::leave(v, q)),
        "/validating/withdraw" => shown("/validating", validating::withdraw(v, q)),
        "/validating/remove" => shown("/validating", stop_validator(v, q)),
        "/validating/fees" => told("/validating", set_fees(v, q)),
        "/stakes/start" => shown("/stakes", stakes::start(v, q)),
        "/stakes/end" => shown("/stakes", stakes::end(v, q)),
        "/stakes/give" => shown("/stakes", stakes::give(v, q)),
        "/swap" => swap::swap(v, q).unwrap_or_else(|why| Done::Again(String::from("/swap"), why)),
        "/swap/add" => pools::add(v, q).unwrap_or_else(|why| Done::Again(String::from("/swap/add"), why)),
        "/swap/take" => shown("/swap/liquidity", pools::take(v, q)),
        _ if path.starts_with("/meme/") => meme::act(v, &path[6..], q),
        "/network/add" => told("/network", add_peer(v, q)),
        "/network/drop" => told("/network", drop_peer(v, q)),
        "/stop" => stop(v),
        _ => Done::Failed("/node", String::from("The node can't do that.")),
    }
}
