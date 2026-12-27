//! Collections of pictures, and the market where they, names and stakes are sold.
//! One card does everything that an account can do with an NFT. The rules are the
//! contracts' (contracts/nft), and the pages only show them.

use super::control::{confirm, held, hidden, sender, Done, Question};
use super::meme::{finish, who_acts};
use super::stakes::fact;
use super::swap::{enter, news, number, payer, percent, pressed, side, Side};
use super::{names as name_pages, Fields, Page, View};
use crate::account::{Address, H256, NAMES};
use crate::block::Receipt;
use crate::exchange::Token;
use crate::folder::Traits;
use crate::goods::{self, Act, Plan, COLLECTION_PRICE, KEPT, PROFILE_PRICE, ROYALTY, SALE_FEE};
use crate::html::{ago, count, date, parse_units, units, Html};
use crate::images::Found;
use crate::names::{self, Name};
use crate::nft::{self, Collection, Listing, Offer};
use crate::state::World;
use crate::timestake::{self, TimeStake, TIME};
use crate::trade::YIN;
use crate::u256::U256;
use crate::{cid, hex, rpc};
use std::sync::Arc;

/// How many NFTs a page shows, and how many collections it compares.
const LISTED: usize = 48;
const COMPARED: u64 = 1000;
/// For how many days an offer can stand.
const TERMS: [u64; 4] = [1, 3, 7, 30];

pub fn yin() -> Token {
    Token { at: YIN, symbol: String::from("YIN"), decimals: 18, image: None }
}

pub fn coins(v: U256) -> String {
    format!("{} YIN", number(v, 18))
}

fn part(v: U256, bps: u64) -> U256 {
    v.wmul(U256::from_u64(bps)).div(U256::from_u64(10_000))
}

/// What an NFT is.
pub enum Kind {
    Picture(Collection),
    Name(Name),
    Stake(TimeStake),
}

/// An NFT that the market takes, with what is known about it.
pub struct Thing {
    pub nft: Address,
    pub id: u64,
    pub kind: Kind,
    pub owner: Option<Address>,
    pub listing: Option<Listing>,
}

impl Thing {
    pub fn read(w: &World, nft: &Address, id: u64, now: u64) -> Option<Thing> {
        let kind = if *nft == NAMES {
            Kind::Name(names::name(w, id)?)
        } else if *nft == TIME {
            Kind::Stake(timestake::stake(w.get(&TIME)?, id)?)
        } else {
            Kind::Picture(nft::collection(w, nft).filter(|c| (1..=c.supply).contains(&id))?)
        };
        Some(Thing { nft: *nft, id, kind, owner: nft::owner_of(w, nft, id, now), listing: nft::listing(w, nft, id, now) })
    }

    pub fn title(&self) -> String {
        match &self.kind {
            Kind::Picture(c) => format!("{} #{}", c.name, self.id),
            Kind::Name(n) => n.show(),
            Kind::Stake(_) => format!("Stake {}", count(self.id)),
        }
    }

    pub fn path(&self) -> String {
        place(&self.nft, self.id)
    }

    pub fn art(&self, class: &str) -> Html {
        let mut out = Html::new();
        match &self.kind {
            Kind::Picture(c) => return art(&c.at, self.id, class),
            Kind::Name(n) => {
                let size = if n.label.len() < 9 { "" } else if n.label.len() < 16 { "long" } else { "longest" };
                out.fill("<span class=\"art plate {} {}\"><b>{}</b><small>.yin</small></span>", &[class, size, &n.label]);
            }
            Kind::Stake(s) => {
                out.fill("<span class=\"art plate stake {}\"><b>{}</b><small>YIN, {}</small></span>", &[
                    class,
                    &number(s.amount, 18),
                    &super::stakes::length(s.days),
                ]);
            }
        }
        out
    }
}

pub fn place(nft: &Address, id: u64) -> String {
    format!("/nfts/{}/{}", hex::encode0x(nft), id)
}

/// A picture of a collection. It may still come: live.js asks for it again.
pub fn art(at: &Address, id: u64, class: &str) -> Html {
    let mut out = Html::new();
    let id = format!("{}", id);
    out.fill("<span class=\"art {}\"><img data-art loading=\"lazy\" src=\"/picture/{}/{}\" alt=\"\"></span>", &[class, &hex::encode0x(at), &id]);
    out
}

/// A tile that leads to an NFT.
fn tile(out: &mut Html, v: &View, x: &Thing, below: &str) {
    out.fill("<a class=\"tile\" href=\"{}{}\">", &[&v.base, &x.path()]).add(&x.art(""));
    out.fill("<b>{}</b><small>{}</small></a>", &[&x.title(), below]);
}

fn price_of(x: &Thing) -> Option<U256> {
    match (&x.listing, &x.kind, x.owner) {
        (Some(l), ..) => Some(l.price),
        (None, Kind::Picture(c), None) if c.open => Some(c.price),
        _ => None,
    }
}

// The frame of all pages

pub fn page(v: &View, path: &str, q: &Fields) -> Page {
    let w = v.world.clone();
    let mut out = Html::new();
    out.raw("<section class=\"band trade nfts\"><nav class=\"tabs\" aria-label=\"NFTs\">");
    for (to, label, own) in [
        ("", "Collections", false),
        ("names", "Names", false),
        ("stakes", "Stakes", false),
        ("yours", "Yours", true),
        ("new", "Create", false),
    ] {
        if v.owner || !own {
            let current = if path == to { "true" } else { "false" };
            let to = if to.is_empty() { String::new() } else { format!("/{}", to) };
            out.fill("<a href=\"{}/nfts{}\" aria-current=\"{}\">{}</a>", &[&v.base, &to, current, label]);
        }
    }
    out.raw("</nav>");
    let title = match path {
        "" => {
            collections(&mut out, v, &w);
            String::from("NFTs")
        }
        "names" => {
            market(&mut out, v, &w, &NAMES);
            String::from("Names for sale")
        }
        "stakes" => {
            market(&mut out, v, &w, &TIME);
            String::from("Stakes for sale")
        }
        "yours" if v.owner => {
            yours(&mut out, v, &w);
            String::from("Your NFTs")
        }
        "new" => {
            create(&mut out, v, &w, q);
            String::from("Create NFTs")
        }
        _ => {
            let (at, rest) = path.split_once('/').unwrap_or((path, ""));
            let at = hex::address(at)?;
            match rest {
                "" => collection(&mut out, v, &w, &nft::collection(&w, &at)?, q),
                "manage" => manage(&mut out, v, &w, &nft::collection(&w, &at)?, q),
                id => one(&mut out, v, &w, &Thing::read(&w, &at, id.parse().ok()?, v.now)?, q),
            }
        }
    };
    out.raw("</section>");
    Some((title, out))
}

// Many

fn collections(out: &mut Html, v: &View, w: &World) {
    let count_all = nft::count(w);
    let mut list: Vec<(Collection, (u64, U256))> = Vec::new();
    for at in (0..count_all).rev().take(COMPARED as usize).filter_map(|i| nft::nth(w, i)) {
        list.extend(nft::collection(w, &at).map(|c| (nft::totals(w, &at), c)).map(|(t, c)| (c, t)));
    }
    // Where the most was paid comes first, and then the latest.
    list.sort_by(|a, b| b.1.1.cmp(&a.1.1));
    out.raw("<div class=\"title\"><h1>Collections</h1>");
    out.fill("<a class=\"button\" href=\"{}/nfts/new\">Create NFTs</a></div><div data-live=\"collections\">", &[&v.base]);
    if list.is_empty() {
        out.raw("<p class=\"empty\">None yet</p>");
    }
    let listings = nft::listings(w, None, v.now);
    out.raw("<div class=\"wall\">");
    for (c, (_, volume)) in list.iter().take(LISTED) {
        out.fill("<a class=\"tile\" href=\"{}/nfts/{}\">", &[&v.base, &hex::encode0x(&c.at)]).add(&art(&c.at, 1, ""));
        out.fill("<b>{}</b>", &[&c.name]);
        let first = if c.open && c.sold < c.supply { Some(c.price) } else { None };
        let floor = nft::floor(&listings, &c.at).into_iter().chain(first).min();
        out.fill("<small>{}</small>", &[&match floor {
            Some(p) if p.is_zero() => String::from("Free"),
            Some(p) => format!("From {}", coins(p)),
            None => format!("{} pictures", count(c.supply)),
        }]);
        if !volume.is_zero() {
            out.fill("<small>{} traded</small>", &[&coins(*volume)]);
        }
        out.raw("</a>");
    }
    out.raw("</div>");
    if list.len() > LISTED {
        out.fill("<p class=\"dim\">{} of {}</p>", &[&count(LISTED as u64), &count(count_all)]);
    }
    out.raw("</div>");
}

