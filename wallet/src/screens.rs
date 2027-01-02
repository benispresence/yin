//! What the wallet shows. Every button names what it does in `data-do`, and
//! every form too; the page only passes that on.

use crate::account::{Address, COLLECTIONS, IMAGES, MARKET, MEME, NAMES, NEW_IMAGES, POSITIONS, PROFILES, ROUTER, STAKING, TIME};
use crate::app::{least_bond, App, Bond, Draft, Quote, Screen, Stake, TimeNote, Wish};
use crate::app::{APPROVE, APPROVE_ALL, LEAST_DAYS, REGISTER, TRANSFER};
use crate::hex;
use crate::html::{about, ago, count, date, digits, position, short, units, Html};
use crate::meme::Act;
use crate::look::{icon, LOGO, MARK};
use crate::memes::{self, picture};
use crate::nfts;
use crate::phrase;
use crate::store::{Account, Token, LIMIT};
use crate::trade::{Call, Swap, YIN};
use crate::u256::U256;
use crate::wiki::{self, Links};

pub fn draw(app: &App) -> Html {
    let mut out = Html::new();
    header(app, &mut out);
    if let Some((good, what)) = &app.said {
        out.fill("<p class=\"said {}\" role=\"status\">{}</p>", &[if *good { "good" } else { "bad" }, what]);
    }
    out.raw("<main>");
    match &app.screen {
        Screen::Welcome => welcome(app, &mut out),
        Screen::Create => create(&mut out),
        Screen::Words => words(app, &mut out),
        Screen::Check => check(app, &mut out),
        Screen::Restore => restore(&mut out),
        Screen::Import => import(app, &mut out),
        Screen::Unlock => unlock(app, &mut out),
        Screen::Wait(what) => {
            out.fill("<div class=\"wait\"><p>{}…</p>", &[what]).raw(MARK).raw("</div>");
        }
        Screen::Home => home(app, &mut out),
        Screen::Tokens => tokens(app, &mut out),
        Screen::Stakes => stakes(app, &mut out),
        Screen::Stake => stake(app, &mut out),
        Screen::One(id) => one(app, *id, &mut out),
        Screen::Lend(id) => lend(app, *id, &mut out),
        Screen::Give(id) => give(app, *id, &mut out),
        Screen::Memes => memes::list(app, &mut out),
        Screen::Meme(id) => memes::one(app, *id, &mut out),
        Screen::Nfts => nfts::list(app, &mut out),
        Screen::Nft(at, id) => nfts::one(app, at, *id, &mut out),
        Screen::Name => nfts::name(app, &mut out),
        Screen::Send => send(app, &mut out),
        Screen::Swap => swap(app, &mut out),
        Screen::Review => review(app, &mut out),
        Screen::Receive => receive(app, &mut out),
        Screen::Accounts => accounts(app, &mut out),
        Screen::AddToken => add_token(app, &mut out),
        Screen::Settings => settings(app, &mut out),
        Screen::Networks => networks(app, &mut out),
        Screen::Sites => sites(app, &mut out),
        Screen::ShowSecret => show_secret(app, &mut out),
        Screen::Secret(s) => secret(s, &mut out),
        Screen::Connect => connect(app, &mut out),
        Screen::Watch => watch(app, &mut out),
        Screen::Wiki(topic) => read(topic, &mut out),
    }
    out.raw("</main>");
    out
}

fn header(app: &App, out: &mut Html) {
    out.raw("<header>");
    let open = !matches!(
        app.screen,
        Screen::Welcome | Screen::Create | Screen::Words | Screen::Check | Screen::Restore | Screen::Unlock | Screen::Wait(_)
    ) && !app.store.vault.is_null();
    if !open {
        out.raw(MARK).raw("<b>Yin</b></header>");
        return;
    }
    let net = app.store.net();
    if app.ask.is_some() {
        out.raw(MARK).fill("<span class=\"net\">{}</span></header>", &[&net.name]);
        return;
    }
    out.raw("<button class=\"home\" data-do=\"go\" data-value=\"home\" aria-label=\"Home\" title=\"Home\">").raw(MARK).raw("</button>");
    out.raw("<button class=\"net\" data-do=\"go\" data-value=\"networks\" title=\"Network\">");
    out.fill("<i class=\"{}\"></i>{}</button><span class=\"grow\"></span>", &[
        if app.seen.problem.is_some() { "off" } else { "on" },
        &net.name,
    ]);
    if app.can_read() {
        let topic = about_screen(&app.screen);
        let to = if topic.is_empty() { String::from("wiki") } else { format!("wiki:{}", topic) };
        out.fill("<button class=\"quiet\" data-do=\"go\" data-value=\"{}\" aria-label=\"Wiki\" title=\"Wiki\">", &[&to]);
        out.raw(icon("wiki")).raw("</button>");
    }
    out.raw("<button class=\"quiet\" data-do=\"go\" data-value=\"settings\" aria-label=\"Settings\" title=\"Settings\">");
    out.raw(icon("settings")).raw("</button>");
    out.raw("<button class=\"quiet\" data-do=\"lock\">Lock</button></header>");
}

/// The topic of the wiki that explains a screen, or none for the list of all.
fn about_screen(s: &Screen) -> &'static str {
    match s {
        Screen::Stakes | Screen::Stake | Screen::One(_) | Screen::Give(_) => "stake",
        Screen::Lend(_) => "lend",
        Screen::Memes | Screen::Meme(_) => "meme",
        Screen::Nfts | Screen::Nft(..) => "nfts",
        Screen::Name => "names",
        Screen::Send | Screen::Receive | Screen::AddToken => "send",
        Screen::Swap => "swap",
        Screen::Accounts | Screen::Networks | Screen::Sites | Screen::Settings => "wallet",
        _ => "",
    }
}

/// A topic of the wiki, or all of them.
fn read(topic: &'static str, out: &mut Html) {
    let t = match wiki::topic(topic) {
        Some(t) => t,
        None => {
            title(out, "back", "Wiki");
            for (group, topics) in wiki::groups() {
                out.fill("<h2>{}</h2><ul class=\"items links\">", &[group]);
                for name in topics {
                    if let Some(t) = wiki::topic(name) {
                        out.fill("<li><button data-do=\"go\" data-value=\"wiki:{}\"><b>{}</b><small>{}</small></button></li>", &[
                            name,
                            &t.title,
                            &wiki::first(t.about),
                        ]);
                    }
                }
                out.raw("</ul>");
            }
            return;
        }
    };
    title(out, "back", &t.title);
    out.raw("<article>").add(&wiki::body(&t, &Links::Wallet)).raw("</article>");
    out.raw("<button class=\"plain\" data-do=\"go\" data-value=\"wiki\">All topics</button>");
}

pub fn title(out: &mut Html, back: &'static str, name: &str) {
    out.fill("<div class=\"head\"><button class=\"quiet back\" data-do=\"go\" data-value=\"{}\">Back</button>", &[back]);
    out.fill("<h1>{}</h1></div>", &[name]);
}

fn passwords(out: &mut Html) {
    out.raw("<label for=\"password\">New password</label><input id=\"password\" name=\"password\" type=\"password\" ");
    out.raw("minlength=\"8\" autocomplete=\"new-password\" required><label for=\"again\">The same password again</label>");
    out.raw("<input id=\"again\" name=\"again\" type=\"password\" autocomplete=\"new-password\" required>");
    out.raw("<p class=\"dim\">Nobody can reset it.</p>");
}

// Making a wallet

