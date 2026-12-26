//! Tests of the memes on a chain: the battle, what the node launches by itself,
//! and what it reads from the contract.

use crate::account::{BURN, H256, MEME, WYIN};
use crate::battle::{self, Battle};
use crate::chain::Chain;
use crate::chain_tests::{big, coins, key, owner, Net};
use crate::config::Config;
use crate::exchange::Asker;
use crate::keys::sign_tx;
use crate::meme::{Act, LEAST};
use crate::state::Account;
use crate::trade::{Call, Swap, YIN};
use crate::u256::U256;
use crate::wallet;

fn net() -> Net {
    Net { chain: Chain::new(Config::dev(4, 12, 0), true), signers: Vec::new() }
}

/// Sends calls of a dev account in a block. Returns whether they worked.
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

fn act(net: &mut Net, who: usize, act: Act) -> bool {
    assert_eq!(Act::read(&act.call()), Some(act.clone()));
    send(net, who, vec![act.call()])
}

fn propose(name: &str, amount: U256, image: H256) -> Act {
    let long = "A stone that rolls downhill and never stops, or so they say. ".repeat(4);
    Act::Propose { texts: [name, "STONE", &long, "https://example.org"].map(String::from), image, amount }
}

fn contract(net: &Net) -> Account {
    net.chain.head_world().get(&MEME).unwrap().clone()
}

fn state(net: &Net) -> Battle {
    Battle::read(&contract(net))
}

/// Goes on until the round is over. Returns the block that ended it.
fn end_round(net: &mut Net) -> u64 {
    let rounds = state(net).rounds;
    while state(net).rounds == rounds {
        net.run(1);
    }
    net.chain.head().block.header.number
}

fn asker(net: &Net) -> Asker {
    let head = net.chain.head();
    let env = net.chain.env(&head, [0; 20], head.block.header.timestamp + 1, 30_000_000);
    Asker { world: net.chain.head_world().clone(), env }
}

#[test]
fn the_node_launches_the_best_meme() {
    let mut net = net();
    net.run(1);
    let b = state(&net);
    assert_eq!((b.round_length, b.open_length, b.rounds), (840, 180, 0));
    assert_eq!(b.round_end, net.chain.head().block.header.timestamp + 840);
    assert!(act(&mut net, 0, propose("Rolling stone", coins(10), [7; 32])));
    assert!(act(&mut net, 1, propose("Другой камень 🪨", coins(4), [0; 32])));
    assert!(act(&mut net, 2, Act::Commit { id: 2, amount: coins(16) }));
    assert!(!act(&mut net, 2, Act::TakeBack { id: 2, amount: coins(16) }), "not yet");
    assert!(!act(&mut net, 2, Act::Commit { id: 3, amount: coins(1) }), "there is none");

    let a = contract(&net);
    let list = battle::ranking(&a, 10);
    assert_eq!(list.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 1]);
    assert_eq!((list[0].total, list[0].backers, list[0].creator), (coins(20), 2, owner(1)));
    assert_eq!((list[0].name.as_str(), list[1].name.as_str()), ("Другой камень 🪨", "Rolling stone"));
    assert_eq!((list[1].about.len(), list[1].link.as_str()), (244, "https://example.org"));
    assert_eq!(battle::committed(&a, 2, &owner(2)), coins(16));
    let (_, images) = battle::contracts(net.chain.head_world());
    let images = images.unwrap();
    assert_eq!(battle::image_of(Some(images), &list[1].token), Some([7; 32]));
    assert_eq!(battle::image_of(Some(images), &list[0].token), None);
    assert_eq!((battle::images_count(images), battle::image_token(images, 0)), (1, list[1].token));

    let burned = |net: &Net| net.chain.head_world().get(&BURN).unwrap().slot(&U256::ZERO);
    let (before, creator) = (burned(&net), net.chain.head_world().get(&owner(1)).unwrap().balance);
    let number = end_round(&mut net);
    let e = net.chain.at(number).unwrap();
    let launch = e.launch.unwrap();
    assert_eq!((launch.id, launch.token), (2, list[0].token));
    assert!(e.receipts.is_empty(), "no transaction did it");
    assert_eq!(burned(&net).wsub(before), coins(20).div(big(100)));
    assert_eq!(e.burned, coins(20).div(big(100)));
    let now = net.chain.head_world().get(&owner(1)).unwrap().balance;
    assert_eq!(now.wsub(creator), coins(20).div(big(100)));

    // Everybody has their tokens, and the exchange knows the pool.
    let a = asker(&net);
    let half = coins(500_000_000);
    assert_eq!(a.token(&launch.token).unwrap().symbol, "STONE");
    assert_eq!(a.balance(&launch.token, &owner(2)), half.wmul(big(4)).div(big(5)));
    let pool = net.chain.market.get(&launch.pool).unwrap().clone();
    assert_eq!(pool.tokens, [WYIN, launch.token]);
    assert_eq!(a.look(&pool).held, [coins(196).div(big(10)), half]);
    let give = half.div(big(100));
    let route = a.route(&net.chain.market, &launch.token, &YIN, give, true).unwrap();
    let calls = a.swap(&owner(2), &launch.token, &YIN, &route, route.limit(50), u64::MAX);
    assert!(Swap::read(calls.last().unwrap()).is_some());
    assert!(send(&mut net, 2, calls), "they can sell at once");

    // The other one is still in the battle, and its YIN can leave.
    let c = contract(&net);
    assert_eq!(battle::winners(&c, 5)[0].round, 1);
    assert_eq!(battle::commitments(&c, &owner(2), 9)[0].0.id, 2);
    assert!(state(&net).is_open(net.chain.head().block.header.timestamp));
    assert!(!act(&mut net, 1, Act::TakeBack { id: 1, amount: coins(1) }), "it isn't theirs");
    assert!(act(&mut net, 0, Act::TakeBack { id: 1, amount: coins(3) }));
    assert_eq!(battle::ranking(&contract(&net), 5)[0].total, coins(7));
    while state(&net).is_open(net.chain.head().block.header.timestamp + 12) {
        net.run(1);
    }
    assert!(!act(&mut net, 0, Act::TakeBack { id: 1, amount: coins(1) }), "closed");
    end_round(&mut net);
    assert_eq!(battle::winners(&contract(&net), 5).iter().map(|c| c.id).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(net.chain.market.pools.len(), 2);
}

