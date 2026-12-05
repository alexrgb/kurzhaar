// spec: REQ-INGEST-J5R5, REQ-INGEST-XS9C, REQ-QUEUE-YATM, REQ-INGEST-93JB
//! The Redis Streams consumer (ADR-HB8W, ADR-EEQX): one group per sink, one reader per shard
//! held by a lease, pending entries first, a dead-letter stream and the retention job.

use crate::redis::stream_name;
use crate::shards::Leases;
pub use crate::shards::LEASE_TTL;
use crate::{BoxFuture, Consumer, Delivery, QueueError, Stats};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::Value;
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::OnceCell;

/// The dead-letter stream keeps this many entries.
pub const DEAD_LETTER_CAP: usize = 10_000;
/// How often entries left unfinished by this instance are offered again.
const RETRY_PENDING_EVERY: Duration = Duration::from_secs(10);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub struct ConsumerConfig {
    /// The same prefix and shard count the collector writes with.
    pub prefix: String,
    pub shards: u32,
    /// The group of the sink, for example `kz-raw`.
    pub group: String,
    /// The name of this instance inside the group.
    pub consumer: String,
    /// The stream for messages that are set aside, for example `kurzhaar:dead:raw`.
    pub dead_stream: String,
    /// How long the lease of a shard lives without renewal; [`LEASE_TTL`] outside tests.
    pub lease_ttl: Duration,
}

pub struct RedisConsumer {
    client: redis::Client,
    config: ConsumerConfig,
    streams: Vec<String>,
    /// Used for commands that return at once.
    commands: OnceCell<ConnectionManager>,
    /// Used for the blocking read, so it never holds up an acknowledgement.
    reader: OnceCell<ConnectionManager>,
    leases: Leases,
}

impl RedisConsumer {
    pub fn new(url: &str, config: ConsumerConfig) -> Result<RedisConsumer, QueueError> {
        if config.shards == 0 {
            return Err(QueueError("the number of shards must be at least 1".into()));
        }
        let client = redis::Client::open(url)
            .map_err(|_| QueueError("the Redis URL is not valid".into()))?;
        let streams: Vec<String> = (0..config.shards)
            .map(|n| stream_name(&config.prefix, n))
            .collect();
        if config.lease_ttl.is_zero() {
            return Err(QueueError("the lease time must not be zero".into()));
        }
        let leases = Leases::new(&streams, &config.group, &config.consumer, config.lease_ttl);
        Ok(RedisConsumer {
            client,
            config,
            streams,
            commands: OnceCell::new(),
            reader: OnceCell::new(),
            leases,
        })
    }

    async fn connect(&self, response: Duration) -> Result<ConnectionManager, QueueError> {
        let config = ConnectionManagerConfig::new()
            .set_connection_timeout(Some(COMMAND_TIMEOUT))
            .set_response_timeout(Some(response));
        ConnectionManager::new_with_config(self.client.clone(), config)
            .await
            .map_err(err)
    }

    /// Connects and creates the group on every stream, from the start of the stream so entries
    /// written before the consumer first ran are not skipped.
    async fn commands(&self) -> Result<ConnectionManager, QueueError> {
        self.commands
            .get_or_try_init(|| async {
                let mut c = self.connect(COMMAND_TIMEOUT).await?;
                for stream in &self.streams {
                    let created: Result<String, _> = redis::cmd("XGROUP")
                        .arg("CREATE")
                        .arg(stream)
                        .arg(&self.config.group)
                        .arg("0")
                        .arg("MKSTREAM")
                        .query_async(&mut c)
                        .await;
                    match created {
                        Ok(_) => {}
                        Err(e) if e.code() == Some("BUSYGROUP") => {}
                        Err(e) => return Err(err(e)),
                    }
                }
                Ok(c)
            })
            .await
            .cloned()
    }

    async fn reader(&self, block: Duration) -> Result<ConnectionManager, QueueError> {
        self.reader
            .get_or_try_init(|| self.connect(block + COMMAND_TIMEOUT))
            .await
            .cloned()
    }

