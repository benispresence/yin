//! The pages of the native exchange. One form swaps through both kinds of
//! pools, and one adds liquidity to either: symmetrical, which works at every
//! price, or asymmetrical, which works between two prices.

use super::control::{choose, form, held, review_with, sender, sent, Done, Held};
use super::stakes::fact;
use super::{Fields, Page, View};
use crate::account::{Address, BURN, POSITIONS, ROUTER, WYIN};
use crate::exchange::{price_at, power, root_for, Asker, Holding, Now, Token};
use crate::html::{about, count, parse_units, short, units, Html};
use crate::market::{Market, Pool, Route, FEES, SYMMETRICAL_BURN, SYMMETRICAL_FEE};
use crate::ticks::{mul_div, other_amount, root_at, root_of, tick_at, MAX_TICK};
use crate::trade::{in_pools, put_in, take_out, Both, Call, Open, Swap, PATIENCE, YIN};
use crate::u256::U256;
use crate::{hex, rpc};

/// How many tokens a list offers, and how many pools a page shows.
const OFFERED: usize = 60;
const LISTED: usize = 100;
/// The price may move by so much until a block has it, in hundredths of a percent.
const SLIPPAGE: [(u64, &str); 4] = [(10, "0.1%"), (50, "0.5%"), (100, "1%"), (300, "3%")];

// Numbers

/// A number, rounded down to about so many digits that count.
fn digits(v: U256, decimals: u8, many: i64) -> String {
    let (len, decimals) = (v.to_dec().len() as i64, decimals as i64);
    let places = (many - (len - decimals)).max(2).min(decimals);
    String::from(about(v, decimals as usize, places as usize).trim_start_matches('~'))
}

fn number(v: U256, decimals: u8) -> String {
    digits(v, decimals, 6)
}

fn amount_of(v: U256, t: &Token) -> String {
    format!("{} {}", number(v, t.decimals), t.symbol)
}

/// An amount that somebody typed, with all of its places.
fn exactly(v: U256, t: &Token) -> String {
    format!("{} {}", units(v, t.decimals as usize), t.symbol)
}

/// Millionths as a percentage, such as 0.29% for 2900.
fn rate(ppm: u32) -> String {
    format!("{}%", units(U256::from_u64(ppm as u64), 4))
}

/// Hundredths of a percent as a percentage.
fn percent(bps: u64) -> String {
    format!("{}%", units(U256::from_u64(bps), 2))
}

/// What one of a token is worth in another, if so much of them is worth the same.
fn price(of: U256, of_t: &Token, is: U256, is_t: &Token) -> Option<U256> {
    let up = mul_div(is, power(18), power(is_t.decimals as u64))?;
    mul_div(up, power(of_t.decimals as u64), of)
}

fn kind(fee: Option<u32>) -> &'static str {
    if fee.is_none() { "Symmetrical" } else { "Asymmetrical" }
}

fn full(p: &Pool) -> String {
    format!("{} {}", kind(p.fee), rate(p.fee.unwrap_or(SYMMETRICAL_FEE)))
}

/// What of a swap's amount goes to a pool's liquidity, and what of it burns.
fn shares(fee: Option<u32>) -> (u32, u32) {
    match fee {
        None => (SYMMETRICAL_FEE - SYMMETRICAL_BURN, SYMMETRICAL_BURN),
        Some(f) => (f - f / 4, f / 4),
    }
}

/// A token of a pool, also if it doesn't say what it is.
fn token(a: &Asker, at: &Address) -> Token {
    a.token(at).unwrap_or(Token { at: *at, symbol: String::from("units"), decimals: 0 })
}

/// What a swap in a transaction asks for, for the explorer.
pub fn swap_words(v: &View, s: &Swap) -> Option<String> {
    let (a, _) = rpc::exchange_now(v.node)?;
    let (give, get) = (token(&a, &s.give), token(&a, &s.get));
    let (most, least) = (amount_of(s.most(), &give), amount_of(s.least(), &get));
    Some(if s.exact_in { format!("{} for at least {}", most, least) } else { format!("At most {} for {}", most, least) })
}

// The frame of all pages

pub fn page(v: &View, path: &str, q: &Fields) -> Page {
    let (a, m) = rpc::exchange_now(v.node)?;
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>Exchange</h1><p class=\"tabs\">");
    for (to, label, own) in [("", "Swap", false), ("pools", "Pools", false), ("liquidity", "My liquidity", true), ("add", "Add liquidity", true)] {
        if v.owner || !own {
            let current = if path == to { "true" } else { "false" };
            let to = if to.is_empty() { String::new() } else { format!("/{}", to) };
            out.fill("<a href=\"{}/exchange{}\" aria-current=\"{}\">{}</a>", &[&v.base, &to, current, label]);
        }
    }
    out.raw("</p>");
    match path {
        "" => swap_page(&mut out, v, &a, &m, q),
        "pools" => pools_page(&mut out, v, &a, &m),
        "liquidity" if v.owner => mine(&mut out, v, &a, &m),
        "add" if v.owner => add_page(&mut out, v, &a, &m, q),
        _ => pool_page(&mut out, v, &a, m.get(&hex::address(path.strip_prefix("pool/")?)?)?),
    }
    out.raw("</section>");
    Some((String::from("Exchange"), out))
}

fn figures(v: &View, a: &Asker, m: &Market) -> Html {
    let mut out = Html::new();
    let day = v.now.saturating_sub(86_400);
    let swapped = m.pools.iter().filter(|p| p.has_yin()).fold(U256::ZERO, |s, p| s.wadd(p.past.since(day)[0]));
    let inside = m.pools.iter().fold(U256::ZERO, |s, p| s.wadd(a.depth(p)));
    out.raw("<div class=\"cards\" data-live=\"figures\">");
    for (title, big, small) in [
        ("Burned", a.slot(&BURN, &U256::ZERO), "Since the first block"),
        ("Burned in a day", m.burned.since(day)[0], "In the last 24 hours"),
        ("Swapped in a day", swapped, "Through pools with YIN"),
        ("In the pools", inside, "Next to other tokens"),
    ] {
        out.fill("<div class=\"card\"><h2>{}</h2><p class=\"big\">{} YIN</p><p>{}</p></div>", &[title, &digits(big, 18, 4), small]);
    }
    out.raw("</div>");
    out
}

