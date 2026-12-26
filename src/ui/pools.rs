//! Liquidity: the pools of the exchange, and one card that gives tokens to them.
//! It is either symmetrical, which works at every price, or asymmetrical, which
//! works between two prices.

use super::control::{confirm, form, held, hidden, sender, Done, Held, Question};
use super::stakes::fact;
use super::swap::{
    amount_of, beware, big, both_tokens, choose_account, coin_of, enough, enter, first_token, kind, main_button, name_of, named,
    news, number, offers, part_of, payer, percent, plain, plus, press, pressed, rate, settings, settled, side, slippage, text, token_sheet, Side,
    Trouble,
};
use super::{Fields, View};
use crate::account::{Address, BURN, POSITIONS, ROUTER, WYIN};
use crate::exchange::{price_at, power, root_for, Asker, Holding, Now, Token};
use crate::html::{count, digits, parse_units, short, Html};
use crate::market::{Market, Pool, FEES, SYMMETRICAL_BURN, SYMMETRICAL_FEE};
use crate::ticks::{mul_div, other_amount, root_at, root_of, tick_at, MAX_TICK};
use crate::trade::{in_pools, put_in, take_out, Both, Call, Open, PATIENCE, YIN};
use crate::u256::U256;
use crate::{hex, rpc};

/// How many pools a page shows.
const LISTED: usize = 100;

fn fee_text(fee: Option<u32>) -> String {
    rate(fee.unwrap_or(SYMMETRICAL_FEE))
}

/// What of a swap's amount goes to a pool's liquidity, and what of it burns.
fn shares(fee: Option<u32>) -> (u32, u32) {
    match fee {
        None => (SYMMETRICAL_FEE - SYMMETRICAL_BURN, SYMMETRICAL_BURN),
        Some(f) => (f - f / 4, f / 4),
    }
}

// The pools

/// A pool's two tokens with their pictures, the one that isn't YIN first.
fn pair(t: &[Token; 2]) -> Html {
    let mut out = Html::new();
    out.raw("<span class=\"coins\">").add(&coin_of(&t[1])).add(&coin_of(&t[0]));
    out.fill("</span><b>{} / {}</b>", &[&t[1].symbol, &t[0].symbol]);
    out
}

fn price_now(now: &Now, t: &[Token; 2]) -> String {
    match now.price([t[0].decimals, t[1].decimals]).filter(|p| !p.is_zero()) {
        Some(p) => format!("{} {}", number(p, 18), t[0].symbol),
        None => String::from("–"),
    }
}

