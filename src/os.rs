//! What differs between Unix and Windows: where randomness comes from, and how
//! to make a file that nobody else reads.

use std::fs::{File, OpenOptions};

#[cfg(unix)]
pub fn random() -> std::io::Result<[u8; 32]> {
    use std::io::Read;
    let mut out = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut out)?;
    Ok(out)
}

#[cfg(windows)]
#[link(name = "bcryptprimitives", kind = "raw-dylib")]
unsafe extern "system" {
    fn ProcessPrng(data: *mut u8, len: usize) -> i32;
}

#[cfg(windows)]
pub fn random() -> std::io::Result<[u8; 32]> {
    let mut out = [0u8; 32];
    // SAFETY: Windows writes exactly the 32 bytes that `out` has.
    if unsafe { ProcessPrng(out.as_mut_ptr(), out.len()) } == 0 {
        return Err(std::io::Error::other("Windows gave none"));
    }
    Ok(out)
}

/// Makes a file that only its owner can read, or empties the one that is there.
#[cfg(unix)]
pub fn private(path: &str) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)
}

/// The same on Windows, where a file has the rights of its folder. In a user's own
/// folder, only that user and the computer's administrators can read it.
#[cfg(windows)]
pub fn private(path: &str) -> std::io::Result<File> {
    OpenOptions::new().write(true).create(true).truncate(true).open(path)
}
