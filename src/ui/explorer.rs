//! The block explorer.

use super::{meme, names, nfts, stakes, swap, wiki, Fields, Page, View};
use crate::account::{Address, COLLECTIONS, EXPIRY_VERIFIER, IMAGES, MARKET, MEME, NAMES, NEW_IMAGES, POSITIONS, PROFILES, ROUTER};
use crate::battle;
use crate::chain::{next_base_fee, Entry, PATIENCE};
use crate::history;
use crate::html::{about, ago, count, date, short, units, Html};
use crate::look::MARK;
use crate::meme::{did, Act};
use crate::state::Account;
use crate::trade::{Call, Swap};
use crate::trie::H256;
use crate::tx::{Tx, MODE_PROOF, MODE_SENDER, MODE_VERIFY};
use crate::u256::U256;
use crate::timestake::{self, Totals};
use crate::{goods, hex, rpc, schedule, shares, stake};
use std::sync::Arc;

/// The board of recent blocks has 19 columns, as a Go board does.
const COLUMNS: u64 = 19;
const ROWS: u64 = 7;
/// How many heights to come the board shows.
const AHEAD: u64 = 5;
const LISTED: usize = 25;

pub fn page(v: &View, path: &str, q: &Fields) -> Page {
    if let Some(rest) = path.strip_prefix("/swap").filter(|r| r.is_empty() || r.starts_with('/')) {
        return swap::page(v, rest.trim_matches('/'), q);
    }
    if let Some(rest) = path.strip_prefix("/meme").filter(|r| r.is_empty() || r.starts_with('/')) {
        return meme::page(v, rest.trim_matches('/'), q);
    }
    if let Some(rest) = path.strip_prefix("/nfts").filter(|r| r.is_empty() || r.starts_with('/')) {
        return nfts::page(v, rest.trim_matches('/'), q);
    }
    if let Some(rest) = path.strip_prefix("/wiki").filter(|r| r.is_empty() || r.starts_with('/')) {
        return wiki::page(v, rest.trim_matches('/'), q);
    }
    let mut parts = path.trim_matches('/').split('/');
    let (kind, what) = (parts.next().unwrap_or(""), parts.next());
    if parts.next().is_some() {
        return None;
    }
    match (kind, what) {
        ("", None) => Some(home(v)),
        ("blocks", None) => Some(blocks(v, q)),
        ("block", Some(b)) => block(v, b),
        ("tx", Some(h)) => transaction(v, &hex::hash(h)?),
        ("address", Some(a)) => address(v, &hex::address(a)?, q),
        ("validators", None) => Some(validators(v, q)),
        ("stakes", None) => Some((String::from("Stake"), stakes::page(v, q))),
        ("stake", Some(id)) => Some((format!("Stake {}", id), stakes::one(v, id.parse().ok()?)?)),
        ("names", None) => names::page(v, q),
        ("consensus", None) => Some(consensus(v)),
        ("pending", None) => Some(pending(v)),
        _ => None,
    }
}

/// Where a search leads.
pub fn search(v: &View, text: &str) -> Option<String> {
    let text = text.trim();
    let digits: String = text.chars().filter(|c| !matches!(c, ',' | ' ' | '\u{202f}')).collect();
    let chain = v.node.chain.lock().unwrap();
    if let Ok(n) = digits.parse::<u64>() {
        return chain.at(n).map(|_| format!("/block/{}", n));
    }
    if let Some(a) = hex::address(text) {
        return Some(format!("/address/{}", hex::encode0x(&a)));
    }
    let h = match hex::hash(text) {
        Some(h) => h,
        None => {
            // A name leads to its address, or to where it can be registered.
            drop(chain);
            let label = goods::label(text).ok()?;
            return Some(match v.who(&label) {
                Some(a) => format!("/address/{}", hex::encode0x(&a)),
                None => format!("/names?q={}", label),
            });
        }
    };
    if chain.find_tx(&h).is_some() || chain.pool.get(&h).is_some() {
        return Some(format!("/tx/{}", hex::encode0x(&h)));
    }
    chain.entry(&h).map(|_| format!("/block/{}", hex::encode0x(&h)))
}

fn kind_name(e: &Entry) -> &'static str {
    match (e.block.header.number, e.block.header.is_stake()) {
        (0, _) => "Genesis",
        (_, true) => "Staked",
        (_, false) => "Mined",
    }
}

fn stone(e: &Entry) -> &'static str {
    if e.block.header.is_stake() { "white" } else { "black" }
}

fn percent(ppm: u64) -> String {
    format!("{}.{:02}%", ppm / 10_000, ppm % 10_000 / 100)
}

/// A price per gas, in gwei.
pub fn gwei(v: U256) -> String {
    format!("{} gwei", about(v, 9, 3))
}

