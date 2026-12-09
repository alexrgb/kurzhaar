//! API key format, hashing and scope checks.
//!
//! spec: REQ-ADMIN-NP2N
//! A key is `kz_live_` followed by 32 base62 characters. The admin backend stores only the first
//! 12 characters as the prefix and the SHA-256 of the whole key; a service looks a key up by that
//! hash (view `service_api_keys`) and compares hashes in constant time. The shared vectors in
//! `contracts/api-keys` fix all of it for every implementation.

use sha2::{Digest, Sha256};

/// What every key starts with.
pub const KEY_PREFIX: &str = "kz_live_";
/// Random base62 characters after [`KEY_PREFIX`].
pub const RANDOM_LEN: usize = 32;
/// Characters of a key kept in clear as its prefix.
pub const PREFIX_LEN: usize = 12;

/// Is `key` a well-formed API key? A malformed one is rejected before any lookup.
pub fn is_well_formed(key: &str) -> bool {
    key.len() == KEY_PREFIX.len() + RANDOM_LEN
        && key.starts_with(KEY_PREFIX)
        && key[KEY_PREFIX.len()..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric())
}

/// The prefix stored and shown for a well-formed key.
pub fn prefix(key: &str) -> Option<&str> {
    is_well_formed(key).then(|| &key[..PREFIX_LEN])
}

/// SHA-256 of the whole key, 64 lowercase hex characters, for a well-formed key.
pub fn hash(key: &str) -> Option<String> {
    if !is_well_formed(key) {
        return None;
    }
    let digest = Sha256::digest(key.as_bytes());
    Some(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Compares two stored hashes without stopping at the first difference.
pub fn hashes_equal(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}
