//! The node's pages in a browser: a block explorer for everyone who can reach
//! the RPC port, and control pages for the node's owner.
//!
//! The control pages are under /ui/ and a secret of 32 hexadecimal digits that
//! the node prints when it starts. Web pages and other people don't know it, so
//! they can't make requests in the owner's name. There are no cookies. Every
//! page is made here, and works without its script, which only keeps the
//! numbers fresh.

mod control;
mod explorer;
mod meme;
mod names;
mod nfts;
mod pools;
mod stakes;
mod swap;
mod validating;
mod wiki;

use crate::account::Address;
use crate::html::{self, Html};
use crate::node::Node;
use crate::look::{icon, MARK};
use crate::state::World;
use crate::{chain, goods, hex, images, nft};
use std::sync::Arc;

const CSS: &str = include_str!("base.css");
const NODE_CSS: &str = include_str!("node.css");
const SCRIPT: &str = include_str!("live.js");
const MORPH: &str = include_str!("morph.js");
const WALLET_SCRIPT: &str = include_str!("wallet.js");
const UPLOAD: &str = include_str!("upload.js");
const CREATE: &str = include_str!("create.js");
const TIPS: &str = include_str!("tips.js");
const ALIVE: &str = include_str!("alive.js");

pub struct Reply {
    pub status: &'static str,
    pub kind: &'static str,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// A page: its title and what is in it. None if there is no such thing.
type Page = Option<(String, Html)>;

/// The fields of a form or a query.
pub struct Fields(Vec<(String, String)>);

impl Fields {
    pub fn read(text: &str) -> Fields {
        let mut out = Vec::new();
        for pair in text.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            out.push((decode(k), decode(v)));
        }
        Fields(out)
    }

    pub fn get(&self, name: &str) -> &str {
        self.0.iter().find(|f| f.0 == name).map_or("", |f| f.1.trim())
    }

    pub fn number(&self, name: &str) -> Option<u64> {
        self.get(name).parse().ok()
    }

    pub fn set(&mut self, name: &str, value: &str) {
        self.0.retain(|f| f.0 != name);
        self.0.push((String::from(name), String::from(value)));
    }

    /// Only these fields, without those that are empty.
    pub fn only(&self, names: &[&str]) -> Fields {
        let kept = names.iter().filter(|n| !self.get(n).is_empty());
        Fields(kept.map(|n| (String::from(*n), String::from(self.get(n)))).collect())
    }

    /// The fields as a query.
    pub fn query(&self) -> String {
        let one = |f: &(String, String)| format!("{}={}", encode(&f.0), encode(&f.1));
        self.0.iter().map(one).collect::<Vec<String>>().join("&")
    }
}

