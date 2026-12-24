//! Recovery phrases: 24 words that hold 32 random bytes and 8 bits to catch
//! mistakes, in BIP-39's encoding and with its English words. What follows from
//! those bytes is Yin's own: account number i has the leanSPHINCS key with the
//! seed shake256("yin wallet v1" || bytes || i). So the words give other
//! addresses here than in an Ethereum wallet.

use crate::crypto::keccak::shake256;
use crate::crypto::sha2::sha256;

const WORDS: &str = include_str!("words.txt");
pub const COUNT: usize = 24;

/// The words of 32 bytes. Only the wallet makes phrases.
#[allow(dead_code)]
pub fn encode(entropy: &[u8; 32]) -> Vec<&'static str> {
    let list: Vec<&'static str> = WORDS.split_ascii_whitespace().collect();
    let mut bytes = entropy.to_vec();
    bytes.push(sha256(entropy)[0]);
    let mut out = Vec::new();
    for i in 0..COUNT {
        let mut index = 0usize;
        for bit in 11 * i..11 * i + 11 {
            index = 2 * index + ((bytes[bit / 8] >> (7 - bit % 8)) & 1) as usize;
        }
        out.push(list[index]);
    }
    out
}

/// Reads words in any case and with any space between them.
pub fn decode(text: &str) -> Result<[u8; 32], String> {
    let list: Vec<&'static str> = WORDS.split_ascii_whitespace().collect();
    let text = text.to_ascii_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() != COUNT {
        return Err(format!("a recovery phrase has {} words, and this has {}", COUNT, words.len()));
    }
    let mut bytes = [0u8; 33];
    for (i, w) in words.iter().enumerate() {
        let index = list.iter().position(|x| x == w).ok_or(format!("word {} is not in the list of words", i + 1))?;
        for b in 0..11 {
            let bit = 11 * i + b;
            bytes[bit / 8] |= (((index >> (10 - b)) & 1) as u8) << (7 - bit % 8);
        }
    }
    let mut entropy = [0u8; 32];
    entropy.copy_from_slice(&bytes[..32]);
    if sha256(&entropy)[0] != bytes[32] {
        return Err(String::from("these words do not belong together: one is wrong, or two are swapped"));
    }
    Ok(entropy)
}

/// The seed of account number `index`.
pub fn seed(entropy: &[u8; 32], index: u32) -> [u8; 32] {
    let mut input = b"yin wallet v1".to_vec();
    input.extend_from_slice(entropy);
    input.extend_from_slice(&index.to_be_bytes());
    let mut out = [0u8; 32];
    shake256(&input, &mut out);
    out
}
