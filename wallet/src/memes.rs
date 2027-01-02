//! The battle of the memes in the wallet: which one leads, what the owner has
//! committed, and committing YIN and taking it back. Also the pictures of tokens,
//! which the wallet only shows if they are the files that the chain names.

use crate::account::{Address, H256};
use crate::app::{App, Draft, Quote};
use crate::cid;
use crate::hex;
use crate::html::{about, coin, count, date, digits, units, Html};
use crate::json::Json;
use crate::meme::{Act, HALF};
use crate::screens::{fact, title, top};
use crate::trade::YIN;
use crate::u256::U256;

pub struct Meme {
    pub id: u64,
    pub name: String,
    pub symbol: String,
    pub about: String,
    pub image: Option<H256>,
    pub total: U256,
    pub backers: u64,
    pub token: Address,
    pub launched: bool,
    /// The owner's YIN in it.
    pub mine: U256,
}

/// The state of the battle, and its memes from the one with the most YIN.
pub struct Battle {
    pub round: u64,
    pub end: u64,
    /// Until when YIN can be taken back.
    pub open: u64,
    pub list: Vec<Meme>,
}

pub fn read_meme(v: &Json) -> Option<Meme> {
    let n = |name: &str| v.get(name).and_then(|x| x.u256());
    // Nobody could read more, whatever the node says.
    let t = |name: &str| v.get(name).and_then(|x| x.str()).map_or(String::new(), |s| s.chars().take(300).collect());
    let small = |name: &str| n(name).filter(|x| x.bits() <= 128);
    Some(Meme {
        id: n("id")?.to_u64()?,
        name: t("name"),
        symbol: t("symbol"),
        about: t("about"),
        image: v.get("image").and_then(|x| x.str()).and_then(cid::read),
        total: small("total")?,
        backers: n("backers")?.to_u64()?,
        token: hex::address(v.get("token")?.str()?)?,
        launched: v.get("launched").is_some_and(|l| !l.is_null()),
        mine: small("committed").unwrap_or(U256::ZERO),
    })
}

pub fn read_battle(v: &Json) -> Option<Battle> {
    let n = |name: &str| v.get(name).and_then(|x| x.u64());
    let list = v.get("memes")?.array()?.iter().take(100).filter_map(read_meme).collect();
    Some(Battle { round: n("round")?, end: n("roundEnd")?, open: n("openUntil")?, list })
}

impl Meme {
    /// The tokens for the owner if this launched now with so much more from them.
    fn tokens(&self, more: U256) -> U256 {
        let total = self.total.wadd(more);
        let half = U256::from_u64(HALF);
        if total.is_zero() || more.bits() > 128 { U256::ZERO } else { self.mine.wadd(more).wmul(half).wmul(U256::from_u64(1_000_000)).div(total) }
    }
}

fn tokens_text(millionths: U256) -> String {
    digits(millionths, 6, 3)
}

/// A token's picture, once the wallet has it and has checked it.
pub fn picture(app: &App, image: Option<&H256>, token: &Address, class: &str) -> Html {
    let mut out = Html::new();
    match image.filter(|f| app.has_picture(f)) {
        Some(f) => out.fill("<img class=\"{}\" data-cid=\"{}\" alt=\"\">", &[class, &cid::show(f)]),
        None => out.add(&coin(token, class)),
    };
    out
}

fn left(seconds: u64) -> String {
    let (d, h, min) = (seconds / 86_400, seconds / 3_600 % 24, seconds / 60 % 60);
    match (d, h, min) {
        (0, 0, 0) => String::from("less than a minute"),
        (0, 0, _) => format!("{} min", min),
        (0, ..) => format!("{} h {} min", h, min),
        _ => format!("{} d {} h", d, h),
    }
}

fn when(b: &Battle, now: u64) -> String {
    if b.end == 0 { String::from("with the first block") } else if b.end <= now { String::from("with the next block") } else { format!("in {}", left(b.end - now)) }
}

