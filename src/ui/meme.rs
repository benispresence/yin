//! The battle of the memes: which one leads and until when, what each of them
//! is, and cards that propose one, commit YIN to one and take it back. Also the
//! card for the picture of any other token. The rules are the contract's
//! (contracts/meme/YinMeme.sol), and this page only shows them.

use super::control::{confirm, held, hidden, sender, Done, Held, Question};
use super::stakes::fact;
use super::swap::{
    amount_of, big, choose_account, enter, main_button, news, number, part_of, payer, percent, picture, pressed, side, visitor, Side, DOWN,
};
use super::{Fields, Page, View};
use crate::account::{Address, H256, MEME, NEW_IMAGES};
use crate::battle::{self, Battle, Contender};
use crate::block::Receipt;
use crate::exchange::{Asker, Token};
use crate::html::{ago, count, date, digits, parse_units, units, Html};
use crate::meme::{self, Act, FEE, LEAST, LONGEST, REWARD};
use crate::state::Account;
use crate::ticks::mul_div;
use crate::trade::{input, Call, YIN};
use crate::u256::U256;
use crate::{cid, hex, images, rpc};

/// How many memes a page lists.
const LISTED: usize = 50;
/// How far the place of a meme is counted.
const COUNTED: usize = 500;
const PEN: &str = "<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 5v14M5 12h14\"/></svg>";

fn yin() -> Token {
    Token { at: YIN, symbol: String::from("YIN"), decimals: 18, image: None }
}

fn people(n: u64) -> String {
    if n == 1 { String::from("1 person") } else { format!("{} people", count(n)) }
}

/// A length of time in its largest unit that fits.
fn lasts(seconds: u64) -> String {
    for (unit, one, many) in [(86_400, "day", "days"), (3_600, "hour", "hours"), (60, "minute", "minutes")] {
        if seconds >= unit && seconds % unit == 0 {
            let n = seconds / unit;
            return format!("{} {}", count(n), if n == 1 { one } else { many });
        }
    }
    format!("{} seconds", count(seconds))
}

/// How long it is until then. live.js counts down from there.
fn until(out: &mut Html, time: u64, late: &str) {
    let left = (time * 1000).saturating_sub(crate::chain::now_ms());
    let minutes = left.div_ceil(60_000);
    out.fill("<b role=\"timer\" data-left=\"{}\" data-late=\"{}\">", &[&format!("{}", left), late]);
    if left == 0 {
        out.text(late);
    } else {
        out.fill("{} d {} h {} min", &[&format!("{}", minutes / 1440), &format!("{}", minutes / 60 % 24), &format!("{}", minutes % 60)]);
    }
    out.raw("</b>");
}

fn image_of(a: &Asker, token: &Address) -> Option<H256> {
    battle::picture(&a.world, token)
}

fn face(a: &Asker, c: &Contender, class: &str) -> Html {
    picture(&image_of(a, &c.token), &c.token, class)
}

/// A part of the tokens that there are, in percent.
fn of_all(tokens: U256) -> String {
    let whole = U256::from_u64(2 * meme::HALF).wmul(crate::config::COIN);
    percent(mul_div(tokens, U256::from_u64(10_000), whole).map_or(0, |v| v.sat_u64()))
}

pub fn page(v: &View, path: &str, q: &Fields) -> Page {
    let a = rpc::asker(v.node)?;
    let memes = a.world.get(&MEME)?;
    let b = Battle::read(memes);
    let mut out = Html::new();
    out.raw("<section class=\"band trade memes\"><nav class=\"tabs\" aria-label=\"Memes\">");
    for (to, label, own) in [("", "Battle", false), ("launched", "Launched", false), ("yours", "Yours", true), ("new", "Create a meme", false)] {
        if v.owner || !own {
            let current = if path == to { "true" } else { "false" };
            let to = if to.is_empty() { String::new() } else { format!("/{}", to) };
            out.fill("<a href=\"{}/meme{}\" aria-current=\"{}\">{}</a>", &[&v.base, &to, current, label]);
        }
    }
    out.raw("</nav>");
    let title = match path {
        "" => {
            all(&mut out, v, &a, memes, &b, q);
            String::from("Meme")
        }
        "launched" => {
            launched(&mut out, v, &a, memes, &b);
            String::from("Launched memes")
        }
        "yours" if v.owner => {
            yours(&mut out, v, &a, memes, &b);
            String::from("Your memes")
        }
        "new" => {
            create(&mut out, v, &a, &b, q);
            String::from("Create a meme")
        }
        "picture" => {
            for_token(&mut out, v, &a, memes, q);
            String::from("Picture of a token")
        }
        id => one(&mut out, v, &a, memes, &b, id.parse().ok()?, q)?,
    };
    out.raw("</section>");
    Some((title, out))
}

// The battle

