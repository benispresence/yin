//! The page of time staking: its figures for everyone, and for the node's owner
//! also their stakes, starting and ending one.

use super::control::{amount, button, choose, form, held, review_with, sender, sent, Done};
use super::{validating, Fields, View};
use crate::html::{about, count, date, units, Html};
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

pub fn page(v: &View) -> Html {
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>Time staking</h1><p class=\"lead\">Lock YIN for 1 to 5\u{202f}555 days and earn new ");
    out.raw("YIN. A longer stake counts more for every one of its days, up to three times as much. The amount makes no ");
    out.raw("difference to that, and no computer has to run for it. Each stake is an NFT that you can sell or give away.</p>");
    let t = match rpc::time_totals(v.node) {
        Some(t) => t,
        None => {
            out.raw("<p>This network has no time staking.</p></section>");
            return out;
        }
    };
    let part = t.locked.wmul(U256::from_u64(10_000)).div(t.supply).sat_u64();
    let mut cards = Html::new();
    let mut card = |title: &str, big: String, small: String| {
        cards.fill("<div class=\"card\"><h2>{}</h2><p class=\"big\">{}</p><p>{}</p></div>", &[title, &big, &small]);
    };
    card("Locked", format!("{} YIN", about(t.locked, 18, 2)), format!("{}% of all YIN", hundredths(part)));
    let whole = t.whole().max(U256::ONE);
    card("Paid for today", format!("{} YIN", about(shares::part(t.pot(), t.active, t.active, whole), 18, 2)), {
        if t.pool.is_zero() { String::from("Shared by all who stake") } else { format!("{} from penalties are left", about(t.pool, 18, 4)) }
    });
    let staked = t.active.wmul(U256::from_u64(10_000)).div(whole).sat_u64();
    card("Shares", format!("{}%", hundredths(staked)), String::from("Of all that there could be"));
    card("Price of a share", format!("{} YIN", about(t.rate, 18, 4)), String::from("It only goes up"));
    card("Day", count(t.today), format!("The next begins {}", date(t.time_of(t.today + 1))));
    out.raw("<div class=\"cards\" data-live=\"figures\">").add(&cards).raw("</div>");
    if t.day_length != 86_400 {
        out.fill("<p class=\"dim\">On this test network, a day takes {} seconds.</p>", &[&count(t.day_length)]);
    }
    if v.owner {
        own(&mut out, v, &t);
    }
    let [short, long, more] = validating::yields(v, &t);
    out.raw("<h2>What it pays now</h2><div class=\"scroll\" data-live=\"yields\"><table class=\"fit\"><thead><tr><th>Stake</th>");
    out.raw("<th class=\"n\">New coins in 365 days</th></tr></thead><tbody>");
    for (label, rate) in [("For 1 day", short), ("For 3 641 days or more", long), ("The same, and validating with it", long + more)] {
        out.fill("<tr><td>{}</td><td class=\"n\">{}%</td></tr>", &[label, &hundredths(rate)]);
    }
    out.raw("</tbody></table></div><p>The more shares there are, the less each one earns: with four times as many, half as ");
    out.raw("much. All new coins together, for miners, validators and time stakes, are at most 3.69% of all coins in 366 ");
    out.raw("days, ");
    let (height, end) = {
        let c = v.node.chain.lock().unwrap();
        (c.head().block.header.number, c.config.transition)
    };
    if height < end {
        out.fill("once the launch is over with block {}. Until then, every block makes some more. ", &[&count(end)]);
    } else {
        out.raw("a third for each. ");
    }
    out.fill("Validating takes <a href=\"{}/{}\">a bond</a> on top.</p>", &[&v.base, if v.owner { "staking" } else { "validators" }]);
    out.raw("<h2>Longer pays better</h2><div class=\"scroll\"><table class=\"fit\"><thead><tr><th>Stake for</th>");
    out.raw("<th class=\"n\">Each day counts</th><th class=\"n\">One day at a time, over and over, earns at most</th>");
    out.raw("</tr></thead><tbody>");
    for days in LENGTHS {
        out.fill("<tr><td>{}</td><td class=\"n\">{}×</td>", &[&length(days), &units(U256::from_u64(10_000 + shares::bonus(days)), 4)]);
        let least = units(U256::from_u64(shares::over_and_over(1, days)), 1);
        let least = if days == 1 { String::from("the same") } else { format!("{}% of that", least) };
        out.fill("<td class=\"n\">{}</td></tr>", &[&least]);
    }
    out.raw("</tbody></table></div><p>Staking the same coins again and again never gets ahead: with each day, the price ");
    out.raw("of a share rises by what the longest stakes earned, so what a stake pays out buys no more shares than it had. ");
    out.raw("The last column is for days that all pay the same.</p><h2>The rules</h2><ul class=\"rules\">");
    out.raw("<li>A stake counts from the day after it starts. Until then, it can be taken back for free.</li>");
    out.raw("<li>Ending it early costs what half of its days earn, and at least 90 days. That can take part of the coins ");
    out.raw("that you staked.</li><li>Once it is over, end it within 14 days. After that it loses a 700th for each day, ");
    out.raw("until nothing is left.</li><li>Half of every penalty goes to the others who stake, and half is burned.</li>");
    out.raw("<li>What isn't earned is never made.</li><li>A stake that has validated can't end early any more.</li></ul>");
    out.fill("<p class=\"dim\">The rules are in the contract <a href=\"{}/address/0x{}\">0x…0947</a>, ", &[
        &v.base,
        &crate::hex::encode(&TIME),
    ]);
    out.raw("and the node itself ends each day.</p></section>");
    out
}

