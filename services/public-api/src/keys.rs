// spec: REQ-API-AG5D, REQ-API-RQEX, REQ-API-M0SM, REQ-AUTH-TNJR, REQ-AUTH-3FX4
//! The in-memory copy of the API keys and sites (ADR-12D0). It is only trusted while it is
//! fresh: a service that cannot read Postgres cannot know what was revoked.

use arc_swap::ArcSwapOption;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

/// How old the copy may be before requests are refused (REQ-AUTH-TNJR).
pub const MAX_AGE_MS: u64 = 60_000;

/// One row of `service_api_keys`.
#[derive(Debug, Clone)]
pub struct KeyRecord {
    pub prefix: String,
    pub hash: String,
    pub scopes: Vec<String>,
    /// Allowed sites; empty means every site.
    pub site_ids: Vec<String>,
    pub expires_at_ms: Option<i64>,
    /// The expiry as RFC 3339, for `/v1/key`.
    pub expires_at: Option<String>,
    pub revoked: bool,
}

/// One row of `service_sites`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Site {
    pub id: String,
    pub name: String,
    /// IANA name. Reports are in UTC; the time zone is not applied yet.
    pub timezone: String,
}

impl KeyRecord {
    pub fn may_read_site(&self, site: &str) -> bool {
        self.site_ids.is_empty() || self.site_ids.iter().any(|s| s == site)
    }

    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }
}

struct Snapshot {
    /// Keys by their prefix, which is unique.
    keys: HashMap<String, Arc<KeyRecord>>,
    /// Sites that are not deleted, by id.
    sites: Vec<Site>,
    loaded_at_ms: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The copy was never loaded or is too old.
    Unavailable,
    /// Missing, malformed, unknown, revoked or expired; the caller is not told which.
    Invalid,
}

#[derive(Default)]
pub struct KeyStore {
    snapshot: ArcSwapOption<Snapshot>,
}

impl KeyStore {
    pub fn new() -> KeyStore {
        KeyStore::default()
    }

    /// Replaces the copy. `loaded_at_ms` is the time the read started.
    pub fn replace(&self, keys: Vec<KeyRecord>, mut sites: Vec<Site>, loaded_at_ms: u64) {
        sites.sort_by(|a, b| a.id.cmp(&b.id));
        let keys = keys
            .into_iter()
            .map(|k| (k.prefix.clone(), Arc::new(k)))
            .collect();
        self.snapshot.store(Some(Arc::new(Snapshot {
            keys,
            sites,
            loaded_at_ms,
        })));
    }

    fn fresh(&self, now_ms: u64) -> Result<Arc<Snapshot>, Refused> {
        match self.snapshot.load_full() {
            Some(s) if now_ms.saturating_sub(s.loaded_at_ms) <= MAX_AGE_MS => Ok(s),
            _ => Err(Refused::Unavailable),
        }
    }

    pub fn is_fresh(&self, now_ms: u64) -> bool {
        self.fresh(now_ms).is_ok()
    }

    /// The record of a key that may be used now.
    pub fn check(&self, key: &str, now_ms: u64) -> Result<Arc<KeyRecord>, Refused> {
        let snapshot = self.fresh(now_ms)?;
        let (prefix, hash) = kurzhaar_auth::prefix(key)
            .zip(kurzhaar_auth::hash(key))
            .ok_or(Refused::Invalid)?;
        let record = snapshot.keys.get(prefix).ok_or(Refused::Invalid)?;
        if !kurzhaar_auth::hashes_equal(&record.hash, &hash) || record.revoked {
            return Err(Refused::Invalid);
        }
        let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
        if record.expires_at_ms.is_some_and(|at| at <= now) {
            return Err(Refused::Invalid);
        }
        Ok(Arc::clone(record))
    }

    /// The sites `key` may read, ordered by id.
    pub fn sites_for(&self, key: &KeyRecord, now_ms: u64) -> Result<Vec<Site>, Refused> {
        Ok(self
            .fresh(now_ms)?
            .sites
            .iter()
            .filter(|s| key.may_read_site(&s.id))
            .cloned()
            .collect())
    }
}
