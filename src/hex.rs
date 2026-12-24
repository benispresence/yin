//! Hexadecimal text.

pub fn encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[(*b >> 4) as usize] as char);
        out.push(DIGITS[(*b & 15) as usize] as char);
    }
    out
}

pub fn encode0x(bytes: &[u8]) -> String {
    let mut out = String::from("0x");
    out.push_str(&encode(bytes));
    out
}

fn digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Decodes hexadecimal text, with or without a leading "0x".
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let digits = text.strip_prefix("0x").unwrap_or(text).as_bytes();
    if digits.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(digits.len() / 2);
    let mut i = 0;
    while i < digits.len() {
        out.push((digit(digits[i])? << 4) | digit(digits[i + 1])?);
        i += 2;
    }
    Some(out)
}

pub fn address(text: &str) -> Option<[u8; 20]> {
    let bytes = decode(text)?;
    if bytes.len() != 20 {
        return None;
    }
    let mut out = [0u8; 20];
    out.copy_from_slice(&bytes);
    Some(out)
}

pub fn hash(text: &str) -> Option<[u8; 32]> {
    let bytes = decode(text)?;
    if bytes.len() != 32 {
        return None;
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Some(out)
}
