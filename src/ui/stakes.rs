//! The pages of stakes: how much is staked and what that pays, all stakes that
//! there have been, and for the node's owner also starting and ending one.

use super::control::{amount, button, choose, form, held, review_with, sender, sent, Done};
use super::{validating, Fields, View};
use crate::html::{about, ago, count, date, units, Html};
use crate::rpc::{AnyStake, Which};
use crate::timestake::{self, Totals, TIME};
use crate::u256::U256;
use crate::{rpc, shares};

/// The lengths that the page compares.
const LENGTHS: [u64; 8] = [1, 7, 30, 90, 364, 1820, 3641, 5555];

pub fn length(days: u64) -> String {
    if days == 1 { String::from("1 day") } else { format!("{} days", count(days)) }
}

/// Hundredths as a number, such as 1.2 for 120.
pub fn hundredths(v: u64) -> String {
    units(U256::from_u64(v), 2)
}

/// An amount after a word such as "about".
pub fn roughly(v: U256, places: usize) -> String {
    String::from(about(v, 18, places).trim_start_matches('~'))
}

pub fn when(t: &Totals, day: u64) -> String {
    let at = date(t.time_of(day));
    // Whole days don't need the time of day.
    if t.day_length % 86_400 == 0 { at.replace(" 00:00:00 UTC", "") } else { at }
}

/// How many stakes a page lists.
const LISTED: usize = 25;

/// A part of a whole in hundredths of a percent, so that little isn't nothing.
fn percent(part: U256, whole: U256) -> String {
    let v = part.wmul(U256::from_u64(10_000)).div(whole.max(U256::ONE)).sat_u64();
    if v == 0 && !part.is_zero() { String::from("<0.01%") } else { format!("{}%", hundredths(v)) }
}

/// What an amount has become, as a mark and a part of it.
fn gain(amount: U256, back: U256) -> (&'static str, String) {
    match back.checked_sub(amount) {
        Some(more) if more.is_zero() => ("", String::from("0%")),
        Some(more) => ("good", format!("+{}", percent(more, amount)).replace("+<0.01", "≈0")),
        None => ("bad", format!("−{}", percent(amount.wsub(back), amount)).replace("−<0.01", "≈0")),
    }
}

