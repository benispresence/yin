//! The control pages: what the command line can do, for the node's owner.

use super::{explorer, meme, names, nfts, pools, stakes, swap, validating, Fields, Page, View};
use crate::account::Address;
use crate::crypto::leansphincs::Profile;
use crate::html::{about, ago, count, parse_units, units, Html};
use crate::keys::Signer;
use crate::look::icon;
use crate::node::{self, spawn, Node, Owned, Running};
use crate::router::Door;
use crate::u256::U256;
use crate::{hex, json, os, rpc, settings, term};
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
        out.raw("<div class=\"warn alone\"><b>No other node is connected</b>").info("This node keeps trying. Until it finds one, it \
            can't tell which chain the others have, and blocks that it makes alone may be lost.").raw("</div>");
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
    out.raw("<div class=\"in\">").add(&alone(v)).raw("<div class=\"cards six\" data-live=\"cards\">");
    let mut card = |to: &str, title: &str, big: String, small: String| {
        let picture = match to {
            "stakes" => "stake",
            other => other,
        };
        out.fill("<a class=\"card\" href=\"{}/{}\">", &[&v.base, to]).raw(icon(picture)).fill("<h2>{}</h2>", &[title]);
        out.fill("<p class=\"big\">{}</p><p>{}</p></a>", &[&big, &small]);
    };
    card("accounts", "Accounts", format!("{} YIN", about(sum, 18, if sum > parse_units("10000", 18).unwrap_or(U256::ZERO) { 0 } else { 2 })), match list.len() {
        0 => String::from("Make the first one"),
        1 => String::from("In 1 account"),
        n => format!("In {} accounts", n),
    });
    let rate = v.node.hash_rate.load(Ordering::Relaxed);
    match coinbase {
        None => card("mining", "Mining", String::from("Off"), String::from("Start")),
        Some(_) if threads == 0 => card("mining", "Mining", String::from("On"), String::from("For external miners")),
        Some(_) => card("mining", "Mining", String::from("On"), format!("{} H/s", count(rate))),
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
        0 => String::from("None yet"),
        1 => String::from("In 1 stake"),
        n => format!("In {} stakes", n),
    });
    card("validating", "Validating", if running == 0 { String::from("Off") } else { format!("{} running", running) }, {
        if running == 0 { String::from("No key on this node") } else { String::from("On this node") }
    });
    let (leader, how) = meme::card(v);
    card("meme", "Meme", leader, how);
    card("network", "Peers", count(peers as u64), {
        if peers == 0 && v.node.expects_others() {
            String::from("Looking for others")
        } else if peers == 0 {
            String::from("Practice network")
        } else { String::from("Connected") }
    });
    out.raw("</div><section data-live=\"notes\"><h2>Activity</h2>");
    let notes: Vec<(u64, String)> = v.node.notes.lock().unwrap().iter().rev().take(12).cloned().collect();
    if notes.is_empty() {
        out.raw("<p class=\"empty\">Nothing yet</p>");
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
        out.raw("<p class=\"empty\">None yet</p>");
    }
    out.raw("<ul class=\"accounts\">");
    for h in &list {
        let a = hex::encode0x(&h.account);
        out.raw("<li>").add(&v.face(&h.account, "seat big")).fill("<div class=\"grow\"><h2>{}</h2>", &[&h.name]);
        out.fill("<a class=\"address\" href=\"{}/address/{}\"><code>{}</code></a>", &[&v.base, &a, &a]);
        let mut key = Html::new();
        key.fill("<p>Exactly {} YIN.</p>", &[&units(h.balance, 18)]);
        key.fill("<p>Its key can sign {} more times.</p>", &[&count(h.left)]);
        match &h.file {
            Some(f) => key.fill("<p>Key file: {}</p>", &[f]),
            None => key.raw("<p>The key is only in memory.</p>"),
        };
        out.fill("<div class=\"titled\"><p class=\"balance\">{} YIN</p>", &[about(h.balance, 18, 4).trim_start_matches('~')]).info_with(&key).raw("</div>");
        if h.open {
            out.raw("<span class=\"chip\">Open to programs</span> ");
            out.info("Programs on this computer can spend from this account without asking you, with eth_sendTransaction.");
        }
        out.fill("</div><div class=\"acts\"><a class=\"button\" href=\"{}/send?from={}\">Send</a>", &[&v.base, &a]);
        out.fill("<a class=\"button plain\" href=\"{}/deploy?from={}\">Deploy</a>", &[&v.base, &a]);
        if h.open {
            out.add(&button(v, "/accounts/close", "account", &a, "Close to programs", "plain"));
        } else {
            out.add(&button(v, "/accounts/share", "account", &a, "Open to programs", "plain"));
        }
        out.add(&button(v, "/accounts/rotate", "account", &a, "Change key", "plain"));
        out.info("The account gets a new key, and keeps its address and coins. The old key file is then of no use.").raw("</div></li>");
    }
    out.raw("</ul><div class=\"two\"><section><h2>Make an account</h2>");
    form(&mut out, v, "/accounts/new");
    out.raw("<label for=\"name\">Name</label><input id=\"name\" name=\"name\" value=\"\" placeholder=\"savings\" ");
    out.raw("maxlength=\"40\" autocomplete=\"off\"><button>Make account</button></form>");
    out.raw(match v.node.setup.dir {
        Some(_) => "<p class=\"warn\">Back up its key file. Without it, the coins are lost.</p>",
        None => "<p class=\"warn\">This node keeps nothing on disk. The key is gone when it stops.</p>",
    });
    out.raw("</section><section>").titled("h2", "Open a key file", "The file counts the signatures of its key, so use each key in \
        one place only.");
    form(&mut out, v, "/accounts/open");
    out.raw("<label for=\"file\">Path on this computer</label><input id=\"file\" name=\"file\" ");
    out.raw("placeholder=\"/home/me/savings.key\" autocomplete=\"off\" spellcheck=\"false\"><button>Open key</button></form>");
    out.raw("</section></div></section>");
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
    let seed = os::random().map_err(|e| format!("No randomness: {}", e))?;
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
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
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
    out.raw("<section class=\"band narrow\">").titled("h1", "Send", "Only send to addresses that a Yin wallet or this node made. An \
        address from MetaMask, Ledger or Trezor looks the same, but nobody can ever spend from it on Yin.");
    let list = held(v);
    if list.is_empty() {
        out.fill("<p>First <a href=\"{}/accounts\">make an account</a>.</p></section>", &[&v.base]);
        return out;
    }
    form(&mut out, v, "/send");
    choose(&mut out, "from", "From", &list, from);
    out.raw("<label for=\"to\">To</label><input id=\"to\" name=\"to\" placeholder=\"0x… or alice.yin\" autocomplete=\"off\" ");
    out.raw("spellcheck=\"false\" required><label for=\"amount\">Amount in YIN</label><input id=\"amount\" ");
    out.raw("name=\"amount\" inputmode=\"decimal\" value=\"0\" autocomplete=\"off\"><details><summary>Call a contract");
    out.raw("</summary><label for=\"data\">Data in hexadecimal</label><textarea id=\"data\" name=\"data\" rows=\"4\" ");
    out.raw("spellcheck=\"false\"></textarea></details><button>Review</button></form></section>");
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
    out.label("code", "Bytecode", "In hexadecimal, or the whole JSON file that Foundry or Hardhat made.");
    out.raw("<textarea id=\"code\" name=\"code\" rows=\"8\" spellcheck=\"false\" required></textarea>");
    out.label("args", "Constructor arguments", "Encoded in hexadecimal. Leave it empty if there are none.");
    out.raw("<input id=\"args\" name=\"args\" autocomplete=\"off\" ");
    out.raw("spellcheck=\"false\"><label for=\"amount\">Amount in YIN</label><input id=\"amount\" ");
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
        "about {} YIN, at most {}",
        about(q.likely, 18, 6).trim_start_matches('~'),
        about(q.most, 18, 6).trim_start_matches('~'),
    ));
    line(&mut out, "Gas", &count(q.gas));
    out.raw("</dl>").add(warning);
    let is_new = target.is_none_or(|a| a.nonce == 0 && a.code.is_empty());
    let own = call.to.is_some_and(|t| v.own.iter().any(|o| o.0 == t));
    if call.to.is_some() && is_new && !own {
        out.raw("<div class=\"warn\">New address. If MetaMask, Ledger or Trezor made it, the coins are lost for good.");
        out.info("It has never sent anything, so nobody has shown that they hold its key.").raw("</div>");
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
        out.fill("<p class=\"warn bad\">Not enough: the account has {} YIN, and the fee comes on top.</p>", &[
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
    let to = v.who(q.get("to")).ok_or("There is no such address or name. An address has 0x and 40 hexadecimal digits.")?;
    let data = hex::decode(q.get("data")).ok_or("The data must be hexadecimal.")?;
    let call = rpc::a_call(sender(q)?, Some(to), amount(q)?, data);
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/accounts", sent(&rpc::spend(v.node, &[call])?)));
    }
    // The question is about the address that the name stands for now.
    let address = hex::encode0x(&to);
    let fields = [("from", q.get("from")), ("to", address.as_str()), ("amount", q.get("amount")), ("data", q.get("data"))];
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
    out.raw("<section class=\"band narrow\">").titled("h1", "Mining", "This computer looks for new blocks. A mined block earns new \
        coins and the tips of its transactions.").raw("<div data-live=\"mining\">");
    match coinbase {
        None => {
            out.raw("<p class=\"lead\"><span class=\"state\">Off</span></p>");
        }
        Some(a) => {
            out.raw("<p class=\"lead\"><span class=\"state on\">On</span></p><dl class=\"facts\"><div><dt>Rewards go to</dt><dd>").add(&v.account(&a));
            out.raw("</dd></div>");
            line(&mut out, "Threads", &count(threads));
            let rate = v.node.hash_rate.load(Ordering::Relaxed);
            line(&mut out, "Speed", &format!("{} H/s", count(rate)));
            let e = v.node.chain.lock().unwrap().head();
            line(&mut out, "Difficulty", &units(e.work, 0));
            if rate > 0 {
                let seconds = e.work.div(U256::from_u64(rate)).sat_u64();
                line(&mut out, "One block alone", &format!("about {} s", count(seconds)));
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
    out.raw("spellcheck=\"false\">");
    let (now, most) = (format!("{}", if coinbase.is_some() { threads } else { 1 }), format!("{}", cores()));
    let mut words = Html::new();
    words.fill("This computer can run {} at once. With 0, the node only serves external Ethash miners through eth_getWork.", &[&most]);
    out.raw("<div class=\"titled\"><label for=\"threads\">Threads</label>").info_with(&words).raw("</div>");
    out.fill("<input id=\"threads\" name=\"threads\" type=\"number\" min=\"0\" max=\"{}\" value=\"{}\">", &[&most, &now]);
    out.raw("<label class=\"check\"><input type=\"checkbox\" name=\"dag\" value=\"yes\"");
    out.raw(if dag { " checked>" } else { ">" });
    out.raw(" Faster, with over 1 GB of memory</label>");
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
    out.fill("<section class=\"band narrow\"><div class=\"titled\"><h1>Stop {}?</h1>", &[&name]).info("It then makes no blocks and \
        casts no votes, so the stakes behind it earn nothing from blocks, the lent ones too. Its bonds stay as they are.");
    out.raw("</div>");
    if running <= 1 {
        out.raw("<div class=\"warn\">This is the last validator on this node.").info("If no other node runs one, miners soon make \
            every block, and nothing new becomes final until enough validators are back.").raw("</div>");
    }
    // A development key comes back with the node, any other only from its file.
    let known = (0..v.node.chain.lock().unwrap().config.validators.len()).any(|i| name == format!("dev-validator-{}", i));
    match &file {
        Some(path) => {
            out.fill("<p>To run it again, open <code>{}</code></p>", &[path]);
        }
        None if known => {
            out.raw("<div class=\"warn\">It runs again only after the node restarts.").info("This practice key has no file. A node \
                without --data also begins a new chain when it restarts.").raw("</div>");
        }
        None => {
            out.raw("<div class=\"warn bad\">Stopping loses this key for good.").info("It has no file, because the node runs \
                without --data.").raw("</div>");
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
            "<p class=\"empty\">None yet. Trying every few seconds</p>"
        } else {
            "<p class=\"empty\">None. This is a practice network</p>"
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
    out.raw("<div class=\"two\"><section>").titled("h2", "Add a node", "The nodes that meet each other tell each other about more \
        nodes, so one address is enough.");
    form(&mut out, v, "/network/add");
    out.raw("<label for=\"peer\">Address and port</label><input id=\"peer\" name=\"peer\" ");
    out.raw("placeholder=\"203.0.113.7:30946\" autocomplete=\"off\" spellcheck=\"false\"><button>Connect</button></form>");
    out.raw("</section><section><h2>This node</h2><dl class=\"facts\">");
    line(&mut out, "Program", crate::rpc::VERSION);
    line(&mut out, "Network", &format!("{}, chain ID {}", name, id));
    line(&mut out, "Blocks", &count(blocks));
    line(&mut out, "For wallets", &format!("http://{}", setup.rpc));
    line(&mut out, "For nodes", &setup.p2p);
    if !seeds.is_empty() {
        let mut meet = Html::new();
        meet.text(&seeds.join(", ")).info("New nodes meet the others there. This node keeps each address where a node answered.");
        out.raw("<div><dt>Meeting points</dt><dd>").add(&meet).raw("</dd></div>");
        line(&mut out, "Other known nodes", &count(open));
    }
    line(&mut out, "Files", setup.dir.as_deref().unwrap_or("None: everything is in memory"));
    line(&mut out, "Genesis", &hex::encode0x(&genesis));
    out.raw("</dl></section></div>");
    storage(&mut out, v);
    out.titled("h2", "Stop the node", "Mining and validating stop too. These pages work again once you \
        start the node.");
    if setup.dir.is_none() {
        out.raw("<p class=\"warn\">Its chain is only in memory, and will be lost.</p>");
    }
    out.add(&button(v, "/stop", "sure", "yes", "Stop the node", "danger"));
    out.raw("</section>");
    out
}

/// The choices for pictures: the value of each, and what it is called.
const STORAGE: [(&str, &str); 3] = [("off", "Off"), ("own", "My own"), ("all", "Also what I look at")];

/// Which pictures this node keeps and gives to others.
fn storage(out: &mut Html, v: &View) {
    let ((own, bytes, memory), (others, shared), (room, share)) = {
        let i = v.node.images.lock().unwrap();
        (i.sums(), i.sums_of_others(), i.rooms())
    };
    let (on, reached, told, id) = {
        let i = v.node.ipfs.lock().unwrap();
        (i.on, i.is_reached(), i.announced(), i.name())
    };
    let now = if !crate::images::can_take(v.node) { "off" } else if share > 0 { "all" } else { "own" };
    let mega = |b: u64| format!("{} MB", units(U256::from_u64(b / 10_000), 2));
    let files = |n: usize| if n == 1 { String::from("1 file") } else { format!("{} files", count(n as u64)) };
    let mut words = Html::new();
    words.raw("<p>IPFS only has what somebody's computer keeps. With this, yours is one of them.</p>");
    words.raw("<p>It has to be on to upload a picture. \"Also what I look at\" keeps the pictures of memes and other tokens that you \
        see here, and gives them to everybody, so they stay there when their creator's computer is off. Nobody checks what \
        they show.</p>");
    if let Some(d) = &v.node.setup.dir {
        words.fill("<p>When you turn it off, the files stay in {}/images.</p>", &[d]);
    }
    out.raw("<section id=\"pictures\"><div class=\"titled\"><h2>Picture storage</h2>").info_with(&words).raw("</div>");
    form(out, v, "/network/pictures");
    out.raw("<div class=\"choices\">");
    for (value, label) in STORAGE {
        out.fill("<label><input type=\"radio\" name=\"keep\" value=\"{}\"", &[value]).raw(if value == now { " checked>" } else { ">" });
        out.fill("<span>{}</span></label>", &[label]);
    }
    out.raw("</div><label for=\"room\">Room for pictures of others, in MB</label>");
    let most = format!("{}", if share > 0 { share } else { crate::images::SHARE });
    out.fill("<input id=\"room\" name=\"room\" type=\"number\" min=\"1\" max=\"1000000\" value=\"{}\">", &[&most]);
    out.raw("<button>Apply</button></form><dl class=\"facts\">");
    if room > 0 {
        line(out, "Yours", &format!("{}, {}", files(own), mega(bytes)));
        if share > 0 {
            line(out, "Of others", &format!("{}, {}", files(others), mega(shared)));
        }
        out.raw("<div><dt>In memory</dt><dd>").text(&mega(memory));
        out.info("They come from other nodes or from IPFS when you look at them.").raw("</dd></div>");
    }
    out.raw("<div><dt>On IPFS</dt><dd>");
    match (on, reached) {
        (false, _) => out.raw("Off"),
        (_, false) => {
            let port = v.node.p2p_port;
            let mut why = Html::new();
            why.raw("Nodes that others can reach give their pictures to IPFS. ").raw(match *v.node.door.lock().unwrap() {
                Door::Open => "Your router lets them in, but nobody has come over the internet yet.",
                _ => "Your router doesn't let them in by itself. In its settings, forward this port to your computer: ",
            });
            if *v.node.door.lock().unwrap() != Door::Open {
                why.text(&port.to_string());
            }
            out.raw("Not reachable yet").info_with(&why)
        }
        _ => out.fill("Announced {} of them, as {}", &[&count(told as u64), &id]),
    };
    out.raw("</dd></div></dl></section>");
}

fn set_storage(v: &View, q: &Fields) -> Result<String, String> {
    use crate::images::ROOM;
    let keep = q.get("keep");
    let share = match keep {
        "off" | "own" => 0,
        "all" => q.number("room").filter(|r| (1..=1_000_000).contains(r)).ok_or("How many MB for the pictures of others?")?,
        _ => return Err(String::from("Which pictures should the node keep?")),
    };
    {
        let mut images = v.node.images.lock().unwrap();
        let own = images.rooms().0;
        images.set_room(if keep == "off" { 0 } else if own == 0 { ROOM } else { own });
        images.set_share(share);
    }
    v.node.ipfs.lock().unwrap().on = keep != "off";
    remember(v.node);
    Ok(String::from(match keep {
        "off" => "The picture storage is off.",
        "own" => "This node keeps the pictures that you upload.",
        _ => "This node also keeps the pictures that you look at.",
    }))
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
        term::event("stopped from the control pages");
        std::process::exit(0);
    });
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>The node has stopped</h1>");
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
        "/names" => names::register(v, q).unwrap_or_else(|why| Done::Again(String::from("/names"), why)),
        _ if path.starts_with("/nfts/") => nfts::act(v, &path[6..], q),
        "/network/add" => told("/network", add_peer(v, q)),
        "/network/drop" => told("/network", drop_peer(v, q)),
        "/network/pictures" => told("/network", set_storage(v, q)),
        "/stop" => stop(v),
        _ => Done::Failed("/node", String::from("The node can't do that.")),
    }
}
