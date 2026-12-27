//! The wiki: what Yin is and how to use it, on the node's pages and in the
//! wallet. Its texts are the files in wiki/, in a small part of Markdown:
//! headings, paragraphs, lists, tables, code, notes, links, bold and code in a
//! line. The first line of a file is its title, and the first paragraph says
//! what it is about.

use crate::html::Html;

/// The topics of each group, in the order in which one would read them.
pub fn groups() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("Begin", vec!["yin", "run", "pages", "wallet", "questions"]),
        ("Use Yin", vec!["send", "stake", "swap", "liquidity", "meme", "names", "nfts", "create"]),
        ("Take part", vec!["mine", "validate", "lend"]),
        ("How it works", vec!["blocks", "coins", "fees", "keys", "network", "storage", "pictures", "safety"]),
        ("Build", vec!["contracts", "agents", "addresses"]),
        ("Look up", vec!["words"]),
    ]
}

fn file(topic: &str) -> Option<&'static str> {
    Some(match topic {
        "yin" => include_str!("../wiki/yin.md"),
        "run" => include_str!("../wiki/run.md"),
        "pages" => include_str!("../wiki/pages.md"),
        "wallet" => include_str!("../wiki/wallet.md"),
        "questions" => include_str!("../wiki/questions.md"),
        "send" => include_str!("../wiki/send.md"),
        "stake" => include_str!("../wiki/stake.md"),
        "swap" => include_str!("../wiki/swap.md"),
        "liquidity" => include_str!("../wiki/liquidity.md"),
        "meme" => include_str!("../wiki/meme.md"),
        "names" => include_str!("../wiki/names.md"),
        "nfts" => include_str!("../wiki/nfts.md"),
        "create" => include_str!("../wiki/create.md"),
        "mine" => include_str!("../wiki/mine.md"),
        "validate" => include_str!("../wiki/validate.md"),
        "lend" => include_str!("../wiki/lend.md"),
        "blocks" => include_str!("../wiki/blocks.md"),
        "coins" => include_str!("../wiki/coins.md"),
        "fees" => include_str!("../wiki/fees.md"),
        "keys" => include_str!("../wiki/keys.md"),
        "network" => include_str!("../wiki/network.md"),
        "storage" => include_str!("../wiki/storage.md"),
        "pictures" => include_str!("../wiki/pictures.md"),
        "safety" => include_str!("../wiki/safety.md"),
        "contracts" => include_str!("../wiki/contracts.md"),
        "agents" => include_str!("../wiki/agents.md"),
        "addresses" => include_str!("../wiki/addresses.md"),
        "words" => include_str!("../wiki/words.md"),
        _ => return None,
    })
}

/// The topic that explains a page of the node, by the first part of its path.
pub fn about(page: &str) -> &'static str {
    match page {
        "node" => "pages",
        "accounts" | "send" => "send",
        "mining" => "mine",
        "validating" | "validators" => "validate",
        "network" => "network",
        "swap" => "swap",
        "meme" => "meme",
        "nfts" => "nfts",
        "names" => "names",
        "stake" | "stakes" => "stake",
        "consensus" | "block" | "blocks" => "blocks",
        "tx" | "pending" => "fees",
        _ => "",
    }
}

/// A topic's name as it is in the groups. None if there is no such topic.
pub fn named(topic: &str) -> Option<&'static str> {
    groups().into_iter().flat_map(|g| g.1).find(|n| *n == topic)
}

/// Whether a page of a node is only for its owner.
fn is_private(page: &str) -> bool {
    matches!(page.trim_start_matches('/'), "accounts" | "mining" | "validating" | "network")
}

/// Where a link of the wiki leads, which depends on where it is shown.
pub enum Links<'a> {
    /// To the node's pages, after this prefix. A visitor doesn't have all of them.
    Pages { base: &'a str, owner: bool },
    /// To another screen of the wallet, which shows nothing from elsewhere
    #[allow(dead_code)]
    Wallet,
}