/// The yield for every ratio, with today's.
fn yield_curve(t: &Totals) -> Html {
    let (left, top, w, h) = (52u64, 16u64, 640u64, 220u64);
    let t = &t.with_coins();
    let whole = t.whole();
    let at = |ratio: u64| t.yearly(shares::MAX_DAYS, whole.wmul(U256::from_u64(ratio)).div(U256::from_u64(10_000)));
    // Three steps of a round number of percents reach the highest yield.
    let highest = at(0).max(1);
    let mut step = 100;
    while step * 3 < highest {
        step = if format!("{}", step).starts_with('2') { step / 2 * 5 } else { step * 2 };
    }
    let x = |ratio: u64| left + ratio * w / 10_000;
    let y = |v: u64| top + h - (v.min(3 * step) as u128 * h as u128 / (3 * step) as u128) as u64;
    // The line itself is finer than whole units.
    let fine = |v: u64| units(U256::from_u64(v), 1);
    let mut out = Html::new();
    out.raw("<svg class=\"curve\" viewBox=\"0 0 720 290\" role=\"img\" aria-label=\"Yearly yield by the part of all shares\">");
    for i in 0..=3u64 {
        let line = format!("{}", y(i * step));
        let label = format!("{}%", i * step / 100);
        out.fill("<path class=\"rule\" d=\"M52 {}H692\"/><text x=\"44\" y=\"{}\" class=\"end\">{}</text>", &[&line, &line, &label]);
    }
    out.raw("<path class=\"line\" d=\"");
    for i in 0..=100u64 {
        // More points where it is steep.
        let ratio = i * i;
        let down = 10 * (top + h) - (at(ratio).min(3 * step) as u128 * 10 * h as u128 / (3 * step) as u128) as u64;
        out.fill("{}", &[if i == 0 { "M" } else { "L" }]);
        out.fill("{} {}", &[&fine(10 * left + ratio * w / 1_000), &fine(down)]);
    }
    out.raw("\"/>");
    let now = t.ratio(t.next_units()).min(10_000);
    let yielded = t.yearly(shares::MAX_DAYS, t.next_units());
    let (cx, cy) = (x(now), y(yielded));
    out.fill("<circle class=\"here\" cx=\"{}\" cy=\"{}\" r=\"6\"/>", &[&format!("{}", cx), &format!("{}", cy)]);
    // Above the line, where there is always room.
    let (to, class) = if cx < 520 { (cx + 14, "start strong") } else { (cx, "end strong") };
    let up = format!("{}", if cx < 520 { cy.max(24) } else { cy - 20 });
    out.fill("<text x=\"{}\" y=\"{}\" class=\"{}\">", &[&format!("{}", to), &up, class]);
    out.fill("Now: {}% a year</text>", &[&hundredths(yielded)]);
    for (ratio, class) in [(0, "start"), (2_500, "mid"), (5_000, "mid"), (7_500, "mid"), (10_000, "end")] {
        let label = format!("{}%", ratio / 100);
        out.fill("<text x=\"{}\" y=\"256\" class=\"{}\">{}</text>", &[&format!("{}", x(ratio)), class, &label]);
    }
    out.raw("<text x=\"372\" y=\"280\" class=\"mid\">Ratio</text>");
    // Wide targets for a pointer, each with its value.
    for i in 0..40u64 {
        out.fill("<rect class=\"hit\" x=\"{}\" y=\"16\" width=\"16\" height=\"220\">", &[&format!("{}", left + 16 * i)]);
        let ratio = 250 * i + 125;
        out.fill("<title>At a ratio of {}%: {}% a year</title></rect>", &[&hundredths(ratio), &hundredths(at(ratio))]);
    }
    out.raw("</svg><details><summary>Table</summary><table class=\"fit\"><thead><tr><th class=\"n\">Ratio</th>");
    out.raw("<th class=\"n\">3 641 days or more</th><th class=\"n\">1 day at a time</th></tr></thead><tbody>");
    for ratio in [100, 500, 1_000, 2_000, 3_000, 5_000, 7_500, 10_000] {
        let units = whole.wmul(U256::from_u64(ratio)).div(U256::from_u64(10_000));
        let [long, short] = [shares::MAX_DAYS, 1].map(|days| hundredths(t.yearly(days, units)));
        let ratio = format!("{}", ratio / 100);
        out.fill("<tr><td class=\"n\">{}%</td><td class=\"n\">{}% a year</td><td class=\"n\">{}% a year</td></tr>", &[&ratio, &long, &short]);
    }
    out.raw("</tbody></table></details>");
    out
}

/// How far a stake is, as a bar and in words.
fn progress(t: &Totals, x: &AnyStake) -> Html {
    let (r, mut out) = (&x.record, Html::new());
    let end = r.first + r.days;
    let served = t.today.saturating_sub(r.first).min(r.days);
    let words = match &r.ended {
        Some(e) if e.time < t.time_of(end) => String::from("Ended early"),
        Some(_) => String::from("Full time"),
        None if t.today >= end => String::from("Time is over"),
        None if t.today < r.first => String::from("Begins tomorrow"),
        None => format!("{} left", length(end - t.today)),
    };
    if r.ended.is_none() {
        out.fill("<progress max=\"{}\" value=\"{}\"></progress>", &[&format!("{}", r.days), &format!("{}", served)]);
    }
    out.fill("<small>{}</small>", &[&words]);
    out
}

/// The state of a stake in a word or two, and the class of its mark.
fn state(t: &Totals, x: &AnyStake) -> (&'static str, &'static str) {
    match &x.now {
        None => ("Ended", "over"),
        Some(n) if n.stake.locked_until > t.today => ("Validates", "on"),
        Some(n) => match n.stake.state(t.today) {
            "pending" => ("Starting", "on"),
            "active" => ("Active", "on"),
            "late" => ("Losing coins", "late"),
            _ => ("Ready to collect", "ready"),
        },
    }
}

