//! Swapping on Yin's own exchange: one card with what you pay and what you
//! receive, as people know it from PulseX, Uniswap and CoW Swap. The node draws
//! the card and everything that a button of it changes, so it works without its
//! script, which only puts the new parts in place.

use super::control::{confirm, held, hidden, options, sender, Done, Held, Question};
use super::{meme, nfts, pools};
use super::stakes::fact;
use super::{Fields, Page, View};
use crate::account::{Address, H256, BURN, POSITIONS, ROUTER, WYIN};
use crate::exchange::{power, Asker, Token};
use crate::html::{coin, digits, parse_units, short, units, Html};
use crate::look::MARK;
use crate::market::{Market, Pool, Route, SYMMETRICAL_FEE};
use crate::meme::Act;
use crate::ticks::mul_div;
use crate::trade::{in_pools, Call, Swap, PATIENCE, YIN};
use crate::u256::U256;
use crate::{cid, goods, hex, history, rpc};

/// How many tokens a list offers.
const OFFERED: usize = 60;
/// The price may move by so much until a block has it, in hundredths of a percent.
const SLIPPAGE: [(u64, &str); 4] = [(10, "0.1%"), (50, "0.5%"), (100, "1%"), (300, "3%")];
const USUAL: u64 = 50;
/// From here on a price is so much worse that it needs a warning.
const DEAR: u64 = 300;

// Numbers

pub fn number(v: U256, decimals: u8) -> String {
    digits(v, decimals, 6)
}

pub fn amount_of(v: U256, t: &Token) -> String {
    format!("{} {}", number(v, t.decimals), t.symbol)
}

/// A number as a field has it, without spaces.
pub fn plain(number: &str) -> String {
    number.chars().filter(|c| *c != '\u{202f}').collect()
}

/// Millionths as a percentage, such as 0.29% for 2900.
pub fn rate(ppm: u32) -> String {
    format!("{}%", units(U256::from_u64(ppm as u64), 4))
}

/// Hundredths of a percent as a percentage.
pub fn percent(bps: u64) -> String {
    format!("{}%", units(U256::from_u64(bps), 2))
}

/// What one of a token is worth in another, if so much of them is worth the same.
fn price(of: U256, of_t: &Token, is: U256, is_t: &Token) -> Option<U256> {
    let up = mul_div(is, power(18), power(is_t.decimals as u64))?;
    mul_div(up, power(of_t.decimals as u64), of)
}

pub fn kind(fee: Option<u32>) -> &'static str {
    if fee.is_none() { "Symmetrical" } else { "Asymmetrical" }
}

// Tokens

/// A token of a pool, also if it doesn't say what it is.
pub fn token(a: &Asker, at: &Address) -> Token {
    a.token(at).unwrap_or(Token { at: *at, symbol: String::from("units"), decimals: 0, image: None })
}

/// How forms and addresses of pages name a token.
pub fn name_of(t: &Address) -> String {
    if *t == YIN || *t == WYIN { String::from("YIN") } else { hex::encode0x(t) }
}

pub fn named(text: &str) -> Option<Address> {
    if text.eq_ignore_ascii_case("YIN") { Some(YIN) } else { hex::address(text).map(|a| if a == WYIN { YIN } else { a }) }
}

/// A token's picture from the registry, or else one that its address gives.
pub fn picture(image: &Option<H256>, token: &Address, class: &str) -> Html {
    let mut out = Html::new();
    match image {
        Some(f) => out.fill("<img class=\"{}\" src=\"/ipfs/{}?or={}\" alt=\"\">", &[class, &cid::show(f), &hex::encode0x(token)]),
        None => out.add(&coin(token, class)),
    };
    out
}

/// The picture of a token that may be YIN inside of a pool.
pub fn coin_of(t: &Token) -> Html {
    picture(&t.image, if t.at == WYIN { &YIN } else { &t.at }, "coin")
}

/// Says which tokens these really are, since their names prove nothing.
pub fn beware(out: &mut Html, tokens: &[&Token]) {
    let others: Vec<&&Token> = tokens.iter().filter(|t| t.at != YIN && t.at != WYIN).collect();
    if others.is_empty() {
        return;
    }
    out.raw("<div class=\"warn\">Check the address:").info("Anybody can make a token with any name. Compare its address with the one that \
        its makers publish.");
    for t in others {
        out.fill("<span class=\"line\">{}: <code>{}</code></span>", &[&t.symbol, &hex::encode0x(&t.at)]);
    }
    out.raw("</div>");
}

/// A token that somebody can choose, and how much of it the account has.
pub struct Offer {
    token: Token,
    has: Option<U256>,
}