fn own(out: &mut Html, v: &View, t: &Totals) {
    let list = held(v);
    let mut mine = Vec::new();
    for h in &list {
        mine.extend(rpc::time_stakes_of(v.node, &h.account));
    }
    out.raw("<div data-live=\"mine\">");
    if !mine.is_empty() {
        out.raw("<h2>Your time stakes</h2><div class=\"scroll\"><table><thead><tr><th>Account</th><th class=\"n\">Staked</th>");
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
                out.add(&button(v, "/time/end", "id", &format!("{}", s.id), label, class));
            }
            out.raw("</td></tr>");
        }
        out.raw("</tbody></table></div>");
        if mine.iter().any(|x| x.stake.days >= crate::stake::MIN_DAYS) {
            out.fill("<p>With a stake of 364 days or more, you can <a href=\"{}/staking\">validate</a> and earn more.</p>", &[&v.base]);
        }
    }
    out.raw("</div><h2>Start a time stake</h2>");
    if list.is_empty() {
        out.fill("<p>First <a href=\"{}/accounts\">make an account</a>.</p>", &[&v.base]);
        return;
    }
    form(out, v, "/time/start");
    choose(out, "from", "From", &list, "");
    out.raw("<label for=\"amount\">Amount in YIN</label><input id=\"amount\" name=\"amount\" inputmode=\"decimal\" ");
    out.raw("autocomplete=\"off\" required><label for=\"days\">Days, from 1 to 5555</label><input id=\"days\" name=\"days\" ");
    out.raw("inputmode=\"numeric\" autocomplete=\"off\" value=\"364\" list=\"lengths\" required><datalist id=\"lengths\">");
    for days in LENGTHS {
        out.fill("<option value=\"{}\">", &[&format!("{}", days)]);
    }
    out.raw("</datalist><button>Review</button></form>");
    let free: Vec<_> = mine.iter().filter(|x| x.stake.locked_until <= t.today).collect();
    if !free.is_empty() {
        out.raw("<details><summary>Give a time stake to somebody else</summary>");
        form(out, v, "/time/give");
        out.raw("<label for=\"gid\">Time stake</label><select id=\"gid\" name=\"id\">");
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
    let days = days.ok_or("A time stake is for 1 to 5555 full days.")?;
    let call = rpc::a_call(sender(q)?, Some(TIME), value, timestake::call("stakeStart(uint256)", days));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/time", sent(&rpc::spend(v.node, call)?)));
    }
    let t = rpc::time_totals(v.node).ok_or("This network has no time staking.")?;
    let more = t.units_for(value, days);
    let daily = t.day_payout(more);
    let mut facts = Html::new();
    fact(&mut facts, "For", &length(days));
    fact(&mut facts, "Shares", &format!("{}, with {}% extra for the time", about(shares::shares(more), 18, 4), hundredths(shares::bonus(days))));
    fact(&mut facts, "Counts from", &when(&t, t.today + 1));
    fact(&mut facts, "Ends", &when(&t, t.today + 1 + days));
    fact(&mut facts, "Payout", &format!(
        "about {} YIN a day, so {} YIN in all, if nothing else changes. When others stake too, it is less.",
        roughly(daily, 6),
        roughly(daily.wmul(U256::from_u64(days)), 4),
    ));
    let mut warning = Html::new();
    warning.fill("<p class=\"warn\">The coins are locked until {}. Ending it earlier costs what {} days earn. ", &[
        &when(&t, t.today + 1 + days),
        &count(timestake::penalty_days(days)),
    ]);
    warning.raw("Once it is over, collect it within 14 days, or it begins to lose coins.</p>");
    let fields = ["from", "amount", "days"].map(|n| (n, q.get(n)));
    review_with(v, "Start this time stake?", "/time/start", &call, &fields, &facts, &warning)
}

