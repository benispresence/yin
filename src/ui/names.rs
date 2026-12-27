//! Names such as alice.yin: a card that finds out whether one is free and
//! registers it, and the names of the node's accounts. Everything else that can be
//! done with a name is on its page as an NFT (see nfts.rs).

use super::control::{confirm, held, sender, Done, Question};
use super::meme::{finish, who_acts};
use super::nfts::{self, coins, Thing};
use super::stakes::fact;
use super::swap::{enter, news, payer};
use super::{Fields, Page, View};
use crate::account::NAMES;
use crate::goods::{self, Act, LONGEST, YEARS};
use crate::html::{count, date, Html};
use crate::names::{self, Name};
use crate::trade::YIN;
use crate::u256::U256;
use crate::{hex, rpc};

const LISTED: u64 = 100;

pub fn length(years: u64) -> String {
    if years == 1 { String::from("1 year") } else { format!("{} years", count(years)) }
}

/// How many years a form asks for.
pub fn years(q: &Fields) -> u64 {
    q.number("years").unwrap_or(1).clamp(1, YEARS)
}

pub fn years_field(out: &mut Html, q: &Fields) {
    let chosen = years(q);
    out.raw("<fieldset class=\"fields\"><legend>For</legend><div class=\"choices\">");
    for y in [1, 2, 5, 10] {
        out.fill("<label><input type=\"radio\" name=\"years\" value=\"{}\"", &[&format!("{}", y)]);
        out.raw(if y == chosen { " checked>" } else { ">" }).fill("<span>{}</span></label>", &[&length(y)]);
    }
    out.raw("</div></fieldset>");
}

