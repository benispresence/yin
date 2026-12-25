//! The pages of validating: the node's keys, beginning a validator with a time
//! stake and a bond, lending a time stake to somebody else's validator, and
//! what all of that has earned.

use super::control::{button, choose, form, held, review_with, sent, Done, Held};
use super::time::{fact, hundredths, length, roughly, when};
use super::{Fields, View};
use crate::account::Address;
use crate::html::{about, count, parse_units, units, Html};
use crate::rpc::{self, Bond};
use crate::stake::{self, STAKING};
use crate::timestake::{call, call_with, TimeStake, Totals};
use crate::u256::U256;
use crate::{hex, shares};

/// A key that this node votes with: its name, the public key, and how many
/// signatures are left.
type Key = (String, [u8; 40], u64);

fn keys(v: &View) -> Vec<Key> {
    let running = v.node.validators.lock().unwrap();
    running.iter().map(|r| (r.name.clone(), r.signer.public(), r.signer.remaining())).collect()
}

fn bonds(v: &View, list: &[Held]) -> Vec<Bond> {
    list.iter().flat_map(|h| rpc::bonds_of(v.node, &h.account)).collect()
}

/// The owner's time stakes that can still begin to validate.
fn ready(v: &View, list: &[Held], t: &Totals) -> Vec<TimeStake> {
    let banned = |id: u64| {
        let chain = v.node.chain.lock().unwrap();
        chain.head_world().get(&STAKING).is_some_and(|s| stake::is_banned(s, id))
    };
    let all = list.iter().flat_map(|h| rpc::time_stakes_of(v.node, &h.account)).map(|x| x.stake);
    let long = all.filter(|s| s.days >= stake::MIN_DAYS && s.end() > t.today + stake::DELAY && s.locked_until <= t.today);
    long.filter(|s| !banned(s.id)).collect()
}

fn bond_state(t: &Totals, b: &Bond) -> String {
    match b.state(t.today) {
        "burned" => String::from("The validator broke a rule. The bond is burned."),
        "free" => String::from("Over. The bond is free."),
        "waiting" => format!("Begins {}", when(t, b.position.first)),
        "active" => format!("Active until {}", when(t, b.last())),
        _ => format!("Over. The bond is free from {}", when(t, b.free)),
    }
}