/// Names or stakes that are for sale.
fn market(out: &mut Html, v: &View, w: &World, nft: &Address) {
    let (title, words, to, label): (_, &'static str, _, _) = if *nft == NAMES {
        ("Names for sale", "A name such as alice.yin stands for an address. Whoever buys it has it until its time is over, and can renew it.", "/names", "Find a free name")
    } else {
        ("Stakes for sale", "Whoever buys a stake gets all of it: the YIN in it, what it has earned and what it will earn. Its length stays the same. \
            Ending it early can cost part of it.", "/stakes", "All stakes")
    };
    out.raw("<div class=\"title\">").titled("h1", title, words);
    out.fill("<a class=\"button plain\" href=\"{}{}\">{}</a></div><div data-live=\"market\">", &[&v.base, to, label]);
    let list = nft::listings(w, Some(nft), v.now);
    if list.is_empty() {
        out.raw("<p class=\"empty\">None at the moment</p>");
    }
    out.raw("<div class=\"wall\">");
    for l in list.iter().take(4 * LISTED) {
        if let Some(x) = Thing::read(w, nft, l.id, v.now) {
            tile(out, v, &x, &coins(l.price));
        }
    }
    out.raw("</div>");
    let (sales, volume) = nft::totals(w, nft);
    if sales > 0 {
        out.fill("<p class=\"dim\">{} sold so far, for {}</p>", &[&count(sales), &coins(volume)]);
    }
    out.raw("</div>");
}

/// Everything that an account has and the market takes.
pub fn all_of(w: &World, who: &Address, now: u64, most: u64) -> Vec<Thing> {
    let mut out = Vec::new();
    for (c, ids) in nft::owned(w, who, most) {
        out.extend(ids.iter().filter_map(|id| Thing::read(w, &c.at, *id, now)));
    }
    let names = names::owned(w, who, most).into_iter().filter(|n| n.is_valid(now)).map(|n| (NAMES, n.id));
    let stakes = w.get(&TIME).map_or(Vec::new(), |a| timestake::stakes_of(a, who, most));
    let stakes = stakes.into_iter().filter(|s| nft::is_free(w, &TIME, s.id)).map(|s| (TIME, s.id));
    out.extend(names.chain(stakes).filter_map(|(nft, id)| Thing::read(w, &nft, id, now)));
    out
}

/// What an account has, as tiles.
pub fn wall_of(v: &View, who: &Address, most: usize) -> Html {
    let mut out = Html::new();
    let list = all_of(&v.world, who, v.now, most as u64);
    if !list.is_empty() {
        out.raw("<div class=\"wall\">");
        for x in list.iter().take(most) {
            let below = match (&x.listing, &x.kind) {
                (Some(l), _) => format!("For sale: {}", coins(l.price)),
                (None, Kind::Name(n)) => format!("Until {}", day(n.until)),
                (None, Kind::Picture(_)) if nft::profile(&v.world, who) == Some((x.nft, x.id)) => String::from("Profile picture"),
                _ => String::new(),
            };
            tile(&mut out, v, x, &below);
        }
        out.raw("</div>");
    }
    out
}

pub fn day(time: u64) -> String {
    String::from(date(time).split(' ').next().unwrap_or(""))
}

fn yours(out: &mut Html, v: &View, w: &World) {
    out.raw("<h1>Yours</h1><div data-live=\"yours\">");
    let mut some = false;
    for h in held(v) {
        let wall = wall_of(v, &h.account, LISTED);
        let made: Vec<Collection> = (0..nft::count(w)).rev().take(COMPARED as usize).filter_map(|i| nft::collection(w, &nft::nth(w, i)?)).collect();
        let made: Vec<&Collection> = made.iter().filter(|c| c.creator == h.account).collect();
        let offers = nft::offers_by(w, &h.account);
        if wall.is_empty() && made.is_empty() && offers.is_empty() {
            continue;
        }
        some = true;
        out.raw("<h2>").add(&v.account(&h.account)).raw("</h2>").add(&wall);
        if !made.is_empty() {
            out.raw("<p>Created:");
            for c in made {
                out.fill(" <a href=\"{}/nfts/{}\">{}</a>", &[&v.base, &hex::encode0x(&c.at), &c.name]);
            }
            out.raw("</p>");
        }
        if !offers.is_empty() {
            out.raw("<h3>Your offers</h3>");
            offer_rows(out, v, w, &offers, &Some(h.account), true);
        }
    }
    if !some {
        out.fill("<p class=\"empty\">None yet. <a href=\"{}/nfts\">See the collections</a></p>", &[&v.base]);
    }
    out.raw("</div>");
}