/// What the fees of the last day would come to in a year, for the average of the
/// pool's liquidity, in hundredths of a percent.
fn a_year(p: &Pool, now: &Now, day: U256) -> Option<u64> {
    let fees = mul_div(day, U256::from_u64(shares(p.fee).0 as u64 * 365), U256::from_u64(1_000_000))?;
    // Both tokens, at the price now, in the first one.
    let other = match now.root {
        Some(r) => mul_div(mul_div(now.held[1], U256::ONE.shl(96), r)?, U256::ONE.shl(96), r)?,
        None => now.held[0],
    };
    mul_div(fees, U256::from_u64(10_000), now.held[0].wadd(other)).and_then(|v| v.to_u64())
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

pub fn list(out: &mut Html, v: &View, a: &Asker, m: &Market, q: &Fields) {
    out.raw("<div class=\"title\"><h1>Pools</h1>");
    if v.owner {
        out.fill("<a class=\"button\" href=\"{}/swap/add\">Add liquidity</a>", &[&v.base]);
    }
    out.raw("</div>").add(&figures(v, a, m));
    if !m.pools.is_empty() {
        out.fill("<form class=\"search\" action=\"{}/swap/pools\" data-preview><input type=\"search\" name=\"find\" value=\"{}\" ", &[&v.base, q.get("find")]);
        out.raw("placeholder=\"Find a token by its name or address\" aria-label=\"Find a token\" autocomplete=\"off\" spellcheck=\"false\"></form>");
    }
    out.raw("<div data-live=\"pools\" data-quick>");
    let wanted = q.get("find").to_lowercase();
    let day = v.now.saturating_sub(86_400);
    let (mut shown, mut more) = (0usize, 0usize);
    let mut rows = Html::new();
    for p in a.deepest(m, None) {
        // Asking every pool's tokens for their names takes long, so there is an end.
        if shown == LISTED || (!wanted.is_empty() && more > 20 * LISTED) {
            more += 1;
            continue;
        }
        let t = both_tokens(a, p);
        let has = |t: &Token| t.symbol.to_lowercase().contains(&wanted) || hex::encode0x(&t.at) == wanted;
        if !wanted.is_empty() && !t.iter().any(has) && hex::encode0x(&p.at) != wanted {
            continue;
        }
        shown += 1;
        let now = a.look(p);
        let swapped = p.past.since(day)[0];
        rows.fill("<tr><td><a class=\"pool\" href=\"{}/swap/pool/{}\">", &[&v.base, &hex::encode0x(&p.at)]).add(&pair(&t));
        rows.fill("</a><small class=\"mono\">{}</small></td><td><span class=\"chip\">{} {}</span></td>", &[&short(&p.tokens[1]), kind(p.fee), &fee_text(p.fee)]);
        rows.fill("<td class=\"n\" data-label=\"Price\">{}</td>", &[&price_now(&now, &t)]);
        rows.fill("<td class=\"n\" data-label=\"In the pool\">{}<small>{}</small></td>", &[&amount_of(now.held[0], &t[0]), &amount_of(now.held[1], &t[1])]);
        rows.fill("<td class=\"n\" data-label=\"Swapped in a day\">{}</td>", &[&amount_of(swapped, &t[0])]);
        let year = a_year(p, &now, swapped).map_or(String::from("–"), percent);
        rows.fill("<td class=\"n\" data-label=\"Fees in a year\">{}</td></tr>", &[&year]);
    }
    if shown > 0 {
        out.raw("<div class=\"scroll\"><table class=\"stakes pools\"><thead><tr><th>Pool</th><th>Liquidity</th><th class=\"n\">Price</th>");
        out.raw("<th class=\"n\">In the pool</th><th class=\"n\">Swapped in a day</th><th class=\"n\">Fees in a year</th></tr></thead><tbody>");
        out.add(&rows).raw("</tbody></table></div>");
        if more > 0 {
            out.fill("<p class=\"dim\">These are the {} with the most YIN, of {}.</p>", &[&count(shown as u64), &count(m.pools.len() as u64)]);
        }
        out.raw("<p class=\"dim\">Fees in a year: what the liquidity would earn if every day were like the last one. Anybody can make a ");
        out.raw("pool, and a token with any name, so compare a token's address with the one that its makers publish.</p>");
    } else if m.pools.is_empty() {
        out.raw("<p class=\"empty\">There are none yet. Whoever adds liquidity makes the first one.</p>");
    } else {
        out.raw("<p class=\"empty\">No pool has such a token.</p>");
    }
    out.raw("</div>");
    rules(out, v);
}

fn rules(out: &mut Html, v: &View) {
    out.raw("<h2>How it works</h2><ul class=\"rules\"><li><b>Symmetrical liquidity</b> works at every price, with the same ");
    out.raw("value of both tokens. A swap costs 0.29%: 0.22% go to those who gave the liquidity, and 0.07% burn.</li>");
    out.raw("<li><b>Asymmetrical liquidity</b> works between two prices that its owner chooses. There it earns more for the ");
    out.raw("same coins, and outside of them nothing. A swap costs 0.01%, 0.05%, 0.3% or 1%, and a quarter of that burns.</li>");
    out.raw("<li>Each swap goes through the pools of both kinds in the way that gives the most.</li>");
    out.raw("<li>The node itself burns YIN with every block. What pools without YIN bring in, it sells for YIN first, in small ");
    out.raw("parts and only at a price near the average.</li><li>Nobody owns these pools, gets a part of the fees, or can ");
    out.raw("change the rules.</li><li>Other exchanges can burn YIN in the same way: whatever YIN they send to ");
    out.fill("<a href=\"{}/address/{}\">the burner</a> is gone with the next block.</li></ul>", &[&v.base, &hex::encode0x(&BURN)]);
}

/// The fields that name a kind of liquidity.
fn kind_fields(fee: Option<u32>) -> String {
    fee.map_or(String::from("kind=symmetrical"), |f| format!("kind=asymmetrical&fee={}", f))
}

/// The page of one pool.
pub fn one(out: &mut Html, v: &View, a: &Asker, p: &Pool) {
    let (t, now) = (both_tokens(a, p), a.look(p));
    let (liquidity, burns) = shares(p.fee);
    let day = p.past.since(v.now.saturating_sub(86_400));
    out.raw("<div class=\"title\"><h1 class=\"pool\">").add(&pair(&t));
    out.fill("</h1><span class=\"chip\">{} {}</span><span class=\"acts\">", &[kind(p.fee), &fee_text(p.fee)]);
    let (with, token) = (name_of(&t[0].at), name_of(&t[1].at));
    out.fill("<a class=\"button\" href=\"{}/swap?give={}&amp;get={}\">Swap</a>", &[&v.base, &with, &token]);
    if v.owner {
        let to = format!("{}/swap/add?with={}&token={}&{}", v.base, with, token, kind_fields(p.fee));
        out.fill("<a class=\"button plain\" href=\"{}\">Add liquidity</a>", &[&to]);
    }
    out.raw("</span></div><dl class=\"facts\" data-live=\"pool\">");
    fact(out, "Kind", if p.fee.is_none() { "Symmetrical: its liquidity works at every price" } else { "Asymmetrical: each owner chooses between which prices their liquidity works" });
    fact(out, "Fee", &format!("{} of each swap: {} for the liquidity, and {} burns", fee_text(p.fee), rate(liquidity), rate(burns)));
    fact(out, "Price", &format!("1 {} = {}", t[1].symbol, price_now(&now, &t)));
    fact(out, "In the pool", &format!("{} and {}", amount_of(now.held[0], &t[0]), amount_of(now.held[1], &t[1])));
    fact(out, "Swapped in a day", &format!("{} and {}", amount_of(day[0], &t[0]), amount_of(day[1], &t[1])));
    if let Some(year) = a_year(p, &now, day[0]) {
        fact(out, "Fees in a year", &format!("{}, if every day were like the last one", percent(year)));
    }
    out.raw("<div><dt>Pool</dt><dd>").add(&v.account(&p.at)).raw("</dd></div>");
    for x in &t {
        out.fill("<div><dt>{}</dt><dd><a href=\"{}/address/{}\">", &[&x.symbol, &v.base, &hex::encode0x(&x.at)]);
        out.fill("<code>{}</code></a></dd></div>", &[&hex::encode0x(&x.at)]);
    }
    let since = format!("{}", p.since);
    out.fill("<div><dt>Since</dt><dd><a href=\"{}/block/{}\">block {}</a></dd></div></dl>", &[&v.base, &since, &count(p.since)]);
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
        let mut out = vec![self.fee.map_or(String::from("-"), |f| format!("{}", f)), hex::encode0x(&self.tokens[0]), hex::encode0x(&self.tokens[1])];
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
            fee: if w[0] == "-" { None } else { Some(w[0].parse().ok()?) },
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

/// The kind of liquidity that a form asks for, as the fee of its pool.
fn fee_of(q: &Fields) -> Option<u32> {
    if q.get("kind") == "asymmetrical" { Some(q.number("fee").map_or(3_000, |f| f as u32)) } else { None }
}

/// What a form about new liquidity says, as far as it is filled in.
struct Idea {
    t: [Token; 2],
    fee: Option<u32>,
    pool: Option<(Pool, Now)>,
    /// The price that its liquidity is for, now.
    root: Option<U256>,
    range: (i32, i32),
    /// How much of both tokens it takes at this price, and how. None until there
    /// are amounts.
    plan: Option<([U256; 2], Plan)>,
    /// Whether the form names the tokens in the pool's order. Its prices are
    /// those of its second token in its first.
    same: bool,
}

/// The ends of an asymmetrical pool's ticks.
fn widest(spacing: i32) -> (i32, i32) {
    let end = MAX_TICK / spacing * spacing;
    (-end, end)
}

fn idea(a: &Asker, m: &Market, q: &Fields) -> Result<Idea, Trouble> {
    let wrong = |why: String| Trouble("Look at the numbers", why);
    // Adding to a position leaves only the amounts open.
    let id = q.number("id");
    let place = match id {
        Some(id) => Some(a.position(m, id).ok_or(Trouble("There is no such position", String::new()))?),
        None => None,
    };
    let (first, second, fee) = match &place {
        Some(h) => (h.pool.tokens[0], h.pool.tokens[1], h.pool.fee),
        None => match (named(q.get("with")), named(q.get("token"))) {
            (Some(x), Some(y)) => (in_pools(&x), in_pools(&y), fee_of(q)),
            _ => return Err(Trouble("Choose a token", String::new())),
        },
    };
    if first == second {
        return Err(Trouble("Choose two different tokens", String::new()));
    }
    let known = |t: &Address| a.token(t).ok_or(Trouble("No such token", format!("There is no token at {}.", hex::encode0x(t))));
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
            let v = v.ok_or(wrong(format!("An amount of {} is a number with up to {} decimal places.", t[i].symbol, places[i])))?;
            given[i] = Some(v).filter(|v| !v.is_zero());
        }
    }
    let spacing = match fee {
        None => 1,
        Some(f) => FEES.iter().find(|x| x.0 == f).ok_or(Trouble("Choose a fee", String::new()))?.1,
    };
    let root_of_price = |name: &str| -> Result<Option<U256>, Trouble> {
        let text = q.get(name);
        if text.is_empty() {
            return Ok(None);
        }
        let p = parse_units(text, 18).filter(|p| !p.is_zero()).ok_or(wrong(String::from("A price is a number above zero, such as 0.25.")))?;
        let root = if same {
            root_for(p, places)
        } else {
            p.checked_mul(power(places[1] as u64)).and_then(|up| root_of(up, power(18 + places[0] as u64)))
        };
        root.map(Some).ok_or(wrong(String::from("This price is too high.")))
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
        return Err(wrong(String::from("The highest price must be above the lowest one, and further away.")));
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
        ([Some(x), Some(y)], _) => Some(([x, y], [x, y])),
        (_, None) => return Err(Trouble("Enter both amounts", String::from(if fee.is_none() {
            "This pool is new, so it needs an amount of both tokens. They set its first price."
        } else {
            "This pool is new, so it needs its first price, or an amount of both tokens."
        }))),
        ([x, y], Some(now)) => {
            let (back, one) = (x.is_none(), x.or(y).unwrap_or(U256::ZERO));
            let other = match (fee, live) {
                (None, Some((_, n))) => {
                    let (from, to) = if back { (n.held[1], n.held[0]) } else { (n.held[0], n.held[1]) };
                    mul_div(one, to, from).map(|v| v.wadd(U256::ONE))
                }
                _ => other_amount(one, now, root_at(range.0), root_at(range.1), back),
            };
            let only = |i: usize| format!("At this price, liquidity between these two prices takes only {}.", t[i].symbol);
            let other = other.ok_or(wrong(only(if back { 0 } else { 1 })))?;
            Some(if back { ([other, one], [slack(other), one]) } else { ([one, other], [one, slack(other)]) })
        }
    };
    if most.is_some_and(|m| m.1.iter().any(|v| v.bits() > 200)) {
        return Err(wrong(String::from("That is too much.")));
    }
    let root_now = root.unwrap_or(U256::ZERO);
    let plan = most.map(|(takes, most)| (takes, Plan { fee, tokens: at, id, most, least: [U256::ZERO; 2], range, root: root_now }));
    Ok(Idea { t, fee, pool: live.cloned(), root, range, plan, same })
}