pub fn page(v: &View) -> Html {
    let mut out = Html::new();
    out.raw("<section class=\"band\"><h1>Validating</h1><p class=\"lead\">Put a time stake of 364 days or more to work: ");
    out.raw("it then also earns from staked blocks, by its shares. That takes a bond of a quarter of its amount on top, ");
    out.raw("and only the bond can be burned if the validator breaks a rule.</p>");
    let t = match rpc::time_totals(v.node) {
        Some(t) => t,
        None => {
            out.raw("<p>This network has no staking.</p></section>");
            return out;
        }
    };
    let head = v.node.chain.lock().unwrap().head();
    out.fill("<p>{} validators are active, with {} YIN in bonds. ", &[
        &count(head.set.len() as u64),
        &about(U256::from_u128(head.set.bond), 18, 2),
    ]);
    out.fill("<a href=\"{}/validators\">See them all</a></p>", &[&v.base]);
    let list = held(v);
    let own = bonds(v, &list);
    let keys = keys(v);
    // An own validator that isn't active is only known by its operator.
    let mine = |public: &[u8]| {
        let known = own.iter().filter(|b| b.is_founder()).map(|b| &b.validator);
        known.chain(head.set.list.iter()).find(|x| x.key_hash == stake::key_hash(public, &x.operator))
    };
    if !keys.is_empty() {
        out.raw("<div class=\"scroll\" data-live=\"keys\"><table><thead><tr><th>Key on this node</th><th>State</th>");
        out.raw("<th class=\"n\">Bonds</th><th class=\"n\">Signatures left</th><th></th></tr></thead><tbody>");
        for (name, public, left) in &keys {
            let entry = mine(public);
            let state = match entry {
                None => String::from("Has no validator yet"),
                Some(x) if x.slashed != 0 => String::from("Slashed"),
                Some(x) if head.set.get(x.index).is_some() => format!("Active as validator {}", x.index),
                Some(x) if x.until <= t.today => String::from("Closed"),
                Some(x) => format!("Validator {}, not active yet", x.index),
            };
            let bond = entry.map_or(String::from("0"), |x| about(U256::from_u128(x.bond), 18, 2));
            out.fill("<tr><td>{}</td><td>{}</td><td class=\"n\">{} YIN</td>", &[name, &state, &bond]);
            out.fill("<td class=\"n\">{}</td><td>", &[&count(*left)]);
            out.add(&button(v, "/staking/remove", "key", &hex::encode0x(public), "Stop", "plain small")).raw("</td></tr>");
        }
        out.raw("</tbody></table></div>");
    }
    if !own.is_empty() {
        out.raw("<h2>Your time stakes that validate</h2><div class=\"scroll\" data-live=\"bonds\"><table><thead><tr>");
        out.raw("<th>Stake</th><th>Validator</th><th class=\"n\">Bond</th><th class=\"n\">Earned from blocks</th>");
        out.raw("<th>State</th><th></th></tr></thead><tbody>");
        for b in &own {
            let id = format!("{}", b.position.id);
            let role = if b.is_founder() { "your own" } else { "lent" };
            out.fill("<tr><td>Number {}</td><td>{}, {}</td>", &[&id, &count(b.position.validator as u64), role]);
            out.fill("<td class=\"n\">{} YIN</td><td class=\"n\">{} YIN</td>", &[
                &about(b.position.bond, 18, 4),
                &about(b.earned, 18, 6),
            ]);
            out.fill("<td class=\"keep\">{}</td><td class=\"acts\">", &[&bond_state(&t, b)]);
            let state = b.state(t.today);
            if state == "free" || state == "burned" {
                let label = if state == "free" { "Take the bond back" } else { "Close" };
                out.add(&button(v, "/staking/withdraw", "id", &id, label, "small"));
            } else {
                if !b.earned.is_zero() {
                    out.add(&button(v, "/staking/claim", "id", &id, "Collect", "small"));
                }
                if b.last() > t.today + stake::DELAY {
                    out.add(&button(v, "/staking/leave", "id", &id, "Leave", "plain small"));
                }
            }
            out.raw("</td></tr>");
        }
        out.raw("</tbody></table></div>");
    }
    let free = ready(v, &list, &t);
    out.raw("<div class=\"two\"><section><h2>Lend a time stake</h2><p>Somebody else's validator does the work, and keeps ");
    out.raw("its fee. If it breaks a rule, your bond burns with its own, so choose one that you trust.</p>");
    if free.is_empty() {
        need(&mut out, v);
    } else {
        form(&mut out, v, "/staking/lend");
        pick_stake(&mut out, &free, "lstake");
        out.raw("<label for=\"validator\">Number of the validator</label><input id=\"validator\" name=\"validator\" ");
        out.raw("inputmode=\"numeric\" autocomplete=\"off\" required>");
        bond_field(&mut out, "lbond", "a quarter of the stake");
        out.raw("<button>Review</button></form>");
    }
    out.raw("</section><section><h2>Run a validator</h2><p>This computer has to stay online: only votes earn. ");
    out.raw("Others can lend you their time stakes.</p>");
    let unused: Vec<&Key> = keys.iter().filter(|k| mine(&k.1).is_none()).collect();
    if free.is_empty() {
        need(&mut out, v);
    } else if unused.is_empty() {
        out.raw("<p class=\"dim\">This needs a validator key first. Make one below.</p>");
    } else {
        form(&mut out, v, "/staking/begin");
        pick_stake(&mut out, &free, "bstake");
        out.raw("<label for=\"key\">With the key</label><select id=\"key\" name=\"key\">");
        for (name, public, _) in &unused {
            out.fill("<option value=\"{}\">{}</option>", &[&hex::encode0x(public), name]);
        }
        out.raw("</select><label for=\"fee\">Your fee in percent of what lent stakes earn. It can never change</label>");
        out.raw("<input id=\"fee\" name=\"fee\" value=\"5\" inputmode=\"decimal\" autocomplete=\"off\" required>");
        bond_field(&mut out, "bbond", "a quarter of the stake, and at least 32");
        out.raw("<button>Review</button></form>");
    }
    out.raw("</section></div><ol class=\"steps\"><li><h2>Make a validator key</h2>");
    form(&mut out, v, "/staking/key");
    out.raw("<label for=\"kname\">Name</label><input id=\"kname\" name=\"name\" placeholder=\"validator\" maxlength=\"40\" ");
    out.raw("autocomplete=\"off\"><label for=\"size\">How many signatures it can make</label><select id=\"size\" ");
    out.raw("name=\"size\"><option value=\"large\">33 981 680, for years. Takes minutes to make</option>");
    out.raw("<option value=\"small\">130 687, to try it out. Takes a second</option></select>");
    out.raw("<button>Make key</button></form></li><li><h2>Open a key file</h2>");
    form(&mut out, v, "/staking/open");
    out.raw("<label for=\"vfile\">Path of the file on this computer</label><input id=\"vfile\" name=\"file\" ");
    out.raw("autocomplete=\"off\" spellcheck=\"false\"><button>Open key</button></form>");
    out.raw("<p class=\"warn\">Never run one validator key in two places. It would sign two blocks for one turn, and that ");
    out.raw("burns all bonds behind it.</p></li><li><h2>Choose where tips go</h2>");
    let fees = hex::encode0x(&*v.node.fees.lock().unwrap());
    form(&mut out, v, "/staking/fees");
    if list.is_empty() {
        out.raw("<label for=\"to\">Address</label><input id=\"to\" name=\"to\" autocomplete=\"off\" spellcheck=\"false\">");
    } else {
        choose(&mut out, "to", "Tips of your blocks go to", &list, &fees);
    }
    out.raw("<button>Save</button></form></li></ol><h2>The rules</h2><ul class=\"rules\">");
    out.raw("<li>Blocks pay by the shares of the time stakes. So a longer stake earns more from them too. Collect that ");
    out.raw("whenever you like.</li><li>Votes and turns count by the bonds.</li>");
    out.raw("<li>Beginning and leaving take two days, and the bond stays seven days longer.</li>");
    out.raw("<li>A time stake that has validated can no longer end early, only be sold or given away once its bond is ");
    out.raw("back.</li><li>If a validator votes or proposes twice for one turn, all bonds behind it are burned, the lent ");
    out.raw("ones too. The time stakes themselves stay, but the operator's own can never validate again.</li></ul></section>");
    out
}

