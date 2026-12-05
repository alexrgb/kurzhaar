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
    /// Kafka topic the collector writes to (ADR-AYWJ).
    pub queue_topic: String,
    /// SASL mechanism for a Kafka URL with a user: PLAIN, SCRAM-SHA-256 or SCRAM-SHA-512.
    pub queue_sasl_mechanism: String,
    /// `clickhouse` or `discard` (development only: it keeps nothing).
    pub store: String,
    /// Environment only.
    pub clickhouse_url: Option<Secret>,
    /// Database of the sink; by default `kurzhaar_raw`, `kurzhaar_api` or `kurzhaar_dashboard`.
    pub clickhouse_database: Option<String>,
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
            queue_topic: "kurzhaar.events".into(),
            queue_sasl_mechanism: "SCRAM-SHA-512".into(),
            store: "clickhouse".into(),
            clickhouse_url: None,
            clickhouse_database: None,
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
        if let Some(v) = get("QUEUE_TOPIC") {
            c.queue_topic = v;
        }
        if let Some(v) = get("QUEUE_SASL_MECHANISM") {
            c.queue_sasl_mechanism = v;
        }
        if let Some(v) = get("STORE") {
            c.store = v;
        }
        if let Some(v) = get("CLICKHOUSE_URL") {
            c.clickhouse_url = Some(Secret(v)).filter(|v| !v.0.is_empty());
        }
        if let Some(v) = get("CLICKHOUSE_DATABASE") {
            c.clickhouse_database = Some(v).filter(|v| !v.is_empty());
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
        if !matches!(self.queue.as_str(), "redis" | "kafka" | "rabbitmq") {
            return Err(format!(
                "unknown queue `{}`; known names: redis, kafka, rabbitmq",
                self.queue
            ));
        }
        if self.queue_topic.is_empty() {
            return Err("queue_topic must not be empty".into());
        }
        if !kurzhaar_queue::kafka::SASL_MECHANISMS.contains(&self.queue_sasl_mechanism.as_str()) {
            return Err(format!(
                "queue_sasl_mechanism must be one of {}",
                kurzhaar_queue::kafka::SASL_MECHANISMS.join(", ")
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
                self.clickhouse_settings()?;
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

    /// Connection settings from the ClickHouse URL (`http://user:password@host:8123`). The path
    /// of the URL is ignored; the database comes from `clickhouse_database` or the sink's default.
    pub fn clickhouse_settings(&self) -> Result<kurzhaar_clickhouse::Settings, String> {
        let raw = self
            .clickhouse_url
            .as_ref()
            .ok_or("KURZHAAR_CONSUMER_CLICKHOUSE_URL is not set")?
            .expose();
        // The text of a parse error can quote the input, so it is not passed on.
        let mut url = url::Url::parse(raw)
            .map_err(|_| "KURZHAAR_CONSUMER_CLICKHOUSE_URL is not a valid URL".to_string())?;
        if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
            return Err("KURZHAAR_CONSUMER_CLICKHOUSE_URL must be an http or https URL".into());
        }
        let decode = |s: &str| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8_lossy()
                .into_owned()
        };
        let user = Some(url.username()).filter(|u| !u.is_empty()).map(decode);
        let password = url.password().map(decode);
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_path("");
        url.set_query(None);
        let database =
            self.clickhouse_database
                .clone()
                .unwrap_or_else(|| match self.sink.as_str() {
                    "dash" => "kurzhaar_dashboard".to_string(),
                    sink => format!("kurzhaar_{sink}"),
                });
        Ok(kurzhaar_clickhouse::Settings {
            url: url.as_str().trim_end_matches('/').to_string(),
            user,
            password,
            database,
            // The sinks with rollups cannot use asynchronous inserts (ADR-HB8W).
            async_insert: self.sink == "raw",
        })
    }

    /// The group every instance of this sink shares (ADR-HB8W).
    pub fn group(&self) -> String {
        format!("kz-{}", self.sink)
    }

    pub fn dead_stream(&self) -> String {
        format!("kurzhaar:dead:{}", self.sink)
    }

    /// The Kafka topic for records this sink sets aside; the operator creates it.
    pub fn dead_topic(&self) -> String {
        format!("kurzhaar.dead.{}", self.sink)
    }

    /// The RabbitMQ queue of this sink; the operator declares it (ADR-P57F).
    pub fn rabbit_queue(&self) -> String {
        format!("kz.{}", self.sink)
    }

    pub fn rabbit_dead_queue(&self) -> String {
        format!("kz.dead.{}", self.sink)
    }
}

fn number<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, String> {
    v.trim()
        .parse()
        .map_err(|_| format!("KURZHAAR_CONSUMER_{name}: `{v}` is not a valid number"))
}