    /// `XREADGROUP` on these streams from `position` (`0` for pending, `>` for new).
    async fn xreadgroup(
        &self,
        conn: &mut ConnectionManager,
        streams: &[String],
        max: usize,
        block: Option<Duration>,
        position: &str,
    ) -> Result<Vec<Delivery>, QueueError> {
        let mut cmd = redis::cmd("XREADGROUP");
        cmd.arg("GROUP")
            .arg(&self.config.group)
            .arg(&self.config.consumer)
            .arg("COUNT")
            .arg(max);
        if let Some(block) = block {
            cmd.arg("BLOCK").arg(block.as_millis() as u64);
        }
        cmd.arg("STREAMS");
        for s in streams {
            cmd.arg(s);
        }
        for _ in streams {
            cmd.arg(position);
        }
        let reply: Value = cmd.query_async(conn).await.map_err(err)?;
        let mut out = Vec::new();
        let Value::Array(streams) = reply else {
            return Ok(out);
        };
        for stream in streams {
            let Value::Array(pair) = stream else { continue };
            let [name, entries] = <[Value; 2]>::try_from(pair).map_err(|_| bad_reply())?;
            let name = text(&name).ok_or_else(bad_reply)?;
            out.extend(self.entries(&name, entries, conn).await?);
        }
        Ok(out)
    }

    /// Turns a list of `[id, fields]` into deliveries. An entry that was trimmed away while it
    /// was pending comes back without fields; it is acknowledged and dropped.
    async fn entries(
        &self,
        stream: &str,
        list: Value,
        conn: &mut ConnectionManager,
    ) -> Result<Vec<Delivery>, QueueError> {
        let Value::Array(list) = list else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for entry in list {
            let Value::Array(pair) = entry else { continue };
            let [id, fields] = <[Value; 2]>::try_from(pair).map_err(|_| bad_reply())?;
            let id = text(&id).ok_or_else(bad_reply)?;
            let Value::Array(fields) = fields else {
                self.ack_ids(conn, stream, std::slice::from_ref(&id))
                    .await?;
                continue;
            };
            let mut payload = Vec::new();
            let mut key = String::new();
            for pair in fields.chunks(2) {
                if let [Value::BulkString(name), Value::BulkString(value)] = pair {
                    match name.as_slice() {
                        b"payload" => payload = value.clone(),
                        b"key" => key = String::from_utf8_lossy(value).into_owned(),
                        _ => {}
                    }
                }
            }
            out.push(Delivery {
                stream: stream.to_string(),
                id,
                partition_key: key,
                payload,
                attempt: 1,
            });
        }
        Ok(out)
    }

    /// Fills in how often each message has been delivered, for messages that were read again.
    async fn count_attempts(
        &self,
        conn: &mut ConnectionManager,
        deliveries: &mut [Delivery],
    ) -> Result<(), QueueError> {
        for stream in &self.streams {
            let ids: Vec<&str> = deliveries
                .iter()
                .filter(|d| &d.stream == stream)
                .map(|d| d.id.as_str())
                .collect();
            let (Some(first), Some(last)) = (ids.iter().min(), ids.iter().max()) else {
                continue;
            };
            let rows: Vec<(String, String, u64, u32)> = redis::cmd("XPENDING")
                .arg(stream)
                .arg(&self.config.group)
                .arg(*first)
                .arg(*last)
                .arg(ids.len().max(1) * 4)
                .query_async(conn)
                .await
                .map_err(err)?;
            let counts: HashMap<String, u32> =
                rows.into_iter().map(|(id, _, _, n)| (id, n)).collect();
            for d in deliveries.iter_mut().filter(|d| &d.stream == stream) {
                if let Some(n) = counts.get(&d.id) {
                    d.attempt = *n;
                }
            }
        }
        Ok(())
    }

    /// Makes every pending entry of a shard this instance's own. The previous holder no longer
    /// has the lease, so there is no idle time to wait for (REQ-INGEST-93JB S3).
    async fn claim_all(
        &self,
        conn: &mut ConnectionManager,
        stream: &str,
    ) -> Result<(), QueueError> {
        let mut cursor = "0-0".to_string();
        loop {
            let reply: Value = redis::cmd("XAUTOCLAIM")
                .arg(stream)
                .arg(&self.config.group)
                .arg(&self.config.consumer)
                .arg(0)
                .arg(&cursor)
                .arg("COUNT")
                .arg(100)
                // Ids only: the entries are read, and counted as delivered, right after.
                .arg("JUSTID")
                .query_async(conn)
                .await
                .map_err(err)?;
            let Value::Array(parts) = reply else {
                return Err(bad_reply());
            };
            cursor = parts.first().and_then(text).ok_or_else(bad_reply)?;
            if cursor == "0-0" {
                return Ok(());
            }
        }
    }