/// What a stake is worth to somebody who doesn't end it early, or what it paid.
fn worth(t: &Totals, x: &AnyStake) -> U256 {
    match (&x.record.ended, &x.now) {
        (Some(e), _) => e.back(x.record.amount),
        // It may be losing coins.
        (None, Some(n)) if t.today >= n.stake.end() => n.back,
        (None, Some(n)) => x.record.amount.wadd(n.payout),
        (None, None) => x.record.amount,
    }
}

fn yearly_now(t: &Totals, x: &AnyStake) -> String {
    match x.now.as_ref().and_then(|n| t.yearly_of(&n.stake)) {
        Some(y) => format!("{}%", hundredths(y)),
        None => String::from("–"),
    }
}

/// All stakes, or those of one kind.
fn list(out: &mut Html, v: &View, q: &Fields) {
    let shown = q.get("show");
    let which = match shown {
        "active" => Which::Active,
        "ready" => Which::Ready,
        "ended" => Which::Ended,
        _ => Which::All,
    };
    let from = q.number("from").unwrap_or(u64::MAX);
    let (t, mut found, counts) = match rpc::all_stakes(v.node, which, from, LISTED + 1) {
        Some(f) => f,
        None => return,
    };
    out.raw("<div id=\"all\">").titled("h2", "All stakes", "<p><b>Yield so far</b> is what a stake has earned, as a part of its \
        amount.</p><p><b>Yield now</b> is what today's rate comes to in 365 days, without penalties that others pay and without what \
        validating adds.</p>").raw("</div>");
    out.fill("<div data-live=\"{}\"><p class=\"tabs\">", &[if from == u64::MAX { "stakes" } else { "none" }]);
    for (kind, to, label, many) in [
        (Which::All, "all", "All", counts.iter().sum()),
        (Which::Active, "active", "Active", counts[0]),
        (Which::Ready, "ready", "Ready to collect", counts[1]),
        (Which::Ended, "ended", "Ended", counts[2]),
    ] {
        let current = if kind == which { "true" } else { "false" };
        out.fill("<a href=\"{}/stakes?show={}#all\" aria-current=\"{}\">{} ", &[&v.base, to, current, label]);
        out.fill("<span>{}</span></a>", &[&count(many as u64)]);
    }
    out.raw("</p>");
    let more = found.len() > LISTED;
    found.truncate(LISTED);
    if found.is_empty() {
        out.raw("<p class=\"empty\">None</p>");
    } else {
        out.raw("<div class=\"scroll\"><table class=\"stakes\"><thead><tr><th class=\"n\">No.</th><th>Owner</th><th class=\"n\">Staked</th>");
        out.raw("<th class=\"n\">Worth</th><th class=\"n\">Yield so far</th><th class=\"n\">Yield now</th><th>Time</th>");
        out.raw("<th>State</th></tr></thead><tbody>");
    }
    for x in &found {
        let r = &x.record;
        let id = format!("{}", r.id);
        let owner = match (&r.ended, &x.now) {
            (Some(e), _) => e.owner,
            (None, Some(n)) => n.stake.owner,
            (None, None) => r.owner,
        };
        let back = worth(&t, x);
        let (mark, yielded) = gain(r.amount, back);
        let (state, class) = state(&t, x);
        out.fill("<tr><td class=\"n\"><a href=\"{}/stake/{}\">{}</a></td><td>", &[&v.base, &id, &count(r.id)]);
        out.add(&v.account(&owner));
        out.fill("</td><td class=\"n\" data-label=\"Staked\">{} YIN<small>for {}</small></td>", &[&roughly(r.amount, 4), &length(r.days)]);
        out.fill("<td class=\"n\" data-label=\"Worth\">{} YIN</td><td class=\"n {}\" data-label=\"Yield so far\">{}</td>", &[&roughly(back, 4), mark, &yielded]);
        out.fill("<td class=\"n\" data-label=\"Yield now\">{}</td><td class=\"time\">", &[&yearly_now(&t, x)]).add(&progress(&t, x));
        out.fill("</td><td><span class=\"state {}\">{}</span></td></tr>", &[class, state]);
    }
    if !found.is_empty() {
        out.raw("</tbody></table></div>");
    }
    if more {
        let next = format!("{}", found.last().map_or(0, |x| x.record.id - 1));
        out.fill("<p class=\"pager\"><a href=\"{}/stakes?show={}&amp;from={}#all\">Older</a></p>", &[&v.base, if shown.is_empty() { "all" } else { shown }, &next]);
    }
    out.raw("</div>");
}