/// Offers in a table, each with what the account can do about it.
fn offer_rows(out: &mut Html, v: &View, w: &World, list: &[Offer], who: &Option<Address>, what: bool) {
    out.raw("<div class=\"scroll\"><table><thead><tr>").raw(if what { "<th>For</th>" } else { "<th>From</th>" });
    out.raw("<th class=\"n\">Offer</th><th class=\"n\">Until</th><th></th></tr></thead><tbody>");
    for o in list.iter().take(LISTED) {
        out.raw("<tr><td>");
        if what {
            let title = Thing::read(w, &o.nft, o.id, v.now).map_or(format!("Number {}", o.id), |x| x.title());
            out.fill("<a href=\"{}{}\">{}</a>", &[&v.base, &place(&o.nft, o.id), &title]);
        } else {
            out.add(&v.account(&o.from));
        }
        out.fill("</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">", &[&coins(o.amount), &if o.until < v.now { String::from("Over") } else { date(o.until) }]);
        let act = match who {
            Some(me) if *me == o.from => Some(("back", "Take back")),
            Some(me) if nft::owner_of(w, &o.nft, o.id, v.now) == Some(*me) => Some(("accept", "Accept")),
            _ => None,
        };
        if let (Some((act, label)), Some(me)) = (act, who) {
            let to = format!("{}{}?act={}&offer={}&from={}", v.base, place(&o.nft, o.id), act, o.number, hex::encode0x(me));
            out.fill("<a class=\"button plain small\" href=\"{}\">{}</a>", &[&to, label]);
        }
        out.raw("</td></tr>");
    }
    out.raw("</tbody></table></div>");
}

// A collection

/// Which pictures a page shows: those with these values, for sale or all, and
/// the first of them.
struct Filter {
    wanted: Vec<(usize, u16)>,
    sale: bool,
    sort: String,
    page: usize,
}

fn filter(q: &Fields, t: Option<&Traits>) -> Filter {
    let count = t.map_or(0, |t| t.elements.len());
    let one = |i: usize| q.number(&format!("e{}", i)).filter(|n| *n > 0 && *n <= u16::MAX as u64).map(|n| (i, n as u16));
    Filter {
        wanted: (0..count).filter_map(one).collect(),
        sale: q.get("show") == "sale",
        sort: String::from(q.get("sort")),
        page: q.number("page").unwrap_or(1).clamp(1, 1000) as usize,
    }
}

fn shown(w: &World, c: &Collection, t: Option<&Traits>, f: &Filter, now: u64) -> Vec<(u64, Option<U256>)> {
    let listed: std::collections::HashMap<u64, U256> = nft::listings(w, Some(&c.at), now).iter().map(|l| (l.id, l.price)).collect();
    let account = w.get(&c.at);
    let fits = |id: u64| {
        let item = t.and_then(|t| t.items.get(id as usize - 1));
        f.wanted.iter().all(|(e, value)| item.is_some_and(|i| i.get(*e) == Some(value)))
    };
    let price = |id: u64| match listed.get(&id) {
        Some(p) => Some(*p),
        None if c.open && account.is_some_and(|a| nft::holder(a, id).is_none()) => Some(c.price),
        None => None,
    };
    let all = (1..=c.supply).filter(|id| fits(*id)).map(|id| (id, price(id)));
    let mut out: Vec<(u64, Option<U256>)> = all.filter(|x| !f.sale || x.1.is_some()).collect();
    match (f.sort.as_str(), t) {
        ("price", _) => out.sort_by_key(|x| (x.1.is_none(), x.1.unwrap_or(U256::ZERO), x.0)),
        ("rare", Some(t)) => out.sort_by_key(|x| (t.rank(x.0).unwrap_or(u32::MAX), x.0)),
        _ => {}
    }
    out
}

fn traits_of(v: &View, folder: &H256) -> Found<Arc<Traits>> {
    v.node.images.lock().unwrap().traits(folder, v.now)
}

fn select(out: &mut Html, name: &str, label: &str, options: &[(String, String)], chosen: &str) {
    out.fill("<label>{}<select name=\"{}\">", &[label, name]);
    for (value, words) in options {
        out.fill("<option value=\"{}\"", &[value]).raw(if value == chosen { " selected>" } else { ">" }).fill("{}</option>", &[words]);
    }
    out.raw("</select></label>");
}

/// A part of a whole in percent, with one decimal place if it is small.
fn share(n: u32, all: usize) -> String {
    let (n, all) = (n as u64, all.max(1) as u64);
    if n * 10 >= all {
        return format!("{}%", (n * 200 + all) / (2 * all));
    }
    let tenths = (n * 1000).div_ceil(all);
    if tenths % 10 == 0 { format!("{}%", tenths / 10) } else { format!("{}.{}%", tenths / 10, tenths % 10) }
}

fn collection(out: &mut Html, v: &View, w: &World, c: &Collection, q: &Fields) -> String {
    let act = format!("{}/nfts/{}", v.base, hex::encode0x(&c.at));
    let found = traits_of(v, &c.folder);
    let is_loading = found == Found::Loading;
    let t = found.here();
    let f = filter(q, t.as_deref());
    out.raw("<div class=\"collection\">").add(&art(&c.at, 1, "cover")).raw("<div><h1>").text(&c.name).raw("</h1>");
    if !c.about.is_empty() {
        out.fill("<p class=\"lead\">{}</p>", &[&c.about]);
    }
    out.raw("<p>By ").add(&v.account(&c.creator));
    if v.is_own(&c.creator) {
        out.fill(" <a class=\"button plain small\" href=\"{}/manage\">Manage</a>", &[&act]);
    }
    out.raw("</p></div></div><dl class=\"facts\" data-live=\"collection\">");
    fact(out, "Pictures", &count(c.supply));
    fact(out, "Have an owner", &count(c.sold));
    if c.sold < c.supply {
        fact(out, "New ones", &if !c.open { String::from("Not for sale") } else if c.price.is_zero() { String::from("Free") } else { coins(c.price) });
    }
    if let Some(p) = nft::floor(&nft::listings(w, Some(&c.at), v.now), &c.at) {
        fact(out, "Lowest price from owners", &coins(p));
    }
    let (sales, volume) = nft::totals(w, &c.at);
    if sales > 0 {
        fact(out, "Sold by owners", &format!("{} times, for {}", count(sales), coins(volume)));
    }
    out.raw("<div><dt>Creator's part</dt><dd>").text(&percent(c.royalty)).info("Of every later sale. Another hundredth of each sale burns.");
    let folder = cid::show_folder(&c.folder);
    out.fill("</dd></div><div><dt>On IPFS</dt><dd><code>ipfs://{}</code></dd></div></dl>", &[&folder]);

    out.raw("<form class=\"filters\" data-preview data-live=\"filters\" data-quick").fill(" action=\"{}\">", &[&act]);
    let pair = |a: &str, b: &str| (String::from(a), String::from(b));
    select(out, "show", "Show", &[pair("", "All"), pair("sale", "For sale")], q.get("show"));
    let mut orders = vec![pair("", "Number"), pair("price", "Lowest price")];
    if t.as_ref().is_some_and(|t| !t.elements.is_empty()) {
        orders.push(pair("rare", "Rarest"));
    }
    select(out, "sort", "Order", &orders, q.get("sort"));
    if let Some(t) = &t {
        for (i, e) in t.elements.iter().enumerate() {
            let mut values: Vec<(usize, &(String, u32))> = e.values.iter().enumerate().collect();
            values.sort_by_key(|x| (x.1.1, x.0));
            let mut options = vec![pair("", "Any")];
            options.extend(values.iter().map(|(n, (value, many))| (format!("{}", n + 1), format!("{} ({})", value, share(*many, t.items.len())))));
            let name = format!("e{}", i);
            select(out, &name, &e.name, &options, q.get(&name));
        }
    }
    out.raw("<noscript><button>Show</button></noscript></form><div data-live=\"wall\" data-quick>");
    if is_loading {
        out.raw("<p class=\"dim\">The elements are on their way</p>");
    }
    let list = shown(w, c, t.as_deref(), &f, v.now);
    if list.is_empty() {
        out.raw("<p class=\"empty\">None</p>");
    }
    out.raw("<div class=\"wall\">");
    for (id, price) in list.iter().skip((f.page - 1) * LISTED).take(LISTED) {
        out.fill("<a class=\"tile\" href=\"{}/{}\">", &[&act, &format!("{}", id)]).add(&art(&c.at, *id, ""));
        out.fill("<b>#{}</b><small>{}</small></a>", &[&format!("{}", id), &match price {
            Some(p) if p.is_zero() => String::from("Free"),
            Some(p) => coins(*p),
            None => String::new(),
        }]);
    }
    out.raw("</div>");
    if list.len() > LISTED {
        let pages = list.len().div_ceil(LISTED);
        let link = |to: usize| {
            let mut kept = Fields(q.0.iter().filter(|x| x.0 != "page" && !x.1.is_empty()).cloned().collect());
            kept.set("page", &format!("{}", to));
            format!("{}?{}", act, kept.query())
        };
        out.raw("<p class=\"pager\">");
        if f.page > 1 {
            out.fill("<a href=\"{}\">Back</a> ", &[&link(f.page - 1)]);
        }
        out.fill("Page {} of {}", &[&count(f.page as u64), &count(pages as u64)]);
        if f.page < pages {
            out.fill(" <a href=\"{}\">Next</a>", &[&link(f.page + 1)]);
        }
        out.raw("</p>");
    }
    out.raw("</div>");
    c.name.clone()
}

// One NFT

/// What a card does, once it is filled in.
struct Deed {
    /// What the button and the question say.
    label: &'static str,
    title: &'static str,
    acts: Vec<Act>,
    facts: Html,
    warning: Html,
}

fn deed(label: &'static str, title: &'static str, acts: Vec<Act>) -> Deed {
    Deed { label, title, acts, facts: Html::new(), warning: Html::new() }
}

/// What an account can do with an NFT, and how the card calls it.
fn choices(w: &World, x: &Thing, who: Option<&Address>, q: &Fields, now: u64) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    let mine = who.is_some() && x.owner.as_ref() == who;
    match q.get("act") {
        "accept" if mine => out.push(("accept", "Accept the offer")),
        "back" if !mine => out.push(("back", "Take the offer back")),
        _ => {}
    }
    if x.owner.is_none() {
        if price_of(x).is_some() {
            out.push(("first", "Buy"));
        }
        return out;
    }
    if !mine {
        if x.listing.is_some() {
            out.push(("buy", "Buy"));
        }
        if nft::is_free(w, &x.nft, x.id) {
            out.push(("offer", "Make an offer"));
        }
        return out;
    }
    if nft::is_free(w, &x.nft, x.id) {
        out.push(("sell", if x.listing.is_some() { "Change the price" } else { "Sell" }));
        if x.listing.is_some() {
            out.push(("unlist", "End the sale"));
        }
        out.push(("give", "Give away"));
    }
    match &x.kind {
        Kind::Picture(_) if nft::profile(w, &who.copied().unwrap_or([0; 20])) == Some((x.nft, x.id)) => out.push(("hide", "Stop showing it")),
        Kind::Picture(_) => out.push(("show", "Profile picture")),
        Kind::Name(n) => {
            out.push(("renew", "Renew"));
            out.push(("target", "Change the address"));
            if Some(&n.target) == who && names::of(w, &n.target, now).as_deref() != Some(&n.label) {
                out.push(("choose", "Go by it"));
            }
        }
        Kind::Stake(_) => {}
    }
    out
}

pub fn price(q: &Fields, name: &str) -> Result<U256, &'static str> {
    if q.get(name).is_empty() {
        return Err("Enter an amount");
    }
    parse_units(q.get(name), 18).filter(|v| !v.is_zero() && v.bits() < 96).ok_or("Enter a number such as 1.5")
}

/// The address in a field, which can also hold a name.
fn receiver(v: &View, q: &Fields) -> Result<Address, &'static str> {
    if q.get("to").is_empty() {
        return Err("Enter an address or a name");
    }
    v.who(q.get("to")).ok_or("No such address or name")
}

/// Says so if nobody has shown yet that they hold the key of an address.
fn new_address(v: &View, to: &Address, out: &mut Html) {
    let is_new = v.world.get(to).is_none_or(|a| a.nonce == 0 && a.code.is_empty());
    if is_new && !v.is_own(to) {
        out.raw("<div class=\"warn\">New address. If MetaMask, Ledger or Trezor made it, the NFT is lost for good.");
        out.info("It has never sent anything, so nobody has shown that they hold its key.").raw("</div>");
    }
}

/// What a sale leaves for the seller.
fn proceeds(out: &mut Html, x: &Thing, me: &Address, v: U256) {
    let royalty = match &x.kind {
        Kind::Picture(c) if c.creator != *me => c.royalty,
        _ => 0,
    };
    fact(out, "Burns", &format!("{} of it", percent(SALE_FEE)));
    if royalty > 0 {
        fact(out, "The creator gets", &percent(royalty));
    }
    fact(out, "You get", &coins(v.wsub(part(v, SALE_FEE)).wsub(part(v, royalty))));
}

/// Allows the market to move an NFT, unless it may already.
fn with_leave(x: &Thing, act: Act) -> Vec<Act> {
    match (&x.listing, &act) {
        (Some(_), Act::List { .. } | Act::Accept { .. }) => vec![act],
        _ => vec![Act::Allow { nft: x.nft, id: x.id }, act],
    }
}

