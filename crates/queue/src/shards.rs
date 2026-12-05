// spec: REQ-INGEST-93JB
//! Who reads which Redis shard (ADR-EEQX): a lease per shard and group, shared fairly between the
//! live instances, renewed in the background so that a busy instance keeps what it holds.

use crate::QueueError;
use redis::aio::ConnectionManager;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

/// A lease that is not renewed for this long is free for another instance.
pub const LEASE_TTL: Duration = Duration::from_secs(15);

/// Notes that this instance is alive and returns how many instances of the group are, by the
/// clock of the server.
const HEARTBEAT: &str = r"
local t = redis.call('TIME')
local now = t[1] * 1000 + math.floor(t[2] / 1000)
redis.call('ZADD', KEYS[1], now, ARGV[1])
redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', now - tonumber(ARGV[2]))
redis.call('PEXPIRE', KEYS[1], tonumber(ARGV[2]) * 2)
return redis.call('ZCARD', KEYS[1])";
/// Extends the lease if this instance still holds it.
const RENEW: &str = r"
if redis.call('GET', KEYS[1]) == ARGV[1] then
  return redis.call('PEXPIRE', KEYS[1], tonumber(ARGV[2]))
end
return 0";
/// Frees the lease if this instance still holds it.
const FREE: &str = r"
if redis.call('GET', KEYS[1]) == ARGV[1] then
  return redis.call('DEL', KEYS[1])
end
return 0";

#[derive(Debug, Clone, Copy)]
struct Held {
    /// When the lease was last taken or renewed, measured before the request was sent.
    renewed: Instant,
    /// The pending entries of the previous holder are this instance's now.
    claimed: bool,
    /// Pending entries may be left; they are read before new ones.
    draining: bool,
}

#[derive(Default)]
struct State {
    held: BTreeMap<String, Held>,
    balanced: Option<Instant>,
    retried: Option<Instant>,
}

struct Shared {
    streams: Vec<String>,
    group: String,
    name: String,
    ttl: Duration,
    state: Mutex<State>,
    generation: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("lease state")
    }

    fn lease_key(&self, stream: &str) -> String {
        format!("kurzhaar:lease:{}:{stream}", self.group)
    }

    fn members_key(&self) -> String {
        // The streams of one deployment share a prefix, so the first one names the deployment.
        format!("kurzhaar:members:{}:{}", self.group, self.streams[0])
    }

    fn ttl_ms(&self) -> u64 {
        u64::try_from(self.ttl.as_millis())
            .unwrap_or(u64::MAX)
            .max(1)
    }

    async fn script(
        &self,
        conn: &mut ConnectionManager,
        script: &str,
        key: &str,
    ) -> Result<i64, QueueError> {
        redis::cmd("EVAL")
            .arg(script)
            .arg(1)
            .arg(key)
            .arg(&self.name)
            .arg(self.ttl_ms())
            .query_async(conn)
            .await
            .map_err(err)
    }

    /// Renews every lease held; one that is no longer this instance's is dropped.
    async fn renew(&self, conn: &mut ConnectionManager) -> Result<(), QueueError> {
        let held: Vec<String> = self.lock().held.keys().cloned().collect();
        for stream in held {
            let sent = Instant::now();
            let kept = self.script(conn, RENEW, &self.lease_key(&stream)).await?;
            let mut state = self.lock();
            if kept == 1 {
                if let Some(h) = state.held.get_mut(&stream) {
                    h.renewed = sent;
                }
            } else {
                state.held.remove(&stream);
            }
        }
        Ok(())
    }

    /// Drops the leases whose time has run out without a renewal (REQ-INGEST-93JB S5).
    fn expire(&self) {
        self.lock()
            .held
            .retain(|_, h| h.renewed.elapsed() < self.ttl);
    }
}

fn err(e: redis::RedisError) -> QueueError {
    QueueError(format!("redis: {e}"))
}

pub(crate) struct Leases {
    shared: Arc<Shared>,
    renewer: Mutex<Option<JoinHandle<()>>>,
}

impl Leases {
    pub(crate) fn new(streams: &[String], group: &str, name: &str, ttl: Duration) -> Leases {
        Leases {
            shared: Arc::new(Shared {
                streams: streams.to_vec(),
                group: group.to_string(),
                name: name.to_string(),
                ttl,
                state: Mutex::default(),
                generation: AtomicU64::new(0),
            }),
            renewer: Mutex::new(None),
        }
    }

    pub(crate) fn renew_every(&self) -> Duration {
        (self.shared.ttl / 3).max(Duration::from_millis(1))
    }