/// A choice between YIN and the tokens that have pools, or any other by its address.
fn choose_token(out: &mut Html, field: &'static str, other: &'static str, label: &'static str, list: &[(Token, U256)], q: &Fields, first: &Address) {
    let chosen = chosen_token(q, field, "").unwrap_or(*first);
    out.fill("<label for=\"{}\">{}</label><select id=\"{}\" name=\"{}\">", &[field, label, field, field]);
    let yin = Token { at: YIN, symbol: String::from("YIN"), decimals: 18 };
    for t in std::iter::once(&yin).chain(list.iter().map(|t| &t.0)) {
        let at = hex::encode0x(&t.at);
        let name = if t.at == YIN { String::from("YIN") } else { format!("{} ({})", t.symbol, short(&t.at)) };
        let value = if t.at == YIN { "YIN" } else { &at };
        if t.at == chosen {
            out.fill("<option value=\"{}\" selected>{}</option>", &[value, &name]);
        } else {
            out.fill("<option value=\"{}\">{}</option>", &[value, &name]);
        }
    }
    let known = chosen == YIN || list.iter().any(|t| t.0.at == chosen);
    let typed = if known { String::from(q.get(other)) } else { hex::encode0x(&chosen) };
    out.raw("</select>").raw(if typed.is_empty() { "<details>" } else { "<details open>" });
    out.fill("<summary>Another token</summary><input name=\"{}\" value=\"{}\" placeholder=\"0x…\" aria-label=\"Address of another token\" ", &[other, &typed]);
    out.raw("autocomplete=\"off\" spellcheck=\"false\"></details>");
}

/// The token that a form names, with its own field for another address.
fn chosen_token(q: &Fields, field: &str, other: &str) -> Option<Address> {
    let given = if other.is_empty() || q.get(other).is_empty() { q.get(field) } else { q.get(other) };
    if given.eq_ignore_ascii_case("YIN") { Some(YIN) } else { hex::address(given).map(|a| if a == WYIN { YIN } else { a }) }
}

fn choose_slippage(out: &mut Html, q: &Fields) {
    out.raw("<label for=\"slip\">How much the price may move until then</label><select id=\"slip\" name=\"slip\">");
    for (bps, label) in SLIPPAGE {
        let value = format!("{}", bps);
        if bps == slippage(q) {
            out.fill("<option value=\"{}\" selected>{}</option>", &[&value, label]);
        } else {
            out.fill("<option value=\"{}\">{}</option>", &[&value, label]);
        }
    }
    out.raw("</select>");
}

fn slippage(q: &Fields) -> u64 {
    q.number("slip").filter(|s| SLIPPAGE.iter().any(|x| x.0 == *s)).unwrap_or(50)
}

/// Says which tokens these really are, since their names prove nothing.
fn beware(out: &mut Html, tokens: &[&Token]) {
    let others: Vec<&&Token> = tokens.iter().filter(|t| t.at != YIN && t.at != WYIN).collect();
    if others.is_empty() {
        return;
    }
    out.raw("<p class=\"warn\">Anybody can make a token with any name. Check the address:");
    for t in others {
        out.fill("<span class=\"line\">{}: <code>{}</code></span>", &[&t.symbol, &hex::encode0x(&t.at)]);
    }
    out.raw("</p>");
}

const NO_ADDRESS: &str = "A token's address has 0x and 40 hexadecimal digits.";

// Swapping

/// A swap that a form asks for.
struct Wish {
    give: Token,
    get: Token,
    amount: U256,
    exact_in: bool,
    route: Route,
}

/// Reads the form. Ok(None) if it isn't filled in yet.
fn wish(a: &Asker, m: &Market, q: &Fields) -> Result<Option<Wish>, String> {
    let (give, get) = match (chosen_token(q, "give", "give2"), chosen_token(q, "get", "get2")) {
        (Some(x), Some(y)) => (x, y),
        // An address that isn't one, or nothing yet.
        _ if q.get("amount").is_empty() => return Ok(None),
        _ => return Err(String::from(NO_ADDRESS)),
    };
    let known = |t: &Address| a.token(t).ok_or(format!("There is no token at {}.", hex::encode0x(t)));
    let (give, get) = (known(&give)?, known(&get)?);
    if give.at == get.at {
        return Err(String::from("Choose two different tokens."));
    }
    let exact_in = q.get("exact") != "out";
    if q.get("amount").is_empty() {
        return Ok(None);
    }
    let t = if exact_in { &give } else { &get };
    let amount = parse_units(q.get("amount"), t.decimals as usize);
    let amount = amount.ok_or(format!("The amount must be a number such as 1.5, with up to {} decimal places.", t.decimals))?;
    if amount.is_zero() {
        return Ok(None);
    }
    let route = a.route(m, &give.at, &get.at, amount, exact_in);
    let route = route.ok_or(format!("The pools can't swap that much {} for {}.", give.symbol, get.symbol))?;
    Ok(Some(Wish { give, get, amount, exact_in, route }))
}

/// What a swap comes to.
fn swap_facts(out: &mut Html, a: &Asker, w: &Wish, limit: U256) {
    let r = &w.route;
    if w.exact_in {
        fact(out, "You give", &exactly(w.amount, &w.give));
        fact(out, "You get", &format!("about {} {}, and never less than {}", number(r.got, w.get.decimals), w.get.symbol, number(limit, w.get.decimals)));
    } else {
        fact(out, "You get", &exactly(w.amount, &w.get));
        fact(out, "You give", &format!("about {} {}, and never more than {}", number(r.paid, w.give.decimals), w.give.symbol, number(limit, w.give.decimals)));
    }
    if let Some(p) = price(r.got, &w.get, r.paid, &w.give) {
        fact(out, "Price", &format!("1 {} for {} {}", w.get.symbol, number(p, 18), w.give.symbol));
    }
    match r.impact {
        Some(0) => fact(out, "Price change", "Less than 0.01%"),
        Some(i) => fact(out, "Price change", &format!("{} worse than for a tiny swap", percent(i))),
        None => {}
    }
    let mut burned = Vec::new();
    for (t, amount) in &r.burned {
        let t = token(a, t);
        let what = format!("{} {}", number(*amount, t.decimals), t.symbol);
        burned.push(if t.at == WYIN { what } else { format!("{}, sold for YIN first", what) });
    }
    fact(out, "Burns", &format!("about {}", burned.join(" and ")));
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
    if let Some(i) = r.impact.filter(|i| *i >= 300) {
        out.fill("<p class=\"warn bad\">This swap is large for the pools: its price is {} worse than for a small one.</p>", &[&percent(i)]);
    }
}