fn plan(v: &View, w: &World, x: &Thing, me: &Address, act: &str, q: &Fields) -> Result<Deed, &'static str> {
    let (nft, id) = (x.nft, x.id);
    Ok(match act {
        "first" => {
            let price = price_of(x).ok_or("Not for sale")?;
            let mut d = deed("Buy", "Buy this picture?", vec![Act::First { nft, id, price }]);
            fact(&mut d.facts, "Price", &if price.is_zero() { String::from("Free") } else { coins(price) });
            if !price.is_zero() {
                fact(&mut d.facts, "Burns", &format!("{} of it. The creator gets the rest", percent(SALE_FEE)));
            }
            d
        }
        "buy" => {
            let l = x.listing.as_ref().ok_or("Not for sale any more")?;
            let mut d = deed("Buy", "Buy this?", vec![Act::Buy { nft, id, price: l.price }]);
            fact(&mut d.facts, "Price", &coins(l.price));
            d.facts.raw("<div><dt>Seller</dt><dd>").add(&v.account(&l.seller)).raw("</dd></div>");
            d
        }
        "offer" => {
            let amount = price(q, "pay")?;
            let days = q.number("days").filter(|d| TERMS.contains(d)).unwrap_or(7);
            let until = v.now + days * 86_400;
            let mut d = deed("Make the offer", "Make this offer?", vec![Act::Offer { nft, id, amount, until }]);
            fact(&mut d.facts, "You offer", &coins(amount));
            fact(&mut d.facts, "It stands until", &date(until));
            d.facts.raw("<div><dt>Your YIN</dt><dd>Waits with the offer").info("You can take it back at any time, unless the owner has accepted.").raw("</dd></div>");
            d
        }
        "accept" => {
            let o = q.number("offer").and_then(|n| nft::offer(w, n)).filter(|o| (o.nft, o.id) == (nft, id) && o.until > v.now).ok_or("The offer is gone")?;
            let mut d = deed("Accept", "Sell for this offer?", with_leave(x, Act::Accept { offer: o.number }));
            fact(&mut d.facts, "Offer", &coins(o.amount));
            d.facts.raw("<div><dt>From</dt><dd>").add(&v.account(&o.from)).raw("</dd></div>");
            proceeds(&mut d.facts, x, me, o.amount);
            d
        }
        "back" => {
            let o = q.number("offer").and_then(|n| nft::offer(w, n)).filter(|o| o.from == *me).ok_or("The offer is gone")?;
            let mut d = deed("Take it back", "Take your offer back?", vec![Act::TakeBack { offer: o.number }]);
            fact(&mut d.facts, "You get back", &coins(o.amount));
            d
        }
        "sell" => {
            let price = price(q, "pay")?;
            let mut d = deed("Offer it for sale", "Offer this for sale?", with_leave(x, Act::List { nft, id, price }));
            fact(&mut d.facts, "Price", &coins(price));
            proceeds(&mut d.facts, x, me, price);
            match &x.kind {
                Kind::Stake(s) if price < s.amount => {
                    d.warning.raw("<p class=\"warn bad\">That is less than the YIN in the stake.</p>");
                }
                Kind::Stake(_) => {
                    d.warning.raw("<p class=\"warn\">The buyer gets all of it: the YIN in it and what it earns.</p>");
                }
                Kind::Name(_) => {
                    d.warning.raw("<p class=\"warn\">Once it is sold, the name stands for the buyer's address.</p>");
                }
                Kind::Picture(_) => {}
            }
            d
        }
        "unlist" => deed("End the sale", "End the sale?", vec![Act::Unlist { nft, id }]),
        "give" => {
            let to = receiver(v, q)?;
            if to == *me {
                return Err("It is yours already");
            }
            let mut d = deed("Give it away", "Give this away?", vec![Act::Give { nft, from: *me, to, id }]);
            d.facts.raw("<div><dt>To</dt><dd>").add(&v.account(&to)).fill("<code>{}</code></dd></div>", &[&hex::encode0x(&to)]);
            new_address(v, &to, &mut d.warning);
            d
        }
        "show" => {
            let mut d = deed("Use it as profile picture", "Use this as your profile picture?", vec![Act::Show { nft, id }]);
            fact(&mut d.facts, "Price", &format!("{}, which burns", coins(PROFILE_PRICE)));
            d.facts.raw("<div><dt>Shown</dt><dd>While it is yours</dd></div>");
            d
        }
        "hide" => deed("Stop showing it", "Stop showing this picture?", vec![Act::ShowNone]),
        "renew" => {
            let n = match &x.kind {
                Kind::Name(n) => n,
                _ => return Err("Only names have a time"),
            };
            let years = name_pages::years(q);
            let price = goods::price_of(&n.label).wmul(U256::from_u64(years));
            let mut d = deed("Renew", "Renew this name?", vec![Act::Renew { id, years, price }]);
            fact(&mut d.facts, "Price", &format!("{}, which burns", coins(price)));
            fact(&mut d.facts, "Then yours until", &date(n.until + years * names::year(w)));
            d
        }
        "target" => {
            let target = receiver(v, q)?;
            let mut d = deed("Change the address", "Change the name's address?", vec![Act::SetTarget { id, target }]);
            d.facts.raw("<div><dt>It will stand for</dt><dd>").add(&v.account(&target)).fill("<code>{}</code></dd></div>", &[&hex::encode0x(&target)]);
            new_address(v, &target, &mut d.warning);
            d
        }
        "choose" => {
            let mut d = deed("Go by this name", "Go by this name?", vec![Act::Choose { id }]);
            d.facts.raw("<div><dt>Shown</dt><dd>Wherever your address is</dd></div>");
            d
        }
        _ => return Err("Not possible any more"),
    })
}

/// Which of the choices a card is about.
fn doing<'a>(list: &[(&'a str, &'a str)], q: &Fields) -> &'a str {
    list.iter().find(|c| c.0 == q.get("act")).or(list.first()).map_or("", |c| c.0)
}

/// The fields that a card keeps.
const KEPT_FIELDS: [&str; 7] = ["from", "act", "pay", "days", "to", "years", "offer"];

fn one(out: &mut Html, v: &View, w: &World, x: &Thing, q: &Fields) -> String {
    let a = match rpc::asker(v.node) {
        Some(a) => a,
        None => return x.title(),
    };
    let accounts = if v.owner { held(v) } else { Vec::new() };
    // The owner of the node is most likely here with the account that has it.
    let mut q = q.only(&[&KEPT_FIELDS[..], &["press", "sent"]].concat());
    if let (true, "", Some(owner)) = (v.owner, q.get("from"), x.owner.filter(|o| v.is_own(o))) {
        q.set("from", &hex::encode0x(&owner));
    }
    let who = payer(v, &accounts, &q);
    news(out, v, &a, &q);
    out.raw("<div class=\"nft\"><div class=\"shows\">").add(&x.art("whole")).raw("</div><div class=\"tells\">");
    match &x.kind {
        Kind::Picture(c) => {
            out.fill("<p><a href=\"{}/nfts/{}\">{}</a></p><h1>#{}</h1>", &[&v.base, &hex::encode0x(&c.at), &c.name, &format!("{}", x.id)]);
        }
        _ => {
            out.fill("<h1>{}</h1>", &[&x.title()]);
        }
    }
    out.raw("</div>");
    card(out, v, w, x, &a, &accounts, &who, &q);
    out.raw("<div class=\"more\">");
    if let Kind::Picture(c) = &x.kind {
        elements(out, v, c, x.id);
    }
    out.raw("<dl class=\"facts\" data-live=\"nft\">");
    out.raw("<div><dt>Owner</dt><dd>");
    match &x.owner {
        Some(o) => out.add(&v.account(o)),
        None => out.raw("Nobody yet"),
    };
    out.raw("</dd></div>");
    if let Some((p, at)) = nft::last_sale(w, &x.nft, x.id) {
        fact(out, "Last sold for", &format!("{}, {}", coins(p), ago(at, v.now)));
    }
    match &x.kind {
        Kind::Picture(c) => {
            fact(out, "Creator's part of a sale", &percent(c.royalty));
            let path = format!("{}/{}.jpg", cid::show_folder(&c.folder), x.id);
            out.fill("<div><dt>On IPFS</dt><dd><a href=\"/picture/{}/{}\"><code>ipfs://{}</code></a></dd></div>", &[&hex::encode0x(&c.at), &format!("{}", x.id), &path]);
        }
        Kind::Name(n) => {
            out.raw("<div><dt>Stands for</dt><dd>").add(&v.account(&n.target)).fill("<code>{}</code></dd></div>", &[&hex::encode0x(&n.target)]);
            fact(out, if n.is_valid(v.now) { "Paid until" } else { "Its time was over" }, &date(n.until));
        }
        Kind::Stake(s) => {
            fact(out, "In it", &coins(s.amount));
            fact(out, "Length", &super::stakes::length(s.days));
            out.fill("<div><dt>More</dt><dd><a href=\"{}/stake/{}\">What it earns</a></dd></div>", &[&v.base, &format!("{}", x.id)]);
        }
    }
    out.raw("</dl><div data-live=\"offers\">");
    let offers = nft::offers_on(w, &x.nft, x.id, v.now);
    if !offers.is_empty() {
        out.raw("<h2>Offers</h2>");
        offer_rows(out, v, w, &offers, &who, false);
    }
    out.raw("</div></div></div>");
    x.title()
}