pub struct Topic {
    pub title: String,
    /// What it is about, in a sentence or two.
    pub about: &'static str,
    rest: &'static str,
}

pub fn topic(name: &str) -> Option<Topic> {
    let text = file(name)?;
    let (title, text) = text.strip_prefix("# ")?.split_once('\n')?;
    let (about, rest) = text.trim_start().split_once("\n\n")?;
    Some(Topic { title: printed(title.trim()), about, rest })
}

/// The first sentence of what a topic is about, without marks.
pub fn first(about: &str) -> String {
    let all = plain(about);
    match all.split_once(". ") {
        Some((one, _)) => format!("{}.", one),
        None => all,
    }
}

/// Lines of a paragraph as one.
pub fn flow(text: &str) -> String {
    text.split_whitespace().collect::<Vec<&str>>().join(" ")
}

/// The name of a heading in a link: its letters and digits, with hyphens.
pub fn anchor(heading: &str) -> String {
    let mut out = String::new();
    for c in heading.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == ' ' || c == '-' {
            out.push('-');
        }
    }
    out
}

/// The quotes and apostrophes that a printed text has. In the files they are plain.
pub fn printed(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut last = ' ';
    for c in text.chars() {
        // One that opens comes after a space or a bracket.
        let opens = matches!(last, ' ' | '(' | '\u{201c}');
        out.push(match c {
            '"' if opens => '\u{201c}',
            '"' => '\u{201d}',
            '\'' if !opens => '\u{2019}',
            other => other,
        });
        last = c;
    }
    out
}

/// The parts of a text that a mark on both sides sets apart, in turns: outside,
/// inside, outside, and so on.
fn turns<'t>(text: &'t str, mark: &str) -> Vec<&'t str> {
    text.split(mark).collect()
}

/// A line with bold parts, code and links.
fn line(out: &mut Html, text: &str, links: &Links) {
    for (i, part) in turns(text, "`").into_iter().enumerate() {
        if i % 2 == 1 {
            out.fill("<code>{}</code>", &[part]);
            continue;
        }
        for (k, part) in turns(&printed(part), "**").into_iter().enumerate() {
            // Bold can begin before a piece of code and end after it, but no text needs that.
            if k % 2 == 1 {
                out.raw("<b>");
            }
            linked(out, part, links);
            if k % 2 == 1 {
                out.raw("</b>");
            }
        }
    }
}

fn linked(out: &mut Html, text: &str, links: &Links) {
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        let found = after.split_once("](").and_then(|(words, more)| more.split_once(')').map(|(to, more)| (words, to, more)));
        let (words, to, more) = match found {
            Some(f) => f,
            None => break,
        };
        out.text(before);
        link(out, words, to, links);
        rest = more;
    }
    out.text(rest);
}

fn link(out: &mut Html, words: &str, to: &str, links: &Links) {
    // Another topic is a file next to this one, so the links also work where the files are.
    let (page, place) = to.split_once('#').unwrap_or((to, ""));
    let topic = page.strip_suffix(".md");
    match (links, topic) {
        (Links::Pages { .. }, None) if page.is_empty() => out.fill("<a href=\"#{}\">{}</a>", &[place, words]),
        (Links::Pages { base, .. }, Some(t)) if place.is_empty() => out.fill("<a href=\"{}/wiki/{}\">{}</a>", &[base, t, words]),
        (Links::Pages { base, .. }, Some(t)) => out.fill("<a href=\"{}/wiki/{}#{}\">{}</a>", &[base, t, place, words]),
        (Links::Pages { owner: false, .. }, None) if is_private(to) => out.fill("<b>{}</b>", &[words]),
        (Links::Pages { base, .. }, None) if to.starts_with('/') => out.fill("<a href=\"{}{}\">{}</a>", &[base, to, words]),
        (Links::Pages { .. }, None) => out.fill("<a href=\"{}\" rel=\"noreferrer\">{}</a>", &[to, words]),
        (Links::Wallet, Some(t)) => out.fill("<button class=\"quiet\" data-do=\"go\" data-value=\"wiki:{}\">{}</button>", &[t, words]),
        (Links::Wallet, None) if to.starts_with("https://") => out.fill("{} (<code>{}</code>)", &[words, to]),
        (Links::Wallet, None) if page.is_empty() => out.text(words),
        // A page of a node
        (Links::Wallet, None) => out.fill("<b>{}</b>", &[words]),
    };
}