pub fn page(v: &View, q: &Fields) -> Html {
    let mut out = Html::new();
    out.raw("<section class=\"band\">").titled("h1", "Stake", "<p>Lock YIN for 1 to 5\u{202f}555 days and earn new YIN every day.</p>\
        <p>The longer the stake, the more each day pays. The fewer who stake, the more everyone earns.</p>");
    let t = match rpc::time_totals(v.node) {
        Some(t) => t,
        None => {
            out.raw("<p class=\"empty\">Not on this network</p></section>");
            return out;
        }
    };
    let mut cards = Html::new();
    let mut card = |title: &str, words: &'static str, big: String, small: String| {
        cards.fill("<div class=\"card\"><h2>{}", &[title]);
        if !words.is_empty() {
            cards.info(words);
        }
        cards.fill("</h2><p class=\"big\">{}</p><p>{}</p></div>", &[&big, &small]);
    };
    let [short, long, more] = validating::yields(v, &t);
    card("Yield now", "For stakes of 3\u{202f}641 days or more. Shorter ones earn less.", format!("{}%", hundredths(long)), String::from("A year"));
    card("Staked", "", format!("{} YIN", about(t.locked, 18, 2)), format!("{} of all YIN", percent(t.locked, t.supply)));
    card("Ratio", "The shares of all stakes, compared with those that there would be if all YIN were staked for the longest time.",
        percent(t.next_units(), t.whole()), String::from("Of all shares"));
    card("Paid today", "", {
        let paid = shares::part(t.pot(), t.active, t.active, t.whole().max(U256::ONE));
        format!("{} YIN", about(paid, 18, 2))
    }, if t.pool.is_zero() { String::from("To all who stake") } else { format!("With {} YIN from penalties", roughly(t.pool, 4)) });
    card("Share price", "It rises each day by what the longest stakes earned, and never falls.", format!("{} YIN", about(t.rate, 18, 4)),
        String::from("Only goes up"));
    card("Day", "", count(t.today), format!("Next: {}", date(t.time_of(t.today + 1))));
    out.raw("<div class=\"cards six\" data-live=\"figures\">").add(&cards).raw("</div>");
    if t.day_length != 86_400 {
        out.fill("<p class=\"dim\">Practice network: a day takes {} s</p>", &[&count(t.day_length)]);
    }
    if v.owner {
        own(&mut out, v, &t);
    }
    out.titled("h2", "Yield by ratio", "The fewer who stake, the more it pays: with a quarter of the ratio, everyone earns twice as \
        much, down to a ratio of 1%.");
    // Its table would close again with each update.
    out.raw("<div data-live=\"ratio\">").add(&yield_curve(&t)).raw("</div>");
    list(&mut out, v, q);
    let (height, end) = {
        let c = v.node.chain.lock().unwrap();
        (c.head().block.header.number, c.config.transition)
    };
    let mut words = Html::new();
    words.raw("<p>All new coins together, for miners, validators and stakes, are at most 3.69% of all coins in 366 days");
    if height < end {
        words.fill(", once the launch is over with block {}. Until then, every block makes some more.</p>", &[&count(end)]);
    } else {
        words.raw(", a third for each.</p>");
    }
    words.fill("<p>Validating takes <a href=\"{}/{}\">a bond</a> on top.</p>", &[&v.base, if v.owner { "validating" } else { "validators" }]);
    out.raw("<div class=\"titled\"><h2>A new stake earns now</h2>").info_with(&words).raw("</div><div class=\"scroll\" data-live=\"yields\"><table class=\"fit\"><thead><tr><th>Stake</th>");
    out.raw("<th class=\"n\">Yield in 365 days</th></tr></thead><tbody>");
    for (label, rate) in [("1 day", short), ("3 641 days or more", long), ("The same, and validating", long + more)] {
        out.fill("<tr><td>{}</td><td class=\"n\">{}%</td></tr>", &[label, &hundredths(rate)]);
    }
    out.raw("</tbody></table></div>").titled("h2", "Longer pays better", "Staking the same coins again and again never gets ahead: with \
        each day, the price of a share rises by what the longest stakes earned, so what a stake pays out buys no more shares than it \
        had. The last column is for days that all pay the same.");
    out.raw("<div class=\"scroll\"><table class=\"fit\"><thead><tr><th>Stake for</th>");
    out.raw("<th class=\"n\">Each day counts</th><th class=\"n\">Day by day earns at most</th>");
    out.raw("</tr></thead><tbody>");
    for days in LENGTHS {
        out.fill("<tr><td>{}</td><td class=\"n\">{}×</td>", &[&length(days), &units(U256::from_u64(10_000 + shares::bonus(days)), 4)]);
        let least = units(U256::from_u64(shares::over_and_over(1, days)), 1);
        let least = if days == 1 { String::from("the same") } else { format!("{}% of that", least) };
        out.fill("<td class=\"n\">{}</td></tr>", &[&least]);
    }
    out.raw("</tbody></table></div><details class=\"fold\"><summary>All rules</summary><ul class=\"rules\">");
    out.raw("<li>The amount makes no difference to the yield, and no computer has to run for a stake.</li>");
    out.raw("<li>Each stake is an NFT that you can sell or give away.</li>");
    out.raw("<li>A stake counts from the day after it starts. Until then, it can be taken back for free.</li>");
    out.raw("<li>Ending it early costs what half of its days earn, and at least 90 days. That can take part of the coins ");
    out.raw("that you staked.</li><li>Once it is over, end it within 14 days. After that it loses a 700th for each day, ");
    out.raw("until nothing is left.</li><li>Half of every penalty goes to the others who stake, and half is burned.</li>");
    out.raw("<li>What isn't earned is never made.</li><li>A stake that has validated can't end early any more.</li></ul>");
    out.fill("<p class=\"dim\">The rules are in the contract <a href=\"{}/address/0x{}\">0x…0947</a>, ", &[
        &v.base,
        &crate::hex::encode(&TIME),
    ]);
    out.raw("and the node itself ends each day.</p></details></section>");
    out
}

