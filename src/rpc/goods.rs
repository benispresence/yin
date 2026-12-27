//! What the node answers about names, NFTs and profile pictures.

use super::*;
use crate::account::{NAMES, PROFILES};
use crate::goods;
use crate::images::Found;
use crate::names::{self, Name};
use crate::nft::{self, Collection, Listing};
use crate::timestake;

/// How many a list has at most.
const LISTED: u64 = 100;

fn show_name(n: &Name, now: u64) -> Vec<(&'static str, Json)> {
    vec![
        ("id", quantity(n.id)),
        ("name", text(&n.show())),
        ("owner", data(&n.owner)),
        ("address", if n.is_valid(now) { data(&n.target) } else { Json::Null }),
        ("until", quantity(n.until)),
    ]
}

fn show_collection(w: &World, c: &Collection) -> Json {
    let (sales, volume) = nft::totals(w, &c.at);
    let account = w.get(&c.at);
    let next = (1..=c.supply).find(|id| account.is_some_and(|a| nft::holder(a, *id).is_none()));
    object(vec![
        ("address", data(&c.at)),
        ("name", text(&c.name)),
        ("symbol", text(&c.symbol)),
        ("about", text(&c.about)),
        ("creator", data(&c.creator)),
        ("supply", quantity(c.supply)),
        ("owned", quantity(c.sold)),
        ("isOpen", Json::Bool(c.open)),
        ("price", big(c.price)),
        ("next", next.map_or(Json::Null, quantity)),
        ("royaltyBps", quantity(c.royalty)),
        ("path", text(&format!("ipfs://{}", cid::show_folder(&c.folder)))),
        ("sales", quantity(sales)),
        ("volume", big(volume)),
    ])
}

/// An NFT that the market takes. None if there is no such thing.
fn item(w: &World, at: &Address, id: u64, listing: Option<&Listing>, now: u64) -> Option<Vec<(&'static str, Json)>> {
    let owner = nft::owner_of(w, at, id, now);
    let mut out = vec![
        ("contract", data(at)),
        ("id", quantity(id)),
        ("owner", owner.map_or(Json::Null, |o| data(&o))),
        ("price", listing.map_or(Json::Null, |l| big(l.price))),
        ("canMove", Json::Bool(owner.is_some() && nft::is_free(w, at, id))),
    ];
    if *at == NAMES {
        let n = names::name(w, id)?;
        out.push(("kind", text("name")));
        out.push(("title", text(&n.show())));
        out.push(("address", data(&n.target)));
        out.push(("until", quantity(n.until)));
    } else if *at == timestake::TIME {
        let s = timestake::stake(w.get(at)?, id)?;
        out.push(("kind", text("stake")));
        out.push(("title", text(&format!("Stake {}", id))));
        out.push(("staked", big(s.amount)));
        out.push(("days", quantity(s.days)));
    } else {
        let c = nft::collection(w, at).filter(|c| (1..=c.supply).contains(&id))?;
        out.push(("kind", text("picture")));
        out.push(("title", text(&format!("{} #{}", c.name, id))));
        out.push(("royaltyBps", quantity(c.royalty)));
        if owner.is_none() && c.open {
            out.push(("firstPrice", big(c.price)));
        }
    }
    Some(out)
}

fn show_offer(o: &nft::Offer) -> Vec<(&'static str, Json)> {
    vec![("offer", quantity(o.number)), ("from", data(&o.from)), ("amount", big(o.amount)), ("until", quantity(o.until))]
}

fn resolve(w: &World, params: &[Json], now: u64) -> Answer {
    let typed = arg(params, 0).and_then(|v| v.str()).ok_or_else(|| invalid("expected a name"))?;
    let label = goods::label(typed).map_err(invalid)?;
    let found = names::find(w, &label).filter(|n| now < names::free_from(w, n));
    let mut out = vec![("isFree", Json::Bool(found.is_none())), ("pricePerYear", big(goods::price_of(&label)))];
    match &found {
        Some(n) => out.extend(show_name(n, now)),
        None => out.extend([("name", text(&format!("{}.yin", label))), ("address", Json::Null)]),
    }
    Ok(object(out))
}

fn names_of(w: &World, params: &[Json], now: u64) -> Answer {
    let who = arg_address(params, 0)?;
    let list = names::owned(w, &who, LISTED).iter().map(|n| object(show_name(n, now))).collect();
    let own = names::of(w, &who, now).map_or(Json::Null, |l| text(&format!("{}.yin", l)));
    Ok(object(vec![("goesBy", own), ("names", Json::Array(list))]))
}

fn profile(w: &World, params: &[Json], now: u64) -> Answer {
    let who = arg_address(params, 0)?;
    let own = names::of(w, &who, now).map_or(Json::Null, |l| text(&format!("{}.yin", l)));
    let picture = nft::profile(w, &who).map_or(Json::Null, |(at, id)| object(vec![("contract", data(&at)), ("id", quantity(id))]));
    Ok(object(vec![("name", own), ("picture", picture), ("registry", data(&PROFILES))]))
}