/// One token's price in the other, instead of the other way round.
fn turned(p: U256) -> U256 {
    if p.is_zero() { p } else { power(36).div(p) }
}

/// Between which prices some liquidity works, as a sentence. The prices are those
/// of token 1 in token 0, or the other way round if not `same`.
fn between(range: (i32, i32), t: &[Token; 2], same: bool) -> String {
    let show = |tick: i32| {
        let p = price_at(tick, [t[0].decimals, t[1].decimals]).unwrap_or(U256::ZERO);
        number(if same { p } else { turned(p) }, 18)
    };
    // The distance of the ends says whether there is one.
    let ends = (range.0 <= -MAX_TICK + 200, range.1 >= MAX_TICK - 200);
    let (no_low, no_high, low, high) = if same { (ends.1, ends.0, range.1, range.0) } else { (ends.0, ends.1, range.0, range.1) };
    let of = if same { format!("{} for 1 {}", t[0].symbol, t[1].symbol) } else { format!("{} for 1 {}", t[1].symbol, t[0].symbol) };
    match (no_low, no_high) {
        (true, true) => String::from("At every price"),
        (false, true) => format!("From {} {}", show(low), of),
        (true, false) => format!("Up to {} {}", show(high), of),
        (false, false) => format!("From {} to {} {}", show(low), show(high), of),
    }
}