fn need(out: &mut Html, v: &View) {
    out.fill("<p class=\"dim\">This needs a <a href=\"{}/time\">time stake</a> of at least 364 days that doesn't ", &[&v.base]);
    out.raw("validate yet.</p>");
}

fn pick_stake(out: &mut Html, free: &[TimeStake], id: &str) {
    out.fill("<label for=\"{}\">Time stake</label><select id=\"{}\" name=\"stake\">", &[id, id]);
    for s in free {
        let words = format!("{} YIN for {}, number {}", about(s.amount, 18, 2), length(s.days), s.id);
        out.fill("<option value=\"{}\">{}</option>", &[&format!("{}", s.id), &words]);
    }
    out.raw("</select>");
}

fn bond_field(out: &mut Html, id: &str, least: &str) {
    out.fill("<label for=\"{}\">Bond in YIN. Empty means the least: {}</label>", &[id, least]);
    out.fill("<input id=\"{}\" name=\"bond\" inputmode=\"decimal\" autocomplete=\"off\">", &[id]);
}

/// The time stake of a form, and its bond.
fn chosen(v: &View, q: &Fields, t: &Totals, operator: bool) -> Result<(TimeStake, U256), String> {
    let id = q.number("stake").ok_or("Which time stake?")?;
    let free = ready(v, &held(v), t);
    let s = free.into_iter().find(|s| s.id == id).ok_or("This time stake can't validate.")?;
    let least = stake::least_bond(s.amount, operator);
    let bond = if q.get("bond").is_empty() {
        least
    } else {
        parse_units(q.get("bond"), 18).ok_or("The bond is not an amount.")?
    };
    if bond < least {
        return Err(format!("The bond must be at least {} YIN.", units(least, 18)));
    }
    Ok((s, bond))
}

