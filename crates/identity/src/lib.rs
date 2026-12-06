// spec: REQ-PRIVACY-4P6B, REQ-PRIVACY-0RVD
//! Hashing of the identify id (ADR-S32J), shared by the collector and the erasure tool (ADR-HKV7). The site owner's id may be an e-mail address, so it
//! never leaves the collector as sent: it is replaced by a keyed hash. One master key from the
//! operator gives every site a key of its own, so the same id on two sites hashes differently
//! and the hash is the same on every replica and every day.

use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

const DOMAIN: &[u8] = b"kurzhaar.identify.v1";

/// The operator's master key. It is never printed and is wiped when dropped.
pub struct IdentityKey(Zeroizing<[u8; 32]>);

impl std::fmt::Debug for IdentityKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

impl IdentityKey {
    /// Reads 64 hexadecimal characters. The error never contains the text it was given.
    pub fn from_hex(text: &str) -> Result<IdentityKey, String> {
        let bytes = text.as_bytes();
        if bytes.len() != 64 || !bytes.iter().all(u8::is_ascii_hexdigit) {
            return Err(
                "the identity key must be 64 hexadecimal characters (32 random bytes)".into(),
            );
        }
        let mut key = Zeroizing::new([0u8; 32]);
        for (i, pair) in bytes.chunks(2).enumerate() {
            let hex = |b: u8| (b as char).to_digit(16).expect("checked above") as u8;
            key[i] = hex(pair[0]) << 4 | hex(pair[1]);
        }
        Ok(IdentityKey(key))
    }

    /// `HMAC-SHA-256(master, "kurzhaar.identify.v1" || 0x00 || site_id)`.
    fn site_key(&self, site: &str) -> Zeroizing<[u8; 32]> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.0[..]).expect("any key length");
        mac.update(DOMAIN);
        mac.update(&[0]);
        mac.update(site.as_bytes());
        Zeroizing::new(mac.finalize().into_bytes().into())
    }

    /// The first 16 bytes of `HMAC-SHA-256(site key, id)` as 32 lowercase hex characters. The id
    /// is used exactly as the site sent it; an empty id has no hash.
    pub fn hash(&self, site: &str, id: &str) -> Option<String> {
        if id.is_empty() {
            return None;
        }
        let key = self.site_key(site);
        let mut mac = Hmac::<Sha256>::new_from_slice(&key[..]).expect("any key length");
        mac.update(id.as_bytes());
        Some(
            mac.finalize().into_bytes()[..16]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        )
    }
}