fn idea_facts(out: &mut Html, i: &Idea) {
    let (t, (liquidity, burns)) = (&i.t, shares(i.fee));
    fact(out, "Pool", &match &i.pool {
        Some((_, now)) => format!("Has {} and {}", amount_of(now.held[0], &t[0]), amount_of(now.held[1], &t[1])),
        None => String::from("New: this sets its first price"),
    });
    if i.fee.is_some() {
        fact(out, "Works", &between(i.range, t, i.same));
    }
    fact(out, "Earns", &format!("its part of {} of each swap, and {} burns", rate(liquidity), rate(burns)));
}

fn price_line(i: &Idea) -> String {
    let (first, second) = if i.same { (&i.t[0], &i.t[1]) } else { (&i.t[1], &i.t[0]) };
    match form_price(i) {
        Some(p) => format!("1 {} = {} {}", second.symbol, number(p, 18), first.symbol),
        None => String::from("New pool"),
    }
}

fn apart(out: &mut Html, i: &Idea) {
    let outside = i.root.is_some_and(|r| r < root_at(i.range.0) || r >= root_at(i.range.1));
    if i.fee.is_some() && outside {
        out.raw("<p class=\"warn\">The price is outside of these two now, so this takes only one of the tokens and earns nothing ");
        out.raw("until the price is between them.</p>");
    }
}

/// The price now as a form has it, which is that of its second token in its first.
fn form_price(i: &Idea) -> Option<U256> {
    let now = Now { held: [U256::ZERO; 2], root: Some(i.root?), tick: 0, liquidity: U256::ZERO };
    let p = now.price([i.t[0].decimals, i.t[1].decimals]).filter(|p| !p.is_zero())?;
    Some(if i.same { p } else { turned(p) })
}

/// Prices around the one now that a button offers: in percent of it, the lowest
/// and the highest. No highest one means every price.
fn range_of(button: &str) -> Option<(u64, u64)> {
    match button {
        "5" => Some((95, 105)),
        "20" => Some((80, 120)),
        "double" => Some((50, 200)),
        "all" => Some((0, 0)),
        _ => None,
    }
}