fn all(out: &mut Html, v: &View, a: &Asker, memes: &Account, b: &Battle, q: &Fields) {
    news(out, v, a, q);
    let list = battle::ranking(memes, LISTED);
    out.raw("<div class=\"champion\" data-live=\"champion\">");
    match list.first() {
        Some(c) => {
            let id = format!("{}", c.id);
            out.fill("<a class=\"portrait\" href=\"{}/meme/{}\" aria-hidden=\"true\" tabindex=\"-1\">", &[&v.base, &id]).add(&face(a, c, "coin"));
            out.fill("</a><div><p>Leads round {}</p><h1>", &[&count(b.rounds + 1)]);
            out.fill("<a href=\"{}/meme/{}\">{}</a> <small>{}</small></h1>", &[&v.base, &id, &c.name, &c.symbol]);
            out.fill("<p class=\"big\">{} YIN</p><p>from {}</p></div>", &[&number(c.total, 18), &people(c.backers)]);
        }
        None => {
            out.fill("<div class=\"nobody\"><p>Round {}</p><h1>No meme yet</h1></div>", &[&count(b.rounds + 1)]);
        }
    }
    out.raw("<div class=\"clock\"><p>").raw(if list.is_empty() { "Round ends in" } else { "Launch in" }).raw("</p>");
    if b.round_end == 0 {
        out.raw("<b>First block</b>");
    } else {
        until(out, b.round_end, "the next block");
        out.fill("<p>{}</p>", &[&date(b.round_end)]);
    }
    out.raw("</div></div>");
    window(out, v, b, true);

    let newest = q.get("show") == "newest";
    out.raw("<div class=\"title\"><h2>In the battle</h2>");
    if b.ranked > 1 {
        out.raw("<nav class=\"shares\" aria-label=\"Order\">");
        for (to, label, on) in [("", "Most YIN", !newest), ("?show=newest", "Newest", newest)] {
            out.fill("<a class=\"chip\" href=\"{}/meme{}\" aria-current=\"{}\">{}</a>", &[&v.base, to, if on { "true" } else { "false" }, label]);
        }
        out.raw("</nav>");
    }
    out.raw("</div><div data-live=\"ranking\">");
    if list.is_empty() {
        out.fill("<p class=\"empty\">None yet. <a href=\"{}/meme/new\">Create the first meme</a></p>", &[&v.base]);
    } else {
        let most = list[0].total;
        let shown = if newest { battle::newest(memes, LISTED) } else { list };
        out.raw("<ol class=\"fighters\">");
        for (i, c) in shown.iter().enumerate() {
            out.fill("<li><a href=\"{}/meme/{}\"><span class=\"place\">{}</span>", &[
                &v.base,
                &format!("{}", c.id),
                &if newest { String::new() } else { format!("{}", i + 1) },
            ]);
            out.add(&face(a, c, "coin")).fill("<span class=\"what\"><b>{}</b> <small>{}</small>", &[&c.name, &c.symbol]);
            let part = mul_div(c.total, U256::from_u64(1000), most).map_or(0, |p| p.sat_u64());
            out.fill("<progress max=\"1000\" value=\"{}\"></progress></span>", &[&format!("{}", part)]);
            out.fill("<span class=\"n\"><b>{} YIN</b><small>", &[&number(c.total, 18)]);
            match most.checked_sub(c.total).filter(|gap| !gap.is_zero()) {
                Some(gap) => out.fill("{} behind</small></span></a></li>", &[&number(gap, 18)]),
                None => out.fill("{}</small></span></a></li>", &[&people(c.backers)]),
            };
        }
        out.raw("</ol>");
        if b.ranked as usize > LISTED {
            out.fill("<p class=\"dim\">{} of {} memes</p>", &[&count(LISTED as u64), &count(b.ranked)]);
        }
    }
    out.raw("</div>");
    rules(out, v, b);
}

/// Says so while YIN can be taken back.
fn window(out: &mut Html, v: &View, b: &Battle, link: bool) {
    out.raw("<div data-live=\"window\">");
    if b.is_open(v.now) {
        out.raw("<div class=\"warn window\"><b>YIN can be taken back</b> for another ");
        until(out, b.open_until, "moment");
        out.info("From every meme that hasn't launched. What stays in counts for this round.");
        if link && v.owner {
            out.fill(" <a href=\"{}/meme/yours\">See yours</a>", &[&v.base]);
        }
        out.raw("</div>");
    }
    out.raw("</div>");
}

fn rules(out: &mut Html, v: &View, b: &Battle) {
    let (round, open) = (lasts(b.round_length), lasts(b.open_length));
    out.raw("<details class=\"fold\"><summary>How it works</summary><ol class=\"rules\">");
    out.raw("<li><b>Commit YIN to a meme,</b> or create one with at least 1 YIN. The YIN stays in until the round ends.</li>");
    out.fill("<li><b>Every {}, the meme with the most YIN launches.</b> The node does that by itself, with the next block.</li>", &[&round]);
    out.raw("<li><b>Everybody in it gets tokens,</b> in proportion to their YIN: half of the billion that there will ever be. ");
    out.raw("The other half and the YIN become liquidity on Swap, at the same price, and nobody can ever take it out.</li>");
    out.fill("<li><b>All others can take their YIN back</b> in the {} after a round. What stays counts for the next one.</li></ol>", &[&open]);
    out.fill("<p>A launch costs {} of the meme's YIN, which burns. Another {} goes to its creator. ", &[&percent(FEE), &percent(REWARD)]);
    out.raw("A meme that never launches costs nothing but network fees.</p>");
    out.raw("<p class=\"dim\">Most memes lose their value soon after a launch. Only commit what you can lose. ");
    out.fill("You can also <a href=\"{}/meme/picture\">add a picture to any other token</a>.</p></details>", &[&v.base]);
}

fn launched(out: &mut Html, v: &View, a: &Asker, memes: &Account, b: &Battle) {
    out.raw("<h1>Launched memes</h1><div data-live=\"launched\">");
    let list = battle::winners(memes, LISTED);
    if list.is_empty() {
        out.raw("<p class=\"empty\">None yet</p>");
    }
    out.raw("<ol class=\"fighters\">");
    for c in &list {
        let token = hex::encode0x(&c.token);
        out.fill("<li><a href=\"{}/meme/{}\">", &[&v.base, &format!("{}", c.id)]).add(&face(a, c, "coin"));
        out.fill("<span class=\"what\"><b>{}</b> <small>{}</small>", &[&c.name, &c.symbol]);
        out.fill("<small>Round {}, {}</small></span>", &[&count(c.round), &ago(c.launched, v.now)]);
        out.fill("<span class=\"n\"><b>{} YIN</b><small>{}</small></span></a>", &[&number(c.total, 18), &people(c.backers)]);
        out.fill("<a class=\"button plain small\" href=\"{}/swap?give=YIN&get={}\">Swap</a></li>", &[&v.base, &token]);
    }
    out.raw("</ol>");
    if b.launched as usize > LISTED {
        out.fill("<p class=\"dim\">The latest {} of {}</p>", &[&count(LISTED as u64), &count(b.launched)]);
    }
    out.raw("</div>");
}