fn board(v: &View, head: u64) -> Html {
    let cells = COLUMNS * ROWS;
    let first = (head + AHEAD + 1).saturating_sub(cells);
    let (w, h) = (20 * COLUMNS, 20 * ROWS);
    let mut out = Html::new();
    out.fill("<svg class=\"board\" viewBox=\"0 0 {} {}\" role=\"img\" ", &[&format!("{}", w), &format!("{}", h)]);
    out.raw("aria-label=\"The latest blocks as stones: black for mined, white for staked\"><path class=\"grid\" d=\"");
    for c in 0..COLUMNS {
        out.fill("M{} 10V{}", &[&format!("{}", 10 + 20 * c), &format!("{}", h - 10)]);
    }
    for r in 0..ROWS {
        out.fill("M10 {}H{}", &[&format!("{}", 10 + 20 * r), &format!("{}", w - 10)]);
    }
    out.raw("\"/>");
    let chain = v.node.chain.lock().unwrap();
    for i in 0..cells {
        let n = first + i;
        let at = [format!("{}", 10 + 20 * (i % COLUMNS)), format!("{}", 10 + 20 * (i / COLUMNS))];
        match chain.at(n) {
            Some(e) => {
                let number = format!("{}", n);
                out.fill("<a href=\"{}/block/{}\">", &[&v.base, &number]);
                out.fill("<circle class=\"{}\" cx=\"{}\" cy=\"{}\" r=\"9.2\"/>", &[stone(&e), &at[0], &at[1]]);
                if n == head {
                    out.fill("<circle class=\"last\" cx=\"{}\" cy=\"{}\" r=\"5\"/>", &[&at[0], &at[1]]);
                }
                out.fill("<title>Block {}: {}</title></a>", &[&count(n), kind_name(&e)]);
            }
            None if n <= head + AHEAD => {
                let staked = schedule::is_stake(n, chain.config.transition);
                let class = if staked { "white next" } else { "black next" };
                out.fill("<circle class=\"{}\" cx=\"{}\" cy=\"{}\" r=\"9.2\">", &[class, &at[0], &at[1]]);
                let how = if staked { "staked" } else { "mined" };
                out.fill("<title>Block {} is to be {}</title></circle>", &[&count(n), how]);
            }
            None => {}
        }
    }
    out.raw("</svg>");
    out
}

/// When the next block is due. live.js counts down from there.
fn countdown(v: &View, head: u64, last: u64, validators: bool) -> Html {
    let (slot, staked) = {
        let c = v.node.chain.lock().unwrap();
        (c.config.slot, validators && schedule::is_stake(head + 1, c.config.transition))
    };
    let now = crate::chain::now_ms();
    let mut out = Html::new();
    if head == 0 && last * 1000 > now {
        out.raw("<p class=\"next\">First block in ");
        out.fill("<b role=\"timer\" data-left=\"{}\" data-late=\"no time\">", &[&format!("{}", last * 1000 - now)]);
        let minutes = (last * 1000 - now).div_ceil(60_000);
        out.fill("{} d {} h {} min</b></p>", &[minutes / 1440, minutes / 60 % 24, minutes % 60].map(|n| format!("{}", n)).each_ref().map(|s| s.as_str()));
        return out;
    }
    let (due, every) = ((last + slot) * 1000, slot * 1000);
    if staked {
        // Each time that a validator misses its turn, it is the next one's.
        let left = if due > now { due - now } else { every - (now - due) % every };
        out.raw("<p class=\"next\">Next block <b role=\"timer\" data-before=\"in \" data-late=\"any moment\" ");
        out.fill("data-left=\"{}\" ", &[&format!("{}", due as i64 - now as i64)]);
        out.fill("data-again=\"{}\">in {} s</b></p>", &[&format!("{}", every), &format!("{}", left.div_ceil(1000))]);
    } else {
        // Mining takes as long as it takes. This is the average.
        let left = due.saturating_sub(now);
        out.raw("<p class=\"next\">Next block <b role=\"timer\" data-before=\"in about \" ");
        out.fill("data-left=\"{}\" data-late=\"any moment\">", &[&format!("{}", left)]);
        if left == 0 {
            out.raw("any moment</b></p>");
        } else {
            out.fill("in about {} s</b></p>", &[&format!("{}", left.div_ceil(1000))]);
        }
    }
    out
}

/// The latest blocks and the state of the chain, over the width of the page.
pub fn hero(v: &View) -> Html {
    let (head, last_final, share, base_fee, waiting, active, silent) = {
        let c = v.node.chain.lock().unwrap();
        let e = c.head();
        let n = e.block.header.number;
        let share = schedule::stake_share_ppm(n, c.config.transition);
        let active = e.set.len();
        let base_fee = next_base_fee(&e.block.header);
        let silent = active > 0 && e.silence >= PATIENCE;
        (e, c.finalized.number, share, base_fee, c.pool.len(), active, silent)
    };
    let h = &head.block.header;
    let mut out = Html::new();
    out.raw("<section class=\"hero-band\" data-live=\"hero\"><div class=\"in hero\"><div>");
    out.fill("<h1>Block <a href=\"{}/block/{}\">{}</a></h1>", &[&v.base, &format!("{}", h.number), &count(h.number)]);
    let active_now = active > 0 && !silent;
    out.add(&countdown(v, h.number, h.timestamp, active_now));
    if h.number == 0 && h.timestamp > v.now {
        out.fill("<p class=\"lead\">{}</p>", &[&date(h.timestamp)]);
    } else if h.number == 0 {
        out.raw("<p class=\"lead\">No block yet</p>");
    } else {
        out.fill("<p class=\"lead\">{} {}</p>", &[kind_name(&head), &ago(h.timestamp, v.now)]);
    }
    if silent {
        out.raw("<div class=\"quiet-now\">No validators at work").info("Miners make every block for now. Nothing new becomes \
            final until validators with two thirds of the bonds are back.").raw("</div>");
    }
    out.raw("<dl class=\"figures\">");
    for (label, value, words) in [
        ("Final", count(last_final), "The last block that can't be undone, unless validators lose a third of all bonds."),
        ("Staked blocks", percent(share), "How many of the blocks at this height are staked. All others are mined. It grows to half."),
        ("Validators", count(active as u64), ""),
        ("Base fee", gwei(base_fee), "What each unit of gas costs at least in the next block. This part of a fee is burned."),
        ("Waiting", count(waiting as u64), "Transactions that no block has yet."),
    ] {
        out.fill("<div><dt>{} ", &[label]);
        if !words.is_empty() {
            out.info(words);
        }
        out.fill("</dt><dd>{}</dd></div>", &[&value]);
    }
    out.raw("</dl></div><figure>").add(&board(v, h.number));
    out.raw("<figcaption><span><i class=\"key black\"></i>Mined</span><span><i class=\"key white\"></i>Staked</span>");
    out.raw("<span><i class=\"key last\"></i>Latest</span><span><i class=\"key next\"></i>Next</span>");
    out.raw("</figcaption></figure></div></section>");
    out
}