    /// The pending entries of the shards that still have some, oldest first.
    async fn read_pending(
        &self,
        conn: &mut ConnectionManager,
        max: usize,
    ) -> Result<Vec<Delivery>, QueueError> {
        let draining = self.leases.draining();
        for (stream, claimed) in &draining {
            if !claimed {
                self.claim_all(conn, stream).await?;
                self.leases.claimed(stream);
            }
        }
        let streams: Vec<String> = draining.into_iter().map(|(s, _)| s).collect();
        if streams.is_empty() {
            return Ok(Vec::new());
        }
        let mut pending = self.xreadgroup(conn, &streams, max, None, "0").await?;
        for stream in &streams {
            if !pending.iter().any(|d| &d.stream == stream) {
                self.leases.drained(stream);
            }
        }
        self.count_attempts(conn, &mut pending).await?;
        Ok(pending)
    }

    async fn ack_ids(
        &self,
        conn: &mut ConnectionManager,
        stream: &str,
        ids: &[String],
    ) -> Result<(), QueueError> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut cmd = redis::cmd("XACK");
        cmd.arg(stream).arg(&self.config.group);
        for id in ids {
            cmd.arg(id);
        }
        cmd.query_async::<i64>(conn).await.map(|_| ()).map_err(err)
    }

    /// Removes entries older than `retention` that every group has finished with (REQ-QUEUE-YATM).
    /// It never goes past the oldest entry that is still pending for some group, nor past what a
    /// group has not read yet. Returns the number of entries removed.
    pub async fn trim(&self, retention: Duration, now_ms: u64) -> Result<usize, QueueError> {
        let mut conn = self.commands().await?;
        let cutoff = now_ms.saturating_sub(retention.as_millis() as u64);
        let mut removed = 0;
        for stream in &self.streams {
            let groups: Vec<Value> = redis::cmd("XINFO")
                .arg("GROUPS")
                .arg(stream)
                .query_async(&mut conn)
                .await
                .map_err(err)?;
            let mut limit = (cutoff, 0u64);
            for group in groups {
                let info = info_map(group);
                let name = info.get("name").and_then(text).ok_or_else(bad_reply)?;
                // Entries up to the last delivered id were handed out. With none pending
                // all of them are acknowledged; otherwise nothing from the oldest pending one on
                // may go.
                let last = info
                    .get("last-delivered-id")
                    .and_then(text)
                    .and_then(|id| parse_id(&id))
                    .ok_or_else(bad_reply)?;
                let summary: Value = redis::cmd("XPENDING")
                    .arg(stream)
                    .arg(&name)
                    .query_async(&mut conn)
                    .await
                    .map_err(err)?;
                let oldest = match &summary {
                    Value::Array(s) => s.get(1).and_then(text).and_then(|id| parse_id(&id)),
                    _ => None,
                };
                limit = limit.min(oldest.unwrap_or((last.0, last.1 + 1)));
            }
            let n: usize = redis::cmd("XTRIM")
                .arg(stream)
                .arg("MINID")
                .arg(format!("{}-{}", limit.0, limit.1))
                .query_async(&mut conn)
                .await
                .map_err(err)?;
            removed += n;
        }
        Ok(removed)
    }
}