/// What the node's accounts have committed.
fn yours(out: &mut Html, v: &View, a: &Asker, memes: &Account, b: &Battle) {
    out.raw("<h1>Your memes</h1>");
    window(out, v, b, false);
    out.raw("<div data-live=\"yours\">");
    let mut some = false;
    let ranking = battle::ranking(memes, COUNTED);
    for h in held(v) {
        let list = battle::commitments(memes, &h.account, LISTED);
        if list.is_empty() {
            continue;
        }
        some = true;
        out.raw("<h2>").add(&v.account(&h.account)).raw("</h2><ol class=\"fighters\">");
        for (c, amount) in &list {
            let id = format!("{}", c.id);
            out.fill("<li><a href=\"{}/meme/{}?from={}\">", &[&v.base, &id, &hex::encode0x(&h.account)]).add(&face(a, c, "coin"));
            out.fill("<span class=\"what\"><b>{}</b> <small>{}</small>", &[&c.name, &c.symbol]);
            let state = match ranking.iter().position(|r| r.id == c.id) {
                _ if c.has_launched() => format!("Launched: {} {} for you", number(c.tokens(*amount, U256::ZERO), 18), c.symbol),
                Some(0) => String::from("Leads the battle"),
                Some(i) => format!("In place {}", count(i as u64 + 1)),
                None => String::from("In the battle"),
            };
            out.fill("<small>{}</small></span><span class=\"n\"><b>{} YIN</b><small>yours</small></span></a>", &[&state, &number(*amount, 18)]);
            if c.has_launched() {
                out.fill("<a class=\"button plain small\" href=\"{}/swap?get=YIN&give={}\">Swap</a>", &[&v.base, &hex::encode0x(&c.token)]);
            } else if b.is_open(v.now) {
                let to = format!("{}/meme/{}?act=back&from={}", v.base, id, hex::encode0x(&h.account));
                out.fill("<a class=\"button plain small\" href=\"{}\">Take back</a>", &[&to]);
            }
            out.raw("</li>");
        }
        out.raw("</ol>");
    }
    if !some {
        out.fill("<p class=\"empty\">None yet. <a href=\"{}/meme\">See the battle</a></p>", &[&v.base]);
    }
    out.raw("</div>");
}

// One meme

/// What somebody wants to do with a meme.
struct Wish {
    act: Act,
    amount: U256,
}

fn wants_back(b: &Battle, c: &Contender, mine: U256, now: u64, q: &Fields) -> bool {
    q.get("act") == "back" && !c.has_launched() && b.is_open(now) && !mine.is_zero()
}

fn amount(q: &Fields, name: &str) -> Result<U256, &'static str> {
    if q.get(name).is_empty() {
        return Err("Enter an amount");
    }
    parse_units(q.get(name), 18).filter(|v| !v.is_zero()).ok_or("Enter a number such as 1.5")
}

fn wish(c: &Contender, back: bool, q: &Fields) -> Result<Wish, &'static str> {
    let amount = amount(q, "pay")?;
    Ok(Wish { act: if back { Act::TakeBack { id: c.id, amount } } else { Act::Commit { id: c.id, amount } }, amount })
}

/// The calls for it. Whoever replaces the first picture also puts the contract for
/// that on the chain.
fn calls_of(a: &Asker, act: Option<&Act>) -> Vec<Call> {
    let is_first = matches!(act, Some(Act::Replace { .. })) && !is_prepared(a);
    let first = if is_first { Some(Act::Prepare) } else { None };
    first.iter().chain(act).map(|a| a.call()).collect()
}

fn is_prepared(a: &Asker) -> bool {
    a.world.get(&NEW_IMAGES).is_some_and(|c| !c.code.is_empty())
}

/// Who acts: the owner chooses one of their accounts, and a visitor has theirs
/// in the wallet.
pub fn who_acts(out: &mut Html, v: &View, accounts: &[Held], who: &Option<Address>, q: &Fields) {
    if v.owner && !accounts.is_empty() {
        choose_account(out, accounts, q);
    } else if let Some(who) = who {
        out.add(&v.account(who));
    }
}

/// The end of a card: its button, for the owner or for a visitor's wallet.
pub fn finish(out: &mut Html, v: &View, accounts: &[Held], who: &Option<Address>, label: [&str; 2], on: bool, calls: Vec<Call>) {
    if !v.owner {
        hidden(out, "from", &who.map_or(String::new(), |w| hex::encode0x(&w)));
        hidden(out, "sent", "");
        let calls = if on && who.is_some() { calls } else { Vec::new() };
        visitor(out, v, label[1], "To do this here", who.is_some(), &calls);
    } else if accounts.is_empty() {
        out.fill("<a class=\"button main\" href=\"{}/accounts\">Make an account first</a>", &[&v.base]);
    } else {
        main_button(out, label[0], on);
    }
}