fn home(v: &View) -> (String, Html) {
    let mut out = hero(v);
    let head = v.node.chain.lock().unwrap().head().block.header.number;
    out.raw("<div class=\"in lists\"><section data-live=\"blocks\"><h2>Latest blocks</h2>");
    out.add(&block_rows(v, head, 10));
    out.fill("<p><a href=\"{}/blocks\">All blocks</a></p></section>", &[&v.base]);
    out.raw("<section data-live=\"txs\"><h2>Latest transactions</h2>");
    let mut list = Vec::new();
    {
        let chain = v.node.chain.lock().unwrap();
        let mut n = head;
        while list.len() < 10 && head - n < 2000 {
            if let Some(e) = if chain.is_bare(n) { None } else { chain.at(n) } {
                for i in (0..e.block.txs.len()).rev() {
                    list.push((e.clone(), i));
                }
            }
            if n == 0 {
                break;
            }
            n -= 1;
        }
    }
    list.truncate(10);
    if list.is_empty() {
        out.raw("<p class=\"empty\">None in the recent blocks</p>");
    } else {
        out.add(&tx_rows(v, &list, None));
    }
    out.fill("<p><a href=\"{}/pending\">Waiting transactions</a></p></section></div>", &[&v.base]);
    (String::from("Explorer"), out)
}

fn block_rows(v: &View, from: u64, many: u64) -> Html {
    let mut out = Html::new();
    out.raw("<div class=\"scroll\"><table><thead><tr><th>Block</th><th>Made by</th><th class=\"n\">Transactions</th>");
    out.raw("<th class=\"n\">Full</th><th class=\"n\">Age</th></tr></thead><tbody>");
    for i in 0..many.min(from + 1) {
        let found = v.node.chain.lock().unwrap().at(from - i);
        if let Some(e) = found {
            let h = &e.block.header;
            let n = format!("{}", h.number);
            out.fill("<tr><td><i class=\"key {}\" title=\"{}\"></i>", &[stone(&e), kind_name(&e)]);
            out.fill("<a href=\"{}/block/{}\">{}</a></td><td>", &[&v.base, &n, &count(h.number)]);
            if h.number > 0 {
                out.add(&v.account(&h.coinbase));
            } else {
                out.raw("Genesis");
            }
            let full = format!("{}%", 100 * h.gas_used / h.gas_limit.max(1));
            let txs = count(e.block.txs.len() as u64);
            out.fill("</td><td class=\"n\">{}</td><td class=\"n\">{}</td>", &[&txs, &full]);
            out.fill("<td class=\"n\">{}</td></tr>", &[&ago(h.timestamp, v.now)]);
        }
    }
    out.raw("</tbody></table></div>");
    out
}

fn blocks(v: &View, q: &Fields) -> (String, Html) {
    let head = v.node.chain.lock().unwrap().head().block.header.number;
    let from = q.number("from").unwrap_or(head).min(head);
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>Blocks</h1>");
    let live = if from == head { "rows" } else { "none" };
    out.fill("<div data-live=\"{}\">", &[live]).add(&block_rows(v, from, 50)).raw("</div><p class=\"pager\">");
    if from < head {
        let newer = format!("{}", (from + 50).min(head));
        out.fill("<a href=\"{}/blocks?from={}\">Newer</a>", &[&v.base, &newer]);
    }
    if from >= 50 {
        out.fill("<a href=\"{}/blocks?from={}\">Older</a>", &[&v.base, &format!("{}", from - 50)]);
    }
    out.raw("</p></section>");
    (String::from("Blocks"), out)
}

fn status_mark(ok: bool) -> &'static str {
    if ok { "Succeeded" } else { "Failed" }
}

/// What a transaction does, in a few words.
fn action(v: &View, tx: &Tx) -> &'static str {
    let (to, _, input) = tx.main_call();
    // Approvals before the call that matters don't count.
    let calls = if to.is_some() { 1 } else { tx.frames.iter().filter(|f| f.mode == MODE_SENDER).count() };
    match (calls, to) {
        (1, Some(ROUTER)) if input.len() > 4 => if Swap::is_one(input) { "Swap" } else { "Liquidity" },
        (1, Some(POSITIONS)) if input.len() > 4 => "Liquidity",
        (1, Some(MEME | IMAGES | NEW_IMAGES)) if input.len() > 4 => did(&input[..4]),
        (1, Some(NAMES | COLLECTIONS | MARKET | PROFILES)) if input.len() >= 4 => goods::did(&input[..4]).unwrap_or("Contract call"),
        (1, Some(a)) if input.len() >= 4 && crate::nft::is_collection(&v.world, &a) => goods::did(&input[..4]).unwrap_or("Contract call"),
        (0, _) => "No call",
        (1, None) => "Contract deployment",
        (1, Some(a)) if a == tx.sender && input.first() == Some(&1) => "New key",
        (1, Some(_)) if input.is_empty() => "Transfer",
        (1, Some(_)) => "Contract call",
        _ => "Several calls",
    }
}