fn rows(app: &App, out: &mut Html, list: &[Meme], own: bool) {
    out.raw("<ul class=\"items\">");
    for m in list {
        out.fill("<li><button class=\"me\" data-do=\"meme\" data-value=\"{}\">", &[&format!("{}", m.id)]);
        out.add(&picture(app, m.image.as_ref(), &m.token, "coin")).fill("<span class=\"grow\"><b>{}</b><small>", &[&m.name]);
        out.fill("{}{}</small></span>", &[&m.symbol, if m.launched { ", launched" } else { "" }]);
        out.fill("<span class=\"n\">{} YIN</span></button></li>", &[&about(if own { m.mine } else { m.total }, 18, 4)]);
    }
    out.raw("</ul>");
}

pub fn list(app: &App, out: &mut Html) {
    match app.store.account() {
        Some(a) => top(app, out, a),
        None => return,
    }
    let b = match &app.seen.battle {
        Some(b) => b,
        None => {
            out.raw("<p class=\"dim\">Asking the node…</p>");
            return;
        }
    };
    if b.open > app.now {
        out.fill("<p class=\"warn\">YIN can be taken back for another {}</p>", &[&left(b.open - app.now)]);
    }
    if !app.seen.mine.is_empty() {
        out.raw("<h2>Yours</h2>");
        rows(app, out, &app.seen.mine, true);
    }
    out.fill("<div class=\"titled\"><h2>Round {}</h2>", &[&count(b.round)]).info("The meme with the most YIN launches. All others can be \
        taken back in the days after.");
    out.fill("</div><p class=\"dim\">Launches {}</p>", &[&when(b, app.now)]);
    if b.list.is_empty() {
        out.raw("<p class=\"dim\">No memes yet</p>");
    }
    rows(app, out, &b.list, false);
}

pub fn one(app: &App, id: u64, out: &mut Html) {
    title(out, "memes", "Meme");
    let (m, b) = match (app.meme(id), &app.seen.battle) {
        (Some(m), Some(b)) => (m, b),
        _ => {
            out.raw("<p class=\"dim\">Asking the node…</p>");
            return;
        }
    };
    out.raw("<div class=\"fighter\">").add(&picture(app, m.image.as_ref(), &m.token, "coin portrait"));
    out.fill("<div><h2>{}</h2><p>{}</p></div></div>", &[&m.name, &m.symbol]);
    if !m.about.is_empty() {
        out.fill("<p>{}</p>", &[&m.about]);
    }
    out.raw("<dl class=\"facts\">");
    let people = if m.backers == 1 { String::from("1 person") } else { format!("{} people", count(m.backers)) };
    fact(out, "In it", &format!("{} YIN from {}", about(m.total, 18, 4), people));
    if !m.mine.is_zero() {
        fact(out, "Yours", &format!("{} YIN", units(m.mine, 18)));
    }
    if m.launched {
        if !m.mine.is_zero() {
            fact(out, "You got", &format!("{} {}", tokens_text(m.tokens(U256::ZERO)), m.symbol));
        }
        out.fill("<div><dt>Token</dt><dd><code>{}</code></dd></div></dl>", &[&hex::encode0x(&m.token)]);
        if app.store.tokens_here().iter().any(|t| t.address == m.token) {
            out.raw("<button data-do=\"go\" data-value=\"swap\">Swap</button>");
        } else {
            out.raw("<button data-do=\"keep\">Show it in my tokens</button>");
        }
        return;
    }
    if !m.mine.is_zero() {
        fact(out, "If now", &format!("{} {} for you if it launched", tokens_text(m.tokens(U256::ZERO)), m.symbol));
    }
    fact(out, "Round", &format!("ends {}", when(b, app.now)));
    out.raw("</dl><form class=\"desk\" data-do=\"commit\"><div class=\"side\"><label for=\"amount\">You commit</label><span class=\"token\">");
    out.add(&coin(&YIN, "coin")).raw("<b>YIN</b></span><input id=\"amount\" name=\"amount\" class=\"amount\" inputmode=\"decimal\" ");
    out.raw("autocomplete=\"off\" placeholder=\"0\">");
    if let Some(v) = app.seen.balance {
        out.fill("<p class=\"has\">Balance {}</p>", &[&digits(v, 18, 6)]);
    }
    out.raw("</div><button class=\"main\">Review</button></form>");
    if !m.mine.is_zero() && b.open > app.now {
        out.fill("<button class=\"plain\" data-do=\"back\">Take back {} YIN</button>", &[&units(m.mine, 18)]);
    } else {
        out.raw("<div class=\"titled\"><span class=\"dim\">Locked until the round ends</span>").info("Your YIN stays in until the round ends. \
            Unless this meme launches, you can take it back in the days after.").raw("</div>");
    }
}