fn swap_page(out: &mut Html, v: &View, a: &Asker, m: &Market, q: &Fields) {
    out.raw("<p class=\"lead\">Swap YIN and other tokens. A part of every fee burns YIN, by itself, with every block.</p>");
    let tokens = a.tokens(m, OFFERED);
    let accounts = if v.owner { held(v) } else { Vec::new() };
    if m.pools.is_empty() {
        out.raw("<p class=\"empty\">There are no pools yet. ");
        out.raw(if v.owner { "Add liquidity to make the first one.</p>" } else { "Whoever adds liquidity makes the first one.</p>" });
    } else {
        out.raw("<div class=\"two\"><section>");
        if v.owner && !accounts.is_empty() {
            out.fill("<form method=\"post\" action=\"{}/exchange/swap\" data-preview>", &[&v.base]);
            choose(out, "from", "From", &accounts, q.get("from"));
        } else {
            out.fill("<form action=\"{}/exchange\" data-preview>", &[&v.base]);
        }
        let first = tokens.first().map_or(YIN, |t| t.0.at);
        choose_token(out, "give", "give2", "You give", &tokens, q, &YIN);
        choose_token(out, "get", "get2", "You get", &tokens, q, &first);
        out.fill("<label for=\"amount\">Amount</label><input id=\"amount\" name=\"amount\" value=\"{}\" inputmode=\"decimal\" ", &[q.get("amount")]);
        out.raw("autocomplete=\"off\" required><div class=\"pick\">");
        for (value, label) in [("in", "That much to give"), ("out", "That much to get")] {
            let on = (q.get("exact") == "out") == (value == "out");
            out.fill("<label class=\"check\"><input type=\"radio\" name=\"exact\" value=\"{}\"", &[value]);
            out.raw(if on { " checked>" } else { ">" }).fill("{}</label>", &[label]);
        }
        out.raw("</div>");
        choose_slippage(out, q);
        if v.owner && accounts.is_empty() {
            out.fill("<button>Show the price</button></form><p>To swap, first <a href=\"{}/accounts\">make an account</a>.</p>", &[&v.base]);
        } else if v.owner {
            out.raw("<button>Review</button></form>");
        } else {
            out.raw("<button>Show the price</button></form><p class=\"dim\">To swap, use the Yin wallet or the pages of your own node.</p>");
        }
        out.raw("</section><section data-live=\"quote\" data-quick>").add(&swap_quote(v, a, m, q)).raw("</section></div>");
    }
    out.add(&figures(v, a, m));
    rules(out, v);
}

fn swap_quote(v: &View, a: &Asker, m: &Market, q: &Fields) -> Html {
    let mut out = Html::new();
    out.raw("<h2>What it comes to</h2>");
    match wish(a, m, q) {
        Err(why) => {
            out.fill("<p class=\"warn\">{}</p>", &[&why]);
        }
        Ok(None) => {
            out.raw("<p class=\"empty\">Enter an amount to see the price.</p>");
        }
        Ok(Some(w)) => {
            out.raw("<dl class=\"facts\">");
            swap_facts(&mut out, a, &w, w.route.limit(slippage(q)));
            out.raw("</dl>");
            dear(&mut out, &w.route);
            let name = |t: &Token| if t.at == YIN { String::from("YIN") } else { hex::encode0x(&t.at) };
            out.fill("<p><a href=\"{}/exchange?give={}&amp;get={}\">Swap the other way</a></p>", &[&v.base, &name(&w.get), &name(&w.give)]);
        }
    }
    out
}

fn rules(out: &mut Html, v: &View) {
    out.raw("<h2>How it works</h2><ul class=\"rules\"><li><b>Symmetrical liquidity</b> works at every price, with the same ");
    out.raw("value of both tokens. A swap costs 0.29%: 0.22% go to those who gave the liquidity, and 0.07% burn.</li>");
    out.raw("<li><b>Asymmetrical liquidity</b> works between two prices that its owner chooses. There it earns more for the ");
    out.raw("same coins, and outside of them nothing. A swap costs 0.01%, 0.05%, 0.3% or 1%, and a quarter of that burns.</li>");
    out.raw("<li>Each swap goes through the pools of both kinds in the way that gives the most.</li>");
    out.raw("<li>The node itself burns YIN with every block. What pools without YIN bring in, it sells for YIN first, in small ");
    out.raw("parts and only at a price near the average.</li><li>Nobody owns the exchange, gets a part of the fees, or can ");
    out.raw("change its rules.</li><li>Other exchanges can burn YIN in the same way: whatever YIN they send to ");
    out.fill("<a href=\"{}/address/{}\">the burner</a> is gone with the next block.</li></ul>", &[&v.base, &hex::encode0x(&BURN)]);
}

pub fn swap(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let (a, m) = rpc::exchange_now(v.node).ok_or("The node has no state.")?;
    let w = wish(&a, &m, q)?.ok_or("How much do you want to swap?")?;
    let agreed = if q.get("sure") == "yes" { U256::from_dec(q.get("limit")) } else { None };
    let limit = agreed.unwrap_or(w.route.limit(slippage(q)));
    let worse = if w.exact_in { w.route.got < limit } else { w.route.paid > limit };
    if worse {
        return Err(String::from("The price has moved more than you allowed. Look at the new one."));
    }
    let calls = a.swap(&from, &w.give.at, &w.get.at, &w.route, limit, v.now + PATIENCE);
    let calls = rpc::as_txs(&from, calls);
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/exchange", sent(&rpc::spend(v.node, &calls)?)));
    }
    enough(&a, &from, &[(&w.give, if w.exact_in { w.amount } else { limit })])?;
    let mut facts = Html::new();
    swap_facts(&mut facts, &a, &w, limit);
    let mut warning = Html::new();
    dear(&mut warning, &w.route);
    beware(&mut warning, &[&w.give, &w.get]);
    let limit = limit.to_dec();
    let mut fields: Vec<(&str, &str)> =
        ["from", "give", "give2", "get", "get2", "amount", "exact", "slip"].iter().map(|n| (*n, q.get(n))).collect();
    fields.push(("limit", &limit));
    review_with(v, "Swap this?", "/exchange/swap", &calls, &fields, &facts, &warning)
}

