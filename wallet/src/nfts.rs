//! Names and NFTs in the wallet: what the owner has, what is for sale, and what
//! can be done with each. It also says what calls to these contracts do.

use crate::account::{Address, H256, NAMES, TIME};
use crate::app::{App, Draft, Quote};
use crate::cid;
use crate::goods::{Act, SALE_FEE};
use crate::hex;
use crate::html::{count, date, digits, short, units, Html};
use crate::json::Json;
use crate::screens::{fact, title, top};
use crate::u256::U256;

/// For how long an offer from the wallet stands, in seconds.
pub const STANDS: u64 = 7 * 86_400;

pub struct Offer {
    pub number: u64,
    pub from: Address,
    pub amount: U256,
    pub until: u64,
}

/// An NFT as the node describes it.
pub struct Thing {
    pub at: Address,
    pub id: u64,
    pub title: String,
    pub owner: Option<Address>,
    /// What its owner wants for it, or its creator if nobody has it yet.
    pub price: Option<U256>,
    pub can_move: bool,
    /// What a name stands for, and until when it is paid.
    pub target: Option<Address>,
    pub until: u64,
    /// The YIN in a stake, and its days.
    pub staked: Option<(U256, u64)>,
    /// The creator's part of a sale, in hundredths of a percent.
    pub royalty: u64,
    pub offers: Vec<Offer>,
    pub elements: Vec<(String, String)>,
    pub rarity: Option<(u64, u64)>,
}

/// What a name leads to, as the owner has looked it up.
pub struct Named {
    pub name: String,
    pub is_free: bool,
    pub per_year: U256,
    pub address: Option<Address>,
}

fn words(v: &Json, name: &str) -> String {
    v.get(name).and_then(|x| x.str()).map_or(String::new(), |s| s.chars().take(100).collect())
}

fn who(v: &Json, name: &str) -> Option<Address> {
    v.get(name).and_then(|x| x.str()).and_then(hex::address)
}

fn coins(v: &Json, name: &str) -> Option<U256> {
    v.get(name).and_then(|x| x.u256()).filter(|x| x.bits() <= 128)
}

fn small(v: &Json, name: &str) -> Option<u64> {
    v.get(name).and_then(|x| x.u64())
}

pub fn read(v: &Json) -> Option<Thing> {
    let owner = who(v, "owner");
    let offer = |o: &Json| Some(Offer { number: small(o, "offer")?, from: who(o, "from")?, amount: coins(o, "amount")?, until: small(o, "until")? });
    let list = |name: &str| v.get(name).and_then(|l| l.array()).unwrap_or(&[]).iter().take(40);
    Some(Thing {
        at: who(v, "contract")?,
        id: small(v, "id")?,
        title: words(v, "title"),
        owner,
        price: coins(v, "price").or(if owner.is_none() { coins(v, "firstPrice") } else { None }),
        can_move: v.get("canMove") == Some(&Json::Bool(true)),
        target: who(v, "address"),
        until: small(v, "until").unwrap_or(0),
        staked: coins(v, "staked").zip(small(v, "days")),
        royalty: small(v, "royaltyBps").unwrap_or(0).min(10_000),
        offers: list("offers").filter_map(offer).collect(),
        elements: list("elements").map(|e| (words(e, "element"), words(e, "value"))).collect(),
        rarity: small(v, "rarity").zip(small(v, "of")),
    })
}

pub fn read_list(v: &Json) -> Vec<Thing> {
    v.array().unwrap_or(&[]).iter().take(100).filter_map(read).collect()
}

/// The next new picture of each collection that sells some.
pub fn read_new(v: &Json) -> Vec<Thing> {
    let new = |c: &Json| {
        let id = small(c, "next").filter(|_| c.get("isOpen") == Some(&Json::Bool(true)))?;
        Some(Thing {
            at: who(c, "address")?,
            id,
            title: format!("{} #{}", words(c, "name"), id),
            owner: None,
            price: Some(coins(c, "price")?),
            can_move: false,
            target: None,
            until: 0,
            staked: None,
            royalty: 0,
            offers: Vec::new(),
            elements: Vec::new(),
            rarity: None,
        })
    };
    v.array().unwrap_or(&[]).iter().take(100).filter_map(new).collect()
}