/// Where the price is now, between or next to the two that were chosen.
fn picture(i: &Idea) -> Html {
    let mut out = Html::new();
    let now = match i.root {
        Some(r) => tick_at(r),
        None => return out,
    };
    // A picture goes from left to right, from a low price to a high one.
    let turn = |tick: i32| if i.same { -tick } else { tick };
    let (x, y, now) = (turn(i.range.0), turn(i.range.1), turn(now));
    let (low, high) = if x < y { (x, y) } else { (y, x) };
    let endless = |tick: i32| tick.abs() >= MAX_TICK - 200;
    let ends = [low, high, now];
    let inner: Vec<i32> = ends.iter().copied().filter(|t| !endless(*t)).collect();
    let (least, most) = (inner.iter().copied().min().unwrap_or(now), inner.iter().copied().max().unwrap_or(now));
    // Some room at both ends, and never less than a few percent.
    let room = ((most - least) / 4).max(500);
    let (from, to) = (least - room, most + room);
    let at = |tick: i32| format!("{}", 8 + 384 * (tick.clamp(from, to) - from) as i64 / (to - from) as i64);
    let wide = (384 * (high.clamp(from, to) - low.clamp(from, to)) as i64 / (to - from) as i64).max(3);
    out.raw("<svg class=\"range\" viewBox=\"0 0 400 44\" aria-hidden=\"true\"><path class=\"axis\" d=\"M8 22H392\"/>");
    out.fill("<rect class=\"kaya\" x=\"{}\" y=\"12\" width=\"{}\" height=\"20\" rx=\"3\"/>", &[&at(low), &format!("{}", wide)]);
    let inside = low <= now && now < high;
    out.fill("<circle class=\"{}\" cx=\"{}\" cy=\"22\" r=\"9\"/></svg>", &[if inside { "black" } else { "white" }, &at(now)]);
    out
}

const ADD_FIELDS: [&str; 12] = ["from", "kind", "fee", "low", "high", "price", "a", "b", "slip", "own", "id", "sent"];