/// The file that `act` makes a token's picture, if any.
pub fn file_of(act: &Act) -> Option<H256> {
    match act {
        Act::Propose { image, .. }
        | Act::SetImage { image, .. }
        | Act::AsCreator { image, .. }
        | Act::AsFirst { image, .. }
        | Act::Replace { image, .. } => {
            if *image == [0; 32] { None } else { Some(*image) }
        }
        _ => None,
    }
}

/// What a call to the memes or to the pictures does, as facts and a warning.
pub fn explain(app: &App, d: &Draft, act: &Act, q: &Quote, out: &mut Html) -> Html {
    let mut warning = Html::new();
    let name = |id: u64| match &q.meme {
        Some((m, _)) if m.id == id => format!("{} ({}), number {}", m.name, m.symbol, count(id)),
        _ => format!("number {}, which the node doesn\u{2019}t know", count(id)),
    };
    let file = |out: &mut Html, f: &H256| {
        out.raw("<div><dt>Picture</dt><dd>");
        if app.has_picture(f) {
            out.add(&picture(app, Some(f), &[0; 20], "coin portrait"));
        }
        out.fill("<code>{}</code></dd></div>", &[&cid::path(f)]);
    };
    match act {
        Act::Propose { texts, image, .. } => {
            fact(out, "Creates", &format!("the meme {} ({})", texts[0], texts[1]));
            for (label, i) in [("About", 2), ("Link", 3)] {
                if !texts[i].is_empty() {
                    fact(out, label, &texts[i]);
                }
            }
            if *image != [0; 32] {
                file(out, image);
            }
            warning.raw("<div class=\"warn\">Nobody can change this later.").info("You can only replace the picture, until the meme \
                launches. The YIN stays in until the round ends. If the meme \
                doesn\u{2019}t launch then, you can take it back in the days after.").raw("</div>");
        }
        Act::Commit { id, .. } => {
            fact(out, "Meme", &name(*id));
            if let Some((m, end)) = &q.meme {
                fact(out, "If now", &format!("{} {} for you if it launched", tokens_text(m.tokens(d.value)), m.symbol));
                if *end != 0 {
                    fact(out, "Stays in", &format!("until {}", date(*end)));
                }
            }
            warning.raw("<div class=\"warn\">Buys tokens that may lose their value.").info("This happens if the meme launches. If not, you can \
                take the YIN back in the days after the round.").raw("</div>");
        }
        Act::TakeBack { id, .. } => fact(out, "Meme", &name(*id)),
        Act::SetImage { id, image } | Act::Replace { id, image } => {
            fact(out, "Meme", &name(*id));
            file(out, image);
        }
        Act::AsCreator { token, image, .. } | Act::AsFirst { token, image } => {
            out.fill("<div><dt>Token</dt><dd><code>{}</code></dd></div>", &[&hex::encode0x(token)]);
            file(out, image);
        }
        Act::Prepare => fact(out, "Adds", "the contract for new pictures of memes, once for everybody"),
    }
    match act {
        Act::SetImage { .. } | Act::Replace { .. } => {
            warning.raw("<p class=\"warn\">You can change the picture until the meme launches.</p>");
        }
        Act::AsCreator { .. } => {
            warning.raw("<p class=\"warn\">Nobody can change the picture later.</p>");
        }
        Act::AsFirst { .. } => {
            warning.raw("<p class=\"warn\">The 1 YIN burns. The token\u{2019}s creator can still replace the picture.</p>");
        }
        _ => {}
    }
    warning
}