pub fn read_named(v: &Json) -> Option<Named> {
    let is_free = v.get("isFree") == Some(&Json::Bool(true));
    Some(Named { name: words(v, "name"), is_free, per_year: coins(v, "pricePerYear")?, address: who(v, "address") })
}

/// The name of an account and its profile picture.
pub fn read_profile(v: &Json) -> (Option<String>, Option<(Address, u64)>) {
    let name = Some(words(v, "name")).filter(|n| !n.is_empty());
    (name, v.get("picture").and_then(|p| Some((who(p, "contract")?, small(p, "id")?))))
}

impl Thing {
    pub fn is_picture(&self) -> bool {
        self.at != NAMES && self.at != TIME
    }

    fn cost(&self) -> String {
        self.price.map_or(String::new(), yin)
    }
}

pub fn yin(v: U256) -> String {
    if v.is_zero() { String::from("Free") } else { format!("{} YIN", digits(v, 18, 6)) }
}

/// How things are named in buttons.
fn key(at: &Address, id: u64) -> String {
    format!("{}/{}", hex::encode0x(at), id)
}

pub fn read_key(s: &str) -> Option<(Address, u64)> {
    let (at, id) = s.split_once('/')?;
    Some((hex::address(at)?, id.parse().ok()?))
}

/// A picture that the wallet has, or a plate with words.
fn art(app: &App, t: &Thing, class: &str) -> Html {
    let mut out = Html::new();
    if t.is_picture() {
        match app.art_of(&t.at, t.id) {
            Some(f) => out.fill("<span class=\"art {}\"><img data-cid=\"{}\" alt=\"\"></span>", &[class, &cid::show(&f)]),
            None => out.fill("<span class=\"art {}\"></span>", &[class]),
        };
    } else {
        let (big, less) = match &t.staked {
            Some((v, _)) => (digits(*v, 18, 4), "YIN staked"),
            None => (String::from(t.title.trim_end_matches(".yin")), ".yin"),
        };
        let size = if big.chars().count() < 9 { "" } else if big.chars().count() < 16 { "long" } else { "longest" };
        out.fill("<span class=\"art plate {} {}\"><b>{}</b><small>{}</small></span>", &[class, size, &big, less]);
    }
    out
}

fn wall(app: &App, out: &mut Html, list: &[&Thing]) {
    out.raw("<div class=\"wall\">");
    for t in list {
        out.fill("<button class=\"tile\" data-do=\"thing\" data-value=\"{}\">", &[&key(&t.at, t.id)]).add(&art(app, t, ""));
        out.fill("<b>{}</b><small>{}</small></button>", &[&t.title, &t.cost()]);
    }
    out.raw("</div>");
}

pub fn list(app: &App, out: &mut Html) {
    let me = match app.store.account() {
        Some(a) => a,
        None => return,
    };
    top(app, out, me);
    let g = match &app.seen.goods {
        Some(g) => g,
        None => {
            out.raw("<p class=\"dim\">Asking the node…</p>");
            return;
        }
    };
    out.raw("<div class=\"titled row\"><h2>Yours</h2><button class=\"plain small\" data-do=\"go\" data-value=\"name\">Get a name</button></div>");
    // Stakes have a list of their own.
    let own: Vec<&Thing> = g.mine.iter().filter(|t| t.staked.is_none() || t.price.is_some()).collect();
    if own.is_empty() {
        out.raw("<p class=\"dim\">None yet</p>");
    }
    wall(app, out, &own);
    let sale: Vec<&Thing> = g.sale.iter().filter(|t| t.owner != Some(me.address)).collect();
    if !g.new.is_empty() {
        out.raw("<div class=\"titled\"><h2>New pictures</h2>").info("The next one of each collection. More are on the pages of a node.").raw("</div>");
        wall(app, out, &g.new.iter().collect::<Vec<&Thing>>());
    }
    if !sale.is_empty() {
        out.raw("<h2>For sale</h2>");
        wall(app, out, &sale);
    }
}

fn amount(out: &mut Html, action: &'static str, label: &'static str, button: &str) {
    out.fill("<form class=\"desk\" data-do=\"{}\"><div class=\"side\"><label for=\"amount\">{}</label>", &[action, label]);
    out.raw("<span class=\"token\">").add(&crate::html::coin(&crate::trade::YIN, "coin")).raw("<b>YIN</b></span>");
    out.raw("<input id=\"amount\" name=\"amount\" class=\"amount\" inputmode=\"decimal\" autocomplete=\"off\" placeholder=\"0\"></div>");
    out.fill("<button class=\"main\">{}</button></form>", &[button]);
}