/// Rounds without YIN, and with memes that nobody backs any more.
#[test]
fn a_round_can_end_without_a_launch() {
    let mut net = net();
    let first = end_round(&mut net);
    assert_eq!(net.chain.at(first).unwrap().launch, None);
    assert!(act(&mut net, 0, propose("Gone", LEAST, [0; 32])));
    assert!(act(&mut net, 0, Act::TakeBack { id: 1, amount: LEAST }));
    let c = contract(&net);
    assert!(battle::ranking(&c, 5).is_empty() && battle::newest(&c, 5).is_empty() && battle::commitments(&c, &owner(0), 5).is_empty());
    let second = end_round(&mut net);
    assert_eq!((net.chain.at(second).unwrap().launch, state(&net).rounds), (None, 2));
    assert_eq!(c.balance, U256::ZERO);
}

/// The ranking of many memes is the one that their totals give.
#[test]
fn the_heap_gives_the_ranking() {
    let mut net = net();
    net.run(1);
    let mut totals = Vec::new();
    for i in 0..23u64 {
        let amount = coins(1 + i * i % 7);
        assert!(act(&mut net, 0, propose(&format!("Meme {}", i), amount, [0; 32])));
        totals.push((amount, i + 1));
    }
    for id in [5, 9, 17, 23] {
        assert!(act(&mut net, 1, Act::Commit { id, amount: coins(id) }));
        totals[id as usize - 1].0 = totals[id as usize - 1].0.wadd(coins(id));
    }
    totals.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let c = contract(&net);
    let list = |most| battle::ranking(&c, most).iter().map(|c| c.id).collect::<Vec<_>>();
    let right: Vec<u64> = totals.iter().map(|t| t.1).collect();
    assert_eq!(list(100), right);
    assert_eq!(list(4), right[..4]);
    assert_eq!(battle::newest(&c, 3).iter().map(|c| c.id).collect::<Vec<_>>(), [23, 22, 21]);
}

/// A block that launched goes to disk and back, also when it leaves the chain.
#[test]
fn launches_survive_forks() {
    let mut a = net();
    a.run(1);
    assert!(act(&mut a, 0, propose("Fork", coins(3), [0; 32])));
    while state(&a).round_end > a.chain.head().block.header.timestamp + 12 {
        a.run(1);
    }
    let blocks = |net: &Net| (1..=net.chain.head().block.header.number).map(|n| net.chain.at(n).unwrap().block.clone()).collect::<Vec<_>>();
    let mut b = net();
    for x in blocks(&a) {
        b.chain.import(x, true).unwrap();
    }
    a.run(3);
    assert_eq!(a.chain.market.pools.len(), 1);
    // The other one goes on elsewhere, and gets more work.
    for _ in 0..8 {
        let block = b.make(9, 12);
        b.add(block).unwrap();
    }
    let number = b.chain.head().block.header.number;
    for x in blocks(&b) {
        let _ = a.chain.import(x, true);
    }
    assert_eq!(a.chain.head().hash, b.chain.head().hash);
    assert_eq!(*a.chain.market, *b.chain.market);
    assert_eq!((a.chain.market.pools.len(), a.chain.head().block.header.number), (1, number));
}