/// What a time stake would earn, and what is at risk.
fn outlook(v: &View, t: &Totals, s: &TimeStake, fee: u64) -> Html {
    let mut facts = Html::new();
    let each = rpc::validating_payout(v.node, t, s.units);
    let each = each.wmul(U256::from_u64(10_000 - fee)).div(U256::from_u64(10_000));
    fact(&mut facts, "Time stake", &format!("Number {}, {} YIN for {}", s.id, units(s.amount, 18), length(s.days)));
    fact(&mut facts, "Begins", &when(t, t.today + stake::DELAY));
    fact(&mut facts, "From blocks", &format!(
        "about {} YIN a day, if nothing else changes and no vote is missed. The time stake keeps earning too.",
        roughly(each, 6),
    ));
    facts
}

fn risk(own: bool) -> Html {
    let mut out = Html::new();
    if own {
        out.raw("<p class=\"warn\">Run this key on one computer only. If it signs two votes or blocks for one turn, your bond ");
        out.raw("and all others behind it are burned, and this time stake can never validate again. ");
    } else {
        out.raw("<p class=\"warn\">If this validator breaks a rule, your bond is burned. ");
    }
    out.raw("From now on the time stake can no longer end early.</p>");
    out
}

pub fn begin(v: &View, q: &Fields) -> Result<Done, String> {
    let t = rpc::time_totals(v.node).ok_or("This network has no staking.")?;
    let public = hex::decode(q.get("key")).filter(|k| k.len() == 40).ok_or("Which key?")?;
    let fee = parse_units(q.get("fee"), 2).map(|f| f.sat_u64()).filter(|f| *f <= 10_000);
    let fee = fee.ok_or("The fee is a number from 0 to 100, with up to two decimal places.")?;
    let (s, bond) = chosen(v, q, &t, true)?;
    let key = U256::from_be(&stake::key_hash(&public, &s.owner));
    let words = [key, U256::from_u64(fee), U256::from_u64(s.id)];
    let tx = rpc::a_call(s.owner, Some(STAKING), bond, call_with("register(bytes32,uint256,uint256)", &words));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/staking", sent(&rpc::spend(v.node, tx)?)));
    }
    let mut facts = outlook(v, &t, &s, 0);
    fact(&mut facts, "Your fee", &format!("{}% of what lent stakes earn", hundredths(fee)));
    let fields = ["stake", "key", "fee", "bond"].map(|n| (n, q.get(n)));
    review_with(v, "Begin this validator?", "/staking/begin", &tx, &fields, &facts, &risk(true))
}

pub fn lend(v: &View, q: &Fields) -> Result<Done, String> {
    let t = rpc::time_totals(v.node).ok_or("This network has no staking.")?;
    let index = q.number("validator").and_then(|n| u32::try_from(n).ok()).ok_or("Which validator?")?;
    let validator = {
        let chain = v.node.chain.lock().unwrap();
        chain.head_world().get(&STAKING).and_then(|s| stake::validator(s, index))
    };
    let validator = validator.ok_or("There is no such validator.")?;
    if validator.slashed != 0 || validator.until <= t.today + stake::DELAY {
        return Err(String::from("This validator is closed."));
    }
    let (s, bond) = chosen(v, q, &t, false)?;
    let words = [U256::from_u64(index as u64), U256::from_u64(s.id)];
    let tx = rpc::a_call(s.owner, Some(STAKING), bond, call_with("join(uint256,uint256)", &words));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/staking", sent(&rpc::spend(v.node, tx)?)));
    }
    let mut facts = outlook(v, &t, &s, validator.fee);
    let operator: Address = validator.operator;
    facts.raw("<div><dt>Validator</dt><dd>").fill("Number {} of ", &[&count(index as u64)]).add(&v.account(&operator));
    facts.raw("</dd></div>");
    fact(&mut facts, "Its fee", &format!("{}%", hundredths(validator.fee)));
    let fields = ["stake", "validator", "bond"].map(|n| (n, q.get(n)));
    review_with(v, "Lend this time stake?", "/staking/lend", &tx, &fields, &facts, &risk(false))
}