/// Whether an account has the tokens. The review checks YIN with the fee.
fn enough(a: &Asker, who: &Address, needed: &[(&Token, U256)]) -> Result<(), String> {
    for (t, amount) in needed {
        let has = a.balance(&t.at, who);
        if t.at != YIN && t.at != WYIN && has < *amount {
            return Err(format!("The account has {} {}, and this takes {}.", number(has, t.decimals), t.symbol, number(*amount, t.decimals)));
        }
    }
    Ok(())
}

// Pools

/// A pool's two tokens as a link, the one that isn't YIN first.
fn pair(v: &View, p: &Pool, t: &[Token; 2]) -> Html {
    let mut out = Html::new();
    out.fill("<a href=\"{}/exchange/pool/{}\">{} / {}</a>", &[&v.base, &hex::encode0x(&p.at), &t[1].symbol, &t[0].symbol]);
    out
}

fn both_tokens(a: &Asker, p: &Pool) -> [Token; 2] {
    p.tokens.map(|t| token(a, &t))
}

fn price_now(now: &Now, t: &[Token; 2]) -> String {
    match now.price([t[0].decimals, t[1].decimals]).filter(|p| !p.is_zero()) {
        Some(p) => format!("{} {}", number(p, 18), t[0].symbol),
        None => String::from("–"),
    }
}

fn pools_page(out: &mut Html, v: &View, a: &Asker, m: &Market) {
    out.add(&figures(v, a, m));
    out.raw("<div data-live=\"pools\"><h2>Pools</h2>");
    if m.pools.is_empty() {
        out.raw("<p class=\"empty\">There are none yet.</p></div>");
        return;
    }
    let day = v.now.saturating_sub(86_400);
    out.raw("<div class=\"scroll\"><table class=\"stakes pools\"><thead><tr><th>Pool</th><th>Kind</th><th class=\"n\">Price</th>");
    out.raw("<th class=\"n\">Has</th><th class=\"n\">Swapped in a day</th></tr></thead><tbody>");
    let list = a.deepest(m, None);
    for p in list.iter().take(LISTED) {
        let (t, now) = (both_tokens(a, p), a.look(p));
        out.raw("<tr><td>").add(&pair(v, p, &t));
        out.fill("<small class=\"mono\">{}</small></td>", &[&short(&p.tokens[1])]);
        out.fill("<td>{}</td><td class=\"n\" data-label=\"Price\">{}</td>", &[&full(p), &price_now(&now, &t)]);
        out.fill("<td class=\"n\" data-label=\"Has\">{}<small>{}</small></td>", &[&amount_of(now.held[0], &t[0]), &amount_of(now.held[1], &t[1])]);
        out.fill("<td class=\"n\" data-label=\"Swapped in a day\">{}</td></tr>", &[&amount_of(p.past.since(day)[0], &t[0])]);
    }
    out.raw("</tbody></table></div>");
    if list.len() > LISTED {
        out.fill("<p class=\"dim\">These are the {} with the most YIN, of {}.</p>", &[&count(LISTED as u64), &count(list.len() as u64)]);
    }
    out.raw("</div><p class=\"dim\">Anybody can make a pool, and a token with any name. Compare the address of a token with ");
    out.raw("the one that its makers publish.</p>");
}

fn pool_page(out: &mut Html, v: &View, a: &Asker, p: &Pool) {
    let (t, now) = (both_tokens(a, p), a.look(p));
    let (liquidity, burns) = shares(p.fee);
    let day = p.past.since(v.now.saturating_sub(86_400));
    out.fill("<h2>{} / {}</h2><dl class=\"facts\" data-live=\"pool\">", &[&t[1].symbol, &t[0].symbol]);
    fact(out, "Kind", if p.fee.is_none() { "Symmetrical: its liquidity works at every price" } else { "Asymmetrical: each owner chooses between which prices their liquidity works" });
    fact(out, "Fee", &format!("{} of each swap: {} for the liquidity, and {} burns", rate(p.fee.unwrap_or(SYMMETRICAL_FEE)), rate(liquidity), rate(burns)));
    fact(out, "Price", &format!("1 {} = {}", t[1].symbol, price_now(&now, &t)));
    fact(out, "Has", &format!("{} and {}", amount_of(now.held[0], &t[0]), amount_of(now.held[1], &t[1])));
    fact(out, "Swapped in a day", &format!("{} and {}", amount_of(day[0], &t[0]), amount_of(day[1], &t[1])));
    out.raw("<div><dt>Pool</dt><dd>").add(&v.account(&p.at)).raw("</dd></div>");
    for x in &t {
        out.fill("<div><dt>{}</dt><dd><a href=\"{}/address/{}\">", &[&x.symbol, &v.base, &hex::encode0x(&x.at)]);
        out.fill("<code>{}</code></a></dd></div>", &[&hex::encode0x(&x.at)]);
    }
    let since = format!("{}", p.since);
    out.fill("<div><dt>Since</dt><dd><a href=\"{}/block/{}\">block {}</a></dd></div></dl>", &[&v.base, &since, &count(p.since)]);
    let name = |t: &Token| if t.at == WYIN { String::from("YIN") } else { hex::encode0x(&t.at) };
    out.fill("<p class=\"acts\"><a class=\"button\" href=\"{}/exchange?give={}&amp;get={}\">Swap</a>", &[&v.base, &name(&t[0]), &name(&t[1])]);
    if v.owner {
        out.fill("<a class=\"button plain\" href=\"{}/exchange/add?with={}&amp;token={}&amp;kind={}\">Add liquidity</a>", &[
            &v.base,
            &name(&t[0]),
            &name(&t[1]),
            &tier(p.fee),
        ]);
    }
    out.raw("</p>");
}