/// Reads a form that brings a picture. The node keeps the file, and the form then
/// has its path in the field `image`, or in `wrong-picture` why it doesn't work.
fn in_parts(node: &Node, body: &[u8]) -> Fields {
    let find = |from: usize, what: &[u8]| body.get(from..)?.windows(what.len()).position(|w| w == what).map(|i| from + i);
    let mut out = Fields(Vec::new());
    let line = match find(0, b"\r\n").filter(|n| (3..=100).contains(n)) {
        Some(n) => body[..n].to_vec(),
        None => return out,
    };
    let mark = [b"\r\n", &line[..]].concat();
    let mut at = line.len() + 2;
    // Each part has lines about it, an empty line, and what it is.
    while let (Some(begin), Some(end)) = (find(at, b"\r\n\r\n"), find(at, &mark)) {
        if begin + 4 > end || out.0.len() > 100 {
            break;
        }
        let about = String::from_utf8_lossy(&body[at..begin]).into_owned();
        let what = &body[begin + 4..end];
        let name = about.split("; name=\"").nth(1).and_then(|t| t.split('"').next()).unwrap_or("");
        if !about.contains("; filename=\"") {
            out.0.push((String::from(name), String::from_utf8_lossy(what).into_owned()));
        } else if !what.is_empty() {
            let kept = images::offer(node, what.to_vec());
            match kept {
                Ok(file) => out.set("image", &crate::cid::show(&file)),
                Err(why) => out.set("wrong-picture", why),
            }
        }
        at = end + mark.len() + 2;
    }
    out
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let digits = if bytes[i] == b'%' { bytes.get(i + 1..i + 3) } else { None };
        match digits.and_then(|d| std::str::from_utf8(d).ok()).and_then(hex::decode) {
            Some(b) => {
                out.push(b[0]);
                i += 3;
            }
            None => {
                out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Encodes text for a query.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Who is looking, and at what.
pub struct View<'a> {
    pub node: &'a Arc<Node>,
    /// What comes before every path: nothing, or the owner's secret prefix.
    pub base: String,
    pub owner: bool,
    pub now: u64,
    /// The state after the latest block.
    pub world: World,
    /// The owner's accounts and their names.
    own: Vec<(Address, String)>,
}

impl<'a> View<'a> {
    /// Whether an account is one of the owner's.
    pub fn is_own(&self, a: &Address) -> bool {
        self.own.iter().any(|o| o.0 == *a)
    }

    /// Reads an address, or a name that stands for one.
    pub fn who(&self, text: &str) -> Option<Address> {
        hex::address(text).or_else(|| crate::names::resolve(&self.world, &goods::label(text).ok()?, self.now))
    }

    /// A name for an address: the one that this node knows, or the one that it
    /// goes by.
    fn name(&self, a: &Address) -> Option<String> {
        if let Some((_, name)) = self.own.iter().find(|o| o.0 == *a) {
            return Some(name.clone());
        }
        let known = match hex::encode(a).as_str() {
            "0000000000000000000000000000000000000946" => "Validators' stakes",
            "0000000000000000000000000000000000000947" => "Stakes",
            "0000000000000000000000000000000000000948" => "YIN burner",
            "0000000000000000000000000000000000000949" => "Wrapped YIN",
            "000000000000000000000000000000000000094a" => "Symmetrical pools",
            "000000000000000000000000000000000000094b" => "Asymmetrical pools",
            "000000000000000000000000000000000000094c" => "Swap",
            "000000000000000000000000000000000000094d" => "Liquidity positions",
            "000000000000000000000000000000000000094e" => "Swap prices",
            "000000000000000000000000000000000000094f" => "Meme",
            "0000000000000000000000000000000000000950" => "Token images",
            "0000000000000000000000000000000000000951" => "Names",
            "0000000000000000000000000000000000000952" => "Collections",
            "0000000000000000000000000000000000000953" => "NFT market",
            "0000000000000000000000000000000000000954" => "Profile pictures",
            "0000000000000000000000000000000000000955" => "Collections' code",
            "ca11bde05977b3631167028862be2a173976ca11" => "Multicall3",
            "4e59b44847b379578588920ca78fbf26c0b4956c" => "CREATE2 factory",
            "81413f0cf12e9b6a49b1d0439e081c577d57ffff" => "Deadline check",
            "fed470e68fb8ee9deb95ae7fb395417536707e87" => "New meme pictures",
            _ => return crate::names::of(&self.world, a, self.now).map(|l| format!("{}.yin", l)),
        };
        Some(String::from(known))
    }

    /// The picture of an address: the one that it shows, or else its stones.
    pub fn face(&self, a: &Address, class: &'static str) -> Html {
        let mut out = Html::new();
        match nft::profile(&self.world, a) {
            Some((at, id)) => {
                let id = format!("{}", id);
                out.fill("<img class=\"{} face\" data-art src=\"/picture/{}/{}\" alt=\"\">", &[class, &hex::encode0x(&at), &id]);
            }
            None => {
                out.add(&html::position(a, class));
            }
        }
        out
    }

    /// A link to an account, with its picture.
    fn account(&self, a: &Address) -> Html {
        let mut out = Html::new();
        let full = hex::encode0x(a);
        out.fill("<a class=\"who\" href=\"{}/address/{}\" title=\"{}\">", &[&self.base, &full, &full]);
        out.add(&self.face(a, "seat"));
        match self.name(a) {
            Some(n) => out.fill("<span>{}</span></a>", &[&n]),
            None => out.fill("<span class=\"mono\">{}</span></a>", &[&html::short(a)]),
        };
        out
    }
}

fn layout(v: &View, title: &str, path: &str, main: &Html, said: &Fields) -> String {
    let mut p = Html::new();
    let name = v.node.chain.lock().unwrap().config.name.clone();
    p.raw("<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">");
    p.raw("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    p.raw("<meta name=\"color-scheme\" content=\"light dark\">");
    p.fill("<title>{} – Yin</title>", &[title]);
    p.raw("<link rel=\"icon\" href=\"/ui/mark.svg\"><link rel=\"stylesheet\" href=\"/ui/style.css\">");
    p.raw("<link rel=\"preload\" as=\"font\" type=\"font/woff2\" crossorigin href=\"/ui/fonts/wide.woff2\">");
    p.raw("<script src=\"/ui/alive.js\"></script>");
    p.raw("<script type=\"module\" src=\"/ui/live.js\"></script><script type=\"module\" src=\"/ui/tips.js\"></script>");
    p.fill("</head><body><header class=\"top\"><a class=\"brand\" href=\"{}/\">", &[&v.base]).raw(MARK);
    p.raw("Yin</a>");
    if name != "mainnet" {
        p.fill("<span class=\"net\">{} network</span>", &[&name]);
    }
    p.fill("<form class=\"find\" action=\"{}/search\" role=\"search\">", &[&v.base]).raw(icon("search"));
    p.raw("<input name=\"q\" aria-label=\"Search\" placeholder=\"Block, transaction, address or name\" autocomplete=\"off\" ");
    p.raw("spellcheck=\"false\"></form>");
    let first = path.split('/').nth(1).unwrap_or("");
    // From a page, the wiki opens where it explains that page.
    let about = crate::wiki::about(first);
    let to = if about.is_empty() { String::from("wiki") } else { format!("wiki/{}", about) };
    let current = if first == "wiki" { "page" } else { "false" };
    p.fill("<a class=\"help\" href=\"{}/{}\" aria-current=\"{}\">", &[&v.base, &to, current]).raw(icon("wiki"));
    p.raw("Wiki</a></header><nav class=\"rail\">");
    let here = match first {
        "block" => "blocks",
        "stake" => "stakes",
        "validators" if v.owner => "validating",
        other => other,
    };
    let mut link = |to: &str, label: &str, picture: &str| {
        let current = if here == to { "page" } else { "false" };
        p.fill("<a href=\"{}/{}\" aria-current=\"{}\">", &[&v.base, to, current]).raw(icon(picture));
        p.fill("<span>{}</span></a>", &[label]);
    };
    if v.owner {
        link("node", "My node", "node");
        link("accounts", "Accounts", "accounts");
        link("mining", "Mining", "mining");
        link("validating", "Validating", "validating");
        link("network", "Network", "network");
    }
    link("", "Explorer", "search");
    if !v.owner {
        link("blocks", "Blocks", "block");
    }
    link("swap", "Swap", "swap");
    link("meme", "Meme", "meme");
    link("nfts", "NFTs", "nfts");
    link("names", "Names", "names");
    link("stakes", "Stake", "stake");
    if !v.owner {
        link("validators", "Validators", "validating");
    }
    link("consensus", "Consensus", "consensus");
    p.raw("</nav><main>");
    for (field, class) in [("done", "good"), ("problem", "bad")] {
        if !said.get(field).is_empty() {
            p.fill("<p class=\"said {}\" role=\"status\">{}</p>", &[class, said.get(field)]);
        }
    }
    p.add(main);
    p.raw("</main><footer>");
    p.fill("<span>{}</span><a href=\"/openrpc.json\">JSON-RPC methods</a>", &[crate::rpc::VERSION]);
    p.raw("</footer></body></html>");
    p.show()
}

fn found(kind: &'static str, body: String) -> Reply {
    Reply { status: "200 OK", kind, location: None, body: body.into_bytes() }
}

fn go(to: String) -> Reply {
    Reply { status: "303 See Other", kind: "text/plain", location: Some(to), body: Vec::new() }
}

/// The fonts of the pages. fonts/LICENSE says whose they are.
fn font(name: &str) -> Option<Reply> {
    let body = match name {
        "wide.woff2" => include_bytes!("fonts/wide.woff2").to_vec(),
        "mono.woff2" => include_bytes!("fonts/mono.woff2").to_vec(),
        "tech.woff2" => include_bytes!("fonts/tech.woff2").to_vec(),
        "serif.woff2" => include_bytes!("fonts/serif.woff2").to_vec(),
        "LICENSE" => return Some(found("text/plain; charset=utf-8", String::from(include_str!("fonts/LICENSE")))),
        _ => return None,
    };
    Some(Reply { status: "200 OK", kind: FONT, location: None, body })
}

/// Fonts are the only thing here that browsers may keep.
pub const FONT: &str = "font/woff2";

/// Splits the owner's prefix off a path. None if the secret is wrong.
fn owner_path<'p>(node: &Node, path: &'p str) -> Option<(String, &'p str)> {
    let secret = node.setup.control.as_ref()?;
    let rest = path.strip_prefix("/ui/")?;
    let (given, _) = rest.split_once('/').unwrap_or((rest, ""));
    // Comparing hashes tells nothing about how much of a guess was right.
    let hash = |s: &str| crate::crypto::keccak::keccak256(s.as_bytes());
    if hash(given) != hash(secret) {
        return None;
    }
    let base = format!("/ui/{}", secret);
    Some((base, &path[4 + given.len()..]))
}

fn view<'a>(node: &'a Arc<Node>, base: String, owner: bool) -> View<'a> {
    let mut own = Vec::new();
    if owner {
        for a in node.accounts.lock().unwrap().iter() {
            own.push((a.signer.account(), a.name.clone()));
        }
    }
    let world = node.chain.lock().unwrap().head_world().clone();
    View { node, base, owner, now: chain::now(), world, own }
}