/// What a picture shows, and how rare that is.
fn elements(out: &mut Html, v: &View, c: &Collection, id: u64) {
    out.raw("<div data-live=\"elements\">");
    match traits_of(v, &c.folder) {
        Found::Here(t) => {
            let list = t.of(id);
            if !list.is_empty() {
                out.raw("<div class=\"title\"><h2>Elements</h2>");
                if let Some(rank) = t.rank(id) {
                    out.fill("<span class=\"rank\">Rarity {} of {}", &[&count(rank as u64), &count(t.items.len() as u64)]);
                    out.info("Each element counts for more the fewer pictures have it. The rarest picture is number 1.").raw("</span>");
                }
                out.raw("</div><ul class=\"elements\">");
                for (name, value, many) in list {
                    let part = share(many, t.items.len());
                    out.fill("<li><small>{}</small><b>{}</b><small>{} have it</small></li>", &[name, value, &part]);
                }
                out.raw("</ul>");
            }
        }
        Found::Loading => {
            out.raw("<p class=\"dim\">The elements are on their way</p>");
        }
        Found::Not => {}
    }
    out.raw("</div>");
}

#[allow(clippy::too_many_arguments)]
fn card(
    out: &mut Html,
    v: &View,
    w: &World,
    x: &Thing,
    a: &crate::exchange::Asker,
    accounts: &[super::control::Held],
    who: &Option<Address>,
    q: &Fields,
) {
    let list = choices(w, x, who.as_ref(), q, v.now);
    let act = doing(&list, q);
    let has = who.map(|h| a.balance(&YIN, &h));
    let mut f = q.only(&KEPT_FIELDS);
    if let (("pay", part), Some(has)) = (pressed(q), has) {
        f.set("pay", &super::swap::part_of(v, &yin(), has, part));
    }
    let to = format!("{}{}", v.base, x.path());
    let d = match who {
        Some(me) => plan(v, w, x, me, act, &f),
        // A visitor sees the card before their wallet is connected.
        None => Err("Connect a wallet"),
    };
    let needs = d.as_ref().map_or(U256::ZERO, |d| d.acts.iter().fold(U256::ZERO, |s, a| s.wadd(a.call().value)));
    let (label, on) = match &d {
        Err(why) => (*why, false),
        Ok(_) if has.is_some_and(|h| h < needs) => ("Not enough YIN", false),
        Ok(_) => ("Review", true),
    };
    out.raw("<form class=\"desk\" data-preview data-live=\"card\" data-quick").raw(if v.owner { " method=\"post\"" } else { "" });
    out.fill(" action=\"{}\">", &[&to]);
    enter(out, on || !v.owner);
    out.raw("<div class=\"desk-top\">");
    match price_of(x) {
        Some(p) if p.is_zero() => out.raw("<h2>Free</h2>"),
        Some(p) => out.fill("<h2>{}</h2>", &[&coins(p)]),
        None => out.raw("<h2>Not for sale</h2>"),
    };
    who_acts(out, v, accounts, who, &f);
    out.raw("</div>");
    if list.len() > 1 {
        out.raw("<div class=\"choices many\">");
        for (value, label) in &list {
            out.fill("<label><input type=\"radio\" name=\"act\" value=\"{}\"", &[value]).raw(if *value == act { " checked>" } else { ">" });
            out.fill("<span>{}</span></label>", &[label]);
        }
        out.raw("</div>");
    } else {
        hidden(out, "act", act);
    }
    match act {
        "sell" | "offer" => {
            side(out, &to, &Side {
                label: if act == "sell" { "Price" } else { "You offer" },
                pick: None,
                amount: "pay",
                or: "",
                token: Some(&yin()),
                typed: f.get("pay"),
                worked: None,
                has: if act == "offer" { has } else { None },
                shares: act == "offer",
            });
            if act == "offer" {
                let chosen = f.number("days").filter(|d| TERMS.contains(d)).unwrap_or(7);
                out.raw("<fieldset class=\"fields\"><legend>For</legend><div class=\"choices\">");
                for days in TERMS {
                    out.fill("<label><input type=\"radio\" name=\"days\" value=\"{}\"", &[&format!("{}", days)]);
                    out.raw(if days == chosen { " checked>" } else { ">" }).fill("<span>{}</span></label>", &[&super::stakes::length(days)]);
                }
                out.raw("</div></fieldset>");
            }
        }
        "give" | "target" => {
            out.raw("<fieldset class=\"fields\"><label>").raw(if act == "give" { "To" } else { "New address" });
            out.fill("<input name=\"to\" value=\"{}\" placeholder=\"0x… or alice.yin\" autocomplete=\"off\" spellcheck=\"false\"></label></fieldset>", &[f.get("to")]);
        }
        "renew" => name_pages::years_field(out, &f),
        "accept" | "back" => hidden(out, "offer", f.get("offer")),
        _ => {}
    }
    let mut calls = Vec::new();
    let mut words = label;
    if let Ok(d) = &d {
        out.raw("<dl class=\"facts\">").add(&d.facts).raw("</dl>").add(&d.warning);
        calls = d.acts.iter().map(|a| a.call()).collect();
        words = d.label;
    }
    if list.is_empty() {
        let why = if x.owner.is_some() { "It can't change hands while the stake validates." } else { "The creator hasn't opened the sale." };
        out.fill("<p class=\"dim\">{}</p>", &[why]);
        hidden(out, "from", f.get("from"));
    } else {
        finish(out, v, accounts, who, [label, if on { words } else { label }], on, calls);
    }
    out.raw("</form>");
}

fn sent(hash: &H256, from: &str) -> Fields {
    let mut to = Fields(Vec::new());
    to.set("from", from);
    to.set("sent", &hex::encode0x(hash));
    to
}

fn do_one(v: &View, nft: &Address, id: u64, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let w = v.world.clone();
    let x = Thing::read(&w, nft, id, v.now).ok_or("There is no such NFT.")?;
    let list = choices(&w, &x, Some(&from), q, v.now);
    if !list.iter().any(|c| c.0 == q.get("act")) {
        return Err(String::from("That isn't possible any more."));
    }
    let d = plan(v, &w, &x, &from, q.get("act"), q).map_err(|e| format!("{}.", e))?;
    // A price that has changed since the question was asked needs a new one.
    let agreed = d.acts.iter().fold(U256::ZERO, |s, a| s.wadd(a.call().value)).to_dec();
    let calls = rpc::as_txs(&from, d.acts.iter().map(|a| a.call()).collect());
    if q.get("sure") == "yes" {
        if q.get("limit") != agreed {
            return Err(String::from("The price has changed. Look at the new one."));
        }
        return Ok(Done::Sent(x.path(), sent(&rpc::spend(v.node, &calls)?, q.get("from"))));
    }
    let mut top = Html::new();
    top.raw("<div class=\"said-what\">").add(&x.art("small")).fill("<b>{}</b></div>", &[&x.title()]);
    let form = q.only(&KEPT_FIELDS);
    let mut fields: Vec<(&str, &str)> = form.0.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    fields.push(("limit", &agreed));
    confirm(v, &calls, &Question {
        title: d.title,
        yes: d.label,
        back: &format!("{}?{}", x.path(), form.query()),
        to: &x.path(),
        fields: &fields,
        top: &top,
        facts: &d.facts,
        warning: &d.warning,
    })
}

// What a creator does with a collection later

fn manage_plan(v: &View, w: &World, c: &Collection, me: &Address, act: &str, q: &Fields) -> Result<Deed, &'static str> {
    if c.creator != *me {
        return Err("Only its creator can do that");
    }
    if act == "sale" {
        let open = q.get("open") != "no";
        // What nobody touched stays as it is.
        let typed = parse_units(q.get("pay"), 18).filter(|p| p.bits() < 96);
        let price = if !open || q.get("pay").is_empty() { c.price } else { typed.ok_or("Enter a number such as 1.5")? };
        let mut d = deed("Change the sale", "Change the sale?", vec![Act::SetSale { nft: c.at, price, open }]);
        fact(&mut d.facts, "New pictures", &if !open { String::from("Not for sale") } else if price.is_zero() { String::from("Free for everybody") } else { coins(price) });
        return Ok(d);
    }
    let to = receiver(v, q)?;
    let account = w.get(&c.at).ok_or("There is no such collection")?;
    let mut ids = Vec::new();
    for word in q.get("ids").split([',', ' ']).filter(|t| !t.is_empty()) {
        let (from, until) = word.split_once('-').unwrap_or((word, word));
        let (from, until): (u64, u64) = (from.parse().map_err(|_| "Enter numbers such as 1, 5, 10-20")?, until.parse().map_err(|_| "Enter numbers such as 1, 5, 10-20")?);
        if from == 0 || until > c.supply || until < from || ids.len() as u64 + until - from >= 200 {
            return Err("At most 200 numbers of the collection at once");
        }
        ids.extend(from..=until);
    }
    if ids.is_empty() {
        return Err("Enter the numbers");
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.iter().any(|id| nft::holder(account, *id).is_some()) {
        return Err("One of them has an owner already");
    }
    let many = ids.len() as u64;
    let mut d = deed("Give them away", "Give these away?", vec![Act::GiveFirst { nft: c.at, to, ids }]);
    d.facts.raw("<div><dt>To</dt><dd>").add(&v.account(&to)).fill("<code>{}</code></dd></div>", &[&hex::encode0x(&to)]);
    fact(&mut d.facts, "Pictures", &count(many));
    new_address(v, &to, &mut d.warning);
    Ok(d)
}