fn tier(fee: Option<u32>) -> String {
    fee.map_or(String::from("symmetrical"), |f| format!("{}", f))
}

// Adding liquidity

/// Liquidity to add, with everything decided.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Plan {
    fee: Option<u32>,
    /// As the pool has them.
    tokens: [Address; 2],
    /// A position to add to.
    id: Option<u64>,
    most: [U256; 2],
    least: [U256; 2],
    range: (i32, i32),
    /// The root of the price if the pool is new.
    root: U256,
}

impl Plan {
    fn write(&self) -> String {
        let mut out = vec![tier(self.fee), hex::encode0x(&self.tokens[0]), hex::encode0x(&self.tokens[1])];
        out.push(self.id.map_or(String::from("-"), |id| format!("{}", id)));
        out.extend(self.most.iter().chain(&self.least).map(|v| v.to_dec()));
        out.extend([format!("{}", self.range.0), format!("{}", self.range.1), self.root.to_dec()]);
        out.join(" ")
    }

    fn read(text: &str) -> Option<Plan> {
        let w: Vec<&str> = text.split(' ').collect();
        if w.len() != 11 {
            return None;
        }
        let v = |i: usize| U256::from_dec(w[i]);
        Some(Plan {
            fee: if w[0] == "symmetrical" { None } else { Some(w[0].parse().ok()?) },
            tokens: [hex::address(w[1])?, hex::address(w[2])?],
            id: if w[3] == "-" { None } else { Some(w[3].parse().ok()?) },
            most: [v(4)?, v(5)?],
            least: [v(6)?, v(7)?],
            range: (w[8].parse().ok()?, w[9].parse().ok()?),
            root: v(10)?,
        })
    }

    fn calls(&self, a: &Asker, who: &Address, deadline: u64) -> Vec<Call> {
        let native = self.tokens.map(|t| if t == WYIN { YIN } else { t });
        let to = if self.fee.is_none() { ROUTER } else { POSITIONS };
        let mut out: Vec<Call> = (0..2).flat_map(|i| a.allow(&native[i], who, &to, self.most[i])).collect();
        out.push(match (self.fee, self.id) {
            (None, _) => Both { tokens: native, amounts: self.most, least: self.least, to: *who, deadline }.add(),
            (Some(_), Some(id)) => put_in(id, &self.tokens, self.most, self.least, deadline),
            (Some(fee), None) => {
                let (tokens, range, most, least) = (self.tokens, self.range, self.most, self.least);
                Open { tokens, fee, range, most, least, to: *who, deadline, root: self.root }.call()
            }
        });
        out
    }

    /// What the contract says that it took, from what its call returned.
    fn took(&self, output: &[u8]) -> Option<[U256; 2]> {
        let word = |i: usize| output.get(32 * i..32 * i + 32).map(U256::from_be);
        // A new position's number comes first.
        let first = if self.fee.is_some() && self.id.is_none() { 1 } else { 0 };
        Some([word(first)?, word(first + 1)?])
    }
}

/// What a form about new liquidity says, as far as it is filled in.
struct Idea {
    t: [Token; 2],
    fee: Option<u32>,
    pool: Option<(Pool, Now)>,
    /// The price that its liquidity is for, now.
    root: Option<U256>,
    range: (i32, i32),
    /// None until there are amounts.
    plan: Option<Plan>,
}

/// The ends of an asymmetrical pool's ticks.
fn widest(spacing: i32) -> (i32, i32) {
    let end = MAX_TICK / spacing * spacing;
    (-end, end)
}

