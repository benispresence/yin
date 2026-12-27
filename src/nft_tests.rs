//! Tests of names, collections, the market and profile pictures on a chain: that
//! the node reads from the contracts what they mean.

use crate::account::{Address, BURN, NAMES};
use crate::chain::Chain;
use crate::chain_tests::{big, coins, key, owner, Net};
use crate::config::Config;
use crate::goods::{Act, Plan};
use crate::keys::sign_tx;
use crate::state::World;
use crate::timestake::{self, TIME};
use crate::trade::Call;
use crate::u256::U256;
use crate::{names, nft, wallet};

fn net() -> Net {
    let mut net = Net { chain: Chain::new(Config::dev(4, 12, 0), true), signers: Vec::new() };
    net.run(1);
    net
}

fn send(net: &mut Net, who: usize, calls: Vec<Call>) -> bool {
    let me = owner(who);
    let mut signer = key(who);
    let calls = calls.into_iter().map(|c| (Some(c.to), c.value, c.data, 6_000_000)).collect();
    let nonce = net.chain.head_world().get(&me).map_or(0, |a| a.nonce);
    let id = net.chain.config.chain_id;
    let frames = wallet::batch(&signer.public(), calls);
    let mut tx = wallet::build(id, me, nonce, big(1), big(100_000_000_000), frames);
    net.chain.submit(sign_tx(&mut tx, &mut [&mut signer]).unwrap()).unwrap();
    net.run(1);
    net.chain.head().receipts.last().unwrap().success
}

fn act(net: &mut Net, who: usize, acts: &[Act]) -> bool {
    send(net, who, acts.iter().map(|a| a.call()).collect())
}

fn now(net: &Net) -> (World, u64) {
    (net.chain.head_world().clone(), net.chain.head().block.header.timestamp)
}

fn burned(net: &Net) -> U256 {
    net.chain.head_world().get(&BURN).unwrap().slot(&U256::ZERO)
}

#[test]
fn names_stand_for_addresses() {
    let mut net = net();
    let register = |l: &str, years| Act::Register { label: String::from(l), years };
    let before = burned(&net);
    assert!(act(&mut net, 0, &[register("alice", 2)]));
    assert_eq!(burned(&net).wsub(before), coins(2));
    assert!(!act(&mut net, 1, &[register("alice", 1)]), "it is taken");
    assert!(act(&mut net, 0, &[register("al-1", 1)]));
    let (w, t) = now(&net);
    let n = names::find(&w, "alice").unwrap();
    // A day of a dev network has 60 seconds.
    let year = 365 * net.chain.config.day;
    assert_eq!((names::year(&w), names::count(&w), n.id, n.owner, n.target), (year, 2, 1, owner(0), owner(0)));
    assert_eq!((n.label.as_str(), n.until - n.since), ("alice", 2 * year));
    assert_eq!(names::resolve(&w, "alice", t), Some(owner(0)));
    assert_eq!(names::resolve(&w, "alice", n.until), None);
    assert_eq!(names::resolve(&w, "nobody", t), None);
    assert_eq!(names::of(&w, &owner(0), t).as_deref(), Some("alice"));
    assert_eq!(names::of(&w, &owner(0), n.until), None);
    assert_eq!(names::free_from(&w, &n), n.until + year / 12);
    assert_eq!(names::owned(&w, &owner(0), 9).iter().map(|n| n.show()).collect::<Vec<_>>(), ["alice.yin", "al-1.yin"]);

    assert!(act(&mut net, 0, &[Act::SetTarget { id: 1, target: owner(3) }, Act::Choose { id: 2 }]));
    let (w, t) = now(&net);
    assert_eq!((names::resolve(&w, "alice", t), names::of(&w, &owner(3), t)), (Some(owner(3)), None));
    assert_eq!(names::of(&w, &owner(0), t).as_deref(), Some("al-1"));
    assert!(act(&mut net, 0, &[Act::Give { nft: NAMES, from: owner(0), to: owner(2), id: 2 }]));
    assert!(act(&mut net, 1, &[Act::Renew { id: 1, years: 1, price: coins(1) }]), "anybody can pay");
    let (w, t) = now(&net);
    assert_eq!((names::of(&w, &owner(0), t), names::owned(&w, &owner(2), 9).len()), (None, 1));
    assert_eq!(names::name(&w, 1).unwrap().until, n.until + year);
}

fn plan(keep: bool, supply: u64) -> Act {
    Act::Create(Plan {
        texts: [String::from("Bored Yin"), String::from("BYIN"), "Pictures of the Yin that has nothing to do. ".repeat(3)],
        folder: [5; 32],
        supply,
        price: coins(10),
        royalty: 500,
        open: true,
        keep,
    })
}