fn welcome(app: &App, out: &mut Html) {
    out.raw("<div class=\"cover\"><svg viewBox=\"0 0 460 230\" aria-hidden=\"true\"><path fill=\"#00609a\" d=\"M322 0H460V230H264z\"/>");
    out.raw("<path fill=\"#01f0f7\" d=\"M318 0H323L265 230H260z\"/><g transform=\"translate(140 25) scale(0.9)\">").raw(LOGO);
    out.raw("</g></svg></div>").titled("h1", "A wallet that quantum computers can't open", "It keeps your YIN and signs with leanSPHINCS, \
        on this device.");
    if app.role == "popup" {
        out.raw("<div class=\"stack\"><button data-do=\"tab\">Get started</button>");
        out.raw("<button class=\"plain\" data-do=\"go\" data-value=\"wiki:yin\">What is Yin?</button></div>");
        return;
    }
    out.raw("<div class=\"stack\"><button data-do=\"go\" data-value=\"create\">Make a new wallet</button>");
    out.raw("<button class=\"plain\" data-do=\"go\" data-value=\"restore\">I have a recovery phrase</button>");
    out.raw("<button class=\"plain\" data-do=\"go\" data-value=\"import\">I have a key file</button>");
    out.raw("<button class=\"quiet\" data-do=\"go\" data-value=\"wiki:yin\">What is Yin?</button></div>");
}

fn create(out: &mut Html) {
    title(out, "welcome", "Choose a password");
    out.raw("<form data-do=\"create\">");
    passwords(out);
    out.raw("<button>Continue</button></form>");
}

fn words(app: &App, out: &mut Html) {
    out.titled("h1", "Write down these 24 words", "<p>They are the wallet: without them, nobody can bring it back. Keep them on paper, in \
        order, and don't photograph them.</p><p>Use them with Yin only. In MetaMask or a Ledger they would open other accounts.</p>");
    out.raw("<p class=\"warn\">Whoever has them has your coins.</p><ol class=\"words\">");
    for w in phrase::encode(&app.fresh.unwrap_or([0; 32])) {
        out.fill("<li>{}</li>", &[w]);
    }
    out.raw("</ol><button data-do=\"wrote\">I wrote them down</button>");
}

fn check(app: &App, out: &mut Html) {
    out.raw("<h1>Check what you wrote</h1><form data-do=\"check\">");
    for i in app.asked_words() {
        let n = format!("{}", i + 1);
        let id = format!("word{}", i);
        out.fill("<label for=\"{}\">Word {}</label>", &[&id, &n]);
        out.fill("<input id=\"{}\" name=\"{}\" autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" required>", &[
            &id, &id,
        ]);
    }
    out.raw("<button>Finish</button></form><button class=\"quiet\" data-do=\"words\">Show the words again</button>");
}