/// YIN, the tokens that the account has, and then those with the most YIN in
/// their pools.
pub fn offers(a: &Asker, m: &Market, who: Option<&Address>) -> Vec<Offer> {
    let yin = Token { at: YIN, symbol: String::from("YIN"), decimals: 18, image: None };
    let has = |t: &Token| who.map(|w| a.balance(&t.at, w));
    let mut out: Vec<Offer> = std::iter::once(yin).chain(a.tokens(m, OFFERED).into_iter().map(|t| t.0)).map(|t| Offer { has: has(&t), token: t }).collect();
    out.sort_by_key(|o| if o.token.at == YIN { 0 } else if o.has.is_some_and(|h| !h.is_zero()) { 1 } else { 2 });
    out
}

/// The token with the most YIN in its pools, which a card begins with.
pub fn first_token(a: &Asker, m: &Market) -> Option<Address> {
    a.tokens(m, 1).first().map(|t| t.0.at)
}

// The parts of a card

/// What was wrong with a form: in short for its button, and more if there is
/// more to say.
pub struct Trouble(pub &'static str, pub String);

impl Trouble {
    pub fn words(self) -> String {
        if self.1.is_empty() { format!("{}.", self.0) } else { self.1 }
    }
}

/// What a button in a card did: its name, and what it is about.
pub fn pressed(q: &Fields) -> (&str, &str) {
    let text = q.get("press");
    text.split_once(':').unwrap_or((text, ""))
}

/// The form after its button chose a token or turned it around. `kept` are its
/// other fields, `two` those of its tokens, and `first` what they begin with.
pub fn settled(q: &Fields, kept: &[&str], two: [&str; 2], first: [Option<Address>; 2]) -> (Fields, Option<Trouble>) {
    let mut f = q.only(kept);
    let mut wrong = false;
    let mut read = |text: &str| {
        let t = named(text);
        wrong |= t.is_none() && !text.is_empty();
        t
    };
    let mut now = [read(q.get(two[0])), read(q.get(two[1]))];
    let (what, about) = pressed(q);
    for i in 0..2 {
        let new = if what == two[i] {
            read(about)
        } else if what == "other" && about == two[i] {
            read(q.get(&format!("other-{}", two[i])))
        } else {
            None
        };
        if new.is_some() {
            // The token of the other side changes places with this one.
            if now[1 - i] == new {
                now[1 - i] = now[i];
            }
            now[i] = new;
        }
    }
    for i in 0..2 {
        if now[i].is_none() {
            now[i] = first.iter().copied().find(|t| t.is_some() && *t != now[1 - i]).flatten();
        }
    }
    if what == "flip" {
        now.swap(0, 1);
    }
    for i in 0..2 {
        if let Some(t) = &now[i] {
            f.set(two[i], &name_of(t));
        }
    }
    let wrong = if wrong { Some(Trouble("Choose a token", String::from("A token's address has 0x and 40 hexadecimal digits."))) } else { None };
    (f, wrong)
}

/// A button that changes the card and leaves everything else in it as it is.
pub fn press(out: &mut Html, act: &str, class: &str, value: &str, label: &str, inside: &Html) {
    out.fill("<button name=\"press\" value=\"{}\" class=\"{}\" formmethod=\"get\" formaction=\"{}\" formnovalidate", &[value, class, act]);
    if !label.is_empty() {
        out.fill(" aria-label=\"{}\"", &[label]);
    }
    out.raw(">").add(inside).raw("</button>");
}

pub fn text(t: &str) -> Html {
    let mut out = Html::new();
    out.text(t);
    out
}

pub const DOWN: &str = "<svg class=\"down\" viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"m6 9 6 6 6-6\"/></svg>";
const PLUS: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 5v14M5 12h14\"/></svg>";
const ARROW: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 4v15M5.5 13 12 19.5 18.5 13\"/></svg>";
const CLOSE: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"m6 6 12 12M18 6 6 18\"/></svg>";
const SLIDERS: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M4 8h9M19 8h1M4 16h1M11 16h9\"/><circle cx=\"16\" cy=\"8\" r=\"2.6\"/><circle cx=\"8\" cy=\"16\" r=\"2.6\"/></svg>";

/// One side of a card: a token, and how much of it.
pub struct Side<'a> {
    pub label: &'static str,
    /// The field of the token, if it can be changed.
    pub pick: Option<&'static str>,
    pub amount: &'static str,
    /// The amount that typing this one empties, since one follows from the other.
    pub or: &'static str,
    pub token: Option<&'a Token>,
    pub typed: &'a str,
    /// The amount that follows from the other one.
    pub worked: Option<U256>,
    pub has: Option<U256>,
    /// Whether there are buttons for a part of what the account has.
    pub shares: bool,
}