pub fn card(out: &mut Html, v: &View, a: &Asker, m: &Market, q: &Fields) {
    let accounts = held(v);
    let act = format!("{}/swap/add", v.base);
    let who = payer(v, &accounts, q);
    let (mut f, wrong) = settled(q, &ADD_FIELDS, ["with", "token"], [Some(YIN), first_token(a, m)]);
    let place = f.number("id").and_then(|id| a.position(m, id));
    if let Some(h) = &place {
        f.set("with", &name_of(&h.pool.tokens[0]));
        f.set("token", &name_of(&h.pool.tokens[1]));
    }
    let two = ["with", "token"].map(|n| named(f.get(n)).and_then(|t| a.token(&t)));
    let has = [0, 1].map(|i| two[i].as_ref().zip(who.as_ref()).map(|(t, w)| a.balance(&t.at, w)));
    let (what, about) = pressed(q);
    for (i, name, other) in [(0, "a", "b"), (1, "b", "a")] {
        if let (true, Some(t), Some(has)) = (what == name, &two[i], has[i]) {
            f.set(name, &part_of(v, t, has, about));
            f.set(other, "");
        }
    }
    let range = if what == "range" { range_of(about) } else { None };
    if let Some((low, high)) = range {
        let ends = ["low", "high"].map(|n| String::from(f.get(n)));
        // What was chosen before must not stand in the way of the price now.
        f.set("low", "");
        f.set("high", "");
        let now = idea(a, m, &f).ok().and_then(|i| form_price(&i));
        match now {
            _ if high == 0 => {}
            Some(p) => {
                let of = |part: u64| plain(&digits(p.wmul(U256::from_u64(part)).div(U256::from_u64(100)), 18, 6));
                f.set("low", &of(low));
                f.set("high", &of(high));
            }
            None => {
                f.set("low", &ends[0]);
                f.set("high", &ends[1]);
            }
        }
    }
    let q = &f;
    let i = match wrong {
        Some(t) => Err(t),
        None => idea(a, m, q),
    };
    let plan = i.as_ref().ok().and_then(|i| i.plan.as_ref().map(|p| (i, p)));
    // In the order of the form.
    let takes = plan.map(|(i, p)| if i.same { p.0 } else { [p.0[1], p.0[0]] });
    let short_of = (0..2).find(|n| takes.zip(has[*n]).is_some_and(|(t, h)| t[*n] > h)).and_then(|n| two[n].as_ref());
    let (label, on) = match (&i, short_of) {
        (Err(t), _) => (String::from(t.0), false),
        (Ok(i), _) if i.plan.is_none() => (String::from("Enter an amount"), false),
        (_, Some(t)) => (format!("Not enough {}", t.symbol), false),
        _ => (String::from("Review"), true),
    };
    let new = i.as_ref().is_ok_and(|i| i.pool.is_none()) || i.as_ref().is_err_and(|t| t.0 == "Enter both amounts");
    let asymmetrical = fee_of(q).is_some() && place.is_none();

    news(out, v, a, q);
    out.fill("<form class=\"desk\" data-preview data-live=\"card\" data-quick method=\"post\" action=\"{}\">", &[&act]);
    enter(out, on);
    out.fill("<div class=\"desk-top\"><a class=\"icon\" href=\"{}/swap/liquidity\" aria-label=\"Back\">", &[&v.base]);
    out.raw(super::control::BACK).raw("</a><h1>Add liquidity</h1>");
    if !accounts.is_empty() {
        choose_account(out, &accounts, q);
    }
    settings(out, q);
    out.raw("</div>");
    match &place {
        Some(h) => {
            let id = format!("{}", h.id.unwrap_or(0));
            out.fill("<p class=\"dim\">To your position {}: asymmetrical, fee {}</p>", &[&id, &fee_text(h.pool.fee)]);
        }
        None => {
            out.raw("<div class=\"choices two-kinds\">");
            for (value, label, words) in [
                ("symmetrical", "Symmetrical", "Works at every price. Simple."),
                ("asymmetrical", "Asymmetrical", "Works between two prices. Earns more there."),
            ] {
                let on = (value == "asymmetrical") == asymmetrical;
                out.fill("<label><input type=\"radio\" name=\"kind\" value=\"{}\"", &[value]).raw(if on { " checked>" } else { ">" });
                out.fill("<span><b>{}</b><small>{}</small></span></label>", &[label, words]);
            }
            out.raw("</div>");
        }
    }
    // Typing one amount works out the other, unless the pool is new and needs both.
    let or = if new { ["", ""] } else { ["b", "a"] };
    for (n, field, amount) in [(0, "with", "a"), (1, "token", "b")] {
        if n == 1 {
            plus(out);
        }
        side(out, &act, &Side {
            label: "You add",
            pick: if place.is_none() { Some(field) } else { None },
            amount,
            or: or[n],
            token: two[n].as_ref(),
            typed: q.get(amount),
            worked: takes.map(|t| t[n]).filter(|_| q.get(amount).is_empty()),
            has: has[n],
            shares: true,
        });
    }
    if asymmetrical {
        out.raw("<fieldset><legend>Fee of each swap</legend><div class=\"choices fees\">");
        for (value, label, words) in [
            ("100", "0.01%", "For tokens of nearly the same value"),
            ("500", "0.05%", "For tokens that are swapped a lot"),
            ("3000", "0.3%", "For most tokens"),
            ("10000", "1%", "For tokens that are rarely swapped"),
        ] {
            let on = fee_of(q).is_some_and(|f| format!("{}", f) == value);
            out.fill("<label><input type=\"radio\" name=\"fee\" value=\"{}\"", &[value]).raw(if on { " checked>" } else { ">" });
            out.fill("<span><b>{}</b><small>{}</small></span></label>", &[label, words]);
        }
        out.raw("</div></fieldset>");
        let names = [0, 1].map(|n| two[n].as_ref().map_or("token", |t| t.symbol.as_str()));
        out.fill("<fieldset><legend>Prices in {} for 1 {}</legend>", &names);
        if new {
            out.raw("<label class=\"price\"><span>First price</span><input name=\"price\" ");
            out.fill("value=\"{}\" placeholder=\"From the two amounts\" inputmode=\"decimal\" autocomplete=\"off\"></label>", &[q.get("price")]);
        }
        let now = i.as_ref().ok().and_then(form_price);
        out.raw("<p class=\"shares\">");
        for (value, label) in [("5", "± 5%"), ("20", "± 20%"), ("double", "Half to double"), ("all", "Every price")] {
            if now.is_some() || value == "all" {
                press(out, &act, "chip", &format!("range:{}", value), "", &text(label));
            }
        }
        out.raw("</p>");
        if let Ok(i) = &i {
            out.add(&picture(i));
        }
        out.raw("<div class=\"ends\">");
        for (name, label, none) in [("low", "Lowest", "No lowest"), ("high", "Highest", "No highest")] {
            out.fill("<label class=\"price\"><span>{}</span><input name=\"{}\" value=\"{}\" ", &[label, name, q.get(name)]);
            out.fill("placeholder=\"{}\" inputmode=\"decimal\" autocomplete=\"off\"></label>", &[none]);
        }
        out.raw("</div>");
        if let Some(p) = now {
            out.fill("<p class=\"dim\">The price is {} now.</p>", &[&number(p, 18)]);
        }
        out.raw("</fieldset>");
    } else {
        // They come back with the other kind.
        for name in ["fee", "low", "high", "price"] {
            if !q.get(name).is_empty() {
                hidden(out, name, q.get(name));
            }
        }
    }
    match &i {
        Ok(i) => {
            out.fill("<details class=\"rate\"><summary><span>{}</span><span class=\"dim\">", &[&price_line(i)]);
            out.raw(if i.pool.is_some() { "Details" } else { "New pool" }).raw(super::swap::DOWN);
            out.raw("</span></summary><dl class=\"facts\">");
            idea_facts(out, i);
            out.raw("</dl></details>");
            apart(out, i);
        }
        Err(t) if !t.1.is_empty() => {
            out.fill("<p class=\"warn\">{}</p>", &[&t.1]);
        }
        Err(_) => {}
    }
    if accounts.is_empty() {
        out.fill("<a class=\"button main\" href=\"{}/accounts\">Make an account first</a>", &[&v.base]);
    } else {
        main_button(out, &label, on);
    }
    for name in ["with", "token", "id", "sent"] {
        if !q.get(name).is_empty() {
            hidden(out, name, q.get(name));
        }
    }
    if place.is_none() {
        let list = offers(a, m, who.as_ref());
        token_sheet(out, &act, "with", "First token", &list, two[0].as_ref());
        token_sheet(out, &act, "token", "Second token", &list, two[1].as_ref());
    }
    out.raw("</form><p class=\"under\">You earn a part of the fee of each swap in the pool. When the price moves, the pool holds more of ");
    out.raw("the token that lost value. Taken out then, the two are worth less than if you had just kept them, and the fees may ");
    out.raw("not make up for that. Asymmetrical liquidity feels this more.</p>");
}