impl Consumer for RedisConsumer {
    fn read(
        &self,
        max: usize,
        block: Duration,
    ) -> BoxFuture<'_, Result<Vec<Delivery>, QueueError>> {
        Box::pin(async move {
            let mut conn = self.commands().await?;
            // Asking for nothing only makes sure the group exists; to Redis a count of 0 would
            // mean no limit.
            if max == 0 {
                return Ok(Vec::new());
            }
            // Shards change hands only here, between two batches, when nothing is in flight.
            self.leases.balance(&mut conn).await?;
            self.leases.retry_pending(RETRY_PENDING_EVERY);
            // Unfinished entries come first, so the order of a session is kept.
            let pending = self.read_pending(&mut conn, max).await?;
            if !pending.is_empty() {
                return Ok(pending);
            }
            let held = self.leases.held();
            if held.is_empty() {
                // A standby: every shard is read by another instance.
                tokio::time::sleep(block.min(self.leases.renew_every())).await;
                return Ok(Vec::new());
            }
            let mut reader = self.reader(block).await?;
            self.xreadgroup(&mut reader, &held, max, Some(block), ">")
                .await
        })
    }

    fn generation(&self) -> u64 {
        self.leases.generation()
    }

    fn release(&self) -> BoxFuture<'_, Result<(), QueueError>> {
        Box::pin(async move {
            let mut conn = self.commands().await?;
            self.leases.release(&mut conn).await
        })
    }

    fn ack<'a>(&'a self, deliveries: &'a [Delivery]) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            let mut conn = self.commands().await?;
            for stream in &self.streams {
                let ids: Vec<String> = deliveries
                    .iter()
                    .filter(|d| &d.stream == stream)
                    .map(|d| d.id.clone())
                    .collect();
                self.ack_ids(&mut conn, stream, &ids).await?;
            }
            Ok(())
        })
    }

    fn stats(&self, now_ms: u64) -> BoxFuture<'_, Result<Stats, QueueError>> {
        Box::pin(async move {
            let mut conn = self.commands().await?;
            let mut total = Stats::default();
            let mut oldest: Option<u64> = None;
            for stream in &self.streams {
                let groups: Vec<Value> = redis::cmd("XINFO")
                    .arg("GROUPS")
                    .arg(stream)
                    .query_async(&mut conn)
                    .await
                    .map_err(err)?;
                for group in groups {
                    let info = info_map(group);
                    if info.get("name").and_then(text).as_deref() != Some(&self.config.group) {
                        continue;
                    }
                    total.pending += count(info.get("pending"));
                    total.lag += count(info.get("lag"));
                    let summary: Value = redis::cmd("XPENDING")
                        .arg(stream)
                        .arg(&self.config.group)
                        .query_async(&mut conn)
                        .await
                        .map_err(err)?;
                    if let Value::Array(s) = &summary {
                        if let Some((ms, _)) = s.get(1).and_then(text).and_then(|id| parse_id(&id))
                        {
                            oldest = Some(oldest.map_or(ms, |o| o.min(ms)));
                        }
                    }
                }
            }
            total.oldest_pending_age_ms = oldest.map_or(0, |ms| now_ms.saturating_sub(ms));
            Ok(total)
        })
    }

    fn trim(&self, retention: Duration, now_ms: u64) -> BoxFuture<'_, Result<usize, QueueError>> {
        Box::pin(RedisConsumer::trim(self, retention, now_ms))
    }

    fn dead_letter<'a>(
        &'a self,
        delivery: &'a Delivery,
        reason: &'a str,
    ) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            let mut conn = self.commands().await?;
            redis::cmd("XADD")
                .arg(&self.config.dead_stream)
                .arg("MAXLEN")
                .arg(DEAD_LETTER_CAP)
                .arg("*")
                .arg("payload")
                .arg(&delivery.payload[..])
                .arg("key")
                .arg(&delivery.partition_key)
                .arg("reason")
                .arg(reason)
                .arg("stream")
                .arg(&delivery.stream)
                .arg("id")
                .arg(&delivery.id)
                .query_async::<String>(&mut conn)
                .await
                .map_err(err)?;
            self.ack_ids(
                &mut conn,
                &delivery.stream,
                std::slice::from_ref(&delivery.id),
            )
            .await
        })
    }
}

/// A non-negative integer reply; nil and anything else count as 0.
fn count(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Int(n)) => (*n).max(0) as u64,
        _ => 0,
    }
}

fn err(e: redis::RedisError) -> QueueError {
    QueueError(format!("redis: {e}"))
}

fn bad_reply() -> QueueError {
    QueueError("redis: unexpected reply".into())
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::BulkString(b) => String::from_utf8(b.clone()).ok(),
        Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    }
}

fn parse_id(id: &str) -> Option<(u64, u64)> {
    let (ms, seq) = id.split_once('-')?;
    Some((ms.parse().ok()?, seq.parse().ok()?))
}

/// `XINFO GROUPS` rows come as a flat list of names and values (or as a map).
fn info_map(v: Value) -> HashMap<String, Value> {
    match v {
        Value::Array(items) => items
            .chunks(2)
            .filter_map(|p| match p {
                [k, v] => Some((text(k)?, v.clone())),
                _ => None,
            })
            .collect(),
        Value::Map(pairs) => pairs
            .into_iter()
            .filter_map(|(k, v)| Some((text(&k)?, v)))
            .collect(),
        _ => HashMap::new(),
    }
}