fn nfts(w: &World, params: &[Json], now: u64) -> Answer {
    let who = arg_address(params, 0)?;
    let mut all: Vec<(Address, u64)> = Vec::new();
    for (c, ids) in nft::owned(w, &who, LISTED) {
        all.extend(ids.iter().map(|id| (c.at, *id)));
    }
    all.extend(names::owned(w, &who, LISTED).iter().filter(|n| n.is_valid(now)).map(|n| (NAMES, n.id)));
    if let Some(a) = w.get(&timestake::TIME) {
        all.extend(timestake::stakes_of(a, &who, LISTED).iter().map(|s| (timestake::TIME, s.id)));
    }
    let show = |(at, id): &(Address, u64)| item(w, at, *id, nft::listing(w, at, *id, now).as_ref(), now).map(object);
    Ok(Json::Array(all.iter().filter_map(show).collect()))
}

fn one(node: &Node, w: &World, params: &[Json], now: u64) -> Answer {
    let (at, id) = (arg_address(params, 0)?, arg_number(params, 1)?);
    let mut out = match item(w, &at, id, nft::listing(w, &at, id, now).as_ref(), now) {
        Some(out) => out,
        None => return Ok(Json::Null),
    };
    out.push(("offers", Json::Array(nft::offers_on(w, &at, id, now).iter().map(|o| object(show_offer(o))).collect())));
    let traits = match nft::folder_of(w, &at).filter(|_| nft::is_collection(w, &at)) {
        Some(folder) => node.images.lock().unwrap().traits(&folder, now).here(),
        None => None,
    };
    if let Some(t) = traits {
        let element = |(name, value, many): (&str, &str, u32)| object(vec![("element", text(name)), ("value", text(value)), ("have", quantity(many as u64))]);
        out.push(("elements", Json::Array(t.of(id).into_iter().map(element).collect())));
        out.push(("rarity", t.rank(id).map_or(Json::Null, |r| quantity(r as u64))));
        out.push(("of", quantity(t.items.len() as u64)));
    }
    Ok(object(out))
}

fn market(w: &World, params: &[Json], now: u64) -> Answer {
    let at = if arg(params, 0).is_some() { Some(arg_address(params, 0)?) } else { None };
    let mut list = nft::listings(w, at.as_ref(), now);
    list.sort_by_key(|l| std::cmp::Reverse(l.since));
    let show = |l: &Listing| item(w, &l.nft, l.id, Some(l), now).map(object);
    Ok(Json::Array(list.iter().take(LISTED as usize).filter_map(show).collect()))
}

/// The answer to one of the methods. None if the method is another one.
pub fn answer(node: &Node, method: &str, params: &[Json]) -> Option<Answer> {
    let (w, now) = (node.chain.lock().unwrap().head_world().clone(), now());
    Some(match method {
        "yin_resolveName" => resolve(&w, params, now),
        "yin_names" => names_of(&w, params, now),
        "yin_profile" => profile(&w, params, now),
        "yin_nfts" => nfts(&w, params, now),
        "yin_nft" => one(node, &w, params, now),
        "yin_market" => market(&w, params, now),
        "yin_collections" => {
            let latest = (0..nft::count(&w)).rev().take(LISTED as usize).filter_map(|i| nft::collection(&w, &nft::nth(&w, i)?));
            Ok(Json::Array(latest.map(|c| show_collection(&w, &c)).collect()))
        }
        "yin_collection" => arg_address(params, 0).map(|at| nft::collection(&w, &at).map_or(Json::Null, |c| show_collection(&w, &c))),
        "yin_offer" => arg_number(params, 0).map(|n| {
            nft::offer(&w, n).map_or(Json::Null, |o| {
                let item = item(&w, &o.nft, o.id, None, now).unwrap_or_default();
                let mut out = show_offer(&o);
                out.extend([("contract", data(&o.nft)), ("id", quantity(o.id))]);
                out.extend(item.into_iter().filter(|f| f.0 == "title" || f.0 == "royaltyBps"));
                object(out)
            })
        }),
        "yin_getPicture" => picture(node, &w, params, now),
        _ => return None,
    })
}

fn picture(node: &Node, w: &World, params: &[Json], now: u64) -> Answer {
    let (at, id) = (arg_address(params, 0)?, arg_number(params, 1)?);
    let c = nft::collection(w, &at).filter(|c| (1..=c.supply).contains(&id)).ok_or_else(|| invalid("there is no such picture"))?;
    match node.images.lock().unwrap().of_collection(&c.folder, id, now) {
        Found::Here(file) => Ok(data(&file)),
        Found::Loading => Ok(Json::Null),
        Found::Not => Err(server("the collection has no such file")),
    }
}