#[test]
fn pictures_are_sold_and_shown() {
    let mut net = net();
    assert!(act(&mut net, 0, &[plan(false, 10_000)]) && act(&mut net, 1, &[plan(true, 3)]));
    let (w, t) = now(&net);
    assert_eq!(nft::count(&w), 2);
    let at = nft::nth(&w, 0).unwrap();
    let c = nft::collection(&w, &at).unwrap();
    assert_eq!((c.creator, c.supply, c.sold, c.royalty, c.open, c.price), (owner(0), 10_000, 0, 500, true, coins(10)));
    assert_eq!((c.name.as_str(), c.symbol.as_str(), c.about.len(), c.folder), ("Bored Yin", "BYIN", 132, [5; 32]));
    assert_eq!((nft::folder_of(&w, &at), nft::collection(&w, &owner(0)).is_none()), (Some([5; 32]), true));
    let own = nft::owned(&w, &owner(1), 100);
    assert_eq!((own.len(), own[0].1.clone(), nft::held(&w, &own[0].0.at, &owner(1))), (1, vec![1, 2, 3], 3));

    // First sale, then a listing, an offer and a second sale.
    let price = c.price;
    assert!(act(&mut net, 2, &[Act::First { nft: at, id: 77, price }, Act::Show { nft: at, id: 77 }]));
    assert!(!act(&mut net, 3, &[Act::First { nft: at, id: 77, price }]), "it has an owner");
    assert!(act(&mut net, 2, &[Act::Allow { nft: at, id: 77 }, Act::List { nft: at, id: 77, price: coins(50) }]));
    assert!(act(&mut net, 3, &[Act::Offer { nft: at, id: 77, amount: coins(20), until: t + 5000 }]));
    assert!(act(&mut net, 1, &[Act::Offer { nft: at, id: 77, amount: coins(30), until: t + 5000 }]));
    let (w, t) = now(&net);
    assert_eq!(nft::profile(&w, &owner(2)), Some((at, 77)));
    let l = nft::listing(&w, &at, 77, t).unwrap();
    assert_eq!((l.price, l.seller, nft::listings(&w, None, t), nft::listings(&w, Some(&NAMES), t).len()), (coins(50), owner(2), vec![l.clone()], 0));
    assert_eq!(nft::floor(&[l], &at), Some(coins(50)));
    let offers = nft::offers_on(&w, &at, 77, t);
    assert_eq!(offers.iter().map(|o| (o.number, o.amount, o.from)).collect::<Vec<_>>(), [(2, coins(30), owner(1)), (1, coins(20), owner(3))]);
    assert_eq!((nft::offers_by(&w, &owner(3)), nft::offers_on(&w, &at, 77, t + 9000).len()), (vec![offers[1].clone()], 0));

    let before = burned(&net);
    assert!(act(&mut net, 3, &[Act::Buy { nft: at, id: 77, price: coins(50) }]));
    assert_eq!(burned(&net).wsub(before), coins(1).div(big(2)));
    let (w, t) = now(&net);
    assert_eq!((nft::owner_of(&w, &at, 77, t), nft::listing(&w, &at, 77, t), nft::profile(&w, &owner(2))), (Some(owner(3)), None, None));
    assert_eq!((nft::totals(&w, &at), nft::last_sale(&w, &at, 77)), ((1, coins(50)), Some((coins(50), t))));
    assert_eq!(nft::held_ids(&w, &c, &owner(3), 5), [77]);
    // The other offer is still there, now for the new owner.
    assert!(act(&mut net, 3, &[Act::Allow { nft: at, id: 77 }, Act::Accept { offer: 2 }]));
    let (w, t) = now(&net);
    assert_eq!((nft::owner_of(&w, &at, 77, t), nft::offers_on(&w, &at, 77, t).len()), (Some(owner(1)), 1));
    assert!(act(&mut net, 3, &[Act::TakeBack { offer: 1 }]));
    assert!(nft::offers_by(&now(&net).0, &owner(3)).is_empty());

    // The creator closes the sale and gives some away.
    assert!(act(&mut net, 0, &[Act::SetSale { nft: at, price: coins(1), open: false }]));
    assert!(act(&mut net, 0, &[Act::GiveFirst { nft: at, to: owner(3), ids: vec![1, 9_999] }]));
    let (w, _) = now(&net);
    let c = nft::collection(&w, &at).unwrap();
    assert_eq!((c.open, c.price, c.sold, nft::held_ids(&w, &c, &owner(3), 5)), (false, coins(1), 3, vec![1, 9_999]));
}

#[test]
fn names_and_stakes_are_sold_too() {
    let mut net = net();
    let offer = |nft: Address, id| [Act::Allow { nft, id }, Act::List { nft, id, price: coins(7) }];
    assert!(act(&mut net, 0, &[Act::Register { label: String::from("alice"), years: 1 }]));
    assert!(act(&mut net, 0, &offer(NAMES, 1)));
    let start = Call { to: TIME, value: coins(5), data: timestake::call("stakeStart(uint256)", 30) };
    assert!(send(&mut net, 0, vec![start]));
    let (w, _) = now(&net);
    let id = timestake::stakes_of(w.get(&TIME).unwrap(), &owner(0), 9)[0].id;
    assert!(act(&mut net, 0, &offer(TIME, id)));
    let (w, t) = now(&net);
    assert!(nft::is_known(&w, &TIME) && nft::is_known(&w, &NAMES) && !nft::is_known(&w, &BURN));
    assert_eq!((nft::listings(&w, None, t).len(), nft::listings(&w, Some(&TIME), t).len()), (2, 1));
    // One that validates can't be sold, and those of the first validators do.
    let (other, all) = (Config::dev(4, 12, 2).genesis_world(), 1..=2);
    assert!(all.clone().count() == 2 && all.into_iter().all(|id| !nft::is_free(&other, &TIME, id)) && nft::is_free(&w, &TIME, id));
    assert!(act(&mut net, 1, &[Act::Buy { nft: TIME, id, price: coins(7) }, Act::Buy { nft: NAMES, id: 1, price: coins(7) }]));
    let (w, t) = now(&net);
    assert_eq!((nft::owner_of(&w, &TIME, id, t), names::resolve(&w, "alice", t)), (Some(owner(1)), Some(owner(1))));
    assert!(nft::listings(&w, None, t).is_empty());
    // A name whose time is over isn't for sale any more.
    assert!(act(&mut net, 1, &offer(NAMES, 1)));
    let (w, t) = now(&net);
    let until = names::name(&w, 1).unwrap().until;
    assert_eq!((nft::listings(&w, None, t).len(), nft::listings(&w, None, until).len()), (1, 0));
}