/// Rows of transactions. With `who`, each says which way the coins went.
fn tx_rows(v: &View, list: &[(Arc<Entry>, usize)], who: Option<&Address>) -> Html {
    let mut out = Html::new();
    out.raw("<div class=\"scroll\"><table><thead><tr><th>Transaction</th><th>From</th><th>To</th>");
    out.raw("<th class=\"n\">Amount</th><th class=\"n\">Age</th></tr></thead><tbody>");
    for (e, i) in list {
        let (tx, r) = (&e.block.txs[*i], &e.receipts[*i]);
        let (to, value, _) = tx.main_call();
        let hash = hex::encode0x(&tx.hash);
        let what = if r.success { action(v, tx) } else { "Failed" };
        out.fill("<tr><td><a class=\"mono\" href=\"{}/tx/{}\">{}</a>", &[&v.base, &hash, &short(&tx.hash)]);
        out.fill("<small class=\"{}\">{}</small></td><td>", &[if r.success { "" } else { "bad" }, what]);
        out.add(&v.account(&tx.sender)).raw("</td><td>");
        match to.or(r.created) {
            Some(a) => out.add(&v.account(&a)),
            None => out.raw("Several"),
        };
        let sign = match who {
            Some(a) if value.is_zero() || (tx.sender != *a && to != Some(*a)) => "",
            Some(a) if tx.sender == *a && to == Some(*a) => "",
            Some(a) if tx.sender == *a => "−",
            Some(_) => "+",
            None => "",
        };
        out.fill("</td><td class=\"n\">{}{} YIN</td>", &[sign, &about(value, 18, 4)]);
        out.fill("<td class=\"n\">{}</td></tr>", &[&ago(e.block.header.timestamp, v.now)]);
    }
    out.raw("</tbody></table></div>");
    out
}

fn row(out: &mut Html, label: &'static str, value: &Html) {
    out.fill("<div><dt>{}</dt><dd>", &[label]).add(value).raw("</dd></div>");
}

fn plain(text: &str) -> Html {
    let mut out = Html::new();
    out.text(text);
    out
}

fn code(bytes: &[u8]) -> Html {
    let mut out = Html::new();
    out.fill("<code>{}</code>", &[&hex::encode0x(bytes)]);
    out
}

fn block(v: &View, which: &str) -> Page {
    let (e, head, last_final, canonical) = {
        let chain = v.node.chain.lock().unwrap();
        let e = match hex::hash(which) {
            Some(h) if which.len() >= 64 => chain.entry(&h),
            _ => chain.at(which.parse().ok()?),
        }?;
        let canonical = chain.is_canonical(&e);
        (e, chain.head().block.header.number, chain.finalized.number, canonical)
    };
    let h = &e.block.header;
    let mut out = Html::new();
    out.raw("<section class=\"band\"><p class=\"pager\">");
    if h.number > 0 {
        let n = h.number - 1;
        out.fill("<a href=\"{}/block/{}\">Block {}</a>", &[&v.base, &format!("{}", n), &count(n)]);
    }
    if h.number < head {
        let n = h.number + 1;
        out.fill("<a href=\"{}/block/{}\">Block {}</a>", &[&v.base, &format!("{}", n), &count(n)]);
    }
    out.fill("</p><h1><i class=\"key big {}\"></i>Block {}</h1>", &[stone(&e), &count(h.number)]);
    let (state, class, words) = if !canonical {
        ("Not on the chain", "late", "Another block won this height.")
    } else if h.number <= last_final {
        ("Final", "on", "It can't be undone, unless validators lose a third of all bonds.")
    } else {
        ("Not final yet", "", "Validators have to vote on it first.")
    };
    out.fill("<div class=\"titled\"><span class=\"state {}\">{}</span>", &[class, state]).info(words);
    out.raw("</div><dl class=\"facts\">");
    let made = match (h.number, h.is_stake()) {
        (0, _) => String::from("Part of the program"),
        (_, false) => format!("Mined at difficulty {}", units(h.difficulty, 0)),
        (_, true) => format!("Staked by validator {}, in round {}", h.proposer().unwrap_or(0), h.nonce + 1),
    };
    row(&mut out, "How", &plain(&made));
    row(&mut out, "Time", &plain(&format!("{} ({})", date(h.timestamp), ago(h.timestamp, v.now))));
    if h.number > 0 {
        let new = about(e.reward, 18, 6);
        if h.is_stake() {
            row(&mut out, "Tips to", &v.account(&h.coinbase));
            row(&mut out, "New coins", plain(&format!("{} YIN", new)).info("For all who validate and vote, by their shares."));
        } else {
            row(&mut out, "Reward to", &v.account(&h.coinbase));
            row(&mut out, "New coins", plain(&format!("{} YIN", new)).info("The miner gets these and the tips."));
        }
    }
    let used = format!("{} of {}", count(h.gas_used), count(h.gas_limit));
    row(&mut out, "Gas", &plain(&used));
    let burned = h.base_fee.wmul(U256::from_u64(h.gas_used));
    row(&mut out, "Base fee", &plain(&format!("{}, {} YIN burned", gwei(h.base_fee), about(burned, 18, 9))));
    if !e.burned.is_zero() {
        row(&mut out, "Also burned", &plain(&format!("{} YIN from swaps and memes", about(e.burned, 18, 9))));
    }
    if let Some(l) = &e.launch {
        let (id, world) = (format!("{}", l.id), v.node.chain.lock().unwrap().head_world().clone());
        let name = world.get(&MEME).and_then(|m| battle::contender(m, l.id)).map_or(id.clone(), |c| c.name);
        let mut what = Html::new();
        what.fill("<a href=\"{}/meme/{}\">{}</a>, which had the most YIN", &[&v.base, &id, &name]);
        row(&mut out, "Launched", &what);
    }
    let payload = &e.block.payload;
    if !payload.votes.is_empty() {
        let mut votes = Html::new();
        for x in &payload.votes {
            let (from, to) = (count(x.source.number), count(x.target.number));
            votes.fill("<span class=\"line\">Validator {}: from {} to {}</span>", &[&count(x.validator as u64), &from, &to]);
        }
        row(&mut out, "Votes", &votes);
    }
    if !payload.evidence.is_empty() {
        row(&mut out, "Slashed", &plain(&format!("{} validators broke a rule", payload.evidence.len())));
    }
    row(&mut out, "Hash", &code(&e.hash));
    let mut parent = Html::new();
    let p = hex::encode0x(&h.parent);
    parent.fill("<a href=\"{}/block/{}\"><code>{}</code></a>", &[&v.base, &p, &p]);
    if h.number > 0 {
        row(&mut out, "Parent", &parent);
    }
    row(&mut out, "State root", &code(&h.state_root));
    row(&mut out, "Size", &plain(&format!("{} bytes", count(e.size as u64))));
    out.raw("</dl><h2>Transactions</h2>");
    if e.block.txs.is_empty() {
        out.raw("<p class=\"empty\">This block has none.</p>");
    } else {
        let list: Vec<(Arc<Entry>, usize)> = (0..e.block.txs.len()).map(|i| (e.clone(), i)).collect();
        out.add(&tx_rows(v, &list, None));
    }
    out.raw("</section>");
    Some((format!("Block {}", h.number), out))
}