/// One stake, also if it ended long ago.
pub fn one(v: &View, id: u64) -> Option<Html> {
    let (t, x) = rpc::any_stake(v.node, id)?;
    let r = &x.record;
    let end = r.first + r.days;
    let (word, class) = state(&t, &x);
    let back = worth(&t, &x);
    let (mark, yielded) = gain(r.amount, back);
    let mut out = Html::new();
    out.fill("<section class=\"band\"><p class=\"pager\"><a href=\"{}/stakes#all\">All stakes</a></p>", &[&v.base]);
    out.fill("<div data-live=\"stake\"><h1>Stake {}</h1><p class=\"lead\"><span class=\"state {}\">{}</span></p>", &[&count(id), class, word]);
    out.raw("<div class=\"cards\">");
    let mut card = |title: &str, big: &str, mark: &str, small: &str| {
        out.fill("<div class=\"card\"><h2>{}</h2><p class=\"big {}\">{}</p><p>{}</p></div>", &[title, mark, big, small]);
    };
    card("Staked", &format!("{} YIN", about(r.amount, 18, 4)), "", &format!("For {}", length(r.days)));
    let ended = r.ended.is_some();
    card(if ended { "Paid out" } else { "Worth now" }, &format!("{} YIN", about(back, 18, 4)), "", {
        if ended { "To its last owner" } else { "With its yield" }
    });
    card("Yield so far", &yielded, mark, "Of the amount");
    if !ended {
        card("Yield now", &yearly_now(&t, &x), "", "A year");
    }
    out.raw("</div><dl class=\"facts\"><div><dt>Time</dt><dd class=\"time\">").add(&progress(&t, &x)).raw("</dd></div>");
    let owner = r.ended.as_ref().map(|e| e.owner).or(x.now.as_ref().map(|n| n.stake.owner)).unwrap_or(r.owner);
    out.raw("<div><dt>Owner</dt><dd>").add(&v.account(&owner)).raw("</dd></div>");
    if owner != r.owner {
        out.raw("<div><dt>Started by</dt><dd>").add(&v.account(&r.owner)).raw("</dd></div>");
    }
    fact(&mut out, "Shares", &format!("{}, with {}% extra for the time", about(shares::shares(r.units), 18, 4), hundredths(shares::bonus(r.days))));
    fact(&mut out, "Counts from", &when(&t, r.first));
    fact(&mut out, "Full time", &when(&t, end));
    if let Some(e) = &r.ended {
        fact(&mut out, "Ended", &format!("{} ({})", date(e.time), ago(e.time, v.now)));
        fact(&mut out, "Earned", &format!("{} YIN", about(e.payout, 18, 6)));
        fact(&mut out, "Penalty", &if e.penalty.is_zero() { String::from("None") } else { format!("{} YIN", about(e.penalty, 18, 6)) });
    } else if let Some(n) = &x.now {
        fact(&mut out, "Earned", &format!("{} YIN", about(n.payout, 18, 6)));
        if n.stake.locked_until > t.today {
            fact(&mut out, "Ending it early", "Not possible, because it has validated");
        } else if n.penalty.is_zero() {
            fact(&mut out, "Ending it now", &format!("Pays {} YIN, without a penalty", about(n.back, 18, 6)));
        } else {
            fact(&mut out, "Ending it now", &format!("Pays {} YIN, after a penalty of {} YIN", about(n.back, 18, 6), about(n.penalty, 18, 6)));
        }
        if let Some(b) = rpc::bonds_of(v.node, &n.stake.owner).iter().find(|b| b.position.id == id) {
            out.fill("<div><dt>Bond</dt><dd>{} YIN behind <a href=\"{}/validators\">validator {}</a></dd></div>", &[
                &units(b.position.bond, 18),
                &v.base,
                &count(b.position.validator as u64),
            ]);
            fact(&mut out, "From blocks", &format!("{} YIN on top, not collected yet", about(b.earned, 18, 6)));
        }
    }
    out.raw("</dl></div></section>");
    Some(out)
}