fn cells(row: &str) -> Vec<&str> {
    row.trim().trim_matches('|').split('|').map(|c| c.trim()).collect()
}

/// The number that a line of a list with numbers begins with, and what follows.
fn step(text: &str) -> Option<&str> {
    let (n, rest) = text.split_once(". ")?;
    if !n.is_empty() && n.len() < 3 && n.bytes().all(|b| b.is_ascii_digit()) { Some(rest) } else { None }
}

/// Which list a line begins an entry of, and the entry.
fn entry(text: &str) -> Option<(bool, &str)> {
    match text.strip_prefix("- ") {
        Some(rest) => Some((false, rest)),
        None => step(text).map(|rest| (true, rest)),
    }
}

fn list(out: &mut Html, lines: &[&str], links: &Links) {
    let steps = entry(lines[0]).is_some_and(|e| e.0);
    out.raw(if steps { "<ol class=\"how\">" } else { "<ul>" });
    let mut held = String::new();
    let mut put = |held: &mut String| {
        if !held.is_empty() {
            out.raw("<li>");
            line(out, &flow(held), links);
            out.raw("</li>");
            held.clear();
        }
    };
    for l in lines {
        match entry(l) {
            Some((_, rest)) => {
                put(&mut held);
                held.push_str(rest);
            }
            None => {
                held.push(' ');
                held.push_str(l);
            }
        }
    }
    put(&mut held);
    out.raw(if steps { "</ol>" } else { "</ul>" });
}

fn table(out: &mut Html, lines: &[&str], links: &Links) {
    out.raw("<div class=\"scroll\"><table><thead><tr>");
    for c in cells(lines[0]) {
        out.raw("<th>");
        line(out, c, links);
        out.raw("</th>");
    }
    out.raw("</tr></thead><tbody>");
    for l in lines.iter().skip(2) {
        out.raw("<tr>");
        for c in cells(l) {
            out.raw("<td>");
            line(out, c, links);
            out.raw("</td>");
        }
        out.raw("</tr>");
    }
    out.raw("</tbody></table></div>");
}

/// The headings of a topic, for its table of contents.
pub fn headings(t: &Topic) -> Vec<&'static str> {
    let mut code = false;
    let mut out = Vec::new();
    for l in t.rest.lines() {
        if l.starts_with("```") {
            code = !code;
        } else if let (false, Some(h)) = (code, l.strip_prefix("## ")) {
            out.push(h);
        }
    }
    out
}

