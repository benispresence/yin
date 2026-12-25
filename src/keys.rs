//! Post-quantum key files. A leanSPHINCS key is only safe for a limited number
//! of signatures, so the file counts them, and it is written before a signature
//! leaves this module. It also keeps a validator from breaking a slashing rule
//! after a restart. Never use one key from two copies of its file. Two programs
//! may not share one file either: the second one to sign finds that the count
//! has moved, and stops.

use crate::block::Vote;
use crate::crypto::leansphincs::{PrivateKey, Profile};
use crate::json;
use crate::trie::H256;
use crate::account::{address_of, Address};
use crate::tx::Tx;
use crate::{hex, rules, stake, wallet};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;

pub struct Signer {
    path: Option<String>,
    seed: [u8; 32],
    key: PrivateKey,
    /// The account that the key controls.
    account: Address,
    used: u64,
    /// The count that the file has.
    saved: u64,
    /// The epochs of the source and target of the latest vote.
    voted: (u64, u64),
    /// The height and round of the latest proposal.
    proposed: (u64, u64),
}

/// Signs a transaction with the keys of its proof frames, in their order.
pub fn sign_tx(tx: &mut Tx, keys: &mut [&mut Signer]) -> Result<Tx, String> {
    let hash = tx.frame_sig_hash();
    let mut signatures = Vec::new();
    for key in keys.iter_mut() {
        signatures.push(key.sign(&hash)?);
    }
    wallet::attach(tx, &signatures)
}

pub fn random() -> std::io::Result<[u8; 32]> {
    let mut out = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut out)?;
    Ok(out)
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// The large profile takes minutes of work to derive, so FILE.tree keeps the
/// result. It holds nothing secret, and can be deleted.
fn save_tree(path: &str, key: &PrivateKey) {
    if key.profile() == Profile::Automated && std::fs::write(format!("{}.tree", path), key.leaves()).is_err() {
        println!("can't write {}.tree, so the key has to be derived again next time", path);
    }
}

fn load(path: &str, seed: &[u8; 32], profile: Profile, public: &[u8]) -> Result<PrivateKey, String> {
    if profile == Profile::Automated {
        let leaves = std::fs::read(format!("{}.tree", path)).unwrap_or_default();
        if let Some(key) = PrivateKey::restore(seed, profile, &leaves) {
            if key.public()[..] == *public {
                return Ok(key);
            }
        }
        println!("deriving the key of {}, which takes some minutes", path);
    }
    let key = PrivateKey::generate(seed, profile, threads());
    if key.public()[..] != *public {
        return Err(format!("the seed and the public key in {} do not match", path));
    }
    save_tree(path, &key);
    Ok(key)
}

impl Signer {
    /// A key that is only kept in memory.
    pub fn from_seed(seed: [u8; 32], profile: Profile) -> Signer {
        let key = PrivateKey::generate(&seed, profile, threads());
        let account = address_of(&key.public());
        Signer { path: None, seed, key, account, used: 0, saved: 0, voted: (0, 0), proposed: (0, 0) }
    }

    /// Writes a new key file. It never replaces a file.
    pub fn create(path: &str, seed: [u8; 32], profile: Profile) -> Result<Signer, String> {
        if std::path::Path::new(path).exists() {
            return Err(format!("{} already exists", path));
        }
        let mut signer = Signer::from_seed(seed, profile);
        signer.path = Some(String::from(path));
        signer.save()?;
        save_tree(path, &signer.key);
        Ok(signer)
    }