/// What a token's button shows.
fn face(t: Option<&Token>) -> Html {
    let mut out = Html::new();
    match t {
        Some(t) => out.add(&coin_of(t)).fill("<b>{}</b>", &[&t.symbol]),
        None => out.raw("<b>Choose a token</b>"),
    };
    out
}

pub fn side(out: &mut Html, act: &str, s: &Side) {
    out.fill("<div class=\"side\"><label for=\"{}\">{}</label>", &[s.amount, s.label]);
    match s.pick {
        Some(field) => {
            let class = if s.token.is_some() { "token" } else { "token none" };
            out.fill("<button type=\"button\" class=\"{}\" popovertarget=\"pick-{}\">", &[class, field]);
            out.add(&face(s.token)).raw(DOWN).raw("</button>");
        }
        None => {
            out.raw("<span class=\"token\">").add(&face(s.token)).raw("</span>");
        }
    }
    let worked = s.worked.zip(s.token).map(|(v, t)| digits(v, t.decimals, 7));
    let class = if worked.is_some() { "amount worked" } else { "amount" };
    out.fill("<input id=\"{}\" name=\"{}\" class=\"{}\" value=\"{}\" ", &[s.amount, s.amount, class, s.typed]);
    out.fill("placeholder=\"{}\" data-or=\"{}\" inputmode=\"decimal\" autocomplete=\"off\">", &[worked.as_deref().unwrap_or("0"), s.or]);
    if let (Some(has), Some(t)) = (s.has, s.token) {
        out.fill("<p class=\"has\">Balance {}</p>", &[&number(has, t.decimals)]);
        if s.shares && !has.is_zero() {
            out.raw("<p class=\"shares\">");
            for (part, label) in [("25", "25%"), ("50", "50%"), ("100", "Max")] {
                press(out, act, "chip", &format!("{}:{}", s.amount, part), "", &text(label));
            }
            out.raw("</p>");
        }
    }
    out.raw("</div>");
}

/// Between two amounts that belong together.
pub fn plus(out: &mut Html) {
    out.raw("<div class=\"turn\"><span class=\"flip\">").raw(PLUS).raw("</span></div>");
}

pub fn flip(out: &mut Html, act: &str) {
    let mut arrow = Html::new();
    arrow.raw(ARROW);
    out.raw("<div class=\"turn\">");
    press(out, act, "flip", "flip", "Swap the other way", &arrow);
    out.raw("</div>");
}

/// A part of what an account has, for a button that fills it in. All of the YIN
/// is all but what the network's fee can come to.
pub fn part_of(v: &View, t: &Token, has: U256, part: &str) -> String {
    let part = part.parse::<u64>().unwrap_or(100).min(100);
    let of = has.wmul(U256::from_u64(part)).div(U256::from_u64(100));
    let most = if t.at == YIN || t.at == WYIN { has.checked_sub(rpc::room_for_fees(v.node)).unwrap_or(U256::ZERO) } else { has };
    plain(&units(if of < most { of } else { most }, t.decimals as usize))
}

fn sheet(out: &mut Html, id: &str, title: &str) {
    out.fill("<div popover id=\"{}\" class=\"sheet\" role=\"dialog\" aria-label=\"{}\"><div class=\"desk-top\"><h2>{}</h2>", &[id, title, title]);
    if id.starts_with("pick-") {
        out.info("Anybody can make a token with any name. Compare its address with the one that its makers publish.");
    }
    out.fill("<button type=\"button\" class=\"icon\" popovertarget=\"{}\" popovertargetaction=\"hide\" aria-label=\"Close\">", &[id]);
    out.raw(CLOSE).raw("</button></div>");
}

/// The list from which a side's token comes.
pub fn token_sheet(out: &mut Html, act: &str, field: &str, title: &str, list: &[Offer], chosen: Option<&Token>) {
    sheet(out, &format!("pick-{}", field), title);
    out.fill("<input type=\"search\" name=\"other-{}\" data-find placeholder=\"Name, or address with 0x…\" ", &[field]);
    out.raw("aria-label=\"Name or address of a token\" autocomplete=\"off\" spellcheck=\"false\"><ul class=\"tokens\">");
    for o in list {
        let t = &o.token;
        let mut row = coin_of(t);
        row.fill("<span><b>{}</b>", &[&t.symbol]);
        if t.at == YIN {
            row.raw("<small>Coin</small></span>");
        } else {
            row.fill("<small class=\"mono\">{}</small></span>", &[&short(&t.at)]);
        }
        if let Some(has) = o.has.filter(|h| !h.is_zero()) {
            row.fill("<span class=\"n\">{}</span>", &[&number(has, t.decimals)]);
        }
        let name = name_of(&t.at);
        out.fill("<li data-name=\"{} {}\">", &[&t.symbol, &name]);
        let class = if chosen.is_some_and(|c| in_pools(&c.at) == in_pools(&t.at)) { "row on" } else { "row" };
        press(out, act, class, &format!("{}:{}", field, name), "", &row);
        out.raw("</li>");
    }
    out.raw("</ul>");
    press(out, act, "plain other", &format!("other:{}", field), "", &text("Use the token at this address"));
    out.raw("</div>");
}