/// The text of a topic after its title.
pub fn body(t: &Topic, links: &Links) -> Html {
    let mut out = Html::new();
    out.raw("<p class=\"lead\">");
    line(&mut out, &flow(t.about), links);
    out.raw("</p>");
    let lines: Vec<&str> = t.rest.lines().collect();
    let mut at = 0;
    while at < lines.len() {
        let l = lines[at];
        if l.trim().is_empty() {
            at += 1;
            continue;
        }
        if l.starts_with("```") {
            let end = (at + 1..lines.len()).find(|i| lines[*i].starts_with("```")).unwrap_or(lines.len());
            out.raw("<pre tabindex=\"0\"><code>").text(&lines[at + 1..end].join("\n")).raw("</code></pre>");
            at = end + 1;
            continue;
        }
        if let Some(h) = l.strip_prefix("## ") {
            out.fill("<h2 id=\"{}\">{}</h2>", &[&anchor(h), &printed(h)]);
            at += 1;
            continue;
        }
        // The rest goes on until an empty line.
        let end = (at..lines.len()).find(|i| lines[*i].trim().is_empty()).unwrap_or(lines.len());
        let part = &lines[at..end];
        if l.starts_with('|') {
            table(&mut out, part, links);
        } else if entry(l).is_some() {
            list(&mut out, part, links);
        } else if l.starts_with("> ") {
            let text: Vec<&str> = part.iter().map(|l| l.trim_start_matches('>').trim()).collect();
            out.raw("<p class=\"warn\">");
            line(&mut out, &flow(&text.join(" ")), links);
            out.raw("</p>");
        } else {
            out.raw("<p>");
            line(&mut out, &flow(&part.join(" ")), links);
            out.raw("</p>");
        }
        at = end;
    }
    out
}

/// A text without its marks, to search in.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    // Of a link, only its words count, and none of one that says just "More".
    while let Some((before, after)) = rest.split_once("](") {
        out.push_str(["More", "How", "Why"].iter().find_map(|w| before.strip_suffix(w)?.strip_suffix('[')).unwrap_or(before));
        rest = after.split_once(')').map_or("", |x| x.1);
    }
    out.push_str(rest);
    let kept: String = out.chars().filter(|c| !matches!(c, '[' | ']' | '*' | '`' | '#' | '>' | '|')).collect();
    printed(&flow(&kept))
}

/// Where a search finds something: the topic, the heading that it is under (empty
/// for the beginning), and the words around it.
pub struct Found {
    pub topic: &'static str,
    pub heading: &'static str,
    pub words: String,
}

/// Looks for a text in all topics. Those that have it in their title or a heading
/// come first.
pub fn find(wanted: &str) -> Vec<Found> {
    let words: Vec<String> = wanted.split_whitespace().map(|w| w.to_ascii_lowercase()).take(8).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has = |text: &str| {
        let text = text.to_ascii_lowercase();
        words.iter().all(|w| text.contains(w.as_str()))
    };
    let (mut first, mut second) = (Vec::new(), Vec::new());
    for (_, names) in groups() {
        for name in names {
            let t = match topic(name) {
                Some(t) => t,
                None => continue,
            };
            // The part before the first heading, and then one for each heading.
            let mut parts: Vec<(&'static str, String)> = vec![("", plain(t.about))];
            for (i, part) in t.rest.split("\n## ").enumerate() {
                let part = if i == 0 { part.strip_prefix("## ").unwrap_or(part) } else { part };
                let titled = i > 0 || t.rest.starts_with("## ");
                let (h, text) = if titled { part.split_once('\n').unwrap_or((part, "")) } else { ("", part) };
                parts.push((h, plain(text)));
            }
            let mut best: Option<(bool, Found)> = None;
            for (h, text) in parts {
                let named = has(h) || (h.is_empty() && has(&t.title));
                if (named || has(&text)) && best.as_ref().is_none_or(|b| named && !b.0) {
                    best = Some((named, Found { topic: name, heading: h, words: around(&text, &words[0]) }));
                }
            }
            match best {
                Some((true, f)) => first.push(f),
                Some((false, f)) => second.push(f),
                None => {}
            }
        }
    }
    first.append(&mut second);
    first
}

/// Some words before and after a place in a text.
fn around(text: &str, wanted: &str) -> String {
    let all: Vec<&str> = text.split(' ').collect();
    let at = all.iter().position(|w| w.to_ascii_lowercase().contains(wanted)).unwrap_or(0);
    let begin = at.saturating_sub(8);
    let end = (begin + 28).min(all.len());
    let cut = |yes: bool| if yes { "… " } else { "" };
    format!("{}{}{}", cut(begin > 0), all[begin..end].join(" "), if end < all.len() { " …" } else { "" })
}