fn own(out: &mut Html, v: &View, t: &Totals) {
    let list = held(v);
    let mut mine = Vec::new();
    for h in &list {
        mine.extend(rpc::time_stakes_of(v.node, &h.account));
    }
    out.raw("<div data-live=\"mine\">");
    if !mine.is_empty() {
        out.raw("<h2>Your stakes</h2><div class=\"scroll\"><table><thead><tr><th>Account</th><th class=\"n\">Staked</th>");
        out.raw("<th class=\"n\">For</th><th class=\"n\">Shares</th><th class=\"n\">Earned so far</th><th>State</th><th></th>");
        out.raw("</tr></thead><tbody>");
        for x in &mine {
            let s = &x.stake;
            out.raw("<tr><td>").add(&v.account(&s.owner));
            out.fill("</td><td class=\"n\">{} YIN</td>", &[&about(s.amount, 18, 4)]);
            out.fill("<td class=\"n\">{}</td>", &[&length(s.days)]);
            out.fill("<td class=\"n\">{}</td>", &[&about(shares::shares(s.units), 18, 4)]);
            out.fill("<td class=\"n\">{} YIN</td><td class=\"keep\">", &[&about(x.payout, 18, 6)]);
            let (state, label, class) = match s.state(t.today) {
                _ if s.locked_until > t.today => (format!("Validates. It ends {}", when(t, s.end())), "", ""),
                "pending" | "active" if s.locked_until != 0 => (format!("Until {}", when(t, s.end())), "", ""),
                "pending" => (format!("Counts from {}", when(t, s.first)), "Take back", "plain small"),
                "active" => (format!("Until {}", when(t, s.end())), "End early", "plain small"),
                "late" => (format!("Loses coins daily. It ended {}", when(t, s.end())), "Collect", "small"),
                _ => (String::from("Finished"), "Collect", "small"),
            };
            out.fill("{}</td><td>", &[&state]);
            if !label.is_empty() {
                out.add(&button(v, "/stakes/end", "id", &format!("{}", s.id), label, class));
            }
            out.raw("</td></tr>");
        }
        out.raw("</tbody></table></div>");
        if mine.iter().any(|x| x.stake.days >= crate::stake::MIN_DAYS) {
            out.fill("<p><a href=\"{}/validating\">Earn more by validating</a></p>", &[&v.base]);
        }
    }
    out.raw("</div><h2>Start a stake</h2>");
    if list.is_empty() {
        out.fill("<p>First <a href=\"{}/accounts\">make an account</a>.</p>", &[&v.base]);
        return;
    }
    form(out, v, "/stakes/start");
    choose(out, "from", "From", &list, "");
    out.raw("<label for=\"amount\">Amount in YIN</label><input id=\"amount\" name=\"amount\" inputmode=\"decimal\" ");
    out.raw("autocomplete=\"off\" required><label for=\"days\">Days, 1 to 5555</label><input id=\"days\" name=\"days\" ");
    out.raw("inputmode=\"numeric\" autocomplete=\"off\" value=\"364\" list=\"lengths\" required><datalist id=\"lengths\">");
    for days in LENGTHS {
        out.fill("<option value=\"{}\">", &[&format!("{}", days)]);
    }
    out.raw("</datalist><button>Review</button></form>");
    let free: Vec<_> = mine.iter().filter(|x| x.stake.locked_until <= t.today).collect();
    if !free.is_empty() {
        out.raw("<details><summary>Give a stake away</summary>");
        form(out, v, "/stakes/give");
        out.raw("<label for=\"gid\">Stake</label><select id=\"gid\" name=\"id\">");
        for x in &free {
            let words = format!("{} YIN for {}, number {}", about(x.stake.amount, 18, 2), length(x.stake.days), x.stake.id);
            out.fill("<option value=\"{}\">{}</option>", &[&format!("{}", x.stake.id), &words]);
        }
        out.raw("</select><label for=\"gto\">Address of the new owner</label><input id=\"gto\" name=\"to\" ");
        out.raw("autocomplete=\"off\" spellcheck=\"false\" required><button>Review</button></form></details>");
    }
}