    pub(crate) fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::SeqCst)
    }

    fn start_renewing(&self, conn: &ConnectionManager) {
        let mut renewer = self.renewer.lock().expect("renewer");
        if renewer.is_some() {
            return;
        }
        let shared = self.shared.clone();
        let mut conn = conn.clone();
        let every = self.renew_every();
        *renewer = Some(tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                // A failure is not fatal: a lease that stays unrenewed expires by itself.
                let _ = shared
                    .script(&mut conn, HEARTBEAT, &shared.members_key())
                    .await;
                let _ = shared.renew(&mut conn).await;
                shared.expire();
            }
        }));
    }

    /// Takes free shards up to a fair share and gives up shards above it. Called only between two
    /// batches; does nothing when it ran a moment ago.
    pub(crate) async fn balance(&self, conn: &mut ConnectionManager) -> Result<(), QueueError> {
        let s = &self.shared;
        s.expire();
        {
            let state = s.lock();
            if state
                .balanced
                .is_some_and(|at| at.elapsed() < self.renew_every())
            {
                return Ok(());
            }
        }
        self.start_renewing(conn);
        let live = s.script(conn, HEARTBEAT, &s.members_key()).await?;
        s.renew(conn).await?;
        let live = usize::try_from(live).unwrap_or(1).max(1);
        let share = s.streams.len().div_ceil(live);
        // Above the share: free the last ones.
        let excess: Vec<String> = s.lock().held.keys().skip(share).cloned().collect();
        for stream in excess {
            s.lock().held.remove(&stream);
            s.script(conn, FREE, &s.lease_key(&stream)).await?;
        }
        let mut gained = false;
        for stream in &s.streams {
            {
                let state = s.lock();
                if state.held.len() >= share {
                    break;
                }
                if state.held.contains_key(stream) {
                    continue;
                }
            }
            let sent = Instant::now();
            let key = s.lease_key(stream);
            let taken: Option<String> = redis::cmd("SET")
                .arg(&key)
                .arg(&s.name)
                .arg("NX")
                .arg("PX")
                .arg(s.ttl_ms())
                .query_async(conn)
                .await
                .map_err(err)?;
            // A lease already under this name is this instance's, from before a restart.
            if taken.is_some() || s.script(conn, RENEW, &key).await? == 1 {
                s.lock().held.insert(
                    stream.clone(),
                    Held {
                        renewed: sent,
                        claimed: false,
                        draining: true,
                    },
                );
                gained = true;
            }
        }
        if gained {
            s.generation.fetch_add(1, Ordering::SeqCst);
        }
        s.lock().balanced = Some(Instant::now());
        Ok(())
    }

    /// The shards this instance may read now.
    pub(crate) fn held(&self) -> Vec<String> {
        self.shared.expire();
        self.shared.lock().held.keys().cloned().collect()
    }

    /// The shards with pending entries to read first, with whether those are claimed already.
    pub(crate) fn draining(&self) -> Vec<(String, bool)> {
        self.shared
            .lock()
            .held
            .iter()
            .filter(|(_, h)| h.draining)
            .map(|(s, h)| (s.clone(), h.claimed))
            .collect()
    }

    pub(crate) fn claimed(&self, stream: &str) {
        if let Some(h) = self.shared.lock().held.get_mut(stream) {
            h.claimed = true;
        }
    }

    pub(crate) fn drained(&self, stream: &str) {
        if let Some(h) = self.shared.lock().held.get_mut(stream) {
            h.draining = false;
        }
    }

    /// Now and then looks at the pending entries again: between batches, anything pending was
    /// neither inserted nor set aside.
    pub(crate) fn retry_pending(&self, every: Duration) {
        let mut state = self.shared.lock();
        if state.retried.is_none_or(|at| at.elapsed() >= every) {
            state.retried = Some(Instant::now());
            for h in state.held.values_mut() {
                h.draining = true;
            }
        }
    }

    /// Frees every lease at once, for a clean stop (REQ-INGEST-93JB S4).
    pub(crate) async fn release(&self, conn: &mut ConnectionManager) -> Result<(), QueueError> {
        self.stop_renewing();
        let held: Vec<String> = std::mem::take(&mut self.shared.lock().held)
            .into_keys()
            .collect();
        for stream in held {
            let key = self.shared.lease_key(&stream);
            self.shared.script(conn, FREE, &key).await?;
        }
        self.shared.lock().balanced = None;
        redis::cmd("ZREM")
            .arg(self.shared.members_key())
            .arg(&self.shared.name)
            .query_async::<i64>(conn)
            .await
            .map(|_| ())
            .map_err(err)
    }

    fn stop_renewing(&self) {
        if let Some(task) = self.renewer.lock().expect("renewer").take() {
            task.abort();
        }
    }
}

impl Drop for Leases {
    fn drop(&mut self) {
        self.stop_renewing();
    }
}