/// By how much the price may move, in hundredths of a percent.
pub fn slippage(q: &Fields) -> u64 {
    let own = parse_units(q.get("own"), 2).and_then(|v| v.to_u64()).filter(|v| (1..=5000).contains(v));
    let listed = q.number("slip").filter(|s| SLIPPAGE.iter().any(|x| x.0 == *s));
    own.or(listed).unwrap_or(USUAL)
}

/// The button for a card's settings, and the settings.
pub fn settings(out: &mut Html, q: &Fields) {
    let now = slippage(q);
    out.raw("<button type=\"button\" class=\"icon\" popovertarget=\"settings\" aria-label=\"Settings\" title=\"Settings\">");
    if now != USUAL {
        out.fill("<small>{}</small>", &[&percent(now)]);
    }
    out.raw(SLIDERS).raw("</button>");
    sheet(out, "settings", "Settings");
    out.raw("<fieldset><legend>Slippage").info("How much worse the price may get until a block has your transaction. If it gets worse than \
        that, nothing happens.").raw("</legend><div class=\"choices\">");
    let own = parse_units(q.get("own"), 2).is_some();
    for (bps, label) in SLIPPAGE {
        out.fill("<label><input type=\"radio\" name=\"slip\" value=\"{}\" data-or=\"own\"", &[&format!("{}", bps)]);
        out.raw(if bps == now && !own { " checked>" } else { ">" }).fill("<span>{}</span></label>", &[label]);
    }
    out.fill("<label class=\"own\"><input name=\"own\" value=\"{}\" placeholder=\"Own\" inputmode=\"decimal\" ", &[q.get("own")]);
    out.raw("autocomplete=\"off\" aria-label=\"Your own slippage in percent\"><span>%</span></label></div>");
    if !q.get("own").is_empty() && parse_units(q.get("own"), 2).and_then(|v| v.to_u64()).is_none_or(|v| !(1..=5000).contains(&v)) {
        out.raw("<p class=\"warn bad\">From 0.01 to 50</p>");
    } else if now > 300 {
        out.raw("<div class=\"warn\">You may get a bad price.").info("With so much room, somebody can move the price first and take the \
            difference from you.").raw("</div>");
    } else if now < 10 {
        out.raw("<p class=\"warn\">This may often fail.</p>");
    }
    out.raw("</fieldset></div>");
}

/// The choice between the node's accounts, small enough for the top of a card.
pub fn choose_account(out: &mut Html, accounts: &[Held], q: &Fields) {
    out.raw("<select name=\"from\" class=\"account\" aria-label=\"Account\" title=\"Account\">");
    options(out, accounts, q.get("from"));
    out.raw("</select>");
}

/// The account of a card: one of the node's, or that of the visitor's wallet.
pub fn payer(v: &View, accounts: &[Held], q: &Fields) -> Option<Address> {
    let given = hex::address(q.get("from"));
    if !v.owner {
        return given;
    }
    let known = accounts.iter().find(|h| Some(h.account) == given).or(accounts.first());
    known.map(|h| h.account)
}

/// The button at the end of a card. While it is off, it says what is missing.
pub fn main_button(out: &mut Html, label: &str, on: bool) {
    out.raw("<button class=\"main\"").raw(if on { ">" } else { " data-off>" }).fill("{}</button>", &[label]);
}

/// The first button of a form is the one that Enter presses.
pub fn enter(out: &mut Html, on: bool) {
    out.raw("<button class=\"enter\" tabindex=\"-1\" aria-hidden=\"true\"").raw(if on { "></button>" } else { " data-off></button>" });
}