fn restore(out: &mut Html) {
    title(out, "welcome", "Restore a wallet");
    out.raw("<form data-do=\"restore\"><label for=\"words\">Your 24 words, in order</label><textarea id=\"words\" ");
    out.raw("name=\"words\" rows=\"4\" autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" required></textarea>");
    passwords(out);
    out.raw("<button>Restore</button></form>");
}

fn import(app: &App, out: &mut Html) {
    let first = app.store.vault.is_null();
    title(out, if first { "welcome" } else { "accounts" }, "Use a key file");
    let file = app.fields.iter().find(|f| f.0 == "file").map_or("", |f| f.1.as_str());
    out.raw("<form data-do=\"import\">").label("file", "Text of the key file", "What is in the file that <code>yin key new</code> made.");
    out.raw("<textarea id=\"file\" name=\"file\" rows=\"5\" autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" ");
    out.fill("required>{}</textarea>", &[file]);
    if first {
        passwords(out);
    } else {
        out.raw("<label for=\"password\">The wallet's password</label><input id=\"password\" name=\"password\" ");
        out.raw("type=\"password\" autocomplete=\"current-password\" required>");
    }
    out.raw("<div class=\"warn\">Keep the file, and sign with it only here.").info("<p>The recovery phrase does not bring this account \
        back.</p><p>Each key may only make a limited number of signatures, and the wallet counts only its own.</p>");
    out.raw("</div><button>Add account</button></form>");
}

fn unlock(app: &App, out: &mut Html) {
    out.raw("<h1>Unlock your wallet</h1>");
    if let Some(a) = &app.ask {
        out.fill("<p><b>{}</b> has a request for you.</p>", &[&a.origin]);
    }
    out.raw("<form data-do=\"unlock\"><label for=\"password\">Password</label><input id=\"password\" name=\"password\" ");
    out.raw("type=\"password\" autocomplete=\"current-password\" autofocus required><button>Unlock</button></form>");
}

// Everyday screens

fn who(out: &mut Html, app: &App, a: &Address) {
    out.raw("<span class=\"who\">").add(&position(a, "seat"));
    match app.store.accounts.iter().find(|x| x.address == *a) {
        Some(x) => out.fill("<span>{}</span></span>", &[&x.name]),
        None if *a == TIME => out.raw("<span>Staking</span></span>"),
        None if *a == STAKING => out.raw("<span>Validating</span></span>"),
        None if *a == ROUTER => out.raw("<span>Swap</span></span>"),
        None if *a == MEME => out.raw("<span>Meme</span></span>"),
        None if *a == IMAGES => out.raw("<span>Token images</span></span>"),
        None if *a == NEW_IMAGES => out.raw("<span>New meme pictures</span></span>"),
        None if *a == POSITIONS => out.raw("<span>Liquidity positions</span></span>"),
        None if *a == NAMES => out.raw("<span>Names</span></span>"),
        None if *a == COLLECTIONS => out.raw("<span>Collections</span></span>"),
        None if *a == MARKET => out.raw("<span>NFT market</span></span>"),
        None if *a == PROFILES => out.raw("<span>Profile pictures</span></span>"),
        None if app.resolved.as_ref().is_some_and(|r| r.1 == *a) => {
            out.fill("<span>{}</span></span>", &[&app.resolved.as_ref().map_or("", |r| r.0.as_str())])
        }
        None => out.fill("<span class=\"mono\">{}</span></span>", &[&short(a)]),
    };
}

/// The profile picture of the owner's account, or the stones of its address.
fn face(app: &App, a: &Account, class: &'static str) -> Html {
    let mut out = Html::new();
    match app.seen.profile.1.and_then(|(at, id)| app.art_of(&at, id)) {
        Some(f) => out.fill("<img class=\"{} face\" data-cid=\"{}\" alt=\"\">", &[class, &crate::cid::show(&f)]),
        None => out.add(&position(&a.address, class)),
    };
    out
}

pub fn top(app: &App, out: &mut Html, a: &Account) {
    out.raw("<button class=\"me\" data-do=\"go\" data-value=\"accounts\" title=\"Accounts\">").add(&face(app, a, "seat big"));
    out.fill("<span><b>{}</b>", &[&a.name]);
    match &app.seen.profile.0 {
        Some(n) => out.fill("<span>{}</span></span></button>", &[n]),
        None => out.fill("<span class=\"mono\">{}</span></span></button>", &[&short(&a.address)]),
    };
    match app.seen.balance {
        Some(b) => out.fill("<p class=\"balance\">{} <small>YIN</small></p>", &[&about(b, 18, 5)]),
        None => out.raw("<p class=\"balance\">– <small>YIN</small></p>"),
    };
    out.raw("<div class=\"pair three\"><button data-do=\"go\" data-value=\"send\">").raw(icon("send")).raw("Send</button>");
    out.raw("<button data-do=\"go\" data-value=\"receive\">").raw(icon("receive")).raw("Receive</button>");
    out.raw("<button data-do=\"go\" data-value=\"swap\">").raw(icon("swap")).raw("Swap</button></div>");
    if let Some(p) = &app.seen.problem {
        out.fill("<p class=\"warn\">{} <button class=\"quiet\" data-do=\"go\" data-value=\"networks\">Change the node</button></p>", &[p]);
    }
    out.raw("<nav class=\"tabs\">");
    for (screen, value, label, picture) in [
        (Screen::Home, "home", "Activity", "activity"),
        (Screen::Tokens, "tokens", "Tokens", "tokens"),
        (Screen::Stakes, "stakes", "Stakes", "stake"),
        (Screen::Memes, "memes", "Memes", "meme"),
        (Screen::Nfts, "nfts", "NFTs", "nfts"),
    ] {
        let here = if app.screen == screen { "true" } else { "false" };
        out.fill("<button data-do=\"go\" data-value=\"{}\" aria-pressed=\"{}\">", &[value, here]).raw(icon(picture));
        out.fill("{}</button>", &[label]);
    }
    out.raw("</nav>");
    if LIMIT.saturating_sub(a.used) < 1000 {
        out.fill("<p class=\"warn bad\">This key can only sign {} more times. Move to another account soon.</p>", &[
            &count(LIMIT.saturating_sub(a.used)),
        ]);
    }
}

fn home(app: &App, out: &mut Html) {
    let a = match app.store.account() {
        Some(a) => a,
        None => return,
    };
    top(app, out, a);
    let chain = app.store.net().chain;
    out.raw("<ul class=\"items\">");
    let mut any = false;
    for s in app.store.sent.iter().rev().filter(|s| s.chain == chain && s.from == a.address) {
        any = true;
        out.fill("<li><i class=\"stone wait\"></i><span class=\"grow\"><b>Waiting</b><small>{}</small></span>", &[&ago(s.time, app.now)]);
        out.fill("<span class=\"n\">{}</span></li>", &[&s.what]);
    }
    for i in &app.seen.items {
        any = true;
        let what = if i.ok { i.what.as_str() } else { "Failed" };
        out.fill("<li title=\"{}\">", &[&i.hash]);
        match &i.other {
            Some(o) if i.ok => out.add(&position(o, "seat")),
            _ => out.raw("<i class=\"stone failed\"></i>"),
        };
        out.fill("<span class=\"grow\"><b class=\"{}\">{}</b><small>", &[if i.ok { "" } else { "bad" }, what]);
        if let Some(o) = &i.other {
            out.fill("{} · ", &[&short(o)]);
        }
        out.fill("{}</small></span><span class=\"n\">{}</span></li>", &[&ago(i.time, app.now), &i.amount]);
    }
    out.raw("</ul>");
    if !any {
        out.raw(match (app.seen.block, &app.seen.problem) {
            (Some(_), _) => "<p class=\"dim\">Nothing here yet</p>",
            (None, None) => "<p class=\"dim\">Asking the node…</p>",
            _ => "",
        });
    }
}

fn tokens(app: &App, out: &mut Html) {
    let a = match app.store.account() {
        Some(a) => a,
        None => return,
    };
    top(app, out, a);
    out.raw("<ul class=\"items\">");
    for t in app.store.tokens_here() {
        let v = app.seen.tokens.iter().find(|x| x.0 == t.address).map(|x| x.1);
        out.raw("<li>").add(&picture(app, app.image_of(&t.address), &t.address, "coin"));
        out.fill("<span class=\"grow\"><b>{}</b><small class=\"mono\">{}</small></span>", &[&t.symbol, &short(&t.address)]);
        let v = v.map_or(String::from("–"), |v| about(v, t.decimals as usize, 5));
        out.fill("<span class=\"n\">{}</span>", &[&v]);
        out.fill("<button class=\"quiet\" data-do=\"hide\" data-value=\"{}\">Hide</button></li>", &[&hex::encode0x(&t.address)]);
    }
    out.raw("</ul><button class=\"plain\" data-do=\"go\" data-value=\"token\">Add a token</button>");
}

fn length(days: u64) -> String {
    if days == 1 { String::from("1 day") } else { format!("{} days", count(days)) }
}

/// A date, with the time only if it isn't midnight.
fn day(time: u64) -> String {
    date(time).replace(" 00:00:00 UTC", "")
}

fn stakes(app: &App, out: &mut Html) {
    let a = match app.store.account() {
        Some(a) => a,
        None => return,
    };
    top(app, out, a);
    out.raw("<ul class=\"items\">");
    for s in &app.seen.stakes {
        out.raw(if s.state == "pending" { "<li><i class=\"stone wait\"></i>" } else { "<li><i class=\"stone set\"></i>" });
        out.fill("<span class=\"grow\"><b>{} YIN for {}</b><small>", &[&about(s.amount, 18, 4), &length(s.days)]);
        progress(s, out);
        if let Some(b) = app.seen.bonds.iter().find(|b| b.id == s.id) {
            out.raw("<br>");
            validating(b, out);
        }
        out.raw("</small></span><span class=\"side\">");
        end_button(s, out);
        out.fill("<button class=\"quiet\" data-do=\"one\" data-value=\"{}\">Open</button></span></li>", &[&format!("{}", s.id)]);
    }
    out.raw("</ul>");
    if app.seen.stakes.is_empty() {
        out.raw("<div class=\"titled\"><span class=\"dim\">None yet</span>").info("Lock YIN for 1 to 5555 days and earn new YIN. The longer, \
            the more each day counts.").raw("</div>");
    }
    out.raw("<button class=\"plain\" data-do=\"go\" data-value=\"stake\">Start a stake</button>");
}

/// Hundredths as a number, such as 1.2 for 120.
fn hundredths(v: u64) -> String {
    units(U256::from_u64(v), 2)
}

/// An amount that came on top.
fn plus(v: U256) -> String {
    format!("+{}", about(v, 18, 6).trim_start_matches('~'))
}

/// How far a stake is.
fn progress(s: &Stake, out: &mut Html) {
    match s.state.as_str() {
        "pending" => out.raw("Counts from tomorrow"),
        "active" => out.fill("{} YIN so far, now {}% a year. Until {}", &[&plus(s.payout), &hundredths(s.rate), &day(s.end)]),
        "late" => out.raw("<span class=\"bad\">Over, and losing coins every day</span>"),
        _ => out.fill("Finished with {} YIN", &[&plus(s.payout)]),
    };
}

/// The button that ends a stake. One that has validated has none until it
/// is over.
fn end_button(s: &Stake, out: &mut Html) {
    let label = match s.state.as_str() {
        "pending" | "active" if s.locked => return,
        "pending" => "Take back",
        "active" => "End early",
        _ => "Collect",
    };
    out.fill("<button class=\"quiet\" data-do=\"unstake\" data-value=\"{}\">{}</button>", &[&format!("{}", s.id), label]);
}

/// What a stake does for its validator.
fn validating(b: &Bond, out: &mut Html) {
    let number = count(b.validator);
    match b.state.as_str() {
        "waiting" => out.fill("Begins to validate soon, with validator {}", &[&number]),
        "active" => out.fill("Validates with validator {}. {} YIN from blocks", &[&number, &plus(b.earned)]),
        "closing" => out.fill("No longer validates. Its bond is free on {}", &[&day(b.free_time)]),
        "free" => out.raw("No longer validates. Its bond is free"),
        _ => out.raw("<span class=\"bad\">Its validator broke a rule, and the bond is burned</span>"),
    };
}

fn one(app: &App, id: u64, out: &mut Html) {
    title(out, "stakes", "Stake");
    let s = match app.seen.stakes.iter().find(|s| s.id == id) {
        Some(s) => s,
        None => {
            out.raw("<p class=\"dim\">This account no longer has this stake.</p>");
            return;
        }
    };
    let number = format!("{}", id);
    out.fill("<p class=\"balance\">{} <small>YIN</small></p><dl class=\"facts\">", &[&about(s.amount, 18, 5)]);
    fact(out, "Number", &number);
    fact(out, "Locked for", &format!("{}, until {}", length(s.days), day(s.end)));
    fact(out, "Earned", &format!("{} YIN, {}% of the amount", plus(s.payout), {
        hundredths(s.payout.wmul(U256::from_u64(10_000)).div(s.amount.max(U256::ONE)).to_u64().unwrap_or(0))
    }));
    if s.state == "active" || s.state == "pending" {
        fact(out, "Yield now", &format!("{}% a year", hundredths(s.rate)));
    }
    fact(out, "State", match s.state.as_str() {
        "pending" => "Counts from tomorrow",
        "active" => "Active",
        "late" => "Over, and losing coins every day",
        _ => "Finished",
    });
    let bond = app.seen.bonds.iter().find(|b| b.id == id);
    if let Some(b) = bond {
        fact(out, "From blocks", &format!("{} YIN", plus(b.earned)));
        fact(out, "Validator", &match b.state.as_str() {
            "waiting" => format!("Number {}, begins soon", count(b.validator)),
            "active" => format!("Number {}, {}% fee", count(b.validator), units(U256::from_u64(b.fee), 2)),
            "burned" => format!("Number {}, which broke a rule", count(b.validator)),
            _ => format!("Number {}, until {}", count(b.validator), day(b.last_time)),
        });
        fact(out, "Bond", &match b.state.as_str() {
            "burned" => format!("{} YIN, burned", units(b.bond, 18)),
            "closing" => format!("{} YIN, free on {}", units(b.bond, 18), day(b.free_time)),
            _ => format!("{} YIN", units(b.bond, 18)),
        });
    }
    out.raw("</dl><div class=\"stack\">");
    let act = |out: &mut Html, what: &str, label: &str| {
        out.fill("<button class=\"plain\" data-do=\"{}\" data-value=\"{}\">{}</button>", &[what, &number, label]);
    };
    match bond {
        Some(b) => {
            let over = b.state == "free" || b.state == "burned";
            if over {
                act(out, "withdraw", if b.state == "free" { "Take the bond back" } else { "Close this" });
            } else if !b.earned.is_zero() {
                act(out, "claim", "Collect from blocks");
            }
            if b.state == "active" {
                act(out, "leave", "Stop validating");
            }
        }
        None => {
            if s.days >= LEAST_DAYS && (s.state == "pending" || s.state == "active") {
                act(out, "lend", "Lend it to a validator");
            }
            act(out, "give", "Give it away");
            let sell = format!("{}/{}", hex::encode0x(&TIME), id);
            out.fill("<button class=\"plain\" data-do=\"thing\" data-value=\"{}\">Sell it</button>", &[&sell]);
        }
    }
    end_button(s, out);
    out.raw("</div>");
    if s.days < LEAST_DAYS {
        out.raw("<p class=\"dim\">Too short to validate</p>");
    } else if s.locked {
        out.raw("<p class=\"dim\">Can\u{2019}t end early any more</p>");
    }
}

fn lend(app: &App, id: u64, out: &mut Html) {
    title(out, "stakes", "Lend to a validator");
    let s = match app.seen.stakes.iter().find(|s| s.id == id) {
        Some(s) => s,
        None => return,
    };
    let held = |n: &str| app.fields.iter().find(|f| f.0 == n).map_or("", |f| f.1.as_str());
    out.fill("<div class=\"titled\"><b>{} YIN</b>", &[&about(s.amount, 18, 4)]).info("Your stake then also earns from blocks, by its \
        shares. Someone else's validator does the work, and keeps its fee.").raw("</div>");
    out.raw("<form data-do=\"join\"><label for=\"validator\">Number of the validator</label>");
    out.fill("<input id=\"validator\" name=\"validator\" inputmode=\"numeric\" autocomplete=\"off\" value=\"{}\" required>", &[
        held("validator"),
    ]);
    let least = units(least_bond(s.amount), 18);
    out.label("bond", "Bond in YIN", "It comes on top of the stake, and is at least a quarter of it. You get it back seven days after you \
        stop.");
    out.raw("<input id=\"bond\" name=\"bond\" ");
    out.fill("inputmode=\"decimal\" autocomplete=\"off\" placeholder=\"{}\" value=\"{}\">", &[&least, held("bond")]);
    out.raw("<p class=\"warn\">If this validator breaks a rule, your bond burns.</p>");
    out.raw("<button>Review</button></form>");
}

fn give(app: &App, id: u64, out: &mut Html) {
    title(out, "stakes", "Give a stake away");
    let s = match app.seen.stakes.iter().find(|s| s.id == id) {
        Some(s) => s,
        None => return,
    };
    let held = app.fields.iter().find(|f| f.0 == "to").map_or("", |f| f.1.as_str());
    out.fill("<p>Number {}: {} YIN for {}, with its yield</p>", &[
        &format!("{}", id),
        &about(s.amount, 18, 4),
        &length(s.days),
    ]);
    out.raw("<form data-do=\"hand\"><label for=\"to\">To</label><textarea id=\"to\" name=\"to\" rows=\"2\" placeholder=\"0x… or alice.yin\" ");
    out.fill("autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" required>{}</textarea>", &[held]);
    out.raw("<button>Review</button></form>");
}

fn stake(app: &App, out: &mut Html) {
    title(out, "stakes", "Start a stake");
    let held = |n: &str| app.fields.iter().find(|f| f.0 == n).map_or("", |f| f.1.as_str());
    out.raw("<form data-do=\"stake\"><label for=\"amount\">Amount in YIN</label><input id=\"amount\" name=\"amount\" ");
    out.fill("inputmode=\"decimal\" autocomplete=\"off\" placeholder=\"0\" value=\"{}\" required>", &[held("amount")]);
    if let Some(b) = app.seen.balance {
        out.fill("<p class=\"dim\">You have {} YIN</p>", &[&units(b, 18)]);
    }
    out.label("days", "Days, 1 to 5555", "A longer stake counts more for every one of its days: 1.2 times for 364 days, and 3 times from \
        3641 days on. Staking short again and again never gets ahead of one long stake.");
    out.raw("<input id=\"days\" name=\"days\" inputmode=\"numeric\" ");
    out.fill("autocomplete=\"off\" value=\"{}\" required>", &[if held("days").is_empty() { "364" } else { held("days") }]);
    out.raw("<button>Review</button></form>");
}

fn send(app: &App, out: &mut Html) {
    title(out, "home", "Send");
    let held = |n: &str| app.fields.iter().find(|f| f.0 == n).map_or("", |f| f.1.as_str());
    out.raw("<form data-do=\"send\"><label for=\"to\">To</label><textarea id=\"to\" name=\"to\" rows=\"2\" placeholder=\"0x… or alice.yin\" ");
    out.fill("autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" required>{}</textarea>", &[held("to")]);
    let tokens = app.store.tokens_here();
    if !tokens.is_empty() {
        out.raw("<label for=\"token\">What</label><select id=\"token\" name=\"token\"><option value=\"\">YIN</option>");
        for t in &tokens {
            let a = hex::encode0x(&t.address);
            if a == held("token") {
                out.fill("<option value=\"{}\" selected>{}</option>", &[&a, &t.symbol]);
            } else {
                out.fill("<option value=\"{}\">{}</option>", &[&a, &t.symbol]);
            }
        }
        out.raw("</select>");
    }
    out.raw("<label for=\"amount\">Amount</label><input id=\"amount\" name=\"amount\" inputmode=\"decimal\" ");
    out.fill("autocomplete=\"off\" placeholder=\"0\" value=\"{}\">", &[held("amount")]);
    if let Some(b) = app.seen.balance {
        out.fill("<p class=\"dim\">You have {} YIN</p>", &[&units(b, 18)]);
    }
    out.raw("<label class=\"check\"><input type=\"checkbox\" name=\"all\" value=\"yes\"> Send everything</label>");
    out.raw("<button>Review</button></form>");
}

fn swap(app: &App, out: &mut Html) {
    title(out, "home", "Swap");
    let list = app.swappable();
    if list.len() < 2 {
        out.raw("<p>First add the token that you want to swap</p>");
        out.raw("<button data-do=\"go\" data-value=\"token\">Add a token</button>");
        return;
    }
    let (give, get, typed) = match app.swapping() {
        Some(s) => s,
        None => return,
    };
    let g = app.glimpse.as_ref();
    let has = app.has(&give);
    let poor = g.zip(has).is_some_and(|(g, has)| g.amount > has);
    let got = g.and_then(|g| g.got);
    out.raw("<form class=\"desk\" data-do=\"swap\" data-preview=\"swapping\">");
    for (name, t) in [("give", &give), ("get", &get)] {
        out.fill("<input type=\"hidden\" name=\"{}\" value=\"{}\">", &[name, &hex::encode0x(&t.address)]);
    }
    out.raw("<div class=\"side\"><label for=\"amount\">You pay</label>");
    token_button(app, out, "give", &give);
    out.raw("<input id=\"amount\" name=\"amount\" class=\"amount\" inputmode=\"decimal\" autocomplete=\"off\" ");
    out.fill("placeholder=\"0\" value=\"{}\">", &[&typed]);
    if let Some(v) = has {
        out.fill("<p class=\"has\">Balance {}</p>", &[&digits(v, give.decimals, 6)]);
        if !v.is_zero() {
            out.raw("<p class=\"shares\">");
            for (part, label) in [("50", "50%"), ("100", "Max")] {
                out.fill("<button type=\"button\" class=\"chip\" data-do=\"part\" data-value=\"{}\">{}</button>", &[part, label]);
            }
            out.raw("</p>");
        }
    }
    out.raw("</div><div class=\"turn\"><button type=\"button\" class=\"flip\" data-do=\"flip\" aria-label=\"Swap the other way\">");
    out.raw("<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 4v15M5.5 13 12 19.5 18.5 13\"/></svg></button></div>");
    out.raw("<div class=\"side\"><p class=\"label\">You receive</p>");
    token_button(app, out, "get", &get);
    out.fill("<output class=\"amount {}\">{}</output>", &[
        if got.is_some() { "" } else { "none" },
        &got.map_or(String::from("0"), |v| digits(v, get.decimals, 7)),
    ]);
    if let Some(v) = app.has(&get) {
        out.fill("<p class=\"has\">Balance {}</p>", &[&digits(v, get.decimals, 6)]);
    }
    out.raw("</div>");
    if let Some((g, got)) = g.zip(got) {
        out.raw("<p class=\"rate\">");
        if let Some(p) = price(g.amount, &give, got, &get) {
            out.fill("<b>1 {} = {} {}</b>", &[&get.symbol, &digits(p, 18, 6), &give.symbol]);
        }
        if let Some(b) = g.burned {
            out.fill("<span class=\"dim\">Burns {} YIN</span>", &[&digits(b, 18, 3)]);
        }
        out.raw("</p>");
        large(out, g.impact);
    }
    if let Some(why) = g.and_then(|g| g.problem.as_ref()) {
        out.fill("<p class=\"warn\">{}</p>", &[why]);
    }
    let (label, on) = match g {
        None => (String::from("Enter an amount"), false),
        Some(_) if poor => (format!("Not enough {}", give.symbol), false),
        Some(g) if g.problem.is_some() => (String::from("No price now"), false),
        Some(_) => (String::from("Review swap"), true),
    };
    out.raw("<button class=\"main\"").raw(if on { ">" } else { " data-off>" }).fill("{}</button></form>", &[&label]);
    for (field, title, chosen) in [("give", "You pay with", &give), ("get", "You receive", &get)] {
        out.fill("<div popover id=\"pick-{}\" class=\"sheet\" role=\"dialog\" aria-label=\"{}\"><div class=\"desk-top\">", &[field, title]);
        out.fill("<h2>{}</h2><button type=\"button\" class=\"icon\" popovertarget=\"pick-{}\" ", &[title, field]);
        out.raw("popovertargetaction=\"hide\" aria-label=\"Close\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\">");
        out.raw("<path d=\"m6 6 12 12M18 6 6 18\"/></svg></button></div><ul class=\"tokens\">");
        for t in &list {
            let class = if t.address == chosen.address { "row on" } else { "row" };
            out.fill("<li><button type=\"button\" class=\"{}\" data-do=\"pick\" data-value=\"{}:{}\" ", &[class, field, &hex::encode0x(&t.address)]);
            out.fill("popovertarget=\"pick-{}\" popovertargetaction=\"hide\">", &[field]).add(&picture(app, app.image_of(&t.address), &t.address, "coin"));
            out.fill("<span><b>{}</b><small class=\"mono\">{}</small></span>", &[
                &t.symbol,
                &if t.address == YIN { String::new() } else { short(&t.address) },
            ]);
            if let Some(v) = app.has(t).filter(|v| !v.is_zero()) {
                out.fill("<span class=\"n\">{}</span>", &[&digits(v, t.decimals, 6)]);
            }
            out.raw("</button></li>");
        }
        out.raw("</ul><button type=\"button\" class=\"plain\" data-do=\"go\" data-value=\"token\">Add another token</button></div>");
    }
}

fn token_button(app: &App, out: &mut Html, field: &str, t: &Token) {
    out.fill("<button type=\"button\" class=\"token\" popovertarget=\"pick-{}\">", &[field]).add(&picture(app, app.image_of(&t.address), &t.address, "coin"));
    out.fill("<b>{}</b>", &[&t.symbol]);
    out.raw("<svg class=\"down\" viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"m6 9 6 6 6-6\"/></svg></button>");
}

/// What one of a token costs in another, with 18 decimal places. None if the
/// numbers are too large for it.
fn price(paid: U256, give: &Token, got: U256, get: &Token) -> Option<U256> {
    let power = |n: u8| U256::from_u64(10).wpow(U256::from_u64(n as u64));
    let up = paid.checked_mul(power(18))?.checked_mul(power(get.decimals))?;
    let down = got.checked_mul(power(give.decimals)).filter(|d| !d.is_zero())?;
    Some(up.div(down))
}

/// Warns if a swap is large for the pools.
fn large(out: &mut Html, impact: Option<u64>) {
    if let Some(i) = impact.filter(|i| *i >= 300) {
        let bad = units(U256::from_u64(i), 2);
        out.fill("<p class=\"warn bad\">This swap is large for the pools: the price is {}% worse.</p>", &[&bad]);
    }
}

/// What the owner's own swap comes to, as facts and a warning.
fn explain_swap(w: &Wish, out: &mut Html) -> Html {
    let amount = |v: U256| format!("{} {}", about(v, w.get.decimals as usize, 6).trim_start_matches('~'), w.get.symbol);
    fact(out, "You get", &format!("about {}, and at least {}", amount(w.about), amount(w.least)));
    let bad = units(U256::from_u64(w.impact.unwrap_or(0)), 2);
    let price = match w.impact {
        None => String::from("unknown, since the amount has too few digits"),
        Some(0) => String::from("like for a small swap"),
        Some(_) => format!("{}% worse than for a small swap", bad),
    };
    fact(out, "Price", &price);
    for t in [&w.give, &w.get].into_iter().filter(|t| t.address != YIN) {
        out.fill("<div><dt>{}</dt><dd><code>{}</code></dd></div>", &[&t.symbol, &hex::encode0x(&t.address)]);
    }
    let mut warning = Html::new();
    large(&mut warning, w.impact);
    warning
}

/// What a website's swap does, from the call alone.
fn explain_trade(s: &Swap, out: &mut Html, app: &App) {
    let known = app.swappable();
    for (label, token, v, limit) in [("Gives", &s.give, s.most(), !s.exact_in), ("Gets", &s.get, s.least(), s.exact_in)] {
        out.fill("<div><dt>{}</dt><dd>", &[label]);
        if limit {
            out.raw(if label == "Gives" { "at most " } else { "at least " });
        }
        match known.iter().find(|t| t.address == *token) {
            Some(t) => out.fill("{} {}", &[&units(v, t.decimals as usize), &t.symbol]),
            None => out.fill("{} units of a token that you haven\u{2019}t added", &[&units(v, 0)]),
        };
        if *token != YIN {
            out.fill("<code>{}</code>", &[&hex::encode0x(token)]);
        }
        out.raw("</dd></div>");
    }
    if app.sender().map(|a| a.address) != Some(s.to) {
        out.raw("</dl><p class=\"warn bad\">What it gets doesn\u{2019}t go to you, but to ");
        who(out, app, &s.to);
        out.raw(".</p><dl class=\"facts\">");
    }
}

pub fn fact(out: &mut Html, label: &'static str, value: &str) {
    out.fill("<div><dt>{}</dt><dd>{}</dd></div>", &[label, value]);
}

fn word(data: &[u8], i: usize) -> Option<U256> {
    data.get(4 + 32 * i..36 + 32 * i).map(U256::from_be)
}

/// What a stake means for the owner, as facts and a warning.
fn explain_time(note: &TimeNote, out: &mut Html) -> Html {
    let mut warning = Html::new();
    match note {
        TimeNote::Start { days, end, shares, bonus, daily, lost } => {
            fact(out, "Locked for", &format!("{}, until {}", length(*days), day(*end)));
            let extra = units(U256::from_u64(*bonus), 2);
            fact(out, "Shares", &format!("{}, with {}% extra for the time", about(*shares, 18, 4), extra));
            let daily = about(*daily, 18, 6);
            fact(out, "Payout", &format!("about {} YIN a day, less when others stake too", daily.trim_start_matches('~')));
            warning.raw("<div class=\"warn\">Ending it early can take part of your coins.");
            let mut words = Html::new();
            words.fill("<p>It costs what {} days earn.</p>", &[&count(*lost)]);
            words.raw("<p>Once it is over, collect it within 14 days, or it begins to lose coins.</p>");
            warning.info_with(&words).raw("</div>");
        }
        TimeNote::End(s) => {
            fact(out, "Staked", &format!("{} YIN for {}", units(s.amount, 18), length(s.days)));
            fact(out, "Earned", &format!("{} YIN", about(s.payout, 18, 6)));
            fact(out, "Penalty", &format!("{} YIN", about(s.penalty, 18, 6)));
            if s.state == "active" {
                warning.fill("<p class=\"warn bad\">This stake is over on {}. Until then, ending it costs a penalty", &[&day(s.end)]);
                if s.value < s.amount {
                    warning.fill(": you get {} YIN less than you staked", &[&about(s.amount.wsub(s.value), 18, 6)]);
                }
                warning.raw(".</p>");
            }
        }
        TimeNote::Join(s, validator) => {
            fact(out, "Stake", &format!("number {}, {} YIN for {}", s.id, units(s.amount, 18), length(s.days)));
            match validator {
                Some(v) => {
                    out.fill("<div><dt>Validator</dt><dd>Number {} of ", &[&count(v.index)]);
                    out.fill("<span class=\"mono\">{}</span>, {}</dd></div>", &[&short(&v.operator), &v.state]);
                    fact(out, "Its bonds", &format!("{} YIN", about(v.bond, 18, 2)));
                    fact(out, "Its fee", &format!("{}% of what you earn from blocks", units(U256::from_u64(v.fee), 2)));
                }
                None => fact(out, "Validator", "not known to the node"),
            }
            warning.raw("<p class=\"warn bad\">This amount is your bond. If the validator breaks a rule, all of it is burned. ");
            warning.raw("From now on, the stake can no longer end early.</p>");
        }
        TimeNote::Leave(b) => {
            fact(out, "Validator", &count(b.validator));
            fact(out, "Bond", &format!("{} YIN, free seven days after the end", units(b.bond, 18)));
            if b.own {
                warning.raw("<p class=\"warn\">This closes your validator, also for everybody who lent it a stake.</p>");
            }
            warning.raw("<p class=\"dim\">Earns for two more days</p>");
        }
        TimeNote::Claim(b) => {
            fact(out, "From blocks", &format!("{} YIN, by validator {}", about(b.earned, 18, 6), count(b.validator)));
        }
        TimeNote::Withdraw(b) => {
            let lost = b.state == "burned";
            fact(out, "Bond", &format!("{} YIN{}", units(b.bond, 18), if lost { ", burned" } else { "" }));
            fact(out, "From blocks", &format!("{} YIN", about(b.earned, 18, 6)));
        }
        TimeNote::Give(s, _) => {
            fact(out, "Gives away", &format!("stake {}, {} YIN for {}", s.id, units(s.amount, 18), length(s.days)));
            warning.raw("<p class=\"warn bad\">Whoever gets it owns the coins in it and all that they earn. ");
            warning.raw("You can\u{2019}t take that back.</p>");
        }
    }
    warning
}

/// Says in words what a website's transaction does, if the wallet can tell.
fn explain(d: &Draft, q: &Quote, out: &mut Html, app: &App) {
    let selector = d.data.get(..4);
    let words = (word(&d.data, 0), word(&d.data, 1));
    let amount = |v: U256| match &q.token {
        Some((symbol, decimals)) => format!("{} {}", units(v, *decimals as usize), symbol),
        None => format!("{} units of the token", units(v, 0)),
    };
    let given = |s: [u8; 4]| selector == Some(&s[..]);
    if let Some(s) = d.to.and_then(|to| Swap::read(&Call { to, value: d.value, data: d.data.clone() })) {
        return explain_trade(&s, out, app);
    }
    match words {
        // For stakes, the second word is a number and not an amount.
        (Some(to), Some(id)) if given(APPROVE) && d.to == Some(TIME) && !to.is_zero() => {
            out.raw("</dl><p class=\"warn bad\">This lets ");
            who(out, app, &to.to_address());
            out.fill(" take your <b>stake number {}</b>, whenever it likes.</p><dl class=\"facts\">", &[&units(id, 0)]);
        }
        _ if given(REGISTER) && d.to == Some(STAKING) => {
            out.raw("</dl><p class=\"warn bad\">This begins a validator with your stake, and the amount is its bond. ");
            out.raw("<b>Whoever has the validator\u{2019}s key can get the bond burned.</b> Only sign this if the key is yours.</p>");
            out.raw("<dl class=\"facts\">");
        }
        (Some(to), Some(v)) if given(TRANSFER) => {
            out.raw("<div><dt>Sends</dt><dd>").fill("{} to ", &[&amount(v)]);
            who(out, app, &to.to_address());
            out.raw("</dd></div>");
        }
        (Some(to), Some(v)) if given(APPROVE) && !v.is_zero() => {
            out.raw("</dl><p class=\"warn bad\">This lets ");
            who(out, app, &to.to_address());
            // Nobody has that many: it means without a limit.
            if v.bits() > 200 {
                out.raw(" take <b>all of these tokens that you have or ever get</b>, whenever it likes.</p><dl class=\"facts\">");
            } else {
                out.fill(" take up to <b>{}</b> from you, whenever it likes.</p><dl class=\"facts\">", &[&amount(v)]);
            }
        }
        (Some(to), Some(v)) if given(APPROVE_ALL) && !v.is_zero() => {
            out.raw("</dl><p class=\"warn bad\">This lets ");
            who(out, app, &to.to_address());
            out.raw(" take <b>every token of this collection</b> from you, whenever it likes.</p><dl class=\"facts\">");
        }
        _ => {
            fact(out, "Calls", &selector.map_or(String::from("the contract"), hex::encode0x));
        }
    }
}

fn review(app: &App, out: &mut Html) {
    let asked = app.ask.is_some();
    if let Some(a) = &app.ask {
        out.fill("<p class=\"origin\">{}</p><h1>asks you to sign a transaction</h1>", &[&a.origin]);
    } else {
        let time = app.draft.as_ref().is_some_and(|d| d.to == Some(TIME) || d.to == Some(STAKING));
        let swaps = app.draft.as_ref().is_some_and(|d| d.wish.is_some());
        let memes = app.draft.as_ref().is_some_and(|d| d.act().is_some());
        let goods = app.draft.as_ref().is_some_and(|d| d.good().is_some());
        title(out, if goods { "nfts" } else if time { "stakes" } else if swaps { "swap" } else if memes { "memes" } else { "send" }, "Check and sign");
    }
    let d = match &app.draft {
        Some(d) => d,
        None => return,
    };
    let to = d.recipient();
    let time = d.quote.as_ref().and_then(|q| q.time.as_ref());
    let act = d.act();
    // A call to a contract of somebody else counts only if the node knows it.
    let good = d.good().filter(|a| a.nft().is_none() || d.quote.as_ref().is_none_or(|q| q.thing.is_some()));
    let sum = match (&d.token, &d.quote) {
        _ if d.value.is_zero() && time.is_some() => match time {
            Some(TimeNote::End(s)) => format!("{} YIN", plus(s.value)),
            Some(TimeNote::Claim(b)) => format!("{} YIN", plus(b.earned)),
            Some(TimeNote::Withdraw(b)) => {
                let bond = if b.state == "burned" { U256::ZERO } else { b.bond };
                format!("{} YIN", plus(b.earned.wadd(bond)))
            }
            Some(TimeNote::Leave(b)) => format!("Leave validator {}", count(b.validator)),
            Some(TimeNote::Give(s, _)) => format!("Stake {}", s.id),
            _ => String::from("0 YIN"),
        },
        _ if d.value.is_zero() && act.is_some() => match &act {
            Some(Act::TakeBack { amount, .. }) => format!("+{} YIN", units(*amount, 18)),
            _ => String::from("A picture"),
        },
        _ if d.value.is_zero() && good.is_some() => good.as_ref().map_or(String::new(), |g| nfts::sum(g, d.quote.as_ref())),
        (Some((t, v, _)), _) => format!("{} {}", units(*v, t.decimals as usize), t.symbol),
        (None, None) if d.all => String::from("Everything"),
        _ => format!("{} YIN", units(d.value, 18)),
    };
    if let Some(w) = &d.wish {
        let about = if w.about.is_zero() { String::from("…") } else { format!("~{}", digits(w.about, w.get.decimals, 7)) };
        out.raw("<div class=\"desk\">");
        for (label, t, v) in [("You pay", &w.give, &units(w.amount, w.give.decimals as usize)), ("You receive", &w.get, &about)] {
            out.fill("<div class=\"side said-so\"><p>{}</p><span class=\"token\">", &[label]).add(&picture(app, app.image_of(&t.address), &t.address, "coin"));
            out.fill("<b>{}</b></span><b class=\"amount\">{}</b></div>", &[&t.symbol, v]);
        }
        out.raw("</div>");
    } else {
        let size = if sum.chars().count() > 16 { "balance long" } else { "balance" };
        out.fill("<p class=\"{}\">{}</p>", &[size, &sum]);
    }
    out.raw("<dl class=\"facts\">");
    if let Some(a) = app.sender() {
        out.raw("<div><dt>From</dt><dd>");
        who(out, app, &a.address);
        out.raw("</dd></div>");
    }
    match &to {
        Some(t) => {
            out.raw("<div><dt>To</dt><dd>");
            who(out, app, t);
            out.fill("<code>{}</code></dd></div>", &[&hex::encode0x(t)]);
        }
        None => fact(out, "Makes", "a new contract"),
    }
    fact(out, "Network", &format!("{}, chain ID {}", app.store.net().name, app.store.net().chain));
    match &d.quote {
        None if d.problem.is_none() => {
            out.raw("</dl><p class=\"dim\">Asking the node for the fee…</p>");
        }
        None => {
            out.raw("</dl>");
        }
        Some(q) => {
            let warning = match &d.wish {
                Some(w) => Some(explain_swap(w, out)),
                None => match &act {
                    Some(act) => Some(memes::explain(app, d, act, q, out)),
                    None => match &good {
                        Some(g) => Some(nfts::explain(d, g, q, out)),
                        None => time.map(|t| explain_time(t, out)),
                    },
                },
            };
            if let (Some(c), true, true) = (&d.to, warning.is_none(), d.to != to) {
                out.fill("<div><dt>Contract</dt><dd><code>{}</code></dd></div>", &[&hex::encode0x(c)]);
            }
            if asked && !d.data.is_empty() && d.to.is_some() && warning.is_none() {
                explain(d, q, out, app);
            }
            fact(out, "Fee", &format!("{} YIN, never more than {}", about(q.most.shr(1), 18, 6), about(q.most, 18, 6)));
            if asked && !d.data.is_empty() {
                out.fill("</dl><details><summary>Data, {} bytes</summary>", &[&count(d.data.len() as u64)]);
                out.fill("<code>{}</code></details>", &[&hex::encode0x(&d.data[..d.data.len().min(2048)])]);
            } else {
                out.raw("</dl>");
            }
            if let Some(w) = &warning {
                out.add(w);
            }
            let own = to.is_some_and(|t| app.store.accounts.iter().any(|a| a.address == t));
            // A token or a stake goes to somebody else than the contract that it calls.
            let gift = d.to != to;
            if gift && q.contract {
                out.raw("<div class=\"warn\">This is a contract. It may lock this forever.").info("If the contract isn\u{2019}t made for this, \
                    nobody gets it out again.").raw("</div>");
            } else if !q.contract && !d.data.is_empty() && !gift && to.is_some() {
                out.raw("<p class=\"warn\">There is no contract at this address. Nothing would happen.</p>");
            } else if q.fresh && !own && to.is_some() {
                out.raw("<div class=\"warn\">New address. If MetaMask, Ledger or Trezor made it, the coins are lost for good.");
                out.info("It has never sent anything, so nobody has shown that they hold its key.").raw("</div>");
            }
        }
    }
    if let Some(p) = &d.problem {
        out.fill("<p class=\"warn bad\">{}</p>", &[p]);
    }
    out.raw("<div class=\"pair\">");
    if asked {
        out.raw("<button class=\"plain\" data-do=\"refuse\">Refuse</button>");
    } else {
        out.raw("<button class=\"plain\" data-do=\"go\" data-value=\"home\">Cancel</button>");
    }
    let ready = d.quote.is_some() && d.problem.is_none();
    out.raw(if ready { "<button data-do=\"sign\">Sign and send</button></div>" } else { "<button disabled>Sign and send</button></div>" });
}

fn receive(app: &App, out: &mut Html) {
    title(out, "home", "Receive");
    if let Some(a) = app.store.account() {
        let address = hex::encode0x(&a.address);
        out.raw("<div class=\"card\">").add(&position(&a.address, "seat huge"));
        out.fill("<b>{}</b><code>{}</code></div>", &[&a.name, &address]);
        out.fill("<button data-do=\"copy\" data-value=\"{}\">Copy address</button>", &[&address]);
        out.raw("<div class=\"titled\"><span class=\"dim\">Only for YIN and tokens on Yin</span>").info("The picture belongs to the address: if \
            two pictures differ, so do the addresses.").raw("</div>");
    }
}

fn accounts(app: &App, out: &mut Html) {
    title(out, "home", "Accounts");
    out.raw("<ul class=\"items\">");
    for (i, a) in app.store.accounts.iter().enumerate() {
        out.raw("<li><button class=\"me\" data-do=\"select\" ").fill("data-value=\"{}\" ", &[&format!("{}", i)]);
        out.fill("aria-pressed=\"{}\">", &[if i == app.store.selected { "true" } else { "false" }]);
        out.add(&position(&a.address, "seat big"));
        out.fill("<span><b>{}</b><span class=\"mono\">{}</span>", &[&a.name, &short(&a.address)]);
        out.raw(if a.index.is_none() { "<small>From a key file</small></span></button></li>" } else { "</span></button></li>" });
    }
    out.raw("</ul><div class=\"stack\">");
    if app.store.has_phrase {
        out.raw("<button class=\"plain\" data-do=\"account\">Make another account</button>");
    }
    out.raw("<button class=\"plain\" data-do=\"go\" data-value=\"import\">Use a key file</button></div>");
    if let Some(a) = app.store.account() {
        out.raw("<form data-do=\"rename\"><label for=\"name\">Name of this account</label>");
        out.fill("<input id=\"name\" name=\"name\" maxlength=\"40\" value=\"{}\" autocomplete=\"off\">", &[&a.name]);
        out.raw("<button class=\"plain\">Rename</button></form>");
        out.fill("<p class=\"dim\">{} signatures left</p>", &[&count(LIMIT.saturating_sub(a.used))]);
    }
}

fn add_token(app: &App, out: &mut Html) {
    title(out, "tokens", "Add a token");
    let held = app.fields.iter().find(|f| f.0 == "address").map_or("", |f| f.1.as_str());
    out.raw("<form data-do=\"token\">").label("address", "Address of its contract", "Anyone can give a token any name. Take the address from \
        a source that you trust.").raw("<textarea id=\"address\" ");
    out.raw("name=\"address\" rows=\"2\" placeholder=\"0x…\" autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" ");
    out.fill("required>{}</textarea><button>Add</button></form>", &[held]);
}

// Settings

fn settings(app: &App, out: &mut Html) {
    title(out, "home", "Settings");
    out.raw("<ul class=\"items links\"><li><button data-do=\"go\" data-value=\"networks\"><b>Network and node</b>");
    out.fill("<small>{}</small></button></li>", &[&app.store.net().url]);
    if app.role != "phone" {
        out.raw("<li><button data-do=\"go\" data-value=\"sites\"><b>Connected websites</b>");
        out.fill("<small>{}</small></button></li>", &[&count(app.store.sites.len() as u64)]);
    }
    out.raw("<li><button data-do=\"go\" data-value=\"show\"><b>Recovery phrase and key file</b>");
    out.raw("</button></li></ul>");
    out.raw("<form data-do=\"minutes\"><label for=\"minutes\">Lock after minutes without use</label>");
    let m = format!("{}", app.store.minutes);
    out.fill("<input id=\"minutes\" name=\"minutes\" type=\"number\" min=\"1\" max=\"1440\" value=\"{}\">", &[&m]);
    out.raw("<button class=\"plain\">Save</button></form>");
}

fn networks(app: &App, out: &mut Html) {
    title(out, "home", "Network and node");
    out.raw("<ul class=\"items\">");
    for (i, n) in app.store.networks.iter().enumerate() {
        out.fill("<li><button class=\"me\" data-do=\"network\" data-value=\"{}\" ", &[&format!("{}", i)]);
        out.fill("aria-pressed=\"{}\"><span><b>{}</b>", &[if i == app.store.network { "true" } else { "false" }, &n.name]);
        out.fill("<small>Chain ID {}, {}</small></span></button></li>", &[&format!("{}", n.chain), &n.url]);
    }
    out.raw("</ul><form data-do=\"node\">").label("url", "Use the node at", if app.role == "phone" {
        "To use the node on your computer, start it with <code>yin run --rpc 0.0.0.0:8545</code>, and give your computer's address in your \
            home network, such as <code>http://192.168.1.20:8545</code>."
    } else {
        "Your own node is at http://127.0.0.1:8545. A node of someone else learns which accounts are yours and could show you wrong \
            balances, but it can't spend."
    });
    out.raw("<input id=\"url\" name=\"url\" type=\"url\" ");
    out.fill("inputmode=\"url\" autocapitalize=\"none\" spellcheck=\"false\" value=\"{}\" required>", &[&app.store.net().url]);
    out.raw("<label for=\"name\">Name, if it is on a new network</label><input id=\"name\" name=\"name\" maxlength=\"40\" ");
    out.raw("autocomplete=\"off\"><button>Connect</button></form>");
}

fn sites(app: &App, out: &mut Html) {
    title(out, "settings", "Connected websites");
    if app.store.sites.is_empty() {
        out.raw("<p class=\"dim\">None</p>");
    }
    out.raw("<ul class=\"items\">");
    for s in &app.store.sites {
        out.fill("<li><span class=\"grow\"><b>{}</b><small>", &[&s.origin]);
        who(out, app, &s.account);
        out.fill("</small></span><button class=\"quiet\" data-do=\"disconnect\" data-value=\"{}\">Disconnect</button></li>", &[&s.origin]);
    }
    out.raw("</ul>");
}

fn show_secret(app: &App, out: &mut Html) {
    title(out, "settings", "Recovery phrase and key file");
    out.raw("<p class=\"warn\">Whoever sees this can take all your coins. No website and no helper ever needs it.</p>");
    out.raw("<form data-do=\"reveal\"><label for=\"what\">Show</label><select id=\"what\" name=\"what\">");
    if app.store.has_phrase {
        out.raw("<option value=\"phrase\">The recovery phrase</option>");
    }
    if let Some(a) = app.store.account() {
        out.fill("<option value=\"key\">The key file of {}, for a node</option>", &[&a.name]);
    }
    out.raw("</select><label for=\"password\">Password</label><input id=\"password\" name=\"password\" type=\"password\" ");
    out.raw("autocomplete=\"current-password\" required><button>Show it</button></form>");
}

fn secret(s: &str, out: &mut Html) {
    title(out, "settings", "Keep this secret");
    out.fill("<p class=\"secret mono\">{}</p>", &[s]);
    out.fill("<button class=\"plain\" data-do=\"copy\" data-value=\"{}\">Copy</button>", &[s]);
}

// What websites ask for

fn connect(app: &App, out: &mut Html) {
    let origin = app.ask.as_ref().map_or("", |a| a.origin.as_str());
    out.fill("<p class=\"origin\">{}</p><h1>wants to see an account</h1>", &[origin]);
    out.titled("h2", "Which account?", "The website could then see the account's address, balance and history, and ask you to sign \
        transactions. It can't spend anything by itself.").raw("<ul class=\"items\">");
    for a in &app.store.accounts {
        out.fill("<li><button class=\"me\" data-do=\"connect\" data-value=\"{}\">", &[&hex::encode0x(&a.address)]);
        out.add(&position(&a.address, "seat big"));
        out.fill("<span><b>{}</b><span class=\"mono\">{}</span></span></button></li>", &[&a.name, &short(&a.address)]);
    }
    out.raw("</ul><button class=\"plain\" data-do=\"refuse\">Refuse</button>");
}

fn watch(app: &App, out: &mut Html) {
    let origin = app.ask.as_ref().map_or("", |a| a.origin.as_str());
    out.fill("<p class=\"origin\">{}</p><h1>wants to add a token to your list</h1>", &[origin]);
    match app.found_token() {
        None => {
            out.raw("<p class=\"dim\">Asking the node about it…</p><button class=\"plain\" data-do=\"refuse\">Refuse</button>");
        }
        Some(t) => {
            out.fill("<p class=\"balance\">{}</p><p><code>{}</code></p>", &[&t.symbol, &hex::encode0x(&t.address)]);
            out.raw("<p class=\"dim\">This only shows the token.</p><div class=\"pair\">");
            out.raw("<button class=\"plain\" data-do=\"refuse\">Refuse</button><button data-do=\"watch\">Add</button></div>");
        }
    }
}