/// What a label leads to.
enum State {
    /// Nothing was typed, or something that is no name.
    Wrong(&'static str),
    Free(String),
    Taken(Name),
}

fn state(v: &View, text: &str) -> State {
    if text.is_empty() {
        return State::Wrong("Enter a name");
    }
    match goods::label(text) {
        Err(why) => State::Wrong(why),
        Ok(l) => match names::find(&v.world, &l) {
            Some(n) if v.now < names::free_from(&v.world, &n) => State::Taken(n),
            _ => State::Free(l),
        },
    }
}

pub fn page(v: &View, q: &Fields) -> Page {
    let a = rpc::asker(v.node)?;
    let accounts = if v.owner { held(v) } else { Vec::new() };
    let who = payer(v, &accounts, q);
    let has = who.map(|h| a.balance(&YIN, &h));
    let mut out = Html::new();
    out.raw("<section class=\"band trade\">");
    news(&mut out, v, &a, q);
    let s = state(v, q.get("q"));
    let act = match &s {
        State::Free(l) => Some(Act::Register { label: l.clone(), years: years(q) }),
        _ => None,
    };
    let price = act.as_ref().map_or(U256::ZERO, |a| a.call().value);
    let (label, on) = match &s {
        State::Wrong(why) => (*why, false),
        State::Taken(_) => ("It is taken", false),
        State::Free(_) if has.is_some_and(|h| h < price) => ("Not enough YIN", false),
        State::Free(_) => ("Review", true),
    };
    out.raw("<form class=\"desk\" data-preview data-live=\"card\" data-quick").raw(if v.owner { " method=\"post\"" } else { "" });
    out.fill(" action=\"{}/names\">", &[&v.base]);
    enter(&mut out, on || !v.owner);
    out.raw("<div class=\"desk-top\"><h1>Names</h1>").info("<p>A name stands for an address: people can send to alice.yin instead of 0x…, and see it \
        wherever your address is.</p><p>You pay by the year, and all of it burns. 5 letters or more cost 1 YIN a year, 4 letters 25 and 3 letters \
        100. A name is an NFT, so you can sell it or give it away.</p>");
    who_acts(&mut out, v, &accounts, &who, q);
    out.raw("</div><div class=\"side name\"><label for=\"q\">Name</label>");
    out.fill("<input id=\"q\" name=\"q\" class=\"amount\" value=\"{}\" placeholder=\"alice\" ", &[q.get("q").trim_end_matches(".yin")]);
    out.fill("maxlength=\"{}\" autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\"><span class=\"token\"><b>.yin</b></span></div>", &[&format!("{}", LONGEST + 4)]);
    match &s {
        State::Free(l) => {
            years_field(&mut out, q);
            out.raw("<dl class=\"facts\">");
            fact(&mut out, "State", if names::find(&v.world, l).is_some() { "Free again" } else { "Free" });
            fact(&mut out, "Price", &format!("{}, which burns", coins(price)));
            out.raw("</dl>");
        }
        State::Taken(n) => {
            out.raw("<dl class=\"facts\"><div><dt>Owner</dt><dd>").add(&v.account(&n.owner)).raw("</dd></div>");
            if n.is_valid(v.now) {
                out.raw("<div><dt>Stands for</dt><dd>").add(&v.account(&n.target)).raw("</dd></div>");
                fact(&mut out, "Until", &nfts::day(n.until));
            } else {
                fact(&mut out, "Its time is over. Free from", &date(names::free_from(&v.world, n)));
            }
            if let Some(l) = crate::nft::listing(&v.world, &NAMES, n.id, v.now) {
                fact(&mut out, "For sale at", &coins(l.price));
            }
            let from = q.only(&["from"]).query();
            out.fill("</dl><a class=\"button plain\" href=\"{}{}?{}\">See it</a>", &[&v.base, &nfts::place(&NAMES, n.id), &from]);
        }
        State::Wrong(_) => {}
    }
    let calls = act.map(|a| a.call()).into_iter().collect();
    finish(&mut out, v, &accounts, &who, [label, if on { "Register the name" } else { label }], on, calls);
    out.raw("</form>");
    if v.owner {
        yours(&mut out, v);
    }
    out.raw("</section>");
    Some((String::from("Names"), out))
}

fn yours(out: &mut Html, v: &View) {
    out.raw("<div data-live=\"names\">");
    let mut rows = Html::new();
    for h in held(v) {
        let own = names::of(&v.world, &h.account, v.now);
        for n in names::owned(&v.world, &h.account, LISTED) {
            let place = nfts::place(&NAMES, n.id);
            rows.fill("<tr><td><a href=\"{}{}\"><b>{}</b></a>", &[&v.base, &place, &n.show()]);
            if own.as_ref() == Some(&n.label) {
                rows.raw("<small>You go by it</small>");
            }
            rows.raw("</td><td>").add(&v.account(&n.target)).raw("</td><td class=\"n\">");
            let free = names::free_from(&v.world, &n);
            if n.is_valid(v.now) {
                rows.text(&nfts::day(n.until));
            } else if v.now < free {
                rows.fill("<b class=\"bad\">Over. Yours to renew until {}</b>", &[&date(free)]);
            } else {
                rows.raw("Over");
            }
            rows.fill("</td><td class=\"n\"><a class=\"button plain small\" href=\"{}{}?act=renew\">Renew</a></td></tr>", &[&v.base, &place]);
        }
    }
    if !rows.is_empty() {
        out.raw("<h2>Your names</h2><div class=\"scroll\"><table><thead><tr><th>Name</th><th>Stands for</th><th class=\"n\">Until</th><th></th></tr></thead><tbody>");
        out.add(&rows).raw("</tbody></table></div>");
    }
    out.raw("</div>");
}

pub fn register(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let label = match state(v, q.get("q")) {
        State::Free(l) => l,
        State::Taken(n) => return Err(format!("{} is taken.", n.show())),
        State::Wrong(why) => return Err(format!("{}.", why)),
    };
    let years = years(q);
    let act = Act::Register { label: label.clone(), years };
    let call = act.call();
    let price = call.value;
    let calls = rpc::as_txs(&from, vec![call]);
    if q.get("sure") == "yes" {
        let mut to = q.only(&["from"]);
        to.set("sent", &hex::encode0x(&rpc::spend(v.node, &calls)?));
        return Ok(Done::Sent(String::from("/names"), to));
    }
    let (mut top, mut facts) = (Html::new(), Html::new());
    let shown = Thing { nft: NAMES, id: 0, owner: None, listing: None, kind: nfts::Kind::Name(Name { id: 0, label, owner: from, target: from, since: 0, until: 0 }) };
    top.raw("<div class=\"said-what\">").add(&shown.art("small")).fill("<b>{}</b></div>", &[&shown.title()]);
    fact(&mut facts, "For", &length(years));
    fact(&mut facts, "Price", &format!("{}, which burns", coins(price)));
    fact(&mut facts, "Yours until", &nfts::day(v.now + years * names::year(&v.world)));
    facts.raw("<div><dt>It will stand for</dt><dd>").add(&v.account(&from)).raw("</dd></div>");
    let form = q.only(&["from", "q", "years"]);
    let fields: Vec<(&str, &str)> = form.0.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    confirm(v, &calls, &Question {
        title: "Register this name?",
        yes: "Register it",
        back: &format!("/names?{}", form.query()),
        to: "/names",
        fields: &fields,
        top: &top,
        facts: &facts,
        warning: &Html::new(),
    })
}