/// How a transaction that was just sent is doing.
pub fn news(out: &mut Html, v: &View, a: &Asker, q: &Fields) {
    out.raw("<div data-live=\"sent\" data-quick>");
    let hash = hex::decode(q.get("sent")).and_then(|b| <[u8; 32]>::try_from(b).ok());
    if let Some(hash) = hash {
        let (place, waiting) = {
            let chain = v.node.chain.lock().unwrap();
            (chain.find_tx(&hash), chain.pool.get(&hash).cloned())
        };
        let did = place.as_ref().and_then(|(e, i)| {
            let (to, value, input) = e.block.txs[*i].main_call();
            let call = Call { to: to?, value, data: input.to_vec() };
            match Act::read(&call) {
                Some(act) => Some(meme::told(v, &act, &e.receipts[*i])),
                None => nfts::told(v, &goods::Act::read(&call)?, &e.receipts[*i]),
            }
        });
        let mut next = None;
        let (state, words) = match (&place, &waiting) {
            (Some((e, i)), _) if e.receipts[*i].success => match did {
                Some((words, to)) => {
                    next = Some(to);
                    ("on", words)
                }
                None => ("on", done(a, &e.block.txs[*i], &history::transfers(e, *i))),
            },
            (Some((e, i)), _) => {
                let priced = e.block.txs[*i].main_call().0.is_some_and(|to| to == ROUTER || to == POSITIONS);
                let why = if priced { " The price may have moved too much." } else { "" };
                ("late", format!("This didn't work, and only the network fee is gone.{}", why))
            }
            (None, Some(_)) => ("", String::from("Sent. It waits for the next block.")),
            (None, None) => ("late", String::from("The node doesn't know this transaction any more.")),
        };
        out.raw("<p class=\"news\" role=\"status\">");
        if place.is_none() && waiting.is_some() {
            out.raw("<span class=\"wait near\">").raw(MARK).text(&words).raw("</span>");
        } else {
            out.fill("<span class=\"state {}\">{}</span>", &[state, &words]);
        }
        if let Some(to) = next {
            out.fill(" <a href=\"{}{}\">See it</a>", &[&v.base, &to]);
        } else if place.is_some() || waiting.is_some() {
            out.fill(" <a href=\"{}/tx/{}\">Look at it</a>", &[&v.base, &hex::encode0x(&hash)]);
        }
        out.raw("</p>");
    }
    out.raw("</div>");
}

/// What a transaction brought, from the tokens that moved.
fn done(a: &Asker, tx: &crate::tx::Tx, moved: &[history::Transfer]) -> String {
    let (to, value, input) = tx.main_call();
    let swap = match to.and_then(|to| Swap::read(&Call { to, value, data: input.to_vec() })) {
        Some(s) => s,
        None => return String::from("Done."),
    };
    // YIN goes to the router first, which unwraps it.
    let (at, to) = if swap.get == YIN { (WYIN, ROUTER) } else { (swap.get, swap.to) };
    let got = moved.iter().filter(|t| t.token == at && t.to == to && !t.unique).fold(U256::ZERO, |sum, t| sum.wadd(t.amount));
    if got.is_zero() { String::from("Done.") } else { format!("Done. You received {}.", amount_of(got, &token(a, &swap.get))) }
}

/// What a swap in a transaction asks for, for the explorer.
pub fn words(v: &View, s: &Swap) -> Option<String> {
    let (a, _) = rpc::exchange_now(v.node)?;
    let (give, get) = (token(&a, &s.give), token(&a, &s.get));
    let (most, least) = (amount_of(s.most(), &give), amount_of(s.least(), &get));
    Some(if s.exact_in { format!("{} for at least {}", most, least) } else { format!("At most {} for {}", most, least) })
}

// The frame of all pages

pub fn page(v: &View, path: &str, q: &Fields) -> Page {
    let (a, m) = rpc::exchange_now(v.node)?;
    let mut out = Html::new();
    out.raw("<section class=\"band trade\"><nav class=\"tabs\" aria-label=\"Swap, liquidity and pools\">");
    let here = if path == "add" { "liquidity" } else { path.split('/').next().unwrap_or("") };
    for (to, label, own) in [("", "Swap", false), ("liquidity", "Liquidity", true), ("pools", "Pools", false)] {
        if v.owner || !own {
            let current = if here == to || (here == "pool" && to == "pools") { "true" } else { "false" };
            let to = if to.is_empty() { String::new() } else { format!("/{}", to) };
            out.fill("<a href=\"{}/swap{}\" aria-current=\"{}\">{}</a>", &[&v.base, &to, current, label]);
        }
    }
    out.raw("</nav>");
    let title = match path {
        "" => {
            card(&mut out, v, &a, &m, q);
            "Swap"
        }
        "pools" => {
            pools::list(&mut out, v, &a, &m, q);
            "Pools"
        }
        "liquidity" if v.owner => {
            pools::mine(&mut out, v, &a, &m, q);
            "Liquidity"
        }
        "add" if v.owner => {
            pools::card(&mut out, v, &a, &m, q);
            "Add liquidity"
        }
        _ => {
            pools::one(&mut out, v, &a, m.get(&hex::address(path.strip_prefix("pool/")?)?)?);
            "Pool"
        }
    };
    out.raw("</section>");
    Some((String::from(title), out))
}

// Swapping

/// A swap that a form asks for.
struct Wish {
    give: Token,
    get: Token,
    amount: U256,
    exact_in: bool,
    route: Route,
}