pub fn fact(out: &mut Html, label: &'static str, value: &str) {
    out.fill("<div><dt>{}</dt><dd>{}</dd></div>", &[label, value]);
}

pub fn start(v: &View, q: &Fields) -> Result<Done, String> {
    let value = amount(q)?;
    if value.is_zero() {
        return Err(String::from("How much do you want to stake?"));
    }
    let days = q.number("days").filter(|d| (1..=shares::MAX_DAYS).contains(d));
    let days = days.ok_or("A stake is for 1 to 5555 full days.")?;
    let call = rpc::a_call(sender(q)?, Some(TIME), value, timestake::call("stakeStart(uint256)", days));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/stakes", sent(&rpc::spend(v.node, &[call])?)));
    }
    let t = rpc::time_totals(v.node).ok_or("This network has no staking.")?;
    let more = t.units_for(value, days);
    let daily = t.day_payout(more);
    let mut facts = Html::new();
    fact(&mut facts, "For", &length(days));
    fact(&mut facts, "Shares", &format!("{}, with {}% extra for the time", about(shares::shares(more), 18, 4), hundredths(shares::bonus(days))));
    fact(&mut facts, "Counts from", &when(&t, t.today + 1));
    fact(&mut facts, "Ends", &when(&t, t.today + 1 + days));
    fact(&mut facts, "Payout", &format!(
        "about {} YIN a day, {} YIN in all, if nothing else changes",
        roughly(daily, 6),
        roughly(daily.wmul(U256::from_u64(days)), 4),
    ));
    let mut warning = Html::new();
    warning.fill("<div class=\"warn\">Locked until {}. Then collect it within 14 days.", &[&when(&t, t.today + 1 + days)]);
    let mut words = Html::new();
    words.fill("<p>Ending it earlier costs what {} days earn, which can take part of your coins.</p>", &[&count(timestake::penalty_days(days))]);
    words.raw("<p>If you collect it more than 14 days late, it loses a 700th for each day.</p>");
    warning.info_with(&words).raw("</div>");
    let fields = ["from", "amount", "days"].map(|n| (n, q.get(n)));
    review_with(v, "Start this stake?", "/stakes/start", &[call], &fields, &facts, &warning)
}