fn manage(out: &mut Html, v: &View, w: &World, c: &Collection, q: &Fields) -> String {
    let accounts = if v.owner { held(v) } else { Vec::new() };
    let mut f = q.only(&["from", "act", "pay", "open", "to", "ids", "sent"]);
    if v.owner && f.get("from").is_empty() {
        f.set("from", &hex::encode0x(&c.creator));
    }
    let who = payer(v, &accounts, &f);
    let act = if f.get("act") == "give" { "give" } else { "sale" };
    let d = who.map_or(Err("Connect a wallet"), |me| manage_plan(v, w, c, &me, act, &f));
    let to = format!("{}/nfts/{}/manage", v.base, hex::encode0x(&c.at));
    if let Some(a) = rpc::asker(v.node) {
        news(out, v, &a, &f);
    }
    let (label, on) = match &d {
        Err(why) => (*why, false),
        Ok(_) => ("Review", true),
    };
    out.raw("<form class=\"desk\" data-preview data-live=\"card\" data-quick").raw(if v.owner { " method=\"post\"" } else { "" });
    out.fill(" action=\"{}\">", &[&to]);
    enter(out, on || !v.owner);
    out.fill("<div class=\"desk-top\"><h1>{}</h1>", &[&c.name]);
    who_acts(out, v, &accounts, &who, &f);
    out.raw("</div><div class=\"choices many\">");
    for (value, label) in [("sale", "Sale of new pictures"), ("give", "Give some away")] {
        out.fill("<label><input type=\"radio\" name=\"act\" value=\"{}\"", &[value]).raw(if value == act { " checked>" } else { ">" });
        out.fill("<span>{}</span></label>", &[label]);
    }
    out.raw("</div>");
    if act == "sale" {
        let open = if f.get("open").is_empty() { c.open } else { f.get("open") != "no" };
        open_field(out, open);
        if open {
            let typed = if f.get("pay").is_empty() { super::swap::plain(&units(c.price, 18)) } else { String::from(f.get("pay")) };
            price_side(out, &to, &typed);
        }
    } else {
        out.fill("<fieldset class=\"fields\"><label>To<input name=\"to\" value=\"{}\" placeholder=\"0x… or alice.yin\" autocomplete=\"off\" spellcheck=\"false\"></label>", &[f.get("to")]);
        out.fill("<label>Numbers<input name=\"ids\" value=\"{}\" placeholder=\"1, 5, 10-20\" autocomplete=\"off\"></label></fieldset>", &[f.get("ids")]);
    }
    let mut calls = Vec::new();
    let mut words = label;
    if let Ok(d) = &d {
        out.raw("<dl class=\"facts\">").add(&d.facts).raw("</dl>").add(&d.warning);
        calls = d.acts.iter().map(|a| a.call()).collect();
        words = d.label;
    }
    finish(out, v, &accounts, &who, [label, words], on, calls);
    out.raw("</form>");
    c.name.clone()
}

fn open_field(out: &mut Html, open: bool) {
    out.raw("<div class=\"choices many\">");
    for (value, label, on) in [("yes", "Anybody can buy", open), ("no", "Not for sale", !open)] {
        out.fill("<label><input type=\"radio\" name=\"open\" value=\"{}\"", &[value]).raw(if on { " checked>" } else { ">" });
        out.fill("<span>{}</span></label>", &[label]);
    }
    out.raw("</div>");
}

fn price_side(out: &mut Html, act: &str, typed: &str) {
    side(out, act, &Side {
        label: "Price of each",
        pick: None,
        amount: "pay",
        or: "",
        token: Some(&yin()),
        typed,
        worked: None,
        has: None,
        shares: false,
    });
}

fn do_manage(v: &View, at: &Address, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let w = v.world.clone();
    let c = nft::collection(&w, at).ok_or("There is no such collection.")?;
    let act = if q.get("act") == "give" { "give" } else { "sale" };
    let d = manage_plan(v, &w, &c, &from, act, q).map_err(|e| format!("{}.", e))?;
    let calls = rpc::as_txs(&from, d.acts.iter().map(|a| a.call()).collect());
    let here = format!("/nfts/{}/manage", hex::encode0x(at));
    if q.get("sure") == "yes" {
        return Ok(Done::Sent(here, sent(&rpc::spend(v.node, &calls)?, q.get("from"))));
    }
    let mut top = Html::new();
    top.raw("<div class=\"said-what\">").add(&art(at, 1, "small")).fill("<b>{}</b></div>", &[&c.name]);
    let form = q.only(&["from", "act", "pay", "open", "to", "ids"]);
    let fields: Vec<(&str, &str)> = form.0.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    confirm(v, &calls, &Question {
        title: d.title,
        yes: d.label,
        back: &format!("{}?{}", here, form.query()),
        to: &here,
        fields: &fields,
        top: &top,
        facts: &d.facts,
        warning: &d.warning,
    })
}

// A new collection

const NEW: [&str; 9] = ["from", "name", "symbol", "about", "folder", "pay", "royalty", "open", "keep"];

/// The folder of the form and how many pictures it has, if it is here.
fn folder_in(v: &View, q: &Fields) -> Result<Option<(H256, u64)>, &'static str> {
    if q.get("folder").is_empty() {
        return Ok(None);
    }
    let folder = cid::read_folder(q.get("folder")).ok_or("The path begins with bafybei or Qm")?;
    let found = v.node.images.lock().unwrap().folder(&folder, v.now);
    match found {
        Found::Here(f) => match f.pictures() as u64 {
            0 => Err("The folder has no 1.jpg"),
            n => Ok(Some((folder, n))),
        },
        Found::Loading => Err("Looking for the folder"),
        Found::Not => Err("This is no folder with pictures"),
    }
}

fn plan_new(q: &Fields, folder: H256, pictures: u64) -> Result<Plan, &'static str> {
    let texts = [q.get("name"), q.get("symbol"), q.get("about")].map(String::from);
    if texts[0].is_empty() {
        return Err("Enter a name");
    }
    if texts[1].is_empty() {
        return Err("Enter a symbol");
    }
    if goods::check(&texts).is_err() {
        return Err("Something needs a change");
    }
    let keep = q.get("keep") == "yes" && pictures <= KEPT;
    let open = !keep && q.get("open") != "no";
    let price = if open { parse_units(if q.get("pay").is_empty() { "0" } else { q.get("pay") }, 18).filter(|p| p.bits() < 96).ok_or("Enter a price such as 1.5")? } else { U256::ZERO };
    let given = if q.get("royalty").is_empty() { "5" } else { q.get("royalty") };
    let royalty = parse_units(given, 2).and_then(|r| r.to_u64()).filter(|r| *r <= ROYALTY).ok_or("Your part can be 0 to 10%")?;
    Ok(Plan { texts, folder, supply: pictures, price, royalty, open, keep })
}