fn known(a: &Asker, name: &str) -> Result<Token, Trouble> {
    let at = named(name).ok_or(Trouble("Choose a token", String::new()))?;
    a.token(&at).ok_or(Trouble("No such token", format!("There is no token at {}.", hex::encode0x(&at))))
}

/// Reads the form. Of its two amounts, the one that is filled in counts.
fn wish(a: &Asker, m: &Market, q: &Fields) -> Result<Wish, Trouble> {
    let (give, get) = (known(a, q.get("give"))?, known(a, q.get("get"))?);
    if give.at == get.at {
        return Err(Trouble("Choose two different tokens", String::new()));
    }
    let (exact_in, typed) = match (q.get("pay"), q.get("receive")) {
        ("", "") => return Err(Trouble("Enter an amount", String::new())),
        (pay, "") => (true, pay),
        ("", receive) => (false, receive),
        _ => return Err(Trouble("Enter one of the two amounts", String::from("The other amount follows from the price. Leave it empty."))),
    };
    let t = if exact_in { &give } else { &get };
    let amount = parse_units(typed, t.decimals as usize);
    let amount = amount.ok_or(Trouble("Enter an amount", format!("An amount of {} is a number such as 1.5, with up to {} decimal places.", t.symbol, t.decimals)))?;
    if amount.is_zero() {
        return Err(Trouble("Enter an amount", String::new()));
    }
    let route = a.route(m, &give.at, &get.at, amount, exact_in);
    let route = route.ok_or(Trouble("Not enough liquidity", format!("The pools can't swap that much {} for {}.", give.symbol, get.symbol)))?;
    Ok(Wish { give, get, amount, exact_in, route })
}

impl Wish {
    /// What it takes at most.
    fn most(&self, limit: U256) -> U256 {
        if self.exact_in { self.amount } else { limit }
    }

    fn price(&self) -> String {
        match price(self.route.got, &self.get, self.route.paid, &self.give) {
            Some(p) => format!("1 {} = {} {}", self.get.symbol, number(p, 18), self.give.symbol),
            None => String::from("Price"),
        }
    }

    fn burns(&self, a: &Asker, many: i64) -> String {
        let one = |b: &(Address, U256)| {
            let t = token(a, &b.0);
            let what = format!("{} {}", digits(b.1, t.decimals, many), t.symbol);
            if t.at == WYIN { what } else { format!("{}, sold for YIN first", what) }
        };
        self.route.burned.iter().map(one).collect::<Vec<String>>().join(" and ")
    }
}

/// What a swap comes to, next to its amounts.
fn swap_facts(out: &mut Html, a: &Asker, w: &Wish, limit: U256) {
    let r = &w.route;
    if w.exact_in {
        fact(out, "You get at least", &amount_of(limit, &w.get));
    } else {
        fact(out, "You pay at most", &amount_of(limit, &w.give));
    }
    match r.impact {
        Some(0) => fact(out, "Price change", "Less than 0.01%"),
        Some(i) => {
            let class = if i >= DEAR { "bad" } else { "" };
            out.fill("<div><dt>Price change</dt><dd class=\"{}\">{} worse than for a tiny swap</dd></div>", &[class, &percent(i)]);
        }
        None => {}
    }
    fact(out, "Burns", &format!("about {}", w.burns(a, 6)));
    out.raw("<div><dt>Way</dt><dd>");
    for way in &r.ways {
        let of = if w.exact_in { (way.paid(), r.paid) } else { (way.got(), r.got) };
        let part = mul_div(of.0, U256::from_u64(100), of.1).map_or(0, |p| p.sat_u64());
        out.raw("<span class=\"line\">");
        if r.ways.len() > 1 {
            out.fill("{}%: ", &[&format!("{}", part)]);
        }
        out.fill("{}", &[&token(a, &way.steps[0].from).symbol]);
        for s in &way.steps {
            let label = format!("{} {}", kind(s.fee).to_lowercase(), rate(s.fee.unwrap_or(SYMMETRICAL_FEE)));
            out.fill(" → {} <span class=\"dim\">({})</span>", &[&token(a, &s.into).symbol, &label]);
        }
        out.raw("</span>");
    }
    out.raw("</dd></div>");
}

fn dear(out: &mut Html, r: &Route) {
    if let Some(i) = r.impact.filter(|i| *i >= DEAR) {
        out.fill("<p class=\"warn bad\">Large for the pools: the price is {} worse.</p>", &[&percent(i)]);
    }
}

const SWAP_FIELDS: [&str; 6] = ["from", "pay", "receive", "slip", "own", "sent"];