/// Answers a GET request.
pub fn get(node: &Arc<Node>, target: &str) -> Reply {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    match path {
        "/ui/style.css" => return found("text/css; charset=utf-8", format!("{}{}", CSS, NODE_CSS)),
        "/ui/live.js" => return found("text/javascript; charset=utf-8", String::from(SCRIPT)),
        "/ui/morph.js" => return found("text/javascript; charset=utf-8", String::from(MORPH)),
        "/ui/wallet.js" => return found("text/javascript; charset=utf-8", String::from(WALLET_SCRIPT)),
        "/ui/upload.js" => return found("text/javascript; charset=utf-8", String::from(UPLOAD)),
        "/ui/create.js" => return found("text/javascript; charset=utf-8", String::from(CREATE)),
        "/ui/tips.js" => return found("text/javascript; charset=utf-8", String::from(TIPS)),
        "/ui/alive.js" => return found("text/javascript; charset=utf-8", String::from(ALIVE)),
        "/ui/mark.svg" => {
            return found("image/svg+xml", MARK.replacen("<svg ", "<svg xmlns=\"http://www.w3.org/2000/svg\" ", 1));
        }
        _ => {}
    }
    if let Some(r) = path.strip_prefix("/ui/fonts/").and_then(font) {
        return r;
    }
    let (base, path, owner) = match owner_path(node, path) {
        Some((base, "")) => return go(format!("{}/node", base)),
        Some((base, rest)) => (base, rest, true),
        None => (String::new(), path, false),
    };
    let v = view(node, base, owner);
    let fields = Fields::read(query);
    if path == "/search" {
        if let Some(to) = explorer::search(&v, fields.get("q")) {
            return go(format!("{}{}", v.base, to));
        }
    }
    let page = match if owner { control::page(&v, path, &fields) } else { None } {
        Some(p) => Some(p),
        None => explorer::page(&v, path, &fields),
    };
    match page {
        Some((title, main)) => found("text/html; charset=utf-8", layout(&v, &title, path, &main, &fields)),
        None => {
            let mut main = Html::new();
            main.raw("<section class=\"band\">").titled("h1", "Nothing here", "This node knows no such block, \
                transaction, address or page. If it is new, the node may not have it yet.").raw("</section>");
            let body = layout(&v, "Nothing here", path, &main, &fields).into_bytes();
            Reply { status: "404 Not Found", kind: "text/html; charset=utf-8", location: None, body }
        }
    }
}