fn find(v: &View, q: &Fields) -> Result<Bond, String> {
    let id = q.number("id").ok_or("Which time stake?")?;
    let own = bonds(v, &held(v));
    own.into_iter().find(|b| b.position.id == id).ok_or(String::from("None of your accounts has this one."))
}

pub fn collect(v: &View, q: &Fields) -> Result<Done, String> {
    let b = find(v, q)?;
    let tx = rpc::a_call(b.position.owner, Some(STAKING), U256::ZERO, call("claim(uint256)", b.position.id));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/staking", sent(&rpc::spend(v.node, tx)?)));
    }
    let mut facts = Html::new();
    fact(&mut facts, "You get", &format!("{} YIN", about(b.earned, 18, 6)));
    review_with(v, "Collect this?", "/staking/claim", &tx, &[("id", q.get("id"))], &facts, &Html::new())
}

pub fn leave(v: &View, q: &Fields) -> Result<Done, String> {
    let b = find(v, q)?;
    let t = rpc::time_totals(v.node).ok_or("This network has no staking.")?;
    let tx = rpc::a_call(b.position.owner, Some(STAKING), U256::ZERO, call("leave(uint256)", b.position.id));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/staking", sent(&rpc::spend(v.node, tx)?)));
    }
    let last = t.today + stake::DELAY;
    let mut facts = Html::new();
    fact(&mut facts, "Stops", &when(&t, last));
    fact(&mut facts, "Bond is free", &when(&t, last + stake::RELEASE));
    let mut warning = Html::new();
    if b.is_founder() {
        warning.raw("<p class=\"warn\">This closes the validator, also for everybody who lent it a time stake. Keep it running ");
        warning.raw("until then.</p>");
    }
    review_with(v, "Stop validating?", "/staking/leave", &tx, &[("id", q.get("id"))], &facts, &warning)
}

pub fn withdraw(v: &View, q: &Fields) -> Result<Done, String> {
    let b = find(v, q)?;
    let tx = rpc::a_call(b.position.owner, Some(STAKING), U256::ZERO, call("withdraw(uint256)", b.position.id));
    if q.get("sure") == "yes" {
        return Ok(Done::Go("/staking", sent(&rpc::spend(v.node, tx)?)));
    }
    let bond = if b.lost { U256::ZERO } else { b.position.bond };
    let mut facts = Html::new();
    fact(&mut facts, "Bond", &format!("{} YIN{}", units(bond, 18), if b.lost { ", as it was burned" } else { "" }));
    fact(&mut facts, "Earned", &format!("{} YIN", about(b.earned, 18, 6)));
    fact(&mut facts, "You get", &format!("{} YIN", about(bond.wadd(b.earned), 18, 6)));
    review_with(v, "Take this back?", "/staking/withdraw", &tx, &[("id", q.get("id"))], &facts, &Html::new())
}

/// What one share more would earn in 365 days, in hundredths of a percent of the
/// coins that it costs: for the shortest and the longest time, and on top by
/// validating with the longest.
pub fn yields(v: &View, t: &Totals) -> [u64; 3] {
    // Few enough coins to change nothing.
    let coin = U256::from_u64(1_000_000_000_000_000_000);
    let year = U256::from_u64(365 * 10_000);
    let rate = |daily: U256| daily.wmul(year).div(coin).sat_u64();
    let longest = t.units_for(coin, shares::MAX_DAYS);
    [rate(t.day_payout(t.units_for(coin, 1))), rate(t.day_payout(longest)), rate(rpc::validating_payout(v.node, t, longest))]
}