fn idea(a: &Asker, m: &Market, q: &Fields) -> Result<Option<Idea>, String> {
    // Adding to a position leaves only the amounts open.
    let id = q.number("id");
    let place = match id {
        Some(id) => Some(a.position(m, id).ok_or("There is no such position.")?),
        None => None,
    };
    let (first, second, fee) = match &place {
        Some(h) => (h.pool.tokens[0], h.pool.tokens[1], h.pool.fee),
        None if q.get("with").is_empty() && q.get("token").is_empty() => return Ok(None),
        None => match (chosen_token(q, "with", "with2"), chosen_token(q, "token", "token2")) {
            (Some(x), Some(y)) => (in_pools(&x), in_pools(&y), q.number("kind").map(|k| k as u32)),
            _ => return Err(String::from(NO_ADDRESS)),
        },
    };
    if first == second {
        return Err(String::from("Choose two different tokens."));
    }
    let known = |t: &Address| a.token(t).ok_or(format!("There is no token at {}.", hex::encode0x(t)));
    // The pool has the lower address first. The form's prices are those of the
    // second token in the first.
    let same = first < second;
    let at = if same { [first, second] } else { [second, first] };
    let t = [known(&at[0])?, known(&at[1])?];
    let places = [t[0].decimals, t[1].decimals];
    let names = if same { ["a", "b"] } else { ["b", "a"] };
    let mut given = [None, None];
    for i in 0..2 {
        if !q.get(names[i]).is_empty() {
            let v = parse_units(q.get(names[i]), places[i] as usize);
            let v = v.ok_or(format!("An amount of {} is a number with up to {} decimal places.", t[i].symbol, places[i]))?;
            given[i] = Some(v).filter(|v| !v.is_zero());
        }
    }
    let spacing = match fee {
        None => 1,
        Some(f) => FEES.iter().find(|x| x.0 == f).ok_or("Choose the kind of liquidity.")?.1,
    };
    let root_of_price = |name: &str| -> Result<Option<U256>, String> {
        let text = q.get(name);
        if text.is_empty() {
            return Ok(None);
        }
        let p = parse_units(text, 18).filter(|p| !p.is_zero()).ok_or("A price is a number above zero, such as 0.25.")?;
        let root = if same {
            root_for(p, places)
        } else {
            p.checked_mul(power(places[1] as u64)).and_then(|up| root_of(up, power(18 + places[0] as u64)))
        };
        root.map(Some).ok_or(String::from("This price is too high."))
    };
    let range = match &place {
        Some(h) => h.range.unwrap_or(widest(spacing)),
        None => {
            // A higher price of token 1 is a lower tick.
            let ends = [root_of_price("low")?, root_of_price("high")?];
            let ends = if same { [ends[1], ends[0]] } else { ends };
            let near = |r: U256| {
                let tick = tick_at(r);
                (tick.div_euclid(spacing) + if tick.rem_euclid(spacing) * 2 >= spacing { 1 } else { 0 }) * spacing
            };
            let (low, high) = widest(spacing);
            (ends[0].map_or(low, near).clamp(low, high), ends[1].map_or(high, near).clamp(low, high))
        }
    };
    if fee.is_some() && range.0 >= range.1 {
        return Err(String::from("The highest price must be above the lowest one, and further away."));
    }
    let pool = m.with(&at[0]).find(|p| p.tokens == at && p.fee == fee).map(|p| (p.clone(), a.look(p)));
    let live = pool.as_ref().filter(|(_, now)| if fee.is_none() { !now.liquidity.is_zero() } else { now.root.is_some() });
    let root = match (live, fee) {
        (Some((_, now)), None) => root_of(now.held[1], now.held[0]),
        (Some((_, now)), Some(_)) => now.root,
        // A new pool begins with a price, or with that of its amounts.
        (None, _) => match (if fee.is_some() { root_of_price("price")? } else { None }, given) {
            (Some(r), _) => Some(r),
            (None, [Some(x), Some(y)]) => root_of(y, x),
            _ => None,
        },
    };
    let slack = |v: U256| v.wmul(U256::from_u64(10_000 + slippage(q))).div(U256::from_u64(10_000));
    let most = match (given, root) {
        ([None, None], _) => None,
        ([Some(x), Some(y)], _) => Some([x, y]),
        (_, None) => return Err(String::from(if fee.is_none() {
            "This pool is new, so it needs an amount of both tokens. They set its first price."
        } else {
            "This pool is new, so it needs its first price, or an amount of both tokens."
        })),
        ([x, y], Some(now)) => {
            let (back, one) = (x.is_none(), x.or(y).unwrap_or(U256::ZERO));
            let other = match (fee, live) {
                (None, Some((_, n))) => {
                    let (from, to) = if back { (n.held[1], n.held[0]) } else { (n.held[0], n.held[1]) };
                    mul_div(one, to, from).map(|v| v.wadd(U256::ONE))
                }
                _ => other_amount(one, now, root_at(range.0), root_at(range.1), back),
            };
            let other = other.ok_or(format!("At this price, liquidity between these two prices takes only {}.", t[if back { 0 } else { 1 }].symbol))?;
            Some(if back { [slack(other), one] } else { [one, slack(other)] })
        }
    };
    if most.is_some_and(|m| m.iter().any(|v| v.bits() > 200)) {
        return Err(String::from("That is too much."));
    }
    let plan = most.map(|most| Plan { fee, tokens: at, id, most, least: [U256::ZERO; 2], range, root: root.unwrap_or(U256::ZERO) });
    Ok(Some(Idea { t, fee, pool: live.cloned(), root, range, plan }))
}

fn price_of(root: U256, t: &[Token; 2]) -> String {
    price_now(&Now { held: [U256::ZERO; 2], root: Some(root), tick: 0, liquidity: U256::ZERO }, t)
}

/// Between which prices some liquidity works, as a sentence.
fn between(range: (i32, i32), t: &[Token; 2]) -> String {
    let show = |tick: i32| price_at(tick, [t[0].decimals, t[1].decimals]).map_or(String::from("0"), |p| number(p, 18));
    // The distance of the ends says whether there is one.
    let (low, high) = (range.0 <= -MAX_TICK + 200, range.1 >= MAX_TICK - 200);
    match (low, high) {
        (true, true) => String::from("At every price"),
        (true, false) => format!("From {} {} for 1 {}", show(range.1), t[0].symbol, t[1].symbol),
        (false, true) => format!("Up to {} {} for 1 {}", show(range.0), t[0].symbol, t[1].symbol),
        (false, false) => format!("From {} to {} {} for 1 {}", show(range.1), show(range.0), t[0].symbol, t[1].symbol),
    }
}

fn idea_facts(out: &mut Html, i: &Idea) {
    let (t, (liquidity, burns)) = (&i.t, shares(i.fee));
    fact(out, "Pool", &match &i.pool {
        Some((_, now)) => format!("Has {} and {}", amount_of(now.held[0], &t[0]), amount_of(now.held[1], &t[1])),
        None => String::from("New: this sets its first price"),
    });
    if let Some(r) = i.root {
        fact(out, if i.pool.is_some() { "Price now" } else { "First price" }, &format!("1 {} = {}", t[1].symbol, price_of(r, t)));
    }
    if i.fee.is_some() {
        fact(out, "Works", &between(i.range, t));
    }
    fact(out, "Earns", &format!("its part of {} of each swap, and {} burns", rate(liquidity), rate(burns)));
}

fn apart(out: &mut Html, i: &Idea) {
    let outside = i.root.is_some_and(|r| r < root_at(i.range.0) || r >= root_at(i.range.1));
    if i.fee.is_some() && outside {
        out.raw("<p class=\"warn\">The price is outside of these two now, so this takes only one of the tokens and earns nothing ");
        out.raw("until the price is between them.</p>");
    }
}