pub fn end(v: &View, q: &Fields) -> Result<Done, String> {
    let id = q.number("id").ok_or("Which stake?")?;
    let mut mine = held(v).into_iter().flat_map(|h| rpc::time_stakes_of(v.node, &h.account));
    let x = mine.find(|x| x.stake.id == id).ok_or("None of your accounts has this stake.")?;
    let call = rpc::a_call(x.stake.owner, Some(TIME), U256::ZERO, timestake::call("stakeEnd(uint256)", id));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/time", sent(&rpc::spend(v.node, call)?)));
    }
    let t = rpc::time_totals(v.node).ok_or("This network has no time staking.")?;
    let mut facts = Html::new();
    fact(&mut facts, "Staked", &format!("{} YIN for {}", units(x.stake.amount, 18), length(x.stake.days)));
    fact(&mut facts, "Earned", &format!("{} YIN", about(x.payout, 18, 6)));
    fact(&mut facts, "Penalty", &format!("{} YIN", about(x.penalty, 18, 6)));
    fact(&mut facts, "You get", &format!("{} YIN", about(x.back, 18, 6)));
    let mut warning = Html::new();
    let mut title = "Collect this stake?";
    if x.stake.state(t.today) == "active" {
        title = "End this stake early?";
        warning.fill("<p class=\"warn bad\">It is over on {}. If you wait until then, there is no penalty", &[
            &when(&t, x.stake.end()),
        ]);
        if x.back < x.stake.amount {
            warning.fill(". Now you would get {} YIN less than you staked", &[&about(x.stake.amount.wsub(x.back), 18, 6)]);
        }
        warning.raw(".</p>");
    } else if x.stake.state(t.today) == "pending" {
        title = "Take this stake back?";
    }
    review_with(v, title, "/time/end", &call, &[("id", q.get("id"))], &facts, &warning)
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
        return Ok(Done::Go("/time", sent(&rpc::spend(v.node, call)?)));
    }
    let mut facts = Html::new();
    fact(&mut facts, "Time stake", &format!("Number {}, {} YIN for {}", id, units(x.stake.amount, 18), length(x.stake.days)));
    facts.raw("<div><dt>New owner</dt><dd>").add(&v.account(&to));
    facts.fill("<code>{}</code></dd></div>", &[&crate::hex::encode0x(&to)]);
    let mut warning = Html::new();
    warning.raw("<p class=\"warn\">The new owner gets the coins and everything they have earned. This can't be undone, and ");
    warning.raw("if no Yin wallet made the address, the coins are lost.</p>");
    let fields = ["id", "to"].map(|n| (n, q.get(n)));
    review_with(v, "Give this time stake away?", "/time/give", &call, &fields, &facts, &warning)
}
