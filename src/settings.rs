//! What the owner set on the control pages, so that a node goes on with it
//! after a restart. It is in DIR/node.json, which only the owner can read, as
//! it holds the secret of the control pages' address.

use crate::json::{self, object, quantity, text, Json};
use crate::keys::Signer;
use crate::node::{self, Node, Owned, Running};
use crate::{hex, os};
use std::io::Write;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub fn read(dir: &str) -> Option<Json> {
    json::parse(&std::fs::read_to_string(format!("{}/node.json", dir)).ok()?)
}

/// The secret of the control pages' address: the saved one, or a new one.
pub fn secret(saved: Option<&Json>) -> Result<String, String> {
    if let Some(s) = saved.and_then(|s| s.get("control")).and_then(|c| c.str()) {
        if s.len() == 32 && hex::decode(s).is_some() {
            return Ok(String::from(s));
        }
    }
    Ok(hex::encode(&os::random().map_err(|e| format!("no randomness: {}", e))?[..16]))
}

/// Saves how the node runs now. A node that keeps nothing has nowhere to.
pub fn save(node: &Node) -> Result<(), String> {
    let dir = match &node.setup.dir {
        Some(d) => d.clone(),
        None => return Ok(()),
    };
    let key = |name: &str, signer: &Signer, open: bool| {
        signer.path().map(|p| object(vec![("name", text(name)), ("file", text(p)), ("open", Json::Bool(open))]))
    };
    let validators = node.validators.lock().unwrap().iter().filter_map(|v| key(&v.name, &v.signer, false)).collect();
    let accounts = node.accounts.lock().unwrap().iter().filter_map(|a| key(&a.name, &a.signer, a.open)).collect();
    let peers = node.named.lock().unwrap().iter().map(|p| text(p)).collect();
    let mine = match *node.coinbase.lock().unwrap() {
        Some(a) => json::data(&a),
        None => Json::Null,
    };
    let fees = json::data(&*node.fees.lock().unwrap());
    let rooms = node.images.lock().unwrap().rooms();
    let ipfs = node.ipfs.lock().unwrap().on;
    let pictures = object(vec![("own", quantity(rooms.0)), ("others", quantity(rooms.1)), ("ipfs", Json::Bool(ipfs))]);
    let file = object(vec![
        ("control", node.setup.control.as_ref().map_or(Json::Null, |c| text(c))),
        ("mine", mine),
        ("threads", quantity(node.threads.load(Ordering::SeqCst))),
        ("dag", Json::Bool(node.dag.load(Ordering::SeqCst))),
        ("fees", fees),
        ("accounts", Json::Array(accounts)),
        ("validators", Json::Array(validators)),
        ("peers", Json::Array(peers)),
        ("pictures", pictures),
    ]);
    let (path, fresh) = (format!("{}/node.json", dir), format!("{}/node.json.new", dir));
    let write = || -> std::io::Result<()> {
        let mut f = os::private(&fresh)?;
        f.write_all(file.show().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&fresh, &path)
    };
    write().map_err(|e| format!("can't write {}: {}", path, e))
}

fn opens(node: &Node, list: Option<&Json>, have: &[String]) -> Vec<(String, Signer, bool)> {
    let mut out = Vec::new();
    for k in list.and_then(|l| l.array()).unwrap_or(&[]) {
        let field = |name: &str| k.get(name).and_then(|v| v.str()).unwrap_or("");
        let path = String::from(field("file"));
        if path.is_empty() || have.contains(&path) {
            continue;
        }
        match Signer::open(&path) {
            Ok(s) => out.push((String::from(field("name")), s, k.get("open") == Some(&Json::Bool(true)))),
            Err(e) => node.note(e),
        }
    }
    out
}

/// Goes on with what was saved, except for what the command line decides.
pub fn restore(node: &Arc<Node>, saved: &Json, mine: bool, local: bool) {
    let have: Vec<String> =
        node.accounts.lock().unwrap().iter().filter_map(|a| a.signer.path().map(String::from)).collect();
    for (name, signer, open) in opens(node, saved.get("accounts"), &have) {
        node.accounts.lock().unwrap().push(Owned { signer, name, open: open && local });
    }
    let have: Vec<String> =
        node.validators.lock().unwrap().iter().filter_map(|v| v.signer.path().map(String::from)).collect();
    for (name, signer, _) in opens(node, saved.get("validators"), &have) {
        node.validators.lock().unwrap().push(Running::new(&name, signer));
    }
    let address = |name: &str| saved.get(name).and_then(|a| a.str()).and_then(hex::address);
    if let Some(a) = address("fees").filter(|a| *a != [0; 20]) {
        let mut fees = node.fees.lock().unwrap();
        if *fees == [0; 20] {
            *fees = a;
        }
    }
    if !mine {
        *node.coinbase.lock().unwrap() = address("mine");
        node.dag.store(saved.get("dag") == Some(&Json::Bool(true)), Ordering::SeqCst);
        node::set_threads(node, saved.get("threads").and_then(|t| t.u64()).unwrap_or(0).min(256));
    }
    for p in saved.get("peers").and_then(|p| p.array()).unwrap_or(&[]) {
        if let Some(p) = p.str() {
            node.name_peer(p);
        }
    }
}