fn one(out: &mut Html, v: &View, a: &Asker, memes: &Account, b: &Battle, id: u64, q: &Fields) -> Option<String> {
    let c = battle::contender(memes, id)?;
    let accounts = if v.owner { held(v) } else { Vec::new() };
    let who = payer(v, &accounts, q);
    let mine = who.map_or(U256::ZERO, |w| battle::committed(memes, id, &w));
    news(out, v, a, q);
    out.raw("<div class=\"meme\"><div class=\"tells\"><div class=\"portrait\">").add(&face(a, &c, "coin"));
    out.fill("</div><h1>{} <small>{}</small></h1>", &[&c.name, &c.symbol]);
    if !c.about.is_empty() {
        out.fill("<p class=\"lead\">{}</p>", &[&c.about]);
    }
    if c.link.starts_with("https://") {
        out.fill("<p><a href=\"{}\" rel=\"nofollow noopener noreferrer\" target=\"_blank\">{}</a></p>", &[&c.link, &c.link]);
    }
    out.raw("</div><dl class=\"facts\" data-live=\"meme\">");
    fact(out, "Committed", &format!("{} YIN from {}", number(c.total, 18), people(c.backers)));
    if c.has_launched() {
        fact(out, "Launched", &format!("Round {}, on {}", count(c.round), date(c.launched)));
        if let Some((_, m)) = rpc::exchange_now(v.node) {
            if let Some(p) = m.pools.iter().find(|p| p.fee.is_none() && p.has_yin() && p.tokens[1] == c.token) {
                let now = a.balance(&crate::account::WYIN, &p.at);
                out.fill("<div><dt>Liquidity</dt><dd><a href=\"{}/swap/pool/{}\">", &[&v.base, &hex::encode0x(&p.at)]);
                out.fill("{} YIN and as much in {}</a>, locked for good</dd></div>", &[&number(now, 18), &c.symbol]);
            }
        }
    } else {
        let list = battle::ranking(memes, COUNTED);
        let place = match list.iter().position(|r| r.id == id) {
            Some(i) => format!("{} of {}", count(i as u64 + 1), count(b.ranked)),
            None if c.total.is_zero() => String::from("None: all of its YIN was taken back"),
            None => format!("After {}", count(COUNTED as u64)),
        };
        fact(out, "Place", &place);
        if let Some(gap) = list.first().and_then(|l| l.total.checked_sub(c.total)).filter(|g| !g.is_zero()) {
            fact(out, "Behind the leader", &format!("{} YIN", number(gap, 18)));
        }
        out.raw("<div><dt>The round ends in</dt><dd>");
        until(out, b.round_end, "the next block");
        out.raw("</dd></div>");
    }
    out.raw("<div><dt>Created</dt><dd>").text(&ago(c.created, v.now)).raw(" by ").add(&v.account(&c.creator)).raw("</dd></div>");
    let token = hex::encode0x(&c.token);
    out.raw("<div><dt>").raw(if c.has_launched() { "Token" } else { "Token, once it launches" });
    out.fill("</dt><dd><a href=\"{}/address/{}\"><code>{}</code></a></dd></div>", &[&v.base, &token, &token]);
    out.raw("<div><dt>Picture</dt><dd>");
    match image_of(a, &c.token) {
        Some(file) => {
            out.fill("<a href=\"/ipfs/{}\"><code>{}</code></a>", &[&cid::show(&file), &cid::path(&file)]);
            let is_creator = accounts.iter().any(|h| h.account == c.creator) || (!v.owner && who == Some(c.creator));
            whereabouts(out, v, &file, &token, is_creator && !c.has_launched());
        }
        None => {
            out.fill("None. Its creator can <a href=\"{}/meme/picture?token={}\">add one</a>.", &[&v.base, &token]);
        }
    }
    out.raw("</dd></div></dl>");

    if c.has_launched() {
        out.raw("<div class=\"desk\"><div class=\"desk-top\"><h2>Launched</h2>");
        out.raw("</div>");
        if !mine.is_zero() {
            let tokens = c.tokens(mine, U256::ZERO);
            out.raw("<dl class=\"facts\">");
            fact(out, "You got", &format!("{} {}", number(tokens, 18), c.symbol));
            fact(out, "For", &format!("{} YIN", number(mine, 18)));
            fact(out, "Part of all tokens", &of_all(tokens));
            out.raw("</dl>");
        }
        out.fill("<a class=\"button main\" href=\"{}/swap?give=YIN&get={}\">Swap for {}</a></div></div>", &[&v.base, &token, &c.symbol]);
        return Some(c.name);
    }
    let act = format!("{}/meme/{}", v.base, id);
    let back = wants_back(b, &c, mine, v.now, q);
    let mut f = q.only(&["from", "act", "pay"]);
    let has = if back { Some(mine) } else { who.map(|w| a.balance(&YIN, &w)) };
    if let (("pay", part), Some(has)) = (pressed(q), has) {
        let all = back && part == "100";
        let filled = if all { units(has, 18) } else { part_of(v, &yin(), has, part) };
        f.set("pay", &super::swap::plain(&filled));
    }
    let w = wish(&c, back, &f);
    let (label, on) = match &w {
        Err(why) => (*why, false),
        Ok(w) if has.is_some_and(|h| h < w.amount) => (if back { "That is more than you committed" } else { "Not enough YIN" }, false),
        Ok(_) => ("Review", true),
    };
    let doing = if !on { label } else if back { "Take YIN back" } else { "Commit YIN" };
    out.raw("<form class=\"desk\" data-preview data-live=\"card\" data-quick").raw(if v.owner { " method=\"post\"" } else { "" });
    out.fill(" action=\"{}\">", &[&act]);
    enter(out, on || !v.owner);
    out.fill("<div class=\"desk-top\"><h2>{}</h2>", &[if back { "Take back" } else { "Commit" }]);
    who_acts(out, v, &accounts, &who, &f);
    out.raw("</div>");
    if b.is_open(v.now) && !mine.is_zero() {
        out.raw("<div class=\"choices two-kinds\">");
        for (value, label, on) in [("commit", "Commit more", !back), ("back", "Take back", back)] {
            out.fill("<label><input type=\"radio\" name=\"act\" value=\"{}\"", &[value]).raw(if on { " checked>" } else { ">" });
            out.fill("<span>{}</span></label>", &[label]);
        }
        out.raw("</div>");
    }
    side(out, &act, &Side {
        label: if back { "You take back" } else { "You commit" },
        pick: None,
        amount: "pay",
        or: "",
        token: Some(&yin()),
        typed: f.get("pay"),
        worked: None,
        has,
        shares: true,
    });
    if !back {
        let more = w.as_ref().map_or(U256::ZERO, |w| w.amount);
        let tokens = c.tokens(mine, more);
        if !tokens.is_zero() {
            out.fill("<details class=\"rate\"><summary><span>If it launched now</span><span class=\"dim\">{} {}", &[&digits(tokens, 18, 3), &c.symbol]);
            out.raw(DOWN).raw("</span></summary><dl class=\"facts\">");
            fact(out, "Your YIN in it", &format!("{} YIN", number(mine.wadd(more), 18)));
            fact(out, "Your part of all tokens", &of_all(tokens));
            out.raw("</dl></details>");
        }
        let mut words = Html::new();
        words.fill("<p>If this meme launches, your YIN buys its tokens. If not, you can take it back in the {} after.</p>", &[&lasts(b.open_length)]);
        words.raw("<p>Your part of the tokens gets smaller with every YIN that others add.</p>");
        out.raw("<div class=\"warn\">Locked until the round ends.").info_with(&words).raw("</div>");
    }
    finish(out, v, &accounts, &who, [label, doing], on, calls_of(a, w.ok().map(|w| w.act).as_ref()));
    out.raw("</form></div>");
    Some(c.name)
}