fn sent(hash: &[u8; 32]) -> Fields {
    let mut to = Fields(Vec::new());
    to.set("sent", &hex::encode0x(hash));
    to
}

pub fn add(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let (a, m) = rpc::exchange_now(v.node).ok_or("The node has no state.")?;
    let deadline = v.now + PATIENCE;
    if q.get("sure") == "yes" {
        let plan = Plan::read(q.get("plan")).ok_or("Something is missing.")?;
        let calls = rpc::as_txs(&from, plan.calls(&a, &from, deadline));
        return Ok(Done::Sent(String::from("/swap/liquidity"), sent(&rpc::spend(v.node, &calls)?)));
    }
    let i = idea(&a, &m, q).map_err(Trouble::words)?;
    let (_, mut plan) = i.plan.clone().ok_or("How much do you want to add?")?;
    enough(&a, &from, &[(&i.t[0], plan.most[0]), (&i.t[1], plan.most[1])])?;
    // What it takes now, by trying it.
    let tried = rpc::quote(v.node, &rpc::as_txs(&from, plan.calls(&a, &from, deadline)));
    let tried = tried.map_err(|e| format!("This would fail: {}.", e))?;
    let took = plan.took(&tried.output).ok_or("The contract gave no answer.")?;
    let keep = U256::from_u64(10_000 - slippage(q));
    plan.least = took.map(|v| v.wmul(keep).div(U256::from_u64(10_000)));
    let calls = rpc::as_txs(&from, plan.calls(&a, &from, deadline));
    let (mut top, mut facts, mut warning) = (Html::new(), Html::new(), Html::new());
    for n in (0..2).filter(|n| !took[*n].is_zero()) {
        big(&mut top, "You add", &i.t[n], took[n], true);
    }
    fact(&mut facts, if i.pool.is_some() { "Price now" } else { "First price" }, &price_line(&i));
    if took[0] < plan.most[0] && i.t[0].at == WYIN {
        fact(&mut facts, "Comes back", &format!("{} at once", amount_of(plan.most[0].wsub(took[0]), &i.t[0])));
    }
    idea_facts(&mut facts, &i);
    apart(&mut warning, &i);
    if i.pool.is_none() {
        warning.raw("<p class=\"warn\">You set the first price. If it isn't the real one, others swap at your cost until it is.</p>");
    }
    beware(&mut warning, &[&i.t[0], &i.t[1]]);
    let text = plan.write();
    let back = q.only(&["from", "with", "token", "kind", "fee", "low", "high", "price", "a", "b", "slip", "own", "id"]);
    confirm(v, &calls, &Question {
        title: "Confirm liquidity",
        yes: "Add liquidity",
        back: &format!("/swap/add?{}", back.query()),
        to: "/swap/add",
        fields: &[("from", q.get("from")), ("plan", &text)],
        top: &top,
        facts: &facts,
        warning: &warning,
    })
}

// Having liquidity

pub fn mine(out: &mut Html, v: &View, a: &Asker, m: &Market, q: &Fields) {
    news(out, v, a, q);
    out.raw("<div class=\"desk\"><div class=\"desk-top\"><h1>Your liquidity</h1></div><div data-live=\"mine\" data-quick>");
    let mut any = false;
    for h in &held(v) {
        for x in a.holdings(m, &h.account) {
            any = true;
            holding(out, v, a, h, &x);
        }
    }
    if !any {
        out.raw("<div class=\"side none\"><p>None of your accounts has any yet.</p><p class=\"dim\">Give two tokens to a pool, and earn a ");
        out.raw("part of the fee of each swap in it.</p></div>");
    }
    out.fill("</div><a class=\"button main\" href=\"{}/swap/add\">+ Add liquidity</a></div>", &[&v.base]);
}