    pub fn open(path: &str) -> Result<Signer, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("can't read {}: {}", path, e))?;
        let bad = || format!("{} is not a Yin key file", path);
        let file = json::parse(&text).ok_or_else(bad)?;
        let field = |name: &str| file.get(name).and_then(|v| v.u64()).ok_or_else(bad);
        let seed = file.get("seed").and_then(|v| v.str()).and_then(hex::hash).ok_or_else(bad)?;
        let public = file.get("public").and_then(|v| v.bytes()).ok_or_else(bad)?;
        let profile = match file.get("profile").and_then(|v| v.str()) {
            Some("standard") => Profile::Standard,
            Some("automated") => Profile::Automated,
            _ => return Err(bad()),
        };
        let account = match file.get("account") {
            Some(a) => a.str().and_then(hex::address).ok_or_else(bad)?,
            None => address_of(&public),
        };
        Ok(Signer {
            path: Some(String::from(path)),
            used: field("used")?,
            saved: field("used")?,
            // Older files have the heights of votes that no longer count.
            voted: (field("sourceEpoch").unwrap_or(0), field("targetEpoch").unwrap_or(0)),
            proposed: (field("proposedHeight")?, field("proposedRound")?),
            seed,
            account,
            key: load(path, &seed, profile, &public)?,
        })
    }

    fn save(&mut self) -> Result<(), String> {
        let path = match &self.path {
            Some(p) => p,
            None => return Ok(()),
        };
        if let Ok(text) = std::fs::read_to_string(path) {
            let count = json::parse(&text).and_then(|f| f.get("used").and_then(|v| v.u64()));
            if count != Some(self.saved) {
                return Err(format!("another program uses {}, or changed it: stop one of them and start again", path));
            }
        }
        let profile = if self.key.profile() == Profile::Automated { "automated" } else { "standard" };
        let file = json::object(vec![
            ("kind", json::text("yin leansphincs key")),
            ("profile", json::text(profile)),
            ("public", json::data(&self.key.public())),
            ("account", json::data(&self.account)),
            ("seed", json::data(&self.seed)),
            ("used", json::quantity(self.used)),
            ("sourceEpoch", json::quantity(self.voted.0)),
            ("targetEpoch", json::quantity(self.voted.1)),
            ("proposedHeight", json::quantity(self.proposed.0)),
            ("proposedRound", json::quantity(self.proposed.1)),
        ]);
        let fresh = format!("{}.new", path);
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&fresh)?;
            f.write_all(file.show().as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&fresh, path)
        };
        write().map_err(|e| format!("can't write {}: {}", path, e))?;
        self.saved = self.used;
        Ok(())
    }

    pub fn public(&self) -> [u8; 40] {
        self.key.public()
    }

    /// The key's file. None if it is only in memory.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn account(&self) -> Address {
        self.account
    }

    /// Notes that the key now controls this account.
    pub fn take_over(&mut self, account: Address) -> Result<(), String> {
        self.account = account;
        self.save()
    }

    /// What stands for this key in the contract of the validators.
    pub fn key_hash(&self, operator: &Address) -> H256 {
        stake::key_hash(&self.key.public(), operator)
    }

    pub fn remaining(&self) -> u64 {
        self.key.profile().limit().saturating_sub(self.used)
    }

    /// Signs with the public key in front, as votes and seals carry it.
    fn sign_with_key(&mut self, message: &[u8; 40]) -> Result<Vec<u8>, String> {
        let mut out = self.key.public().to_vec();
        out.extend_from_slice(&self.sign(message)?);
        Ok(out)
    }

    pub fn sign(&mut self, message: &[u8; 40]) -> Result<Vec<u8>, String> {
        self.used = rules::count_signature(self.used, self.key.profile().limit())
            .ok_or("this key has made all the signatures that are safe")?;
        self.save()?;
        self.key.sign(message).ok_or_else(|| String::from("signing failed"))
    }

    /// Signs a proposal, unless this key has signed one for this turn or a
    /// later one.
    pub fn sign_proposal(&mut self, height: u64, round: u64, message: &[u8; 40]) -> Option<Result<Vec<u8>, String>> {
        if !rules::may_propose(self.proposed.0, self.proposed.1, height, round) {
            return None;
        }
        self.proposed = (height, round);
        Some(self.sign_with_key(message))
    }

    /// Signs a vote, unless it could conflict with an earlier one.
    pub fn sign_vote(&mut self, mut vote: Vote, chain_id: u64) -> Option<Result<Vote, String>> {
        if !rules::may_vote(self.voted.0, self.voted.1, vote.source.epoch, vote.target.epoch) {
            return None;
        }
        self.voted = (vote.source.epoch, vote.target.epoch);
        Some(self.sign_with_key(&vote.message(chain_id)).map(|s| {
            vote.signature = s;
            vote
        }))
    }

    /// The validator that this key signs for.
    pub fn index(&self, set: &stake::Set) -> Option<u32> {
        set.find(&self.key.public()).map(|v| v.index)
    }
}