/// Bytes as hexadecimal, behind a click if they are many.
fn bytes_view(data: &[u8]) -> Html {
    let mut out = Html::new();
    if data.is_empty() {
        out.raw("None");
    } else if data.len() <= 68 {
        out.add(&code(data));
    } else {
        let shown = &data[..data.len().min(4096)];
        out.fill("<details><summary>{} bytes</summary>", &[&count(data.len() as u64)]).add(&code(shown));
        if shown.len() < data.len() {
            out.raw("<p>Only the first 4096 bytes are shown.</p>");
        }
        out.raw("</details>");
    }
    out
}

fn frame_name(tx: &Tx, i: usize) -> &'static str {
    let f = &tx.frames[i];
    match f.mode {
        MODE_PROOF => "Signature",
        MODE_VERIFY if f.target == Some(EXPIRY_VERIFIER) => "Deadline",
        MODE_VERIFY => "Approval",
        MODE_SENDER => "Call",
        _ => "Entry point call",
    }
}

fn transaction(v: &View, hash: &H256) -> Page {
    let (place, waiting) = {
        let chain = v.node.chain.lock().unwrap();
        (chain.find_tx(hash), chain.pool.get(hash).cloned())
    };
    let tx: &Tx = match (&place, &waiting) {
        (Some((e, i)), _) => &e.block.txs[*i],
        (None, Some(t)) => t,
        (None, None) => return None,
    };
    let mut out = Html::new();
    out.fill("<section class=\"band\"><h1>{}</h1>", &[action(v, tx)]);
    if let Some((e, i)) = &place {
        let ok = e.receipts[*i].success;
        out.fill("<p class=\"lead\"><b class=\"{}\">{}</b> ", &[if ok { "good" } else { "bad" }, status_mark(ok)]);
        let n = e.block.header.number;
        out.fill("in <a href=\"{}/block/{}\">block {}</a>, ", &[&v.base, &format!("{}", n), &count(n)]);
        out.fill("{}.</p>", &[&ago(e.block.header.timestamp, v.now)]);
    } else {
        out.raw("<div class=\"wait near\" data-live=\"wait\">").raw(MARK).raw("<p class=\"lead\">Waiting for a block</p></div>");
    }
    let (to, value, input) = tx.main_call();
    out.raw("<dl class=\"facts\">");
    row(&mut out, "From", &v.account(&tx.sender));
    if let Some(a) = to {
        row(&mut out, "To", &v.account(&a));
    }
    row(&mut out, "Amount", &plain(&format!("{} YIN", units(value, 18))));
    let call = to.map(|to| Call { to, value, data: input.to_vec() });
    let swapped = call.as_ref().and_then(Swap::read);
    if let Some(words) = call.as_ref().and_then(Act::read).and_then(|a| meme::words(v, &a)) {
        row(&mut out, "What it does", &plain(&words));
    }
    if let Some(words) = call.as_ref().and_then(goods::Act::read).and_then(|a| nfts::words(v, &a)) {
        row(&mut out, "What it does", &plain(&words));
    }
    if let Some(words) = swapped.and_then(|s| swap::words(v, &s)) {
        row(&mut out, "Swaps", &plain(&words));
    }
    if let Some((e, i)) = &place {
        let r = &e.receipts[*i];
        if let Some(c) = &r.created {
            row(&mut out, "New contract", &v.account(c));
        }
        let fee = r.gas_price.wmul(U256::from_u64(r.gas_used));
        row(&mut out, "Fee", &plain(&format!("{} YIN", units(fee, 18))));
        let gas = format!("{} of {} at {}", count(r.gas_used), count(tx.gas), gwei(r.gas_price));
        row(&mut out, "Gas", &plain(&gas));
        if r.payer != tx.sender {
            row(&mut out, "Paid by", &v.account(&r.payer));
        }
        let mut moved = Html::new();
        for t in history::transfers(e, *i).iter().take(50) {
            moved.raw("<span class=\"line\">");
            let (symbol, decimals) = rpc::token_info(v.node, &t.token).unwrap_or((String::from("tokens"), 0));
            if t.unique {
                moved.fill("No. {} of ", &[&t.amount.to_dec()]);
            } else {
                moved.fill("{} ", &[&about(t.amount, decimals as usize, 6)]);
            }
            moved.fill("<a href=\"{}/address/{}\">{}</a> from ", &[&v.base, &hex::encode0x(&t.token), &symbol]);
            moved.add(&v.account(&t.from)).raw(" to ").add(&v.account(&t.to)).raw("</span>");
        }
        if !moved.is_empty() {
            row(&mut out, "Tokens", &moved);
        }
    } else {
        row(&mut out, "Highest fee", &plain(&format!("{} YIN", units(tx.fee, 18))));
    }
    row(&mut out, "Nonce", &plain(&count(tx.nonce)));
    row(&mut out, "Data", &bytes_view(input));
    row(&mut out, "Hash", &code(&tx.hash));
    out.raw("</dl>").titled("h2", "Frames", "The parts of a transaction: the signatures, the approval to pay, and what it does.");
    out.raw("<div class=\"scroll\"><table><thead><tr><th>Frame</th><th>Target</th>");
    out.raw("<th class=\"n\">Gas</th><th>Result</th><th>Data</th></tr></thead><tbody>");
    for (i, f) in tx.frames.iter().enumerate() {
        out.fill("<tr><td>{}</td><td>", &[frame_name(tx, i)]);
        if f.mode == MODE_PROOF {
            out.raw("leanSPHINCS");
        } else {
            out.add(&v.account(&tx.target(i)));
        }
        let ran = place.as_ref().and_then(|(e, at)| e.receipts[*at].frames.get(i));
        let gas = ran.map_or(count(f.gas), |r| format!("{} of {}", count(r.gas_used), count(f.gas)));
        let result = ran.map_or("", |r| match r.status {
            1 => "Succeeded",
            0 => "Failed",
            _ => "Skipped",
        });
        let data = if f.mode == MODE_PROOF && !tx.is_whole() {
            let mut gone = plain("Dropped");
            gone.info("Two weeks after a block, nodes drop its signatures to save space. Only their hash stays.");
            gone
        } else {
            bytes_view(&f.data)
        };
        out.fill("</td><td class=\"n\">{}</td><td>{}</td><td>", &[&gas, result]).add(&data).raw("</td></tr>");
    }
    out.raw("</tbody></table></div>");
    if let Some((e, i)) = &place {
        let logs = &e.receipts[*i].logs;
        if !logs.is_empty() {
            out.raw("<h2>Events</h2>");
            for l in logs.iter().take(100) {
                out.raw("<dl class=\"facts event\">");
                row(&mut out, "Contract", &v.account(&l.address));
                let mut topics = Html::new();
                for t in &l.topics {
                    topics.fill("<span class=\"line\"><code>{}</code></span>", &[&hex::encode0x(t)]);
                }
                row(&mut out, "Topics", &topics);
                row(&mut out, "Data", &bytes_view(&l.data));
                out.raw("</dl>");
            }
        }
    }
    out.raw("</section>");
    Some((String::from("Transaction"), out))
}