/// Whether a meme's picture is here and others can get it, and what can be done
/// about it. Whoever has the file can add it if nobody gives it.
fn whereabouts(out: &mut Html, v: &View, file: &H256, token: &str, can_change: bool) {
    let (room, is_here, is_kept) = {
        let i = v.node.images.lock().unwrap();
        (i.rooms().0, i.has(file), i.is_listed(file))
    };
    if room > 0 {
        let is_out = {
            let i = v.node.ipfs.lock().unwrap();
            i.on && i.is_reached()
        };
        out.raw("<br><small>").raw(match (is_here, is_kept, is_out) {
            (_, true, true) => "This node keeps it and gives it to IPFS.",
            (_, true, false) => "This node keeps it. IPFS can't reach it here yet.",
            (true, false, _) => "Somebody else keeps it.",
            (false, false, _) => "Nobody has given it to this node so far.",
        });
        if !is_here && !is_kept {
            out.fill(" <a href=\"{}/meme/picture?token={}\">Add the file</a>", &[&v.base, token]);
        }
        out.raw("</small>");
    }
    if can_change {
        out.fill(" <small><a href=\"{}/meme/picture?token={}\">Change it</a></small>", &[&v.base, token]);
    }
}

fn sent(hash: &H256) -> Fields {
    let mut to = Fields(Vec::new());
    to.set("sent", &hex::encode0x(hash));
    to
}

fn commit_or_back(v: &View, id: u64, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let a = rpc::asker(v.node).ok_or("The node has no state.")?;
    let memes = a.world.get(&MEME).ok_or("The node has no state.")?;
    let b = Battle::read(memes);
    let c = battle::contender(memes, id).ok_or("There is no such meme.")?;
    let mine = battle::committed(memes, id, &from);
    let back = wants_back(&b, &c, mine, v.now, q);
    if q.get("act") == "back" && !back {
        return Err(String::from("YIN can only be taken back in the days after a round, and only from memes that haven't launched."));
    }
    let w = wish(&c, back, q).map_err(|e| format!("{}.", e))?;
    let calls = rpc::as_txs(&from, vec![w.act.call()]);
    let here = format!("/meme/{}", id);
    if q.get("sure") == "yes" {
        let mut to = sent(&rpc::spend(v.node, &calls)?);
        to.set("from", q.get("from"));
        return Ok(Done::Sent(here, to));
    }
    let (mut top, mut facts, warning) = (Html::new(), Html::new(), Html::new());
    big(&mut top, if back { "You take back" } else { "You commit" }, &yin(), w.amount, false);
    facts.raw("<div><dt>").raw(if back { "From" } else { "To" }).raw("</dt><dd><span class=\"pool\">").add(&face(&a, &c, "coin"));
    facts.fill("<b>{} ({})</b></span></dd></div>", &[&c.name, &c.symbol]);
    if !back {
        let tokens = c.tokens(mine, w.amount);
        fact(&mut facts, "If it launched now", &format!("you get {} {}", digits(tokens, 18, 3), c.symbol));
        fact(&mut facts, "Stays in until", &date(b.round_end));
        fact(&mut facts, "If it doesn't launch", &format!("take it back within {} after that", lasts(b.open_length)));
    }
    let form = q.only(&["from", "act", "pay"]);
    let fields: Vec<(&str, &str)> = form.0.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    confirm(v, &calls, &Question {
        title: if back { "Take YIN back" } else { "Commit YIN" },
        yes: if back { "Take it back" } else { "Commit" },
        back: &format!("{}?{}", here, form.query()),
        to: &here,
        fields: &fields,
        top: &top,
        facts: &facts,
        warning: &warning,
    })
}

// A new meme

const TEXTS: [&str; 4] = ["name", "symbol", "about", "link"];

fn texts(q: &Fields) -> [String; 4] {
    TEXTS.map(|t| String::from(q.get(t)))
}

/// The picture of a form: a file that was uploaded before.
fn chosen(v: &View, q: &Fields) -> Result<Option<H256>, String> {
    if !q.get("wrong-picture").is_empty() {
        return Err(format!("The picture doesn't work: {}.", q.get("wrong-picture")));
    }
    if q.get("image").is_empty() {
        return Ok(None);
    }
    let file = cid::read(q.get("image")).ok_or("The picture has no such path.")?;
    if !v.node.images.lock().unwrap().has(&file) {
        return Err(String::from("This node doesn't have the picture any more. Choose it again."));
    }
    Ok(Some(file))
}

/// The field for a picture. upload.js makes it small enough and shows it. Without
/// the script, the form brings the file along.
fn picture_field(out: &mut Html, v: &View, file: &Option<H256>) {
    if !images::can_take(v.node) {
        out.raw("<div class=\"warn\">Pictures need the picture storage of a node, and it is off here.");
        if v.owner {
            out.fill(" <a href=\"{}/network#pictures\">Turn it on</a>", &[&v.base]);
        } else {
            out.info("IPFS only has what somebody's computer keeps. So a picture goes to your own node, which gives it to everybody.");
        }
        out.raw("</div>");
        hidden(out, "image", "");
        return;
    }
    out.raw("<label class=\"upload\">");
    match file {
        Some(f) => out.add(&picture(&Some(*f), &[0; 20], "coin")).raw("<span><b>Change the picture</b>"),
        None => out.raw("<span class=\"coin none\">").raw(PEN).raw("</span><span><b>Add a picture</b>"),
    };
    out.raw("<small data-upload-says>PNG, JPEG, GIF or WebP</small></span><input type=\"file\" name=\"picture\" ");
    out.raw("accept=\"image/png,image/jpeg,image/gif,image/webp\" aria-label=\"Picture\"></label>");
    hidden(out, "image", &file.map_or(String::new(), |f| cid::show(&f)));
    out.raw("<script type=\"module\" src=\"/ui/upload.js\"></script>");
}