fn button(out: &mut Html, action: &str, label: &str) {
    out.fill("<button class=\"plain\" data-do=\"{}\">{}</button>", &[action, label]);
}

pub fn one(app: &App, at: &Address, id: u64, out: &mut Html) {
    title(out, "nfts", "NFT");
    let t = match app.thing(at, id) {
        Some(t) => t,
        None => {
            out.raw("<p class=\"dim\">Asking the node…</p>");
            return;
        }
    };
    let me = app.store.account().map(|a| a.address);
    let mine = me.is_some() && t.owner == me;
    out.add(&art(app, t, "whole")).fill("<h2>{}</h2><dl class=\"facts\">", &[&t.title]);
    match (&t.owner, mine) {
        (_, true) => fact(out, "Owner", "You"),
        (Some(o), _) => fact(out, "Owner", &short(o)),
        (None, _) => fact(out, "Owner", "Nobody yet"),
    }
    if t.price.is_some() {
        fact(out, "Price", &t.cost());
    }
    if let Some((rank, all)) = t.rarity {
        fact(out, "Rarity", &format!("{} of {}", count(rank), count(all)));
    }
    if let Some(a) = &t.target {
        fact(out, "Stands for", &if Some(*a) == me { String::from("You") } else { short(a) });
        fact(out, "Paid until", &date(t.until));
    }
    if let Some((_, days)) = &t.staked {
        fact(out, "Length", &format!("{} days", count(*days)));
    }
    for (element, value) in &t.elements {
        out.fill("<div><dt>{}</dt><dd>{}</dd></div>", &[element, value]);
    }
    out.raw("</dl>");
    if !mine {
        if t.price.is_some() {
            out.fill("<button class=\"main\" data-do=\"buy\">Buy for {}</button>", &[&t.cost()]);
        }
        if t.owner.is_some() && t.can_move {
            for o in t.offers.iter().filter(|o| Some(o.from) == me) {
                out.fill("<button class=\"plain\" data-do=\"unoffer\" data-value=\"{}\">Take back your {}</button>", &[&format!("{}", o.number), &yin(o.amount)]);
            }
            amount(out, "offer", "You offer", "Make an offer");
            out.raw("<div class=\"titled\"><span class=\"dim\">Stands for 7 days</span>").info("The YIN waits with the offer. You can take it \
                back at any time, unless the owner has accepted.").raw("</div>");
        }
        return;
    }
    for o in t.offers.iter().take(5) {
        out.fill("<button data-do=\"accept\" data-value=\"{}\">Accept {} from {}</button>", &[&format!("{}", o.number), &yin(o.amount), &short(&o.from)]);
    }
    if !t.can_move {
        out.raw("<p class=\"dim\">It can\u{2019}t change hands while the stake validates.</p>");
        return;
    }
    amount(out, "offer-for-sale", "Price", if t.price.is_some() { "Change the price" } else { "Sell" });
    if t.price.is_some() {
        button(out, "unlist", "End the sale");
    }
    if t.is_picture() {
        if app.seen.profile.1 == Some((t.at, t.id)) {
            button(out, "hide-picture", "Stop showing it");
        } else {
            button(out, "show-picture", "Use as profile picture");
        }
    }
    if t.at == NAMES {
        button(out, "renew", "Renew for a year");
        if t.target == me && app.seen.profile.0.as_ref() != Some(&t.title) {
            button(out, "go-by", "Go by this name");
        }
    }
    let held = app.fields.iter().find(|f| f.0 == "to").map_or("", |f| f.1.as_str());
    out.raw("<form data-do=\"give-thing\"><label for=\"to\">Give it to</label><textarea id=\"to\" name=\"to\" rows=\"2\" ");
    out.raw("placeholder=\"0x… or alice.yin\" autocomplete=\"off\" autocapitalize=\"none\" spellcheck=\"false\" required>").text(held);
    out.raw("</textarea><button class=\"plain\">Give it away</button></form>");
}