fn address(v: &View, a: &Address, q: &Fields) -> Page {
    let (account, found) = {
        let chain = v.node.chain.lock().unwrap();
        let account = chain.head_world().get(a).cloned().unwrap_or_else(Account::empty);
        let found = history::search(&chain, a, q.number("from"), LISTED);
        (account, found)
    };
    let keyed = crate::evm::is_keyed(&account.code);
    let contract = !account.code.is_empty() && !keyed;
    let mut out = Html::new();
    out.raw("<section class=\"band\"><div class=\"title\">").add(&v.face(a, "seat big"));
    let name = v.name(a).unwrap_or(String::from(if contract { "Contract" } else { "Account" }));
    out.fill("<div><h1>{}</h1><code>{}</code></div></div>", &[&name, &hex::encode0x(a)]);
    out.raw("<dl class=\"facts\" data-live=\"account\">");
    row(&mut out, "Balance", &plain(&format!("{} YIN", units(account.balance, 18))));
    row(&mut out, if contract { "Contracts made" } else { "Transactions sent" }, &plain(&count(account.nonce)));
    if contract {
        if let Some((symbol, decimals)) = rpc::token_info(v.node, a) {
            row(&mut out, "Token", &plain(&format!("{}, with {} decimal places", symbol, decimals)));
            row(&mut out, "Picture", &meme::picture_of(v, a));
        }
        row(&mut out, "Code", &bytes_view(&account.code));
    } else {
        let (key, words) = if keyed {
            ("leanSPHINCS, changed", "This account has moved to a new key. No quantum computer can break it.")
        } else if account.nonce > 0 {
            ("leanSPHINCS", "The address is the hash of this key. No quantum computer can break it.")
        } else {
            ("Not shown yet", "This account has never sent anything. If no Yin wallet made the address, coins sent here are lost.")
        };
        row(&mut out, "Key", plain(key).info(words));
    }
    for b in rpc::bonds_of(v.node, a).iter().take(20) {
        let mut line = Html::new();
        line.fill("{} YIN behind <a href=\"{}/validators\">validator {}</a>, for stake {}", &[
            &units(b.position.bond, 18),
            &v.base,
            &count(b.position.validator as u64),
            &format!("{}", b.position.id),
        ]);
        row(&mut out, "Bond", &line);
    }
    for x in rpc::time_stakes_of(v.node, a).iter().take(20) {
        let days = if x.stake.days == 1 { String::from("1 day") } else { format!("{} days", count(x.stake.days)) };
        let mut line = Html::new();
        let id = format!("{}", x.stake.id);
        line.fill("<a href=\"{}/stake/{}\">Number {}</a>: ", &[&v.base, &id, &count(x.stake.id)]);
        line.fill("{} YIN for {}, with {} YIN earned", &[&units(x.stake.amount, 18), &days, &about(x.payout, 18, 6)]);
        row(&mut out, "Stake", &line);
    }
    for n in crate::names::owned(&v.world, a, 20).iter().filter(|n| n.is_valid(v.now)) {
        let mut line = Html::new();
        line.fill("<a href=\"{}{}\">{}</a>, until {}", &[&v.base, &nfts::place(&NAMES, n.id), &n.show(), &nfts::day(n.until)]);
        row(&mut out, "Name", &line);
    }
    out.raw("</dl>");
    let wall = nfts::wall_of(v, a, 24);
    if !wall.is_empty() {
        out.raw("<h2>NFTs</h2><div class=\"nfts\" data-live=\"nfts\">").add(&wall).raw("</div>");
    }
    out.raw("<h2>Transactions</h2>");
    if found.list.is_empty() {
        out.raw("<p class=\"empty\">None in the blocks that were searched</p>");
    } else {
        out.add(&tx_rows(v, &found.list, Some(a)));
    }
    if let Some(n) = found.next {
        let from = format!("{}", n);
        out.fill("<p class=\"pager\"><a href=\"{}/address/{}?from={}\">", &[&v.base, &hex::encode0x(a), &from]);
        out.fill("Older, from block {}</a></p>", &[&count(n)]);
    }
    out.raw("</section>");
    Some((name, out))
}