fn create(out: &mut Html, v: &View, a: &Asker, b: &Battle, q: &Fields) {
    let accounts = if v.owner { held(v) } else { Vec::new() };
    let who = payer(v, &accounts, q);
    let has = who.map(|w| a.balance(&YIN, &w));
    let act = format!("{}/meme/new", v.base);
    let mut f = q.only(&["from", "name", "symbol", "about", "link", "image", "pay", "sent"]);
    if let (("pay", part), Some(has)) = (pressed(q), has) {
        f.set("pay", &part_of(v, &yin(), has, part));
    }
    let q = &f;
    let (texts, file) = (texts(q), chosen(v, q));
    let first = amount(q, "pay");
    let (label, on) = match (&file, meme::check(&texts), &first) {
        (Err(_), ..) => ("Choose the picture again", false),
        _ if texts[0].is_empty() => ("Enter a name", false),
        _ if texts[1].is_empty() => ("Enter a symbol", false),
        (_, Err(_), _) => ("Something needs a change", false),
        (.., Err(why)) => (*why, false),
        (.., Ok(v)) if *v < LEAST => ("Commit at least 1 YIN", false),
        (.., Ok(v)) if has.is_some_and(|h| h < *v) => ("Not enough YIN", false),
        _ => ("Review", true),
    };
    news(out, v, a, q);
    out.raw("<form class=\"desk\" enctype=\"multipart/form-data\" data-preview data-live=\"card\" data-quick");
    out.raw(if v.owner { " method=\"post\"" } else { "" }).fill(" action=\"{}\">", &[&act]);
    enter(out, on || !v.owner);
    let mut words = Html::new();
    words.fill("<p>Creating costs nothing but the network fee. Only if your meme launches, {} of all its YIN burns, and you get {}.</p>", &[&percent(FEE), &percent(REWARD)]);
    words.fill("<p>Your first YIN stays in until {}, and can come back ", &[&if b.round_end == 0 { String::from("the round ends") } else { date(b.round_end) }]);
    words.fill("within {} after that.</p>", &[&lasts(b.open_length)]);
    out.raw("<div class=\"desk-top\"><h1>Create a meme</h1>").info_with(&words);
    who_acts(out, v, &accounts, &who, q);
    out.raw("</div><fieldset class=\"fields\">");
    picture_field(out, v, file.as_ref().unwrap_or(&None));
    out.raw("<div class=\"ends\">");
    for (i, (label, hint)) in [("Name", "Grumpy Cat"), ("Symbol", "GRUMP")].iter().enumerate() {
        out.fill("<label>{}<input name=\"{}\" value=\"{}\" ", &[label, TEXTS[i], &texts[i]]);
        out.fill("placeholder=\"{}\" maxlength=\"{}\" autocomplete=\"off\"></label>", &[hint, &format!("{}", LONGEST[i])]);
    }
    out.raw("</div>");
    out.fill("<label>Description (optional)<input name=\"about\" value=\"{}\" maxlength=\"280\" autocomplete=\"off\"></label>", &[&texts[2]]);
    out.fill("<label>Link (optional)<input name=\"link\" value=\"{}\" maxlength=\"120\" placeholder=\"https://…\" ", &[&texts[3]]);
    out.raw("inputmode=\"url\" autocomplete=\"off\" spellcheck=\"false\"></label></fieldset>");
    side(out, &act, &Side {
        label: "Your first YIN for it",
        pick: None,
        amount: "pay",
        or: "",
        token: Some(&yin()),
        typed: q.get("pay"),
        worked: None,
        has,
        shares: true,
    });
    match (&file, meme::check(&texts)) {
        (Err(why), _) => {
            out.fill("<p class=\"warn bad\">{}</p>", &[why]);
        }
        (_, Err(why)) if !texts[0].is_empty() && !texts[1].is_empty() => {
            out.fill("<p class=\"warn bad\">{}</p>", &[why]);
        }
        _ => {}
    }
    let proposal = first.ok().map(|amount| Act::Propose { texts, image: file.ok().flatten().unwrap_or([0; 32]), amount });
    finish(out, v, &accounts, &who, [label, if on { "Create the meme" } else { label }], on, calls_of(a, proposal.as_ref()));
    out.raw("</form>");
}

fn propose(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let a = rpc::asker(v.node).ok_or("The node has no state.")?;
    let b = Battle::read(a.world.get(&MEME).ok_or("The node has no state.")?);
    let texts = texts(q);
    meme::check(&texts)?;
    let file = chosen(v, q)?;
    let amount = amount(q, "pay").map_err(|e| format!("{}.", e))?;
    if amount < LEAST {
        return Err(String::from("A new meme needs at least 1 YIN."));
    }
    let act = Act::Propose { texts: texts.clone(), image: file.unwrap_or([0; 32]), amount };
    let calls = rpc::as_txs(&from, vec![act.call()]);
    if q.get("sure") == "yes" {
        return Ok(Done::Sent(String::from("/meme"), sent(&rpc::spend(v.node, &calls)?)));
    }
    let (mut top, mut facts, mut warning) = (Html::new(), Html::new(), Html::new());
    top.raw("<div class=\"side said-so\"><p>Your meme</p>").add(&picture(&file, &[0; 20], "coin portrait"));
    top.fill("<b class=\"amount\">{} <small>{}</small></b></div>", &[&texts[0], &texts[1]]);
    big(&mut top, "You commit", &yin(), amount, false);
    for (label, i) in [("Description", 2), ("Link", 3)] {
        if !texts[i].is_empty() {
            fact(&mut facts, label, &texts[i]);
        }
    }
    match &file {
        Some(f) => {
            facts.fill("<div><dt>Picture</dt><dd><code>{}</code></dd></div>", &[&cid::path(f)]);
        }
        None => fact(&mut facts, "Picture", "None. You can add one later"),
    }
    if b.round_end != 0 {
        fact(&mut facts, "YIN stays in until", &date(b.round_end));
    }
    warning.raw("<div class=\"warn\">Public, and nobody can change or delete it later.").info("You can only replace the picture, and only \
        until the meme launches. Others can keep the old one. Only use pictures that you may use.").raw("</div>");
    let mut form = q.only(&["from", "name", "symbol", "about", "link", "pay"]);
    if let Some(f) = &file {
        form.set("image", &cid::show(f));
    }
    let fields: Vec<(&str, &str)> = form.0.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    confirm(v, &calls, &Question {
        title: "Create this meme?",
        yes: "Create it",
        back: &format!("/meme/new?{}", form.query()),
        to: "/meme/new",
        fields: &fields,
        top: &top,
        facts: &facts,
        warning: &warning,
    })
}

// The picture of a token