/// Answers a form. Only the owner has any.
pub fn post(node: &Arc<Node>, path: &str, body: &[u8]) -> Reply {
    let (base, path) = match owner_path(node, path) {
        Some(p) => p,
        None => {
            return Reply {
                status: "403 Forbidden",
                kind: "text/plain; charset=utf-8",
                location: None,
                body: b"Open the address that the node printed when it started.".to_vec(),
            };
        }
    };
    // What create.js sends isn't a form.
    if let Some(what @ ("upload" | "pack")) = path.strip_prefix("/nfts/") {
        let (status, body) = match nfts::take(&view(node, base, true), what, body) {
            Ok(place) => ("200 OK", place),
            Err(why) => ("400 Bad Request", why),
        };
        return Reply { status, kind: "text/plain; charset=utf-8", location: None, body: body.into_bytes() };
    }
    // With a file in it, a form comes in parts.
    let fields = if body.starts_with(b"--") { in_parts(node, body) } else { Fields::read(&String::from_utf8_lossy(body)) };
    let v = view(node, base, true);
    match control::act(&v, path, &fields) {
        control::Done::Page(title, main) => {
            found("text/html; charset=utf-8", layout(&v, &title, path, &main, &Fields(Vec::new())))
        }
        control::Done::Go(to, what) => go(format!("{}{}?done={}", v.base, to, encode(&what))),
        control::Done::Sent(to, fields) => go(format!("{}{}?{}", v.base, to, fields.query())),
        control::Done::Again(to, why) => {
            // What was hidden in a review belongs to that review.
            let own = |f: &&(String, String)| !["sure", "limit", "plan", "done", "problem", "wrong-picture"].contains(&f.0.as_str());
            let kept = fields.0.iter().filter(own).map(|(k, x)| format!("{}={}&", encode(k), encode(x)));
            go(format!("{}{}?{}problem={}", v.base, to, kept.collect::<String>(), encode(&why)))
        }
        control::Done::Failed(to, why) => go(format!("{}{}?problem={}", v.base, to, encode(&why))),
    }
}