fn card(out: &mut Html, v: &View, a: &Asker, m: &Market, q: &Fields) {
    let act = format!("{}/swap", v.base);
    let accounts = if v.owner { held(v) } else { Vec::new() };
    let who = payer(v, &accounts, q);
    let (mut f, wrong) = settled(q, &SWAP_FIELDS, ["give", "get"], [Some(YIN), first_token(a, m)]);
    let two = ["give", "get"].map(|n| named(f.get(n)).and_then(|t| a.token(&t)));
    let has = [0, 1].map(|i| two[i].as_ref().zip(who.as_ref()).map(|(t, w)| a.balance(&t.at, w)));
    let (pay, receive) = (String::from(f.get("pay")), String::from(f.get("receive")));
    match pressed(q) {
        // What was typed stays with its token.
        ("flip", _) => {
            f.set("pay", &receive);
            f.set("receive", &pay);
        }
        ("pay", part) => {
            if let (Some(t), Some(has)) = (&two[0], has[0]) {
                f.set("pay", &part_of(v, t, has, part));
                f.set("receive", "");
            }
        }
        _ => {}
    }
    let q = &f;
    let wish = match wrong {
        Some(t) => Err(t),
        None => wish(a, m, q),
    };
    let limit = wish.as_ref().map_or(U256::ZERO, |w| w.route.limit(slippage(q)));
    let poor = wish.as_ref().is_ok_and(|w| has[0].is_some_and(|h| h < w.most(limit)));
    let (label, on) = match &wish {
        _ if m.pools.is_empty() => (String::from("There are no pools yet"), false),
        Err(t) => (String::from(t.0), false),
        Ok(w) if poor => (format!("Not enough {}", w.give.symbol), false),
        Ok(_) if v.owner => (String::from("Review swap"), true),
        Ok(_) => (String::from("Swap"), true),
    };

    news(out, v, a, q);
    out.raw("<form class=\"desk\" data-preview data-live=\"card\" data-quick").raw(if v.owner { " method=\"post\"" } else { "" });
    out.fill(" action=\"{}\">", &[&act]);
    // Without the script a visitor can only look, so the button is never off.
    enter(out, on || !v.owner);
    out.raw("<div class=\"desk-top\"><h1>Swap</h1>");
    if v.owner && !accounts.is_empty() {
        choose_account(out, &accounts, q);
    } else if let Some(who) = who {
        out.add(&v.account(&who));
    }
    settings(out, q);
    out.raw("</div>");
    let worked = |paid: bool| wish.as_ref().ok().filter(|w| w.exact_in != paid).map(|w| if paid { w.route.paid } else { w.route.got });
    side(out, &act, &Side {
        label: "You pay",
        pick: Some("give"),
        amount: "pay",
        or: "receive",
        token: two[0].as_ref(),
        typed: q.get("pay"),
        worked: worked(true),
        has: has[0],
        shares: true,
    });
    flip(out, &act);
    side(out, &act, &Side {
        label: "You receive",
        pick: Some("get"),
        amount: "receive",
        or: "pay",
        token: two[1].as_ref(),
        typed: q.get("receive"),
        worked: worked(false),
        has: has[1],
        shares: false,
    });
    match &wish {
        Ok(w) => {
            out.fill("<details class=\"rate\"><summary><span>{}</span><span class=\"dim\">Burns {}", &[&w.price(), &w.burns(a, 3)]);
            out.raw(DOWN).raw("</span></summary><dl class=\"facts\">");
            swap_facts(out, a, w, limit);
            out.raw("</dl></details>");
            dear(out, &w.route);
        }
        Err(t) if !t.1.is_empty() => {
            out.fill("<p class=\"warn\">{}</p>", &[&t.1]);
        }
        Err(_) => {}
    }
    if !v.owner {
        let calls = wish.as_ref().ok().zip(who).filter(|_| on);
        let calls = calls.map(|(w, who)| a.swap(&who, &w.give.at, &w.get.at, &w.route, limit, v.now + PATIENCE));
        hidden(out, "from", &who.map_or(String::new(), |w| hex::encode0x(&w)));
        visitor(out, v, &label, "To swap here", who.is_some(), &calls.unwrap_or_default());
    } else if accounts.is_empty() {
        out.fill("<a class=\"button main\" href=\"{}/accounts\">Make an account first</a>", &[&v.base]);
    } else {
        main_button(out, &label, on);
    }
    for name in ["give", "get", "sent"] {
        // The script puts a visitor's transaction there.
        if !q.get(name).is_empty() || (name == "sent" && !v.owner) {
            hidden(out, name, q.get(name));
        }
    }
    let list = offers(a, m, who.as_ref());
    token_sheet(out, &act, "give", "You pay with", &list, two[0].as_ref());
    token_sheet(out, &act, "get", "You receive", &list, two[1].as_ref());
    out.raw("</form>");
    if m.pools.is_empty() {
        out.raw("<p class=\"under\">No pools yet.");
        if v.owner {
            out.fill(" <a href=\"{}/swap/add\">Add liquidity</a>", &[&v.base]);
        }
        out.raw("</p>");
    } else {
        out.fill("<p class=\"under\" data-live=\"burned\">{} YIN burned so far. ", &[&digits(a.slot(&BURN, &U256::ZERO), 18, 4)]);
        out.fill("<a href=\"{}/swap/pools\">How it works</a></p>", &[&v.base]);
    }
}