/// Finds the way in which an account can set a token's picture.
fn way(v: &View, a: &Asker, memes: &Account, who: &Address, token: &Address, image: H256) -> Result<Act, String> {
    let id = v.node.images.lock().unwrap().meme_of(token);
    if battle::is_final(&a.world, token, id) {
        return Err(String::from("Its creator has chosen its picture, and that is final."));
    }
    if let Some(c) = id.and_then(|id| battle::contender(memes, id)) {
        if c.creator == *who {
            let has_one = battle::picture(&a.world, token).is_some();
            return Ok(if has_one { Act::Replace { id: c.id, image } } else { Act::SetImage { id: c.id, image } });
        }
        if !c.has_launched() {
            return Err(String::from("Until it launches, only its creator can choose the picture."));
        }
    }
    if a.world.get(token).is_none_or(|t| t.code.is_empty()) {
        return Err(String::from("There is no token at this address."));
    }
    // One of its transactions may have made the token.
    let nonce = a.world.get(who).map_or(0, |w| w.nonce);
    let made = (0..nonce).rev().take(20_000).find(|n| crate::evm::interpreter::create_address(who, *n) == *token);
    let owner = a.ask(&[0; 20], token, input("owner()", &[]), 100_000).filter(|o| o.len() == 32);
    if made.is_some() || owner.is_some_and(|o| U256::from_be(&o) == U256::from_address(who)) {
        return Ok(Act::AsCreator { token: *token, nonce: made.unwrap_or(0), image });
    }
    if battle::picture(&a.world, token).is_some() {
        return Err(String::from("It has a picture already, and only its creator can change it."));
    }
    Ok(Act::AsFirst { token: *token, image })
}

fn for_token(out: &mut Html, v: &View, a: &Asker, memes: &Account, q: &Fields) {
    let accounts = if v.owner { held(v) } else { Vec::new() };
    let who = payer(v, &accounts, q);
    let token = hex::address(q.get("token"));
    let known = token.and_then(|t| a.token(&t));
    let id = token.and_then(|t| v.node.images.lock().unwrap().meme_of(&t));
    let c = id.and_then(|id| battle::contender(memes, id));
    let file = chosen(v, q);
    // Whoever adds the file that the chain names already has nothing more to do.
    let is_it = token.is_some_and(|t| matches!(&file, Ok(Some(f)) if image_of(a, &t) == Some(*f)));
    let act = match (&file, token, who) {
        (Ok(Some(f)), Some(t), Some(w)) if !is_it => Some(way(v, a, memes, &w, &t, *f)),
        _ => None,
    };
    let (label, on) = match (&act, &file, token) {
        (_, _, None) => ("Enter the token's address", false),
        _ if is_it => ("Nothing more to do", false),
        (_, Err(_), _) => ("Choose the picture again", false),
        (_, Ok(None), _) => ("Choose a picture", false),
        (Some(Err(_)), ..) => ("This account can't set it", false),
        _ => ("Review", true),
    };
    let to = format!("{}/meme/picture", v.base);
    news(out, v, a, q);
    out.raw("<form class=\"desk\" enctype=\"multipart/form-data\" data-preview data-live=\"card\" data-quick");
    out.raw(if v.owner { " method=\"post\"" } else { "" }).fill(" action=\"{}\">", &[&to]);
    enter(out, on || !v.owner);
    out.raw("<div class=\"desk-top\"><h1>Token picture</h1>").info("<p>Yin's registry keeps the path of one picture for each token, and \
        wallets and exchanges can look it up there. The file itself is on IPFS.</p><p>A meme's creator can change it until the meme \
        launches. The creator of any other token sets it once. While there is none, anybody else can add one for 1 YIN.</p><p>If nobody \
        gives the file of a picture, whoever has it can add it here again, for free.</p>");
    who_acts(out, v, &accounts, &who, q);
    out.raw("</div><fieldset class=\"fields\"><label>The token's address");
    out.fill("<input name=\"token\" value=\"{}\" placeholder=\"0x…\" autocomplete=\"off\" spellcheck=\"false\"></label>", &[q.get("token")]);
    if let (Some(t), Some(symbol)) = (token, c.as_ref().map(|c| &c.symbol).or(known.as_ref().map(|k| &k.symbol))) {
        out.raw("<p class=\"pool\">").add(&picture(&image_of(a, &t), &t, "coin")).fill("<b>{}</b></p>", &[symbol]);
    }
    picture_field(out, v, file.as_ref().unwrap_or(&None));
    out.raw("</fieldset>");
    if is_it {
        out.raw("<p class=\"warn\">This is its picture. The node keeps the file now, and gives it to others.</p>");
    }
    if let Err(why) = &file {
        out.fill("<p class=\"warn bad\">{}</p>", &[why]);
    }
    match &act {
        Some(Err(why)) => {
            out.fill("<p class=\"warn bad\">{}</p>", &[why]);
        }
        Some(Ok(Act::AsFirst { .. })) => {
            out.raw("<div class=\"warn\">Costs 1 YIN, which burns.").info("This account didn't make the token. Its creator can still replace \
                the picture.").raw("</div>");
        }
        Some(Ok(_)) if c.as_ref().is_some_and(|c| !c.has_launched()) => {
            out.raw("<p class=\"warn\">You can change it until the meme launches.</p>");
        }
        Some(Ok(_)) => {
            out.raw("<p class=\"warn\">You can choose it once, and that is final.</p>");
        }
        None => {}
    }
    let act = act.and_then(|a| a.ok());
    finish(out, v, &accounts, &who, [label, if on { "Set the picture" } else { label }], on, calls_of(a, act.as_ref()));
    out.raw("</form>");
}

