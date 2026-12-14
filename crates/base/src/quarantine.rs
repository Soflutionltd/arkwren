//! The sealed form of a quarantined file: XChaCha20-Poly1305 with a random
//! nonce, bound to its receipt id and original path, so a sealed file cannot
//! be swapped for another one or read without the key. This module only
//! turns bytes into bytes; files are written by the single action module.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

const MAGIC: &[u8] = b"ARKWREN-QUARANTINE\n\x01";
const NONCE: usize = 24;

/// Files above this size are not quarantined: they are sealed in memory.
pub const QUARANTINE_LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Unseal {
    /// Not a sealed file of this format.
    NotSealed,
    /// Wrong key, another receipt, another path, or altered bytes.
    Refused,
}

fn associated(id: &str, original: &str) -> Vec<u8> {
    let mut data = MAGIC.to_vec();
    data.extend(id.as_bytes());
    data.push(0);
    data.extend(original.as_bytes());
    data
}

/// Seal `plain` for the receipt `id` of the file at `original`.
pub fn seal(key: &[u8; 32], id: &str, original: &str, plain: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut nonce = [0u8; NONCE];
    getrandom::fill(&mut nonce).map_err(|error| std::io::Error::other(error.to_string()))?;
    let cipher = XChaCha20Poly1305::new(&(*key).into());
    let aad = associated(id, original);
    let sealed = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plain,
                aad: &aad,
            },
        )
        .map_err(|_| std::io::Error::other("seal failed"))?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE + sealed.len());
    out.extend(MAGIC);
    out.extend(nonce);
    out.extend(sealed);
    Ok(out)
}

/// The original bytes, only when the key, the receipt and the path all match.
pub fn unseal(key: &[u8; 32], id: &str, original: &str, sealed: &[u8]) -> Result<Vec<u8>, Unseal> {
    let Some(rest) = sealed.strip_prefix(MAGIC) else {
        return Err(Unseal::NotSealed);
    };
    if rest.len() < NONCE {
        return Err(Unseal::NotSealed);
    }
    let (nonce, body) = rest.split_at(NONCE);
    let mut fixed = [0u8; NONCE];
    fixed.copy_from_slice(nonce);
    let cipher = XChaCha20Poly1305::new(&(*key).into());
    let aad = associated(id, original);
    cipher
        .decrypt(
            &XNonce::from(fixed),
            Payload {
                msg: body,
                aad: &aad,
            },
        )
        .map_err(|_| Unseal::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_key_receipt_and_path_open_it() {
        let key = [3u8; 32];
        let sealed = seal(&key, "r1", "/home/a/x.bin", b"payload").expect("seal");
        assert!(!sealed.windows(7).any(|window| window == b"payload"));
        assert_eq!(
            unseal(&key, "r1", "/home/a/x.bin", &sealed).expect("open"),
            b"payload"
        );
        assert_eq!(
            unseal(&[4u8; 32], "r1", "/home/a/x.bin", &sealed),
            Err(Unseal::Refused)
        );
        assert_eq!(
            unseal(&key, "r2", "/home/a/x.bin", &sealed),
            Err(Unseal::Refused)
        );
        assert_eq!(
            unseal(&key, "r1", "/home/a/y.bin", &sealed),
            Err(Unseal::Refused)
        );
        let mut altered = sealed.clone();
        let last = altered.len() - 1;
        altered[last] ^= 1;
        assert_eq!(
            unseal(&key, "r1", "/home/a/x.bin", &altered),
            Err(Unseal::Refused)
        );
        assert_eq!(
            unseal(&key, "r1", "/home/a/x.bin", b"plain"),
            Err(Unseal::NotSealed)
        );
        let again = seal(&key, "r1", "/home/a/x.bin", b"payload").expect("seal");
        assert_ne!(sealed, again, "a new nonce each time");
    }
}