fn validators(v: &View, q: &Fields) -> (String, Html) {
    const PAGE: u32 = 100;
    let from = q.number("from").map_or(0, |n| n.min(u32::MAX as u64) as u32);
    let (head, list, all, today) = {
        let chain = v.node.chain.lock().unwrap();
        let world = chain.head_world();
        let contract = world.get(&stake::STAKING);
        let list = contract.map_or(Vec::new(), |s| stake::validators(s, from, PAGE));
        let today = Totals::read(world.get(&timestake::TIME)).map_or(0, |t| t.today);
        (chain.head(), list, contract.map_or(0, stake::registered), today)
    };
    let total = U256::from_u128(head.set.bond);
    let mut out = Html::new();
    out.raw("<section class=\"band\">").titled("h1", "Validators", "They propose and vote on staked blocks. It takes a stake of \
        364 days or more, and a bond of a quarter of it, which is at least 32 YIN. There is no limit on how many there can be.");
    out.fill("<p class=\"lead\">{} active, {} YIN in bonds</p>", &[
        &count(head.set.len() as u64),
        &about(total, 18, 2),
    ]);
    if all == 0 {
        out.raw("<p class=\"empty\">None yet: miners make every block</p></section>");
        return (String::from("Validators"), out);
    }
    out.raw("<div class=\"scroll\"><table><thead><tr><th class=\"n\">Number</th><th>Operator</th><th class=\"n\">Bonds</th>");
    out.raw("<th class=\"n\">Part of the votes</th><th class=\"n\">Shares</th><th class=\"n\">Fee</th><th>State</th>");
    out.raw("</tr></thead><tbody>");
    for x in &list {
        let on = head.set.get(x.index).is_some();
        let bond = U256::from_u128(x.bond);
        let part = if on { bond.wmul(U256::from_u64(1_000_000)).div(total).sat_u64() } else { 0 };
        let state = if x.slashed != 0 {
            "Slashed"
        } else if on {
            "Active"
        } else if x.until <= today {
            "Closed"
        } else {
            "Not active yet"
        };
        out.fill("<tr><td class=\"n\">{}</td><td>", &[&count(x.index as u64)]).add(&v.account(&x.operator));
        out.fill("</td><td class=\"n\">{} YIN</td><td class=\"n\">{}</td>", &[&about(bond, 18, 2), &percent(part)]);
        out.fill("<td class=\"n\">{}</td>", &[&about(shares::shares(x.units), 18, 2)]);
        out.fill("<td class=\"n\">{}%</td><td>{}</td></tr>", &[&units(U256::from_u64(x.fee), 2), state]);
    }
    out.raw("</tbody></table></div>");
    if all - from.min(all) > PAGE {
        let next = format!("{}", from + PAGE);
        out.fill("<p class=\"pager\"><a href=\"{}/validators?from={}\">More</a></p>", &[&v.base, &next]);
    }
    out.raw("</section>");
    (String::from("Validators"), out)
}

/// The share of staked blocks over the transition.
fn curve(height: u64, t: u64) -> Html {
    let (left, top, w, h) = (52u64, 16u64, 640u64, 220u64);
    // The axis goes a quarter past the end of the transition.
    let end = (t + t / 4).max(height);
    let x = |n: u64| left + (n as u128 * w as u128 / end as u128) as u64;
    let y = |ppm: u64| top + h - ppm * h / 500_000;
    let mut out = Html::new();
    out.raw("<svg class=\"curve\" viewBox=\"0 0 720 276\" role=\"img\" aria-label=\"Share of staked blocks by height\">");
    for (ppm, label) in [(0, "0%"), (250_000, "25%"), (500_000, "50%")] {
        let at = format!("{}", y(ppm));
        out.fill("<path class=\"rule\" d=\"M52 {}H692\"/><text x=\"44\" y=\"{}\" class=\"end\">{}</text>", &[&at, &at, label]);
    }
    out.raw("<path class=\"line\" d=\"");
    for i in 0..=80u64 {
        let n = (end as u128 * i as u128 / 80) as u64;
        let at = [format!("{}", x(n)), format!("{}", y(schedule::stake_share_ppm(n, t)))];
        out.fill("{}", &[if i == 0 { "M" } else { "L" }]).fill("{} {}", &[&at[0], &at[1]]);
    }
    out.raw("\"/>");
    let share = schedule::stake_share_ppm(height, t);
    let (cx, cy) = (x(height), y(share));
    out.fill("<circle class=\"here\" cx=\"{}\" cy=\"{}\" r=\"6\"/>", &[&format!("{}", cx), &format!("{}", cy)]);
    // Below the line, where there is always room.
    let (at, class) = if cx < 560 { (cx + 12, "start strong") } else { (cx - 12, "end strong") };
    let down = format!("{}", (cy + 18).min(224));
    out.fill("<text x=\"{}\" y=\"{}\" class=\"{}\">", &[&format!("{}", at), &down, class]);
    out.fill("Now: {}</text>", &[&percent(share)]);
    for (n, class) in [(0, "start"), (t, "mid")] {
        out.fill("<text x=\"{}\" y=\"262\" class=\"{}\">Block {}</text>", &[&format!("{}", x(n)), class, &count(n)]);
    }
    // Wide targets for a pointer, each with its value.
    for i in 0..40u64 {
        let n = (end as u128 * (2 * i as u128 + 1) / 80) as u64;
        out.fill("<rect class=\"hit\" x=\"{}\" y=\"16\" width=\"16\" height=\"220\">", &[&format!("{}", left + 16 * i)]);
        let value = percent(schedule::stake_share_ppm(n, t));
        out.fill("<title>Block {}: {} staked</title></rect>", &[&count(n), &value]);
    }
    out.raw("</svg>");
    out
}

