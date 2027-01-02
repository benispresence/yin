//! Calls to the contracts of the memes and of the tokens' images, which the node
//! and the wallet share. The contracts are in contracts/meme.

use crate::account::{Address, H256, CREATE2_FACTORY, IMAGES, MEME, NEW_IMAGES};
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
const REPLACE: &str = "replace(uint256,bytes32)";

/// What makes contracts/meme/YinNewImages.sol, which isn't part of genesis. Whoever
/// replaces the first image puts it on the chain too, through the CREATE2 factory. Its
/// address, `NEW_IMAGES`, follows from this code, so nothing else can ever be there.
/// contracts/check.sh compares it with its source.
pub const NEW_IMAGES_CODE: &str =
    concat!(
        "6080604052348015600e575f80fd5b506105be8061001c5f395ff3fe608060405234801561000f575f80fd5b506004361061",
        "0055575f3560e01c806306661abd146100595780631d1e4d001461007057806339ae78db146100905780634f64b2be146100",
        "a3578063d795a9bf146100ce575b5f80fd5b6001545b6040519081526020015b60405180910390f35b61008361007e366004",
        "6103a4565b6100e3565b60405161006791906103ca565b61005d61009e3660046103a4565b610175565b6100b66100b13660",
        "046103ff565b610205565b6040516001600160a01b039091168152602001610067565b6100e16100dc366004610416565b61",
        "022d565b005b60605f6100ef83610175565b9050801561015e57604051634ecdb41d60e01b81526004810182905261095090",
        "634ecdb41d906024015f60405180830381865afa158015610132573d5f803e3d5ffd5b505050506040513d5f823e601f3d90",
        "8101601f19168201604052610159919081019061047b565b61016e565b60405180602001604052805f8152505b9392505050",
        "565b6001600160a01b0381165f9081526020819052604081205490819003610200576040516339ae78db60e01b8152600160",
        "0160a01b0383166004820152610950906339ae78db906024016040805180830381865afa1580156101d8573d5f803e3d5ffd",
        "5b505050506040513d601f19601f820116820180604052508101906101fc919061050f565b5090505b919050565b60018181",
        "548110610214575f80fd5b5f918252602090912001546001600160a01b0316905081565b604051630e23d81960e21b815260",
        "0481018390525f9061094f9063388f60649060240161018060405180830381865afa15801561026c573d5f803e3d5ffd5b50",
        "5050506040513d601f19601f820116820180604052508101906102909190610541565b805190915033146102b45760405163",
        "1eb49d6d60e11b815260040160405180910390fd5b6040810151156102d7576040516305d30d4b60e51b8152600401604051",
        "80910390fd5b6101608101518215806102f157506102ee81610175565b83145b1561030f57604051631eb49d6d60e11b8152",
        "60040160405180910390fd5b6001600160a01b0381165f818152602081815260408083208790556001805480820182559352",
        "7fb10e2d527612073b26eecdfd717e6a320cf44b4afac2b0732d9fcbe2b7fa0cf690920180546001600160a01b0319168417",
        "9055905185815233929187917f0f818cafaa792611d07a58bbfac82bf54abbddaff425602bccd27538ddac61a59101604051",
        "80910390a450505050565b5f602082840312156103b4575f80fd5b81356001600160a01b038116811461016e575f80fd5b60",
        "2081525f82518060208401528060208501604085015e5f604082850101526040601f19601f83011684010191505092915050",
        "565b5f6020828403121561040f575f80fd5b5035919050565b5f8060408385031215610427575f80fd5b5050803592602090",
        "9101359150565b634e487b7160e01b5f52604160045260245ffd5b604051601f8201601f1916810167ffffffffffffffff81",
        "11828210171561047357610473610436565b604052919050565b5f6020828403121561048b575f80fd5b815167ffffffffff",
        "ffffff8111156104a1575f80fd5b8201601f810184136104b1575f80fd5b805167ffffffffffffffff8111156104cb576104",
        "cb610436565b6104de601f8201601f191660200161044a565b8181528560208385010111156104f2575f80fd5b8160208401",
        "602083015e5f91810160200191909152949350505050565b5f8060408385031215610520575f80fd5b825191506020830151",
        "8015158114610536575f80fd5b809150509250929050565b5f6101808284031215610552575f80fd5b82601f830112610560",
        "575f80fd5b604051610180810167ffffffffffffffff8111828210171561058457610584610436565b604052806101808401",
        "85811115610599575f80fd5b845b818110156105b357805183526020928301920161059b565b50919594505050505056",
    );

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
    /// Another image for a meme that hasn't launched.
    Replace { id: u64, image: H256 },
    /// Puts the contract for that on the chain, once for everybody.
    Prepare,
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

/// Whether a call is `Act::Prepare`.
pub fn is_preparation(to: &Address, value: &U256, data: &[u8]) -> bool {
    *to == CREATE2_FACTORY && value.is_zero() && data == &Act::Prepare.call().data[..]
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
    } else if is(SET_IMAGE) || is(AS_CREATOR) || is(AS_FIRST) || is(REPLACE) {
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
            Act::Replace { id, image } => (NEW_IMAGES, U256::ZERO, input(REPLACE, &[n(*id), U256::from_be(image)])),
            Act::Prepare => {
                // The factory takes a salt, which is 0, and then the code.
                let mut data = vec![0; 32];
                data.extend_from_slice(&crate::hex::decode(NEW_IMAGES_CODE).unwrap_or_default());
                (CREATE2_FACTORY, U256::ZERO, data)
            }
        };
        Call { to, value, data }
    }

    /// Reads what `call` writes. None for everything else.
    pub fn read(call: &Call) -> Option<Act> {
        if call.to == CREATE2_FACTORY {
            return Some(Act::Prepare).filter(|_| is_preparation(&call.to, &call.value, &call.data));
        }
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
        } else if is(REPLACE) {
            Act::Replace { id: small(0)?, image: word(1)?.to_be() }
        } else {
            return None;
        };
        // Another way to write the same could hide something.
        if act.call() == *call { Some(act) } else { None }
    }
}