fn holding(out: &mut Html, v: &View, a: &Asker, owner: &Held, x: &Holding) {
    let t = both_tokens(a, &x.pool);
    out.raw("<details class=\"side holding\"><summary><span class=\"pool\"><span class=\"coins\">").add(&coin_of(&t[1])).add(&coin_of(&t[0]));
    out.fill("</span><span><b>{} / {}</b>", &[&t[1].symbol, &t[0].symbol]);
    out.fill("<small class=\"{}\">{} {}{}</small></span></span>", &[
        if x.in_use() { "" } else { "bad" },
        kind(x.pool.fee),
        &fee_text(x.pool.fee),
        if x.in_use() { "" } else { ", earns nothing now" },
    ]);
    out.fill("<span class=\"n\">{}<small>{}</small></span>", &[&amount_of(x.amounts[0], &t[0]), &amount_of(x.amounts[1], &t[1])]);
    out.raw(super::swap::DOWN).raw("</summary><dl class=\"facts\">");
    if let (Some(range), Some(id)) = (x.range, x.id) {
        out.fill("<div><dt>State</dt><dd><span class=\"state {}\">{}</span></dd></div>", {
            if x.in_use() { &["on", "Earns"] } else { &["", "Earns nothing, because the price is elsewhere"] }
        });
        fact(out, "Fees so far", &format!("{} and {}", amount_of(x.fees[0], &t[0]), amount_of(x.fees[1], &t[1])));
        fact(out, "Works", &between(range, &t, true));
        fact(out, "Position", &format!("{}, an NFT", id));
    } else {
        let part = mul_div(x.liquidity, U256::from_u64(10_000), x.now.liquidity).map_or(0, |p| p.sat_u64());
        fact(out, "Part of the pool", &if part == 0 { String::from("<0.01%") } else { percent(part) });
    }
    fact(out, "Price now", &format!("1 {} = {}", t[1].symbol, price_now(&x.now, &t)));
    out.fill("<div><dt>Pool</dt><dd><a href=\"{}/swap/pool/{}\">Look at it</a></dd></div>", &[&v.base, &hex::encode0x(&x.pool.at)]);
    out.raw("<div><dt>Account</dt><dd>").add(&v.account(&owner.account)).raw("</dd></div></dl>");
    let from = hex::encode0x(&owner.account);
    let which = x.id.map_or(hex::encode0x(&x.pool.at), |id| format!("{}", id));
    form(out, v, "/swap/take");
    hidden(out, "from", &from);
    hidden(out, "which", &which);
    out.raw("<div class=\"choices\" role=\"radiogroup\" aria-label=\"How much to take out\">");
    for (part, label) in [("25", "25%"), ("50", "50%"), ("75", "75%"), ("100", "All")] {
        out.fill("<label><input type=\"radio\" name=\"part\" value=\"{}\"", &[part]).raw(if part == "100" { " checked>" } else { ">" });
        out.fill("<span>{}</span></label>", &[label]);
    }
    out.raw("</div><div class=\"acts\"><button class=\"plain\">Take out</button>");
    if x.id.is_some() && x.fees.iter().any(|f| !f.is_zero()) {
        out.raw("<button class=\"plain\" name=\"only\" value=\"fees\">Collect fees</button>");
    }
    let more = match x.id {
        Some(_) => format!("id={}", which),
        None => format!("with={}&token={}&kind=symmetrical", name_of(&t[0].at), name_of(&t[1].at)),
    };
    out.fill("<a class=\"button\" href=\"{}\">Add more</a></div></form></details>", &[&format!("{}/swap/add?{}&from={}", v.base, more, from)]);
}

pub fn take(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let (a, m) = rpc::exchange_now(v.node).ok_or("The node has no state.")?;
    let which = q.get("which");
    let part = if q.get("only") == "fees" { Some(0) } else { q.number("part").filter(|p| *p <= 100) };
    let part = part.ok_or("How much of it?")?;
    let part_text = format!("{}", part);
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
        return Ok(Done::Sent(String::from("/swap/liquidity"), sent(&rpc::spend(v.node, &calls)?)));
    }
    let mut facts = Html::new();
    let sum = [0, 1].map(|i| get[i].wadd(x.fees[i]));
    let mut top = Html::new();
    // Above a position's prices it has only one of the tokens, and below them the other.
    for i in (0..2).filter(|i| !sum[*i].is_zero() || sum[1 - *i].is_zero()) {
        big(&mut top, "You receive", &t[i], sum[i], true);
    }
    if x.id.is_some() && part > 0 {
        fact(&mut facts, "Of that, fees", &format!("{} and {}", amount_of(x.fees[0], &t[0]), amount_of(x.fees[1], &t[1])));
    }
    if part > 0 {
        fact(&mut facts, "At least", &format!("{} and {}, or nothing happens", amount_of(least[0], &t[0]), amount_of(least[1], &t[1])));
    }
    let least = least.map(|v| v.to_dec());
    let fields = [("from", q.get("from")), ("which", which), ("part", &part_text), ("least0", &least[0]), ("least1", &least[1])];
    let title = if part == 0 { "Collect fees" } else { "Take out liquidity" };
    let (back, warning) = ("/swap/liquidity", Html::new());
    confirm(v, &calls, &Question { title, yes: title, back, to: "/swap/take", fields: &fields, top: &top, facts: &facts, warning: &warning })
}
