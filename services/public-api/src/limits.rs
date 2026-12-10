// spec: REQ-API-2FME, REQ-AUTH-74ZF
//! Limits kept in memory, per instance (ADR-12D0).

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Requests a minute of one key.
pub const REQUESTS_PER_MINUTE: u32 = 600;
/// Requests of one key in progress at the same time.
pub const CONCURRENT_REQUESTS: usize = 10;
/// Failed key checks a minute from one address, or with one key prefix.
pub const FAILURES_PER_MINUTE: u32 = 20;

const MAX_ENTRIES: usize = 10_000;

struct Bucket {
    tokens: f64,
    last_ms: u64,
}

/// A token bucket per name that refills its whole size in a minute.
pub struct Buckets<K> {
    size: f64,
    per_ms: f64,
    map: Mutex<HashMap<K, Bucket>>,
}

impl<K: Hash + Eq + Clone> Buckets<K> {
    pub fn per_minute(size: u32) -> Buckets<K> {
        Buckets {
            size: f64::from(size),
            per_ms: f64::from(size) / 60_000.0,
            map: Mutex::new(HashMap::new()),
        }
    }

    fn refill(&self, b: &mut Bucket, now_ms: u64) {
        let elapsed = now_ms.saturating_sub(b.last_ms) as f64;
        b.tokens = (b.tokens + elapsed * self.per_ms).min(self.size);
        b.last_ms = now_ms;
    }

    fn wait_seconds(&self, tokens: f64) -> u64 {
        (((1.0 - tokens) / self.per_ms) / 1000.0).ceil().max(1.0) as u64
    }

    /// Takes one token, or says how many seconds to wait.
    pub fn take(&self, name: &K, now_ms: u64) -> Result<(), u64> {
        let mut map = self.map.lock().expect("limiter lock");
        if map.len() >= MAX_ENTRIES && !map.contains_key(name) {
            // An idle bucket is full again after a minute and can be forgotten.
            map.retain(|_, b| now_ms.saturating_sub(b.last_ms) < 60_000);
            if map.len() >= MAX_ENTRIES {
                // Do not let a flood of new names block everyone else.
                return Ok(());
            }
        }
        let b = map.entry(name.clone()).or_insert(Bucket {
            tokens: self.size,
            last_ms: now_ms,
        });
        self.refill(b, now_ms);
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(())
        } else {
            Err(self.wait_seconds(b.tokens))
        }
    }

    /// `Err` with the seconds to wait when the bucket is empty; takes nothing.
    pub fn peek(&self, name: &K, now_ms: u64) -> Result<(), u64> {
        let mut map = self.map.lock().expect("limiter lock");
        match map.get_mut(name) {
            Some(b) => {
                self.refill(b, now_ms);
                if b.tokens >= 1.0 {
                    Ok(())
                } else {
                    Err(self.wait_seconds(b.tokens))
                }
            }
            None => Ok(()),
        }
    }
}

/// At most [`CONCURRENT_REQUESTS`] of one key at a time. Only valid keys get an entry.
#[derive(Default)]
pub struct Concurrency {
    map: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl Concurrency {
    /// A permit that frees its place when dropped, or `None` when all places are taken.
    pub fn enter(&self, prefix: &str) -> Option<OwnedSemaphorePermit> {
        let semaphore = Arc::clone(
            self.map
                .lock()
                .expect("limiter lock")
                .entry(prefix.to_string())
                .or_insert_with(|| Arc::new(Semaphore::new(CONCURRENT_REQUESTS))),
        );
        semaphore.try_acquire_owned().ok()
    }
}
