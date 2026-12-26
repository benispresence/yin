//! Calls to the contracts of the memes and of the tokens' images, which the node
//! and the wallet share. The contracts are in contracts/meme.

use crate::account::{Address, H256, IMAGES, MEME};
use crate::trade::{input, Call};
use crate::u256::U256;

/// What it takes to propose a meme, and what an image for somebody else's token
/// costs, in wei: 1 YIN.
pub const LEAST: U256 = U256::from_u64(1_000_000_000_000_000_000);
/// The tokens for all who committed, without decimal places. The pool gets as many.
pub const HALF: u64 = 500_000_000;
/// The parts of a launch's YIN that burn and that go to the creator, in 10000ths.
pub const FEE: u64 = 100;
pub const REWARD: u64 = 100;
/// The most bytes of a name, a symbol, a text and a link.
pub const LONGEST: [usize; 4] = [32, 10, 280, 120];

const PROPOSE: &str = "propose(string,string,string,string,bytes32)";
const COMMIT: &str = "commit(uint256)";
const TAKE_BACK: &str = "takeBack(uint256,uint256)";
const SET_IMAGE: &str = "setImage(uint256,bytes32)";
const AS_CREATOR: &str = "setAsCreator(address,uint256,bytes32)";
const AS_FIRST: &str = "setAsFirst(address,bytes32)";

/// Something that a person does with memes or images.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// The name, the symbol, a text and a link, and the hash of an image or 0.
    Propose { texts: [String; 4], image: H256, amount: U256 },
    Commit { id: u64, amount: U256 },
    TakeBack { id: u64, amount: U256 },
    SetImage { id: u64, image: H256 },
    /// The image of any other token, by the one who made it with this nonce.
    AsCreator { token: Address, nonce: u64, image: H256 },
    AsFirst { token: Address, image: H256 },
}

/// Whether the contract takes these texts. If not, what is wrong with them.
pub fn check(texts: &[String; 4]) -> Result<(), &'static str> {
    let long = |i: usize| texts[i].len() > LONGEST[i];
    let odd = |t: &String| t.bytes().any(|b| b < 0x20 || b == 0x7f);
    if texts[0].is_empty() {
        return Err("It needs a name.");
    }
    if texts[1].is_empty() || !texts[1].bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("The symbol needs 1 to 10 letters or digits.");
    }
    if long(0) {
        return Err("The name is too long: it can have 32 letters, or fewer if they are special ones.");
    }
    if long(1) {
        return Err("The symbol is too long: it can have 10 letters.");
    }
    if long(2) {
        return Err("The description is too long: it can have 280 letters, or fewer if they are special ones.");
    }
    if long(3) || !(texts[3].is_empty() || texts[3].starts_with("https://")) {
        return Err("The link must begin with https:// and can have 120 letters.");
    }
    if texts.iter().any(odd) {
        return Err("The texts can't have line breaks.");
    }
    Ok(())
}

/// What a call with this function did, for a list of transactions.
pub fn did(function: &[u8]) -> &'static str {
    let is = |f: &str| function == &input(f, &[])[..];
    if is(PROPOSE) {
        "Created a meme"
    } else if is(COMMIT) {
        "Committed to a meme"
    } else if is(TAKE_BACK) {
        "Took YIN back from a meme"
    } else if is(SET_IMAGE) || is(AS_CREATOR) || is(AS_FIRST) {
        "Set a token's picture"
    } else {
        "Called a contract"
    }
}

impl Act {
    pub fn call(&self) -> Call {
        let n = U256::from_u64;
        let (to, value, data) = match self {
            Act::Propose { texts, image, amount } => {
                // Where each text begins, and then the texts with their lengths.
                let (mut head, mut tail) = (Vec::new(), Vec::new());
                for t in texts {
                    head.push(n((5 * 32 + tail.len()) as u64));
                    tail.extend_from_slice(&n(t.len() as u64).to_be());
                    tail.extend_from_slice(t.as_bytes());
                    tail.resize(tail.len().next_multiple_of(32), 0);
                }
                head.push(U256::from_be(image));
                let mut data = input(PROPOSE, &head);
                data.extend_from_slice(&tail);
                (MEME, *amount, data)
            }
            Act::Commit { id, amount } => (MEME, *amount, input(COMMIT, &[n(*id)])),
            Act::TakeBack { id, amount } => (MEME, U256::ZERO, input(TAKE_BACK, &[n(*id), *amount])),
            Act::SetImage { id, image } => (MEME, U256::ZERO, input(SET_IMAGE, &[n(*id), U256::from_be(image)])),
            Act::AsCreator { token, nonce, image } => {
                (IMAGES, U256::ZERO, input(AS_CREATOR, &[U256::from_address(token), n(*nonce), U256::from_be(image)]))
            }
            Act::AsFirst { token, image } => {
                (IMAGES, LEAST, input(AS_FIRST, &[U256::from_address(token), U256::from_be(image)]))
            }
        };
        Call { to, value, data }
    }

    /// Reads what `call` writes. None for everything else.
    pub fn read(call: &Call) -> Option<Act> {
        let is = |f: &str| call.data.get(..4) == Some(&input(f, &[])[..]);
        let data = call.data.get(4..)?;
        let word = |i: usize| data.get(32 * i..32 * i + 32).map(U256::from_be);
        let small = |i: usize| word(i)?.to_u64();
        let token = || word(0).filter(|w| w.bits() <= 160).map(|w| w.to_address());
        let act = if is(PROPOSE) {
            let text = |i: usize| {
                let at = small(i).filter(|v| *v < 1 << 20)? as usize;
                let len = data.get(at..at + 32).map(U256::from_be)?.to_u64().filter(|v| *v < 1 << 20)? as usize;
                String::from_utf8(data.get(at + 32..at + 32 + len)?.to_vec()).ok()
            };
            Act::Propose { texts: [text(0)?, text(1)?, text(2)?, text(3)?], image: word(4)?.to_be(), amount: call.value }
        } else if is(COMMIT) {
            Act::Commit { id: small(0)?, amount: call.value }
        } else if is(TAKE_BACK) {
            Act::TakeBack { id: small(0)?, amount: word(1)? }
        } else if is(SET_IMAGE) {
            Act::SetImage { id: small(0)?, image: word(1)?.to_be() }
        } else if is(AS_CREATOR) {
            Act::AsCreator { token: token()?, nonce: small(1)?, image: word(2)?.to_be() }
        } else if is(AS_FIRST) {
            Act::AsFirst { token: token()?, image: word(1)?.to_be() }
        } else {
            return None;
        };
        // Another way to write the same could hide something.
        if act.call() == *call { Some(act) } else { None }
    }
}