fn consensus(v: &View) -> (String, Html) {
    let (head, t, slot, last_final) = {
        let c = v.node.chain.lock().unwrap();
        let e = c.head();
        (e, c.config.transition, c.config.slot, c.finalized.number)
    };
    let wait = slot * PATIENCE.saturating_sub(head.silence);
    let (justified, active) = (head.finality.justified.number, head.set.len());
    let n = head.block.header.number;
    let mut out = Html::new();
    out.raw("<section class=\"band\">").titled("h1", "From work to stake", "Yin began with mined blocks only. The share of staked \
        blocks grows with every block, until it is half.");
    if n >= t {
        out.raw("<p class=\"lead\">Half and half</p>");
    } else {
        out.fill("<p class=\"lead\">Half in {} blocks</p>", &[&count(t - n)]);
    }
    out.raw("<div data-live=\"curve\">").add(&curve(n, t)).raw("</div>");
    out.raw("<details><summary>Table</summary><table><thead><tr><th class=\"n\">Block</th>");
    out.raw("<th class=\"n\">Share of staked blocks</th><th class=\"n\">Staked blocks so far</th></tr></thead><tbody>");
    for i in 0..=10u64 {
        let at = (t as u128 * i as u128 / 10) as u64;
        let so_far = count(schedule::stake_blocks(at, t));
        let share = percent(schedule::stake_share_ppm(at, t));
        out.fill("<tr><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>", &[&count(at), &share, &so_far]);
    }
    out.raw("</tbody></table></details><h2>What comes next</h2>");
    if active == 0 {
        out.raw("<p class=\"dim\">No validators yet: miners make these too</p>");
    }
    out.raw("<p class=\"line-of-stones\" data-live=\"next\">");
    for i in 1..=38u64 {
        let staked = schedule::is_stake(n + i, t);
        let words = format!("Block {}: {}", count(n + i), if staked { "staked" } else { "mined" });
        out.fill("<i class=\"key {}\" title=\"{}\"></i>", &[if staked { "white" } else { "black" }, &words]);
    }
    let every = crate::rules::epoch_blocks(active as u64);
    let mut words = Html::new();
    words.fill("<p>Validators vote every {} blocks, and less often when there are more than 1 023 of them.</p>", &[&count(every)]);
    words.raw("<p>A block is final once two thirds of the bonds have voted twice in a row. To undo it, validators with a third of ");
    words.raw("the bonds would have to lose them.</p>");
    out.raw("</p><div class=\"titled\"><h2>Finality</h2>").info_with(&words).raw("</div>");
    out.raw("<dl class=\"facts\" data-live=\"final\">");
    row(&mut out, "Final up to", &plain(&format!("Block {}", count(last_final))));
    row(&mut out, "Justified up to", &plain(&format!("Block {}", count(justified))));
    row(&mut out, "Validators", &plain(&count(active as u64)));
    if active > 0 {
        row(&mut out, "Miners step in", plain(&match wait {
            0 => String::from("At once"),
            s => format!("After {} s", s),
        }).info("How long miners wait before they make a staked block that didn't come. With each one missed, they wait less."));
    }
    row(&mut out, "Time between blocks", &plain(&format!("{} s on average", slot)));
    row(&mut out, "Mining difficulty", &plain(&units(head.work, 0)));
    out.raw("</dl></section>");
    (String::from("Consensus"), out)
}

fn pending(v: &View) -> (String, Html) {
    let mut list = v.node.chain.lock().unwrap().pool.all();
    list.sort_by(|a, b| b.tip.cmp(&a.tip).then(a.hash.cmp(&b.hash)));
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>Waiting transactions</h1><div data-live=\"pending\">");
    out.fill("<p class=\"lead\">{}</p>", &[&count(list.len() as u64)]);
    if !list.is_empty() {
        out.raw("<div class=\"scroll\"><table><thead><tr><th>Transaction</th><th>From</th><th class=\"n\">Nonce</th>");
        out.raw("<th class=\"n\">Amount</th><th class=\"n\">Tip</th></tr></thead><tbody>");
        for tx in list.iter().take(200) {
            let hash = hex::encode0x(&tx.hash);
            out.fill("<tr><td><a class=\"mono\" href=\"{}/tx/{}\">{}</a>", &[&v.base, &hash, &short(&tx.hash)]);
            out.fill("<small>{}</small></td><td>", &[action(v, tx)]).add(&v.account(&tx.sender));
            out.fill("</td><td class=\"n\">{}</td>", &[&count(tx.nonce)]);
            out.fill("<td class=\"n\">{} YIN</td>", &[&about(tx.main_call().1, 18, 4)]);
            out.fill("<td class=\"n\">{}</td></tr>", &[&gwei(tx.tip)]);
        }
        out.raw("</tbody></table></div>");
    }
    out.raw("</div></section>");
    (String::from("Waiting transactions"), out)
}