fn add_page(out: &mut Html, v: &View, a: &Asker, m: &Market, q: &Fields) {
    let accounts = held(v);
    if accounts.is_empty() {
        out.fill("<p>First <a href=\"{}/accounts\">make an account</a>.</p>", &[&v.base]);
        return;
    }
    out.raw("<p class=\"lead\">Give two tokens to a pool, and earn a part of the fee of each swap in it.</p><div class=\"two\"><section>");
    out.fill("<form method=\"post\" action=\"{}/exchange/add\" data-preview class=\"adding\">", &[&v.base]);
    choose(out, "from", "From", &accounts, q.get("from"));
    let place = q.number("id").and_then(|id| a.position(m, id));
    let mut names = [String::from("the first token"), String::from("the second token")];
    match &place {
        Some(h) => {
            let t = both_tokens(a, &h.pool);
            let id = format!("{}", h.id.unwrap_or(0));
            out.fill("<input type=\"hidden\" name=\"id\" value=\"{}\"><p>To position {}, ", &[&id, &id]);
            out.fill("{} / {}, {}.</p>", &[&t[1].symbol, &t[0].symbol, &full(&h.pool).to_lowercase()]);
            names = t.map(|t| t.symbol);
        }
        None => {
            let tokens = a.tokens(m, OFFERED);
            let first = tokens.first().map_or(YIN, |t| t.0.at);
            choose_token(out, "with", "with2", "First token", &tokens, q, &YIN);
            choose_token(out, "token", "token2", "Second token", &tokens, q, &first);
            out.raw("<label for=\"kind\">Kind of liquidity</label><select id=\"kind\" name=\"kind\">");
            for (value, label) in [
                ("symmetrical", "Symmetrical: at every price, fee 0.29%"),
                ("100", "Asymmetrical, fee 0.01%: for tokens of nearly the same value"),
                ("500", "Asymmetrical, fee 0.05%: for tokens that are swapped a lot"),
                ("3000", "Asymmetrical, fee 0.3%: for most tokens"),
                ("10000", "Asymmetrical, fee 1%: for tokens that are rarely swapped"),
            ] {
                let on = q.get("kind") == value;
                out.fill("<option value=\"{}\"", &[value]).raw(if on { " selected>" } else { ">" }).fill("{}</option>", &[label]);
            }
            out.raw("</select><fieldset class=\"range\"><legend>Prices of 1 second token in the first</legend><div class=\"pair\">");
            for (name, label, hint) in [("low", "Lowest", "none"), ("high", "Highest", "none"), ("price", "First price", "if the pool is new")] {
                out.fill("<label>{}<input name=\"{}\" value=\"{}\" placeholder=\"{}\" ", &[label, name, q.get(name), hint]);
                out.raw("inputmode=\"decimal\" autocomplete=\"off\"></label>");
            }
            out.raw("</div></fieldset>");
        }
    }
    for (name, label) in [("a", &names[0]), ("b", &names[1])] {
        out.fill("<label for=\"{}\">Amount of {}</label><input id=\"{}\" name=\"{}\" ", &[name, label, name, name]);
        out.fill("value=\"{}\" inputmode=\"decimal\" autocomplete=\"off\">", &[q.get(name)]);
    }
    out.raw("<p class=\"dim\">One amount is enough if the pool has a price: the other one follows from it.</p>");
    choose_slippage(out, q);
    out.raw("<button>Review</button></form></section><section data-live=\"quote\" data-quick><h2>What it comes to</h2>");
    match idea(a, m, q) {
        Err(why) => {
            out.fill("<p class=\"warn\">{}</p>", &[&why]);
        }
        Ok(None) => {
            out.raw("<p class=\"empty\">Choose two tokens, and how much of one of them.</p>");
        }
        Ok(Some(i)) => {
            out.raw("<dl class=\"facts\">");
            idea_facts(out, &i);
            if let Some(p) = &i.plan {
                fact(out, "Takes", &format!("up to {} and {}", amount_of(p.most[0], &i.t[0]), amount_of(p.most[1], &i.t[1])));
            }
            out.raw("</dl>");
            apart(out, &i);
        }
    }
    out.raw("</section></div><p class=\"dim\">When the price moves, a pool holds more of the token that lost value. Taken out then, the ");
    out.raw("two are worth less than if you had just kept them, and the fees may not make up for that. Asymmetrical liquidity ");
    out.raw("feels this more.</p>");
}

pub fn add(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let (a, m) = rpc::exchange_now(v.node).ok_or("The node has no state.")?;
    let deadline = v.now + PATIENCE;
    if q.get("sure") == "yes" {
        let plan = Plan::read(q.get("plan")).ok_or("Something is missing.")?;
        let calls = rpc::as_txs(&from, plan.calls(&a, &from, deadline));
        return Ok(Done::Go("/exchange/liquidity", sent(&rpc::spend(v.node, &calls)?)));
    }
    let i = idea(&a, &m, q)?.ok_or("Choose two tokens.")?;
    let mut plan = i.plan.clone().ok_or("How much do you want to add?")?;
    enough(&a, &from, &[(&i.t[0], plan.most[0]), (&i.t[1], plan.most[1])])?;
    // What it takes now, by trying it.
    let tried = rpc::quote(v.node, &rpc::as_txs(&from, plan.calls(&a, &from, deadline)));
    let tried = tried.map_err(|e| format!("This would fail: {}.", e))?;
    let took = plan.took(&tried.output).ok_or("The contract gave no answer.")?;
    let keep = U256::from_u64(10_000 - slippage(q));
    plan.least = took.map(|v| v.wmul(keep).div(U256::from_u64(10_000)));
    let calls = rpc::as_txs(&from, plan.calls(&a, &from, deadline));
    let mut facts = Html::new();
    fact(&mut facts, "Takes", &format!("{} and {}", amount_of(took[0], &i.t[0]), amount_of(took[1], &i.t[1])));
    if took[0] < plan.most[0] && i.t[0].at == WYIN {
        fact(&mut facts, "Comes back", &format!("{} at once", amount_of(plan.most[0].wsub(took[0]), &i.t[0])));
    }
    idea_facts(&mut facts, &i);
    let mut warning = Html::new();
    apart(&mut warning, &i);
    if i.pool.is_none() {
        warning.raw("<p class=\"warn\">You set the first price. If it isn't the real one, others swap at your cost until it is.</p>");
    }
    beware(&mut warning, &[&i.t[0], &i.t[1]]);
    let text = plan.write();
    review_with(v, "Add this liquidity?", "/exchange/add", &calls, &[("from", q.get("from")), ("plan", &text)], &facts, &warning)
}

// Having liquidity

fn mine(out: &mut Html, v: &View, a: &Asker, m: &Market) {
    let accounts = held(v);
    let mut any = false;
    out.raw("<div data-live=\"mine\">");
    for h in &accounts {
        for x in a.holdings(m, &h.account) {
            any = true;
            holding(out, v, a, h, &x);
        }
    }
    if !any {
        out.fill("<p class=\"empty\">None of your accounts has any. <a href=\"{}/exchange/add\">Add some</a>.</p>", &[&v.base]);
    }
    out.raw("</div>");
}