/// Finding and registering a name.
pub fn name(app: &App, out: &mut Html) {
    title(out, "nfts", "Get a name");
    let held = app.fields.iter().find(|f| f.0 == "name").map_or("", |f| f.1.as_str());
    out.raw("<form data-do=\"look-up\">").label("name", "Name", "People can send to it instead of your address. You pay by the year, and all \
        of it burns.");
    out.fill("<input id=\"name\" name=\"name\" value=\"{}\" placeholder=\"alice.yin\" autocomplete=\"off\" ", &[held]);
    out.raw("autocapitalize=\"none\" spellcheck=\"false\" required><button class=\"plain\">Look it up</button></form>");
    let n = match &app.named {
        Some(n) => n,
        None => return,
    };
    out.fill("<div class=\"card\"><b>{}</b>", &[&n.name]);
    if !n.is_free {
        out.raw("<span>Taken</span>");
        if let Some(a) = &n.address {
            out.fill("<code>{}</code>", &[&hex::encode0x(a)]);
        }
        out.raw("</div>");
        return;
    }
    out.fill("<span>Free, for {} a year</span></div><div class=\"pair\">", &[&yin(n.per_year)]);
    for (years, label) in [("1", "1 year"), ("2", "2 years"), ("5", "5 years")] {
        out.fill("<button data-do=\"register\" data-value=\"{}\">{}</button>", &[years, label]);
    }
    out.raw("</div>");
}

/// What the sum on top of the review says.
pub fn sum(act: &Act, q: Option<&Quote>) -> String {
    match act {
        Act::Accept { .. } => q.and_then(|q| q.offer.as_ref()).map_or(String::from("An offer"), |o| format!("+{}", yin(o.1))),
        Act::List { .. } => String::from("For sale"),
        Act::Unlist { .. } | Act::SetSale { .. } => String::from("Sale"),
        Act::First { .. } => String::from("Free"),
        Act::TakeBack { .. } => q.and_then(|q| q.offer.as_ref()).map_or(String::from("Your offer"), |o| format!("+{}", yin(o.1))),
        Act::SetTarget { .. } | Act::Choose { .. } => String::from("Name"),
        Act::Allow { .. } => String::from("Permission"),
        Act::ShowNone => String::from("Profile picture"),
        _ => String::from("NFT"),
    }
}

fn years(n: u64) -> String {
    if n == 1 { String::from("1 year") } else { format!("{} years", count(n)) }
}

/// The file of the picture on IPFS that comes first in a new collection.
pub fn folder(f: &H256) -> String {
    format!("ipfs://{}", cid::show_folder(f))
}