fn create(out: &mut Html, v: &View, _w: &World, q: &Fields) {
    let accounts = if v.owner { held(v) } else { Vec::new() };
    let a = match rpc::asker(v.node) {
        Some(a) => a,
        None => return,
    };
    let who = payer(v, &accounts, q);
    let act = format!("{}/nfts/new", v.base);
    let folder = folder_in(v, q);
    let ready = folder.as_ref().ok().and_then(|f| *f);
    let p = ready.map(|(f, n)| plan_new(q, f, n));
    let has = who.map(|h| a.balance(&YIN, &h));
    let (label, on) = match (&folder, &p) {
        (Err(why), _) => (*why, false),
        (_, None) => ("Add pictures first", false),
        (_, Some(Err(why))) => (*why, false),
        _ if has.is_some_and(|h| h < COLLECTION_PRICE) => ("Not enough YIN", false),
        _ => ("Review", true),
    };
    news(out, v, &a, q);
    out.raw("<form class=\"desk wide\" data-preview data-live=\"card\" data-quick").raw(if v.owner { " method=\"post\"" } else { "" });
    out.fill(" action=\"{}\"", &[&act]);
    if v.owner {
        out.fill(" data-create=\"{}/nfts\"", &[&v.base]);
    }
    out.raw(">");
    enter(out, on || !v.owner);
    out.raw("<div class=\"desk-top\"><h1>Create NFTs</h1>").info("<p>One picture or up to 10,000. Yin's chain keeps only the path of their \
        folder on IPFS, and nobody can change them later.</p><p>Your own node holds the files and gives them to IPFS, so keep it running. \
        Others can pin the folder, and then it is there without your node too.</p><p>A collection costs 1 YIN, which burns.</p>");
    who_acts(out, v, &accounts, &who, q);
    out.raw("</div>");
    // Until the folder is here, the field with its path stays.
    let elsewhere = !v.owner || (ready.is_none() && !q.get("folder").is_empty());
    match ready {
        Some((f, n)) => chosen_folder(out, v, &f, n),
        None if elsewhere => {}
        None => uploader(out),
    }
    if ready.is_none() {
        out.raw("<details class=\"fold\"").raw(if elsewhere { " open>" } else { ">" }).raw("<summary>The pictures are on IPFS already</summary>");
        out.raw("<fieldset class=\"fields\"><label>Path of the folder<input name=\"folder\" ");
        out.fill("value=\"{}\" placeholder=\"bafybei…\" autocomplete=\"off\" spellcheck=\"false\"></label>", &[q.get("folder")]);
        out.raw("<div class=\"hint\">With 1.jpg, 2.jpg and so on, of up to 256 KB each").info("Next to them, collection.json can say what each \
            picture shows. docs/NFT.md has its format.").raw("</div></fieldset></details>");
    } else {
        hidden(out, "folder", q.get("folder"));
    }
    out.raw("<fieldset class=\"fields\"><div class=\"ends\">");
    for (name, label, hint, most) in [("name", "Name", "Bored Yin", "32"), ("symbol", "Symbol", "BYIN", "10")] {
        out.fill("<label>{}<input name=\"{}\" value=\"{}\" placeholder=\"{}\" maxlength=\"{}\" autocomplete=\"off\"></label>", &[label, name, q.get(name), hint, most]);
    }
    out.fill("</div><label>Description (optional)<input name=\"about\" value=\"{}\" maxlength=\"500\" autocomplete=\"off\"></label></fieldset>", &[q.get("about")]);
    let keep = q.get("keep") == "yes" && ready.is_none_or(|r| r.1 <= KEPT);
    let open = !keep && q.get("open") != "no";
    if ready.is_none_or(|r| r.1 <= KEPT) {
        out.raw("<div class=\"choices many\">");
        for (value, label, on) in [("no", "Sell them", !keep), ("yes", "Keep them all", keep)] {
            out.fill("<label><input type=\"radio\" name=\"keep\" value=\"{}\"", &[value]).raw(if on { " checked>" } else { ">" });
            out.fill("<span>{}</span></label>", &[label]);
        }
        out.raw("</div>");
    }
    if !keep {
        open_field(out, open);
    }
    if open {
        price_side(out, &act, q.get("pay"));
    }
    out.raw("<fieldset class=\"fields\"><label>Your part of every later sale, in percent");
    let royalty = if q.get("royalty").is_empty() { "5" } else { q.get("royalty") };
    out.fill("<input name=\"royalty\" value=\"{}\" inputmode=\"decimal\" autocomplete=\"off\"></label></fieldset>", &[royalty]);
    let texts = [q.get("name"), q.get("symbol"), q.get("about")].map(String::from);
    if let (Err(why), false) = (goods::check(&texts), texts[0].is_empty() || texts[1].is_empty()) {
        out.fill("<p class=\"warn bad\">{}</p>", &[why]);
    }
    let calls = match p {
        Some(Ok(p)) => vec![Act::Create(p).call()],
        _ => Vec::new(),
    };
    finish(out, v, &accounts, &who, [label, if on { "Create the collection" } else { label }], on, calls);
    out.raw("</form>");
    if v.owner {
        out.raw("<script type=\"module\" src=\"/ui/create.js\"></script>");
    }
}

/// The part of the form that create.js fills: pictures, and what they show.
fn uploader(out: &mut Html) {
    out.raw("<div class=\"uploader\" data-uploader><div class=\"choices many\">");
    out.raw("<label><input type=\"radio\" name=\"way\" value=\"pictures\" checked><span>I have the pictures</span></label>");
    out.raw("<label><input type=\"radio\" name=\"way\" value=\"layers\"><span>Mix them from layers</span></label></div>");
    out.raw("<div data-way=\"pictures\"><label class=\"upload\"><span class=\"coin none\">");
    out.raw("<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 5v14M5 12h14\"/></svg></span><span><b>Add pictures</b>");
    out.raw("<small>One or many at once. They become JPEG files</small></span><input type=\"file\" multiple data-pictures ");
    out.raw("accept=\"image/*,.json,.csv\" aria-label=\"Pictures\"></label>");
    out.raw("<div class=\"hint\">With elements in a file").info("<p>Add it together with the pictures. Either a table (.csv) with a column \
        <code>file</code> and one for each element, or the file _metadata.json that programs for NFTs make.</p><p>For up to 100 pictures you can \
        also type the elements here.</p>").raw("</div></div>");
    out.raw("<div data-way=\"layers\" hidden><label class=\"upload\"><span class=\"coin none\">");
    out.raw("<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 5v14M5 12h14\"/></svg></span><span><b>Choose the folder with the layers</b>");
    out.raw("<small>One folder in it for each element</small></span><input type=\"file\" webkitdirectory data-layers aria-label=\"Layers\"></label>");
    out.raw("<div class=\"hint\">How it has to look").info("<p>Folders such as <code>1 Background</code>, <code>2 Fur</code> and <code>3 Hat</code>, \
        drawn in this order. In each are the pictures (PNG) of its values, such as <code>Crown.png</code>.</p><p>Rare ones get a weight in their \
        name: <code>Crown#1.png</code> next to <code>Cap#20.png</code> comes 20 times less often. An empty picture named <code>None.png</code> means \
        that the element is missing.</p>").raw("</div><label class=\"many-of\">How many<input data-many inputmode=\"numeric\" value=\"100\"></label>");
    out.raw("<button type=\"button\" class=\"plain\" data-mix>Mix them</button></div>");
    out.raw("<ol class=\"drafts\" data-drafts></ol><progress data-progress max=\"1\" value=\"0\" hidden></progress>");
    out.raw("<p class=\"dim\" data-says role=\"status\"></p><button type=\"button\" class=\"plain\" data-pack hidden>Use these pictures</button></div>");
}

/// The pictures of a folder that was chosen, and what they show.
fn chosen_folder(out: &mut Html, v: &View, folder: &H256, pictures: u64) {
    let path = cid::show_folder(folder);
    out.fill("<div class=\"chosen\"><p><b>{} {}</b> ", &[&count(pictures), if pictures == 1 { "picture" } else { "pictures" }]);
    out.fill("<a href=\"{}/nfts/new\">Start again</a></p><div class=\"strip\">", &[&v.base]);
    for id in 1..=pictures.min(12) {
        // What isn't here comes while somebody looks.
        let _ = v.node.images.lock().unwrap().of_collection(folder, id, v.now);
        out.fill("<span class=\"art\"><img data-art src=\"/ipfs/{}/{}.jpg\" alt=\"\"></span>", &[&path, &format!("{}", id)]);
    }
    out.raw("</div>");
    if let Found::Here(t) = traits_of(v, folder) {
        if !t.elements.is_empty() {
            out.raw("<details><summary>Elements and how rare they are</summary><dl class=\"facts\">");
            for e in &t.elements {
                let mut values: Vec<&(String, u32)> = e.values.iter().collect();
                values.sort_by_key(|x| x.1);
                let list = values.iter().take(40).map(|x| format!("{} {}", x.0, share(x.1, t.items.len()))).collect::<Vec<String>>().join(", ");
                out.fill("<div><dt>{}</dt><dd>{}</dd></div>", &[&e.name, &list]);
            }
            out.raw("</dl></details>");
        }
    }
    out.raw("</div>");
}

fn do_create(v: &View, q: &Fields) -> Result<Done, String> {
    let from = sender(q)?;
    let (folder, pictures) = folder_in(v, q).map_err(|e| format!("{}.", e))?.ok_or("Add pictures first.")?;
    let texts = [q.get("name"), q.get("symbol"), q.get("about")].map(String::from);
    goods::check(&texts)?;
    let p = plan_new(q, folder, pictures).map_err(|e| format!("{}.", e))?;
    let calls = rpc::as_txs(&from, vec![Act::Create(p.clone()).call()]);
    if q.get("sure") == "yes" {
        return Ok(Done::Sent(String::from("/nfts/new"), sent(&rpc::spend(v.node, &calls)?, q.get("from"))));
    }
    let (mut top, mut facts, mut warning) = (Html::new(), Html::new(), Html::new());
    let path = cid::show_folder(&folder);
    top.fill("<div class=\"said-what\"><span class=\"art small\"><img data-art src=\"/ipfs/{}/1.jpg\" alt=\"\"></span><b>{}</b></div>", &[&path, &p.texts[0]]);
    fact(&mut facts, "Symbol", &p.texts[1]);
    if !p.texts[2].is_empty() {
        fact(&mut facts, "Description", &p.texts[2]);
    }
    fact(&mut facts, "Pictures", &count(p.supply));
    let sale = match (p.keep, p.open) {
        (true, _) => String::from("All of them are yours at first"),
        (_, false) => String::from("Not for sale yet"),
        _ if p.price.is_zero() => String::from("Free for everybody"),
        _ => format!("{} each", coins(p.price)),
    };
    fact(&mut facts, "Sale", &sale);
    fact(&mut facts, "Your part of later sales", &percent(p.royalty));
    fact(&mut facts, "Price", &format!("{}, which burns", coins(COLLECTION_PRICE)));
    facts.fill("<div><dt>Folder on IPFS</dt><dd><code>{}</code></dd></div>", &[&path]);
    warning.raw("<div class=\"warn\">Public, and nobody can change or delete it later.").info("This goes for the texts and the pictures. Only \
        use pictures that you may use. You can still change the price of those that nobody has yet.").raw("</div>");
    let form = q.only(&NEW);
    let fields: Vec<(&str, &str)> = form.0.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    confirm(v, &calls, &Question {
        title: "Create this collection?",
        yes: "Create it",
        back: &format!("/nfts/new?{}", form.query()),
        to: "/nfts/new",
        fields: &fields,
        top: &top,
        facts: &facts,
        warning: &warning,
    })
}