fn holding(out: &mut Html, v: &View, a: &Asker, owner: &Held, x: &Holding) {
    let t = both_tokens(a, &x.pool);
    out.raw("<article class=\"holding\"><h2>").add(&pair(v, &x.pool, &t));
    out.fill(" <span class=\"dim\">{}</span></h2><dl class=\"facts\"><div><dt>Account</dt><dd>", &[&full(&x.pool)]);
    out.add(&v.account(&owner.account)).raw("</dd></div>");
    fact(out, "Worth now", &format!("{} and {}", amount_of(x.amounts[0], &t[0]), amount_of(x.amounts[1], &t[1])));
    if let (Some(range), Some(id)) = (x.range, x.id) {
        fact(out, "Of that, fees", &format!("{} and {}", amount_of(x.fees[0], &t[0]), amount_of(x.fees[1], &t[1])));
        fact(out, "Works", &between(range, &t));
        fact(out, "Position", &format!("{}, an NFT", id));
        out.fill("<div><dt>State</dt><dd><span class=\"state {}\">{}</span></dd></div>", {
            if x.in_use() { &["on", "Earns"] } else { &["", "Earns nothing, because the price is elsewhere"] }
        });
    } else {
        let part = mul_div(x.liquidity, U256::from_u64(10_000), x.now.liquidity).map_or(0, |p| p.sat_u64());
        fact(out, "Part of the pool", &if part == 0 { String::from("<0.01%") } else { percent(part) });
    }
    fact(out, "Price now", &format!("1 {} = {}", t[1].symbol, price_now(&x.now, &t)));
    out.raw("</dl><div class=\"acts\">");
    let from = hex::encode0x(&owner.account);
    form(out, v, "/exchange/take");
    let which = x.id.map_or(hex::encode0x(&x.pool.at), |id| format!("{}", id));
    out.fill("<input type=\"hidden\" name=\"from\" value=\"{}\"><input type=\"hidden\" name=\"which\" value=\"{}\">", &[&from, &which]);
    out.raw("<select name=\"part\" aria-label=\"How much to take out\">");
    for (part, label) in [("100", "All of it"), ("75", "75%"), ("50", "50%"), ("25", "25%"), ("0", "Only the fees")] {
        if part != "0" || x.id.is_some() {
            out.fill("<option value=\"{}\">{}</option>", &[part, label]);
        }
    }
    out.raw("</select><button class=\"small\">Take out</button></form>");
    match x.id {
        Some(_) => out.fill("<a class=\"button plain\" href=\"{}/exchange/add?id={}&amp;from={}\">Add more</a>", &[&v.base, &which, &from]),
        None => {
            let name = |t: &Token| if t.at == WYIN { String::from("YIN") } else { hex::encode0x(&t.at) };
            let (with, token) = (name(&t[0]), name(&t[1]));
            let texts: [&str; 4] = [&v.base, &with, &token, &from];
            out.fill("<a class=\"button plain\" href=\"{}/exchange/add?with={}&amp;token={}&amp;kind=symmetrical&amp;from={}\">Add more</a>", &texts)
        }
    };
    out.raw("</div></article>");
}

pub fn take(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let (a, m) = rpc::exchange_now(v.node).ok_or("The node has no state.")?;
    let which = q.get("which");
    let part = q.number("part").filter(|p| *p <= 100).ok_or("How much of it?")?;
    let x = match which.parse::<u64>() {
        Ok(id) => a.position(&m, id),
        Err(_) => a.holdings(&m, &from).into_iter().find(|h| h.id.is_none() && Some(h.pool.at) == hex::address(which)),
    };
    let x = x.ok_or("The account has no such liquidity.")?;
    if part == 0 && x.id.is_none() {
        return Err(String::from("The fees of symmetrical liquidity are a part of it. Take some of it out to get them."));
    }
    let t = both_tokens(&a, &x.pool);
    let of = |v: U256| v.wmul(U256::from_u64(part)).div(U256::from_u64(100));
    let liquidity = of(x.liquidity);
    // The fees come with any part, and the limits are about the rest.
    let get = [0, 1].map(|i| of(x.amounts[i].wsub(x.fees[i])));
    let least = match (q.get("sure"), U256::from_dec(q.get("least0")), U256::from_dec(q.get("least1"))) {
        ("yes", Some(l0), Some(l1)) => [l0, l1],
        ("yes", ..) => return Err(String::from("Something is missing.")),
        _ => get.map(|v| v.wmul(U256::from_u64(9_950)).div(U256::from_u64(10_000))),
    };
    let deadline = v.now + PATIENCE;
    let calls = match x.id {
        Some(id) => vec![take_out(id, liquidity, least, &from, deadline)],
        None => {
            let tokens = x.pool.tokens.map(|t| if t == WYIN { YIN } else { t });
            let mut calls = a.allow(&x.pool.at, &from, &ROUTER, liquidity);
            calls.push(Both { tokens, amounts: [U256::ZERO; 2], least, to: from, deadline }.remove(liquidity));
            calls
        }
    };
    let calls = rpc::as_txs(&from, calls);
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/exchange/liquidity", sent(&rpc::spend(v.node, &calls)?)));
    }
    let mut facts = Html::new();
    let sum = [0, 1].map(|i| get[i].wadd(x.fees[i]));
    fact(&mut facts, "You get", &format!("about {} {} and {} {}", number(sum[0], t[0].decimals), t[0].symbol, number(sum[1], t[1].decimals), t[1].symbol));
    if x.id.is_some() {
        fact(&mut facts, "Of that, fees", &format!("{} and {}", amount_of(x.fees[0], &t[0]), amount_of(x.fees[1], &t[1])));
    }
    if part > 0 {
        fact(&mut facts, "At least", &format!("{} and {}, or nothing happens", amount_of(least[0], &t[0]), amount_of(least[1], &t[1])));
    }
    let least = least.map(|v| v.to_dec());
    let fields = [("from", q.get("from")), ("which", which), ("part", q.get("part")), ("least0", &least[0]), ("least1", &least[1])];
    let title = if part == 0 { "Collect these fees?" } else { "Take this out?" };
    review_with(v, title, "/exchange/take", &calls, &fields, &facts, &Html::new())
}