/// What a call to these contracts does, as facts and a warning. The numbers come
/// from the call itself, and only titles from the node.
pub fn explain(d: &Draft, act: &Act, q: &Quote, out: &mut Html) -> Html {
    let mut warning = Html::new();
    let known = |at: &Address, id: u64| match &q.thing {
        Some(t) if (t.at, t.id) == (*at, id) => t.title.clone(),
        _ => format!("number {}, which the node doesn\u{2019}t know", count(id)),
    };
    let royalty = q.thing.as_ref().map_or(0, |t| t.royalty);
    let part = |v: U256, bps: u64| v.wmul(U256::from_u64(bps)).div(U256::from_u64(10_000));
    let left = |v: U256| v.wsub(part(v, SALE_FEE)).wsub(part(v, royalty));
    let code = |out: &mut Html, label: &'static str, words: &str| {
        out.fill("<div><dt>{}</dt><dd><code>{}</code></dd></div>", &[label, words]);
    };
    match act {
        Act::Register { label, years: n } => {
            fact(out, "Registers", &format!("{}.yin", label));
            fact(out, "For", &years(*n));
            fact(out, "Burns", &yin(d.value));
        }
        Act::Renew { id, years: n, .. } => {
            fact(out, "Renews", &known(&NAMES, *id));
            fact(out, "For", &years(*n));
            fact(out, "Burns", &yin(d.value));
        }
        Act::SetTarget { id, target } => {
            fact(out, "Name", &known(&NAMES, *id));
            code(out, "Will stand for", &hex::encode0x(target));
            warning.raw("<p class=\"warn\">Whoever sends to the name then sends there.</p>");
        }
        Act::Choose { id: 0 } => fact(out, "Shows", "no name any more"),
        Act::Choose { id } => fact(out, "You go by", &known(&NAMES, *id)),
        Act::Create(p) => {
            fact(out, "Creates", &format!("{} ({}), {} pictures", p.texts[0], p.texts[1], count(p.supply)));
            if !p.texts[2].is_empty() {
                fact(out, "About", &p.texts[2]);
            }
            let sale = if p.keep { String::from("all are yours at first") } else if p.open { format!("{} each", yin(p.price)) } else { String::from("not for sale yet") };
            fact(out, "Sale", &sale);
            fact(out, "Your part", &format!("{}% of later sales", units(U256::from_u64(p.royalty), 2)));
            fact(out, "Burns", &yin(d.value));
            code(out, "Folder", &folder(&p.folder));
            warning.raw("<p class=\"warn\">Nobody can change the texts and pictures later.</p>");
        }
        Act::First { nft, id, .. } | Act::Buy { nft, id, .. } => {
            fact(out, "Buys", &known(nft, *id));
            code(out, "Contract", &hex::encode0x(nft));
            // The contract takes any price, so the call may pay more than is asked.
            if let Some(asked) = q.thing.as_ref().and_then(|t| t.price).filter(|p| *p != d.value) {
                warning.fill("<p class=\"warn bad\">Its price is {}.</p>", &[&yin(asked)]);
            }
        }
        Act::GiveFirst { nft, to, ids } => {
            fact(out, "Gives", &format!("{} new pictures", count(ids.len() as u64)));
            code(out, "Collection", &hex::encode0x(nft));
            code(out, "To", &hex::encode0x(to));
        }
        Act::SetSale { nft, price, open } => {
            fact(out, "New pictures", &if *open { format!("{} each", yin(*price)) } else { String::from("not for sale") });
            code(out, "Collection", &hex::encode0x(nft));
        }
        Act::Allow { nft, id } => {
            fact(out, "Allows", "Yin\u{2019}s market to move it");
            fact(out, "NFT", &known(nft, *id));
        }
        Act::List { nft, id, price } => {
            fact(out, "Sells", &known(nft, *id));
            fact(out, "Price", &yin(*price));
            fact(out, "You get", &format!("{}, after the 1% that burns{}", yin(left(*price)), if royalty > 0 { " and the creator\u{2019}s part" } else { "" }));
            if q.thing.as_ref().and_then(|t| t.staked).is_some_and(|s| *price < s.0) {
                warning.raw("<p class=\"warn bad\">That is less than the YIN in the stake.</p>");
            } else if *nft == TIME {
                warning.raw("<p class=\"warn\">The buyer gets all of it: the YIN in it and what it earns.</p>");
            }
        }
        Act::Unlist { nft, id } => fact(out, "Not for sale", &known(nft, *id)),
        Act::Offer { nft, id, until, .. } => {
            fact(out, "Offers for", &known(nft, *id));
            code(out, "Contract", &hex::encode0x(nft));
            fact(out, "Until", &date(*until));
            warning.raw("<div class=\"warn\">The YIN waits with the offer.").info("You can take it back at any time, unless the owner has \
                accepted.").raw("</div>");
        }
        Act::Accept { offer } | Act::TakeBack { offer } => {
            let sells = matches!(act, Act::Accept { .. });
            fact(out, "Offer", &format!("number {}", count(*offer)));
            match &q.offer {
                Some((title, v)) => {
                    fact(out, if sells { "Sells" } else { "For" }, title);
                    fact(out, "Offered", &yin(*v));
                }
                None => {
                    warning.raw("<p class=\"warn bad\">The node doesn\u{2019}t know this offer.</p>");
                }
            }
            if sells {
                fact(out, "Of that", &format!("1% burns{}", if royalty > 0 { ", and the creator gets their part" } else { "" }));
            }
        }
        Act::Give { nft, id, .. } => {
            fact(out, "Gives", &known(nft, *id));
            code(out, "Contract", &hex::encode0x(nft));
        }
        Act::Show { nft, id } => {
            fact(out, "Shows", &format!("{} as your profile picture", known(nft, *id)));
            fact(out, "Burns", &yin(d.value));
        }
        Act::ShowNone => fact(out, "Shows", "no profile picture any more"),
    }
    warning
}
