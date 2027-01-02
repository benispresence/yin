//! The wiki's texts: whether they can be read, their links lead somewhere, and
//! their numbers are those of the code.

use crate::account;
use crate::hex;
use crate::look;
use crate::wiki::{self, Links};

fn all() -> Vec<&'static str> {
    wiki::groups().into_iter().flat_map(|g| g.1).collect()
}

fn text(name: &str) -> String {
    std::fs::read_to_string(format!("{}/wiki/{}.md", env!("CARGO_MANIFEST_DIR"), name)).unwrap()
}

#[test]
fn every_file_is_a_topic_and_every_topic_reads() {
    let mut files: Vec<String> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/wiki"))
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap().replace(".md", ""))
        .collect();
    let mut topics = all();
    files.sort();
    topics.sort();
    assert_eq!(files, topics);
    for name in topics {
        let t = wiki::topic(name).unwrap_or_else(|| panic!("{} can't be read", name));
        assert!(!t.title.is_empty() && !t.about.starts_with('#') && !t.about.starts_with('|'), "{}", name);
        assert!(wiki::named(name) == Some(name) && wiki::topic("nothing").is_none());
        for links in [Links::Pages { base: "", owner: true }, Links::Pages { base: "/ui/x", owner: false }, Links::Wallet] {
            let html = wiki::body(&t, &links).show();
            // Nothing of the marks is left, and everything that opens closes.
            for mark in ["**", "](", "`", "\n## ", "<p></p>", "<p>|", "<p>- ", "<p>1. "] {
                assert!(!html.contains(mark), "{} still has {}", name, mark);
            }
            for tag in ["p", "b", "a", "li", "ul", "ol", "table", "tr", "td", "code", "pre", "button", "h2"] {
                let opens = html.matches(&format!("<{}>", tag)).count() + html.matches(&format!("<{} ", tag)).count();
                assert_eq!(opens, html.matches(&format!("</{}>", tag)).count(), "{} in {}", tag, name);
            }
        }
        // Rows of a table have as many cells as its head.
        for part in t_tables(&text(name)) {
            let cells: Vec<usize> = part.iter().map(|l| l.matches('|').count()).collect();
            assert!(cells.iter().all(|c| *c == cells[0]) && part[1].starts_with("|---"), "a table in {}: {:?}", name, part);
        }
    }
}

fn t_tables(text: &str) -> Vec<Vec<String>> {
    let parts = text.split("\n\n").filter(|p| p.starts_with('|'));
    parts.map(|p| p.trim().lines().map(String::from).collect()).collect()
}

#[test]
fn every_link_leads_somewhere() {
    for name in all() {
        let text = text(name);
        for (words, to) in text.split('[').filter_map(|p| p.split_once("](")).filter_map(|(w, r)| Some((w, r.split_once(')')?.0))) {
            let (page, place) = to.split_once('#').unwrap_or((to, ""));
            if page.starts_with("https://") {
                continue;
            }
            if let Some(page) = page.strip_prefix('/') {
                let known = ["accounts", "mining", "validating", "network", "swap", "meme", "nfts", "names", "stakes", "consensus", "validators"];
                assert!(known.contains(&page), "{}: [{}]({})", name, words, to);
                continue;
            }
            // Without a file, it is a place on the same page.
            let there = if page.is_empty() { name } else { page.strip_suffix(".md").unwrap_or("?") };
            let t = wiki::topic(there).unwrap_or_else(|| panic!("{}: [{}]({})", name, words, to));
            let places: Vec<String> = wiki::headings(&t).into_iter().map(wiki::anchor).collect();
            assert!(place.is_empty() || places.iter().any(|p| p == place), "{}: [{}]({})", name, words, to);
        }
    }
    for page in ["node", "accounts", "mining", "validating", "network", "swap", "meme", "nfts", "names", "stakes", "block", "tx"] {
        assert!(wiki::topic(wiki::about(page)).is_some(), "{}", page);
    }
}

#[test]
fn links_follow_who_reads() {
    let t = wiki::topic("mine").unwrap();
    let owner = wiki::body(&t, &Links::Pages { base: "/ui/x", owner: true }).show();
    let visitor = wiki::body(&t, &Links::Pages { base: "", owner: false }).show();
    let wallet = wiki::body(&t, &Links::Wallet).show();
    assert!(owner.contains("<a href=\"/ui/x/mining\">Mining</a>"));
    // A visitor has no such page, and the wallet has none at all.
    assert!(visitor.contains("<b>Mining</b>") && !visitor.contains("/mining"));
    assert!(wallet.contains("<b>Mining</b>") && wallet.contains("data-value=\"wiki:coins\"") && !wallet.contains("href="));
    let here = wiki::body(&wiki::topic("questions").unwrap(), &Links::Pages { base: "", owner: true }).show();
    assert!(here.contains("href=\"#there-are-no-new-blocks\""));
}

#[test]
fn a_search_finds_topics() {
    let found = wiki::find("Slippage");
    assert!(found.iter().any(|f| f.topic == "swap") && found.iter().any(|f| f.topic == "words"));
    // What has the word in its title or a heading comes first.
    assert_eq!(wiki::find("stake")[0].topic, "stake");
    assert_eq!(wiki::find("start a stake")[0].heading, "Start a stake");
    assert!(wiki::find("").is_empty() && wiki::find("zebra").is_empty());
    assert!(wiki::find("<script>").is_empty());
}

#[test]
fn the_numbers_are_those_of_the_code() {
    let has = |name: &str, what: &str| assert!(text(name).contains(what), "{} doesn't say {}", name, what);
    for a in [
        account::STAKING, account::TIME, account::WYIN, account::ROUTER, account::POSITIONS, account::MEME,
        account::IMAGES, account::NAMES, account::COLLECTIONS, account::MARKET, account::PROFILES,
        account::NEW_IMAGES,
    ] {
        has("addresses", &hex::encode0x(&a));
    }
    has("pictures", &hex::encode0x(&account::IMAGES));
    has("pictures", &hex::encode0x(&account::NEW_IMAGES));
    has("pictures", &hex::encode0x(&account::COLLECTIONS));
    has("pictures", &hex::encode0x(&account::PROFILES));
    has("stake", &format!("1 to {} days", account::MAX_DAYS));
    has("stake", &format!("within {} days", crate::timestake::GRACE_DAYS));
    has("meme", &format!("After {} days", crate::battle::ROUND_DAYS));
    has("meme", &format!("back for {} days", crate::battle::OPEN_DAYS));
    has("blocks", &format!("every {}nd block", crate::rules::EPOCH));
    has("swap", &format!("after {} minutes", crate::trade::PATIENCE / 60));
    has("swap", &format!("0.{}%", crate::market::SYMMETRICAL_FEE / 100));
    has("swap", &format!("0.0{}%", crate::market::SYMMETRICAL_BURN / 100));
    let main = crate::config::Config::mainnet();
    has("contracts", &format!("| Main | {} |", main.chain_id));
    has("blocks", &format!("every {} seconds", main.slot));
    has("fees", &format!("{} million gas", main.gas_limit / 1_000_000));
    for seed in &main.seeds {
        has("network", seed.split(':').next().unwrap());
    }
    // The first staked block
    let first = (1..5000).find(|n| crate::schedule::is_stake(*n, main.transition)).unwrap();
    has("blocks", &format!("Block {} is the first one", crate::html::count(first).replace('\u{202f}', ",")));
}

/// The wallet shows the logo before its program runs, so its page has a copy.
#[test]
fn the_wallets_page_has_the_logo() {
    let page = include_str!("../wallet/web/app.html");
    assert!(page.contains(look::MARK));
}