/// Takes a picture of a new collection, which is the whole body, or a list of
/// pictures that are to be a folder. create.js calls both.
pub fn take(v: &View, path: &str, body: &[u8]) -> Result<String, String> {
    if path == "upload" {
        let file = v.node.images.lock().unwrap().add(body.to_vec(), v.now)?;
        return Ok(cid::show(&file));
    }
    let j = std::str::from_utf8(body).ok().and_then(crate::json::parse).ok_or("This is no list")?;
    let list = |name: &str| j.get(name).and_then(|l| l.array()).ok_or("The list is incomplete");
    let files: Option<Vec<H256>> = list("pictures")?.iter().map(|p| cid::read(p.str()?)).collect();
    let mut about = Vec::new();
    for item in list("about")? {
        let pair = |p: &crate::json::Json| {
            let p = p.array()?;
            Some((String::from(p.first()?.str()?), String::from(p.get(1)?.str()?)))
        };
        about.push(item.array().and_then(|a| a.iter().map(pair).collect::<Option<Vec<_>>>()).ok_or("The elements are incomplete")?);
    }
    let files = files.ok_or("One of the pictures has no path")?;
    if about.len() != files.len() {
        return Err(String::from("The elements don't fit the pictures"));
    }
    let traits = Traits::new(&about)?;
    let folder = v.node.images.lock().unwrap().pack(&files, &traits, v.now)?;
    Ok(cid::show_folder(&folder))
}

pub fn act(v: &View, path: &str, q: &Fields) -> Done {
    let (at, rest) = path.split_once('/').unwrap_or((path, ""));
    let done = match (path, hex::address(at)) {
        ("new", _) => do_create(v, q),
        (_, Some(at)) if rest == "manage" => do_manage(v, &at, q),
        (_, Some(at)) => rest.parse().map_err(|_| String::from("There is no such NFT.")).and_then(|id| do_one(v, &at, id, q)),
        _ => Err(String::from("There is no such NFT.")),
    };
    done.unwrap_or_else(|why| Done::Again(format!("/nfts/{}", path), why))
}

// For other pages

fn called(v: &View, nft: &Address, id: u64) -> String {
    Thing::read(&v.world, nft, id, v.now).map_or(format!("NFT {}", id), |x| x.title())
}

/// What a transaction does with names and NFTs. None if it goes to a contract that
/// may do something else.
pub fn words(v: &View, act: &Act) -> Option<String> {
    if act.nft().is_some_and(|n| !nft::is_known(&v.world, &n)) {
        return None;
    }
    let name = |id: &u64| names::name(&v.world, *id).map_or(format!("name {}", id), |n| n.show());
    let who = |a: &Address| v.name(a).unwrap_or_else(|| crate::html::short(a));
    let offer = |n: &u64| nft::offer(&v.world, *n).map_or(format!("offer {}", n), |o| format!("the offer of {} for {}", coins(o.amount), called(v, &o.nft, o.id)));
    Some(match act {
        Act::Register { label, years } => format!("Registers {}.yin for {}", label, name_pages::length(*years)),
        Act::Renew { id, years, .. } => format!("Renews {} for {}", name(id), name_pages::length(*years)),
        Act::SetTarget { id, target } => format!("Lets {} stand for {}", name(id), who(target)),
        Act::Choose { id: 0 } => String::from("Goes by no name any more"),
        Act::Choose { id } => format!("Goes by {}", name(id)),
        Act::Create(p) => format!("Creates the collection {} with {}", p.texts[0], if p.supply == 1 { String::from("1 picture") } else { format!("{} pictures", count(p.supply)) }),
        Act::First { nft, id, price } | Act::Buy { nft, id, price } => format!("Buys {} for {}", called(v, nft, *id), coins(*price)),
        Act::GiveFirst { nft, to, ids } => format!("Gives {} pictures of {} to {}", count(ids.len() as u64), nft::collection(&v.world, nft)?.name, who(to)),
        Act::SetSale { price, open: true, .. } => format!("Sells new pictures for {} each", coins(*price)),
        Act::SetSale { .. } => String::from("Ends the sale of new pictures"),
        Act::Allow { nft, id } => format!("Allows the market to move {}", called(v, nft, *id)),
        Act::List { nft, id, price } => format!("Offers {} for sale at {}", called(v, nft, *id), coins(*price)),
        Act::Unlist { nft, id } => format!("Ends the sale of {}", called(v, nft, *id)),
        Act::Offer { nft, id, amount, .. } => format!("Offers {} for {}", coins(*amount), called(v, nft, *id)),
        Act::Accept { offer: n } => format!("Accepts {}", offer(n)),
        Act::TakeBack { offer: n } => format!("Takes back {}", offer(n)),
        Act::Give { nft, to, id, .. } => format!("Gives {} to {}", called(v, nft, *id), who(to)),
        Act::Show { nft, id } => format!("Shows {} as profile picture", called(v, nft, *id)),
        Act::ShowNone => String::from("Shows no profile picture any more"),
    })
}

/// What a transaction did, and the page to go on with.
pub fn told(v: &View, act: &Act, r: &Receipt) -> Option<(String, String)> {
    if act.nft().is_some_and(|n| !nft::is_known(&v.world, &n)) {
        return None;
    }
    let name = |id: &u64| names::name(&v.world, *id).map_or(String::from("The name"), |n| n.show());
    let done = |words: String, to: String| Some((format!("Done. {}", words), to));
    match act {
        Act::Register { label, .. } => done(format!("{}.yin is yours.", label), format!("/names?q={}", label)),
        Act::Renew { id, .. } => done(format!("{} is paid until {}.", name(id), names::name(&v.world, *id).map_or(String::new(), |n| day(n.until))), place(&NAMES, *id)),
        Act::SetTarget { id, .. } => done(format!("{} has its new address.", name(id)), place(&NAMES, *id)),
        Act::Choose { id } => done(format!("You go by {} now.", name(id)), place(&NAMES, *id)),
        Act::Create(p) => {
            // The address of the new collection is in the event about it.
            let at = r.logs.iter().find(|l| l.address == crate::account::COLLECTIONS && l.topics.len() == 3).map(|l| U256::from_be(&l.topics[1]).to_address())?;
            done(format!("{} is there.", p.texts[0]), format!("/nfts/{}", hex::encode0x(&at)))
        }
        Act::First { nft, id, .. } | Act::Buy { nft, id, .. } => done(format!("{} is yours.", called(v, nft, *id)), place(nft, *id)),
        Act::GiveFirst { nft, .. } | Act::SetSale { nft, .. } => done(String::from("The collection has changed."), format!("/nfts/{}", hex::encode0x(nft))),
        Act::Allow { nft, id } => done(format!("The market can move {}.", called(v, nft, *id)), place(nft, *id)),
        Act::List { nft, id, price } => done(format!("{} is for sale at {}.", called(v, nft, *id), coins(*price)), place(nft, *id)),
        Act::Unlist { nft, id } => done(format!("{} isn't for sale any more.", called(v, nft, *id)), place(nft, *id)),
        Act::Offer { nft, id, amount, .. } => done(format!("You offered {} for {}.", coins(*amount), called(v, nft, *id)), place(nft, *id)),
        Act::Accept { .. } => done(String::from("It is sold."), String::from("/nfts/yours")),
        Act::TakeBack { .. } => done(String::from("You have your YIN back."), String::from("/nfts/yours")),
        Act::Give { nft, id, to, .. } => done(format!("{} belongs to {}.", called(v, nft, *id), v.name(to).unwrap_or_else(|| crate::html::short(to))), place(nft, *id)),
        Act::Show { nft, id } => done(String::from("It is your profile picture."), place(nft, *id)),
        Act::ShowNone => done(String::from("Your address shows no picture any more."), String::from("/nfts/yours")),
    }
}
