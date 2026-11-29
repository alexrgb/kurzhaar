// spec: REQ-INGEST-J5R5, REQ-INGEST-45RE
//! Consumer configuration: one TOML file, every key overridable by `KURZHAAR_CONSUMER_<KEY>`
//! (ADR-HB8W). The environment wins. A bad value stops the start. Connection strings carry
//! passwords, so they come from the environment only.

use serde::Deserialize;
use std::net::SocketAddr;

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Secret {
        Secret(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

pub const SINKS: [&str; 3] = ["raw", "api", "dash"];

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Which ClickHouse cluster this process feeds: `raw`, `api` or `dash` (ADR-TDFQ).
    pub sink: String,
    /// Listener for `/healthz`, `/readyz` and `/metrics`; not meant to be published.
    pub listen: String,
    pub queue: String,
    /// Environment only (REQ-QUEUE-754R).
    pub queue_url: Option<Secret>,
    pub queue_shards: u32,
    pub queue_stream_prefix: String,
    /// `clickhouse` or `discard` (development only: it keeps nothing).
    pub store: String,
    /// Environment only.
    pub clickhouse_url: Option<Secret>,
    /// Messages read at once; also bounded by `max_unacked`.
    pub batch_size: usize,
    /// How long a read waits for new messages.
    pub batch_wait_ms: u64,
    /// Envelopes inserted at the same time.
    pub insert_concurrency: usize,
    /// Most messages read and not yet acknowledged (REQ-INGEST-2FH3).
    pub max_unacked: usize,
    /// Hours the queue keeps acknowledged messages (REQ-QUEUE-YATM).
    pub retention_hours: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            sink: "raw".into(),
            listen: "127.0.0.1:9091".into(),
            queue: "redis".into(),
            queue_url: None,
            queue_shards: 1,
            queue_stream_prefix: "kurzhaar:events".into(),
            store: "clickhouse".into(),
            clickhouse_url: None,
            batch_size: 100,
            batch_wait_ms: 1000,
            insert_concurrency: 8,
            max_unacked: 5000,
            retention_hours: 24,
        }
    }
}

impl Config {
    pub fn load(
        file: Option<&str>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Config, String> {
        let mut c: Config = match file {
            Some(text) => toml::from_str(text).map_err(|e| format!("config file: {e}"))?,
            None => Config::default(),
        };
        for (name, set) in [
            ("queue_url", c.queue_url.is_some()),
            ("clickhouse_url", c.clickhouse_url.is_some()),
        ] {
            if set {
                return Err(format!(
                    "{name} is set in the config file; put it in KURZHAAR_CONSUMER_{} so the password stays out of files",
                    name.to_uppercase()
                ));
            }
        }
        let get = |k: &str| env(&format!("KURZHAAR_CONSUMER_{k}"));
        if let Some(v) = get("SINK") {
            c.sink = v;
        }
        if let Some(v) = get("LISTEN") {
            c.listen = v;
        }
        if let Some(v) = get("QUEUE") {
            c.queue = v;
        }
        if let Some(v) = get("QUEUE_URL") {
            c.queue_url = Some(Secret(v)).filter(|v| !v.0.is_empty());
        }
        if let Some(v) = get("QUEUE_SHARDS") {
            c.queue_shards = number("QUEUE_SHARDS", &v)?;
        }
        if let Some(v) = get("QUEUE_STREAM_PREFIX") {
            c.queue_stream_prefix = v;
        }
        if let Some(v) = get("STORE") {
            c.store = v;
        }
        if let Some(v) = get("CLICKHOUSE_URL") {
            c.clickhouse_url = Some(Secret(v)).filter(|v| !v.0.is_empty());
        }
        if let Some(v) = get("BATCH_SIZE") {
            c.batch_size = number("BATCH_SIZE", &v)?;
        }
        if let Some(v) = get("BATCH_WAIT_MS") {
            c.batch_wait_ms = number("BATCH_WAIT_MS", &v)?;
        }
        if let Some(v) = get("INSERT_CONCURRENCY") {
            c.insert_concurrency = number("INSERT_CONCURRENCY", &v)?;
        }
        if let Some(v) = get("MAX_UNACKED") {
            c.max_unacked = number("MAX_UNACKED", &v)?;
        }
        if let Some(v) = get("RETENTION_HOURS") {
            c.retention_hours = number("RETENTION_HOURS", &v)?;
        }
        c.validate()?;
        Ok(c)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !SINKS.contains(&self.sink.as_str()) {
            return Err(format!(
                "unknown sink `{}`; known names: {}",
                self.sink,
                SINKS.join(", ")
            ));
        }
        self.listen
            .parse::<SocketAddr>()
            .map_err(|e| format!("listen `{}`: {e}", self.listen))?;
        if self.queue != "redis" {
            return Err(format!(
                "unknown queue `{}`; known names: redis",
                self.queue
            ));
        }
        if self.queue_url.is_none() {
            return Err("the consumer needs KURZHAAR_CONSUMER_QUEUE_URL".into());
        }
        match self.store.as_str() {
            "clickhouse" => {
                if self.clickhouse_url.is_none() {
                    return Err("store `clickhouse` needs KURZHAAR_CONSUMER_CLICKHOUSE_URL".into());
                }
            }
            "discard" => {}
            other => {
                return Err(format!(
                    "unknown store `{other}`; known names: clickhouse, discard"
                ))
            }
        }
        for (name, v) in [
            ("queue_shards", u64::from(self.queue_shards)),
            ("batch_size", self.batch_size as u64),
            ("batch_wait_ms", self.batch_wait_ms),
            ("insert_concurrency", self.insert_concurrency as u64),
            ("max_unacked", self.max_unacked as u64),
            ("retention_hours", self.retention_hours),
        ] {
            if v == 0 {
                return Err(format!("{name} must be at least 1"));
            }
        }
        Ok(())
    }

    /// The group every instance of this sink shares (ADR-HB8W).
    pub fn group(&self) -> String {
        format!("kz-{}", self.sink)
    }

    pub fn dead_stream(&self) -> String {
        format!("kurzhaar:dead:{}", self.sink)
    }
}

fn number<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, String> {
    v.trim()
        .parse()
        .map_err(|_| format!("KURZHAAR_CONSUMER_{name}: `{v}` is not a valid number"))
}
