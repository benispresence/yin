//! Paths of files on IPFS. A file of up to 256 KiB is one block there, and its
//! content ID is version 1 with the SHA-256 of the file's own bytes. That is what
//! `ipfs add --cid-version 1` gives, so the hash is all that the chain keeps.

use crate::account::H256;

/// What a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    /// The bytes of a file.
    Raw,
    /// A folder, or a file with something around it (see folder.rs).
    Folder,
}

impl Codec {
    /// What comes before the hash: version 1, the kind, SHA-256 of 32 bytes.
    pub fn prefix(self) -> [u8; 4] {
        [0x01, if self == Codec::Raw { 0x55 } else { 0x70 }, 0x12, 0x20]
    }
}

const DIGITS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The content ID of a file with this hash, such as bafkrei…
pub fn show(file: &H256) -> String {
    write(file, Codec::Raw)
}

/// The content ID of a folder, such as bafybei…
pub fn show_folder(file: &H256) -> String {
    write(file, Codec::Folder)
}

fn write(file: &H256, codec: Codec) -> String {
    let mut out = String::from("b");
    let (mut bits, mut have) = (0u32, 0);
    for b in codec.prefix().iter().chain(file) {
        bits = bits << 8 | *b as u32;
        have += 8;
        while have >= 5 {
            have -= 5;
            out.push(DIGITS[(bits >> have) as usize & 31] as char);
        }
        bits &= (1 << have) - 1;
    }
    if have > 0 {
        out.push(DIGITS[(bits << (5 - have)) as usize & 31] as char);
    }
    out
}

/// The content ID as programs hand it to each other
pub fn to_bytes(file: &H256, codec: Codec) -> Vec<u8> {
    [&codec.prefix()[..], file].concat()
}

/// Also reads version 0, which has only the hash.
pub fn from_bytes(data: &[u8]) -> Option<(H256, Codec)> {
    let raw = data.strip_prefix(&Codec::Raw.prefix()[..]).map(|h| (h, Codec::Raw));
    let other = data.strip_prefix(&Codec::Folder.prefix()[..]).or(data.strip_prefix(&[0x12, 0x20][..]));
    let (hash, codec) = raw.or(other.map(|h| (h, Codec::Folder)))?;
    Some((hash.try_into().ok()?, codec))
}

/// The path as the registry gives it.
pub fn path(file: &H256) -> String {
    format!("ipfs://{}", show(file))
}

/// Reads what `show` and `path` write. Other kinds of content IDs, such as those
/// that begin with Qm, are not the hash of the file itself.
pub fn read(text: &str) -> Option<H256> {
    parse(text).filter(|p| p.1 == Codec::Raw).map(|p| p.0)
}

/// Reads the path of a folder, also as other programs write it, with /ipfs/
/// before it or with the older kind of content ID.
pub fn read_folder(text: &str) -> Option<H256> {
    let text = text.trim().trim_end_matches('/');
    let text = text.strip_prefix("/ipfs/").or(text.strip_prefix("ipfs://")).unwrap_or(text);
    if !text.starts_with("Qm") {
        return parse(text).filter(|p| p.1 == Codec::Folder).map(|p| p.0);
    }
    // Base 58
    let mut out = [0u8; 34];
    for d in text.bytes() {
        let digit = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".iter().position(|x| *x == d)?;
        let mut carry = digit as u32;
        for b in out.iter_mut().rev() {
            carry += *b as u32 * 58;
            *b = carry as u8;
            carry >>= 8;
        }
        if carry != 0 {
            return None;
        }
    }
    from_bytes(&out).map(|p| p.0)
}

fn parse(text: &str) -> Option<(H256, Codec)> {
    let text = text.strip_prefix("ipfs://").unwrap_or(text);
    let digits = text.strip_prefix('b')?.as_bytes();
    if digits.len() != 58 {
        return None;
    }
    let mut out = Vec::with_capacity(36);
    let (mut bits, mut have) = (0u32, 0);
    for d in digits {
        bits = bits << 5 | DIGITS.iter().position(|x| x == d)? as u32;
        have += 5;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    if bits == 0 && out.first() == Some(&1) { from_bytes(&out) } else { None }
}

/// What a file is, by its first bytes. SVG isn't among them, since it can have
/// scripts in it.
pub fn kind(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::sha2::sha256;

    #[test]
    fn paths_are_those_of_ipfs() {
        let file = sha256(b"hello world");
        assert_eq!(show(&file), "bafkreifzjut3te2nhyekklss27nh3k72ysco7y32koao5eei66wof36n5e");
        for i in 0..200u8 {
            let file = sha256(&[i]);
            assert_eq!(read(&path(&file)), Some(file));
            assert_eq!(read(&show(&file)), Some(file));
        }
        for bad in ["", "b", "QmbWqxBEKC3P8tqsKc98xmWNzrzDtRLMiMPL8wBuTGsMnR", "bafkreifzjut3te2nhyekklss27nh3k72ysco7y32koao5eei66wof36n5f",
            "bafybeifzjut3te2nhyekklss27nh3k72ysco7y32koao5eei66wof36n5e"] {
            assert_eq!(read(bad), None, "{}", bad);
        }
        // Folders, in the two ways to write them.
        let file = sha256(b"folder");
        let shown = show_folder(&file);
        assert!(shown.starts_with("bafybei") && read(&shown).is_none() && read_folder(&show(&file)).is_none());
        for text in [shown.clone(), format!("ipfs://{}", shown), format!(" /ipfs/{}/ ", shown)] {
            assert_eq!(read_folder(&text), Some(file));
        }
        let old = read_folder("QmbWqxBEKC3P8tqsKc98xmWNzrzDtRLMiMPL8wBuTGsMnR").unwrap();
        assert_eq!(show_folder(&old), "bafybeigdyrzt5sfp7udm7hu76uh7y26nf3efuylqabf3oclgtqy55fbzdi");
        assert_eq!((read_folder("Qm"), read_folder("QmbWqxBEKC3P8tqsKc98xmWNzrzDtRLMiMPL8wBuTGsMnRR")), (None, None));
    }
}