fn set_picture(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let a = rpc::asker(v.node).ok_or("The node has no state.")?;
    let memes = a.world.get(&MEME).ok_or("The node has no state.")?;
    let token = hex::address(q.get("token")).ok_or("A token's address has 0x and 40 hexadecimal digits.")?;
    let file = chosen(v, q)?.ok_or("Choose a picture.")?;
    if image_of(&a, &token) == Some(file) {
        return Err(String::from("This is its picture already, and this node has the file now."));
    }
    let act = way(v, &a, memes, &from, &token, file)?;
    let calls = rpc::as_txs(&from, calls_of(&a, Some(&act)));
    if q.get("sure") == "yes" {
        let mut to = sent(&rpc::spend(v.node, &calls)?);
        to.set("token", q.get("token"));
        return Ok(Done::Sent(String::from("/meme/picture"), to));
    }
    let (mut top, mut facts, mut warning) = (Html::new(), Html::new(), Html::new());
    top.raw("<div class=\"side said-so\"><p>The picture</p>").add(&picture(&Some(file), &token, "coin portrait"));
    let id = v.node.images.lock().unwrap().meme_of(&token);
    let meme = id.and_then(|id| battle::contender(memes, id));
    let is_open = meme.as_ref().is_some_and(|c| !c.has_launched());
    let name = meme.map(|c| c.symbol).or(a.token(&token).map(|t| t.symbol)).unwrap_or(String::from("Token"));
    top.fill("<b class=\"amount\">{}</b></div>", &[&name]);
    facts.fill("<div><dt>Token</dt><dd><code>{}</code></dd></div>", &[&hex::encode0x(&token)]);
    facts.fill("<div><dt>Picture</dt><dd><code>{}</code></dd></div>", &[&cid::path(&file)]);
    if calls.len() > 1 {
        fact(&mut facts, "Also", "Puts the contract for new pictures on the chain, once for everybody");
    }
    if is_open {
        warning.raw("<p class=\"warn\">You can change it until the meme launches. Others can keep the old one.</p>");
    } else if let Act::AsFirst { .. } = act {
        fact(&mut facts, "Price", "1 YIN, which burns");
        warning.raw("<p class=\"warn\">The token's creator can still replace it. You can't.</p>");
    } else {
        warning.raw("<p class=\"warn\">This is final: nobody can change it later.</p>");
    }
    let (image, form) = (cid::show(&file), q.only(&["from", "token"]));
    let fields = [("from", q.get("from")), ("token", q.get("token")), ("image", image.as_str())];
    confirm(v, &calls, &Question {
        title: "Set this picture?",
        yes: "Set it",
        back: &format!("/meme/picture?{}&image={}", form.query(), image),
        to: "/meme/picture",
        fields: &fields,
        top: &top,
        facts: &facts,
        warning: &warning,
    })
}

pub fn act(v: &View, path: &str, q: &Fields) -> Done {
    let done = match path {
        "new" => propose(v, q),
        "picture" => set_picture(v, q),
        id => match id.parse() {
            Ok(id) => commit_or_back(v, id, q),
            Err(_) => Err(String::from("There is no such meme.")),
        },
    };
    done.unwrap_or_else(|why| Done::Again(format!("/meme/{}", path), why))
}

// For other pages

fn named(memes: &Account, id: u64) -> String {
    battle::contender(memes, id).map_or(format!("meme {}", id), |c| format!("{} ({})", c.name, c.symbol))
}

/// What a transaction does with memes and pictures, for the explorer.
pub fn words(v: &View, act: &Act) -> Option<String> {
    let world = v.node.chain.lock().unwrap().head_world().clone();
    let memes = world.get(&MEME)?;
    let much = |x: &U256| amount_of(*x, &yin());
    Some(match act {
        Act::Propose { texts, amount, .. } => format!("Creates {} ({}) with {}", texts[0], texts[1], much(amount)),
        Act::Commit { id, amount } => format!("Commits {} to {}", much(amount), named(memes, *id)),
        Act::TakeBack { id, amount } => format!("Takes {} back from {}", much(amount), named(memes, *id)),
        Act::SetImage { id, image } => format!("Gives {} the picture {}", named(memes, *id), cid::path(image)),
        Act::AsCreator { image, .. } | Act::AsFirst { image, .. } => format!("Gives a token the picture {}", cid::path(image)),
        Act::Replace { id, image } => format!("Gives {} the new picture {}", named(memes, *id), cid::path(image)),
        Act::Prepare => String::from("Puts the contract for new pictures of memes on the chain"),
    })
}

/// What a transaction did, and the page to go on with.
pub fn told(v: &View, act: &Act, r: &Receipt) -> (String, String) {
    let world = v.node.chain.lock().unwrap().head_world().clone();
    let name = |id: u64| world.get(&MEME).map_or(String::new(), |m| named(m, id));
    match act {
        Act::Propose { texts, .. } => {
            // The number of the new meme is in the event about it.
            let id = r.logs.iter().find(|l| l.address == MEME && l.topics.len() == 3).map_or(0, |l| U256::from_be(&l.topics[1]).sat_u64());
            (format!("Done. {} is in the battle.", texts[0]), format!("/meme/{}", id))
        }
        Act::Commit { id, amount } => (format!("Done. You committed {} to {}.", amount_of(*amount, &yin()), name(*id)), format!("/meme/{}", id)),
        Act::TakeBack { id, amount } => (format!("Done. You have {} back from {}.", amount_of(*amount, &yin()), name(*id)), format!("/meme/{}", id)),
        Act::SetImage { id, .. } => (format!("Done. {} has its picture.", name(*id)), format!("/meme/{}", id)),
        Act::Replace { id, .. } => (format!("Done. {} has its new picture.", name(*id)), format!("/meme/{}", id)),
        Act::Prepare => (String::from("Done. Creators can replace the pictures of their memes now."), String::from("/meme")),
        Act::AsCreator { token, .. } | Act::AsFirst { token, .. } => {
            (String::from("Done. The token has its picture."), format!("/address/{}", hex::encode0x(token)))
        }
    }
}

/// Who leads, for the overview: a few large words and small ones.
pub fn card(v: &View) -> (String, String) {
    let world = v.node.chain.lock().unwrap().head_world().clone();
    let first = world.get(&MEME).and_then(|m| battle::ranking(m, 1).into_iter().next());
    match first {
        Some(c) => (c.name, format!("Leads with {} YIN", number(c.total, 18))),
        None => (String::from("No meme yet"), String::from("The first one leads")),
    }
}

/// The picture of a token and its path, for the token's own page.
pub fn picture_of(v: &View, token: &Address) -> Html {
    let world = v.node.chain.lock().unwrap().head_world().clone();
    let mut out = Html::new();
    match battle::picture(&world, token) {
        Some(file) => {
            out.raw("<span class=\"pool\">").add(&picture(&Some(file), token, "coin"));
            out.fill("<a href=\"/ipfs/{}\"><code>{}</code></a></span>", &[&cid::show(&file), &cid::path(&file)]);
        }
        None => {
            out.fill("None. <a href=\"{}/meme/picture?token={}\">Add one</a>", &[&v.base, &hex::encode0x(token)]);
        }
    }
    out
}