/// The button for somebody who has no accounts on this node. With the Yin wallet
/// in the browser, the script hands it these calls to sign.
pub fn visitor(out: &mut Html, v: &View, label: &str, here: &str, connected: bool, calls: &[Call]) {
    let one = |c: &Call| format!("{{\"to\":\"{}\",\"value\":\"{}\",\"data\":\"{}\"}}", hex::encode0x(&c.to), c.value.to_hex(), hex::encode0x(&c.data));
    let calls = format!("[{}]", calls.iter().map(one).collect::<Vec<String>>().join(","));
    let chain = U256::from_u64(v.node.chain.lock().unwrap().config.chain_id).to_hex();
    out.fill("<button class=\"main\" data-wallet=\"{}\" data-chain=\"{}\" data-text=\"{}\" data-calls=\"{}\">Show what it comes to</button>", &[
        if connected { "on" } else { "" },
        &chain,
        label,
        &calls,
    ]);
    out.fill("<p class=\"dim no-wallet\">{}, use the Yin wallet or your own node</p>", &[here]);
    out.raw("<script type=\"module\" src=\"/ui/wallet.js\"></script>");
}

pub fn swap(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let (a, m) = rpc::exchange_now(v.node).ok_or("The node has no state.")?;
    let w = wish(&a, &m, q).map_err(Trouble::words)?;
    let agreed = if q.get("sure") == "yes" { U256::from_dec(q.get("limit")) } else { None };
    let limit = agreed.unwrap_or(w.route.limit(slippage(q)));
    let worse = if w.exact_in { w.route.got < limit } else { w.route.paid > limit };
    if worse {
        return Err(String::from("The price has moved more than you allowed. Look at the new one."));
    }
    let calls = a.swap(&from, &w.give.at, &w.get.at, &w.route, limit, v.now + PATIENCE);
    let calls = rpc::as_txs(&from, calls);
    if q.get("sure") == "yes" {
        let hash = rpc::spend(v.node, &calls)?;
        let mut to = q.only(&["from", "give", "get", "slip", "own"]);
        to.set("sent", &hex::encode0x(&hash));
        return Ok(Done::Sent(String::from("/swap"), to));
    }
    enough(&a, &from, &[(&w.give, w.most(limit))])?;
    let (mut top, mut facts, mut warning) = (Html::new(), Html::new(), Html::new());
    big(&mut top, "You pay", &w.give, w.route.paid, !w.exact_in);
    big(&mut top, "You receive", &w.get, w.route.got, w.exact_in);
    fact(&mut facts, "Price", &w.price());
    swap_facts(&mut facts, &a, &w, limit);
    dear(&mut warning, &w.route);
    beware(&mut warning, &[&w.give, &w.get]);
    let limit = limit.to_dec();
    let form = q.only(&["from", "give", "get", "pay", "receive", "slip", "own"]);
    let mut fields: Vec<(&str, &str)> = form.0.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    fields.push(("limit", &limit));
    confirm(v, &calls, &Question {
        title: "Confirm swap",
        yes: "Confirm swap",
        back: &format!("/swap?{}", form.query()),
        to: "/swap",
        fields: &fields,
        top: &top,
        facts: &facts,
        warning: &warning,
    })
}

/// An amount in a question, large. A `~` says that it isn't exact.
pub fn big(out: &mut Html, label: &str, t: &Token, v: U256, about: bool) {
    let v = if about { format!("~{}", digits(v, t.decimals, 7)) } else { units(v, t.decimals as usize) };
    out.fill("<div class=\"side said-so\"><p>{}</p><span class=\"token\">", &[label]);
    out.add(&face(Some(t))).fill("</span><b class=\"amount\">{}</b></div>", &[&v]);
}

/// Whether an account has the tokens. The review checks YIN with the fee.
pub fn enough(a: &Asker, who: &Address, needed: &[(&Token, U256)]) -> Result<(), String> {
    for (t, amount) in needed {
        let has = a.balance(&t.at, who);
        if t.at != YIN && t.at != WYIN && has < *amount {
            return Err(format!("The account has {} {}, and this takes {}.", number(has, t.decimals), t.symbol, number(*amount, t.decimals)));
        }
    }
    Ok(())
}

pub fn both_tokens(a: &Asker, p: &Pool) -> [Token; 2] {
    p.tokens.map(|t| token(a, &t))
}