pub fn end(v: &View, q: &Fields) -> Result<Done, String> {
    let id = q.number("id").ok_or("Which stake?")?;
    let mut mine = held(v).into_iter().flat_map(|h| rpc::time_stakes_of(v.node, &h.account));
    let x = mine.find(|x| x.stake.id == id).ok_or("None of your accounts has this stake.")?;
    let call = rpc::a_call(x.stake.owner, Some(TIME), U256::ZERO, timestake::call("stakeEnd(uint256)", id));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/stakes", sent(&rpc::spend(v.node, &[call])?)));
    }
    let t = rpc::time_totals(v.node).ok_or("This network has no staking.")?;
    let mut facts = Html::new();
    fact(&mut facts, "Staked", &format!("{} YIN for {}", units(x.stake.amount, 18), length(x.stake.days)));
    fact(&mut facts, "Earned", &format!("{} YIN", about(x.payout, 18, 6)));
    fact(&mut facts, "Penalty", &format!("{} YIN", about(x.penalty, 18, 6)));
    fact(&mut facts, "You get", &format!("{} YIN", about(x.back, 18, 6)));
    let mut warning = Html::new();
    let mut title = "Collect this stake?";
    if x.stake.state(t.today) == "active" {
        title = "End this stake early?";
        warning.fill("<p class=\"warn bad\">Without a penalty from {}", &[
            &when(&t, x.stake.end()),
        ]);
        if x.back < x.stake.amount {
            warning.fill(". Now you would get {} YIN less than you staked", &[&about(x.stake.amount.wsub(x.back), 18, 6)]);
        }
        warning.raw(".</p>");
    } else if x.stake.state(t.today) == "pending" {
        title = "Take this stake back?";
    }
    review_with(v, title, "/stakes/end", &[call], &[("id", q.get("id"))], &facts, &warning)
}

pub fn give(v: &View, q: &Fields) -> Result<Done, String> {
    let id = q.number("id").ok_or("Which stake?")?;
    let to = crate::hex::address(q.get("to")).ok_or("That is not an address.")?;
    let mut mine = held(v).into_iter().flat_map(|h| rpc::time_stakes_of(v.node, &h.account));
    let x = mine.find(|x| x.stake.id == id).ok_or("None of your accounts has this stake.")?;
    let words = [U256::from_address(&x.stake.owner), U256::from_address(&to), U256::from_u64(id)];
    let data = timestake::call_with("safeTransferFrom(address,address,uint256)", &words);
    let call = rpc::a_call(x.stake.owner, Some(TIME), U256::ZERO, data);
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/stakes", sent(&rpc::spend(v.node, &[call])?)));
    }
    let mut facts = Html::new();
    fact(&mut facts, "Stake", &format!("Number {}, {} YIN for {}", id, units(x.stake.amount, 18), length(x.stake.days)));
    facts.raw("<div><dt>New owner</dt><dd>").add(&v.account(&to));
    facts.fill("<code>{}</code></dd></div>", &[&crate::hex::encode0x(&to)]);
    let mut warning = Html::new();
    warning.raw("<div class=\"warn bad\">This can't be undone.").info("The new owner gets the coins and everything they have earned. If \
        no Yin wallet made the address, the coins are lost.").raw("</div>");
    let fields = ["id", "to"].map(|n| (n, q.get(n)));
    review_with(v, "Give this stake away?", "/stakes/give", &[call], &fields, &facts, &warning)
}
