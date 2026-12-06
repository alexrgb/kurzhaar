//! Collector configuration: one TOML file, every key overridable by `KURZHAAR_COLLECTOR_<KEY>`
//! (ADR-K8N9). The environment wins. A bad value stops the start.

use ipnet::IpNet;
use serde::Deserialize;
use std::net::SocketAddr;

/// A value that must not appear in logs or debug output.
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

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Site {
    pub key: String,
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Public listener: `/v1/collect`, `/healthz`, `/readyz`.
    pub listen: String,
    /// Metrics listener, not meant to be published.
    pub metrics_listen: String,
    /// Proxy ranges whose `X-Forwarded-For` is believed (REQ-COLLECT-GZF5).
    pub trusted_proxies: Vec<String>,
    pub max_body_bytes: usize,
    pub max_events_per_batch: usize,
    /// Requests per minute per client address (REQ-COLLECT-51V3).
    pub rate_limit_per_minute: u32,
    pub rate_limit_burst: u32,
    /// Upper bound of tracked addresses.
    pub rate_limit_max_entries: usize,
    /// Detection results kept by the tuple of signals (REQ-COLLECT-4THR).
    pub detector_cache_entries: usize,
    pub detector_cache_seconds: u64,
    /// MMDB country database; unset means events carry no country (REQ-COLLECT-82NX).
    pub country_db: Option<String>,
    /// Queue backend: `memory`, `redis`, `kafka` or `rabbitmq` (REQ-QUEUE-BMGT).
    pub queue: String,
    /// Connection string of the queue. Environment only (REQ-QUEUE-754R).
    pub queue_url: Option<Secret>,
    /// Number of stream shards (REQ-QUEUE-1PF3).
    pub queue_shards: u32,
    /// Prefix of the stream names.
    pub queue_stream_prefix: String,
    /// Kafka topic the batches are written to; the operator creates it (ADR-AYWJ).
    pub queue_topic: String,
    /// SASL mechanism for a Kafka URL with a user: PLAIN, SCRAM-SHA-256 or SCRAM-SHA-512.
    pub queue_sasl_mechanism: String,
    /// RabbitMQ fanout exchange the batches are published to; the operator declares it (ADR-P57F).
    pub queue_exchange: String,
    /// RabbitMQ queues that must exist before batches are accepted (REQ-QUEUE-FT7W).
    pub queue_required_queues: Vec<String>,
    /// Postgres connection string for the site registry and salts. Environment only
    /// (REQ-COLLECT-Y61T); without it the fixed `sites` list and in-memory salts are used.
    pub postgres_url: Option<Secret>,
    /// Connect to Postgres over TLS, verifying the server against the system's roots.
    pub postgres_tls: bool,
    /// Master key for hashing identify ids: 64 hex characters. Environment only (ADR-S32J);
    /// without it identify ids are dropped.
    pub identity_key: Option<Secret>,
    /// Seconds between registry and salt reloads, at most 60 (REQ-COLLECT-EWYP).
    pub registry_refresh_seconds: u64,
    /// Seconds a registry snapshot counts as fresh after its last load (REQ-COLLECT-THCX).
    pub registry_grace_seconds: u64,
    /// Sites known to this collector until the registry is read from Postgres.
    pub sites: Vec<Site>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            listen: "0.0.0.0:8080".into(),
            metrics_listen: "127.0.0.1:9090".into(),
            trusted_proxies: Vec::new(),
            max_body_bytes: 32 * 1024,
            max_events_per_batch: 50,
            rate_limit_per_minute: 300,
            rate_limit_burst: 60,
            rate_limit_max_entries: 100_000,
            detector_cache_entries: 10_000,
            detector_cache_seconds: 3600,
            country_db: None,
            queue: "memory".into(),
            queue_url: None,
            queue_shards: 1,
            queue_stream_prefix: "kurzhaar:events".into(),
            queue_topic: "kurzhaar.events".into(),
            queue_sasl_mechanism: "SCRAM-SHA-512".into(),
            queue_exchange: "kurzhaar.events".into(),
            queue_required_queues: vec!["kz.raw".into(), "kz.api".into(), "kz.dash".into()],
            postgres_url: None,
            postgres_tls: false,
            identity_key: None,
            registry_refresh_seconds: 60,
            registry_grace_seconds: 3600,
            sites: Vec::new(),
        }
    }
}

impl Config {
    /// Reads the optional file text, applies overrides from `env` and validates.
    pub fn load(
        file: Option<&str>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Config, String> {
        let mut c: Config = match file {
            Some(text) => toml::from_str(text).map_err(|e| format!("config file: {e}"))?,
            None => Config::default(),
        };
        if c.postgres_url.is_some() {
            return Err("postgres_url is set in the config file; put it in KURZHAAR_COLLECTOR_POSTGRES_URL so the password stays out of files".into());
        }
        if c.identity_key.is_some() {
            return Err("identity_key is set in the config file; put it in KURZHAAR_COLLECTOR_IDENTITY_KEY so the key stays out of files".into());
        }
        if c.queue_url.is_some() {
            return Err("queue_url is set in the config file; put it in KURZHAAR_COLLECTOR_QUEUE_URL so the password stays out of files".into());
        }
        let get = |k: &str| env(&format!("KURZHAAR_COLLECTOR_{k}"));
        if let Some(v) = get("LISTEN") {
            c.listen = v;
        }
        if let Some(v) = get("METRICS_LISTEN") {
            c.metrics_listen = v;
        }
        if let Some(v) = get("TRUSTED_PROXIES") {
            c.trusted_proxies = list(&v);
        }
        if let Some(v) = get("MAX_BODY_BYTES") {
            c.max_body_bytes = number("MAX_BODY_BYTES", &v)?;
        }
        if let Some(v) = get("MAX_EVENTS_PER_BATCH") {
            c.max_events_per_batch = number("MAX_EVENTS_PER_BATCH", &v)?;
        }
        if let Some(v) = get("RATE_LIMIT_PER_MINUTE") {
            c.rate_limit_per_minute = number("RATE_LIMIT_PER_MINUTE", &v)?;
        }
        if let Some(v) = get("RATE_LIMIT_BURST") {
            c.rate_limit_burst = number("RATE_LIMIT_BURST", &v)?;
        }
        if let Some(v) = get("DETECTOR_CACHE_ENTRIES") {
            c.detector_cache_entries = number("DETECTOR_CACHE_ENTRIES", &v)?;
        }
        if let Some(v) = get("DETECTOR_CACHE_SECONDS") {
            c.detector_cache_seconds = number("DETECTOR_CACHE_SECONDS", &v)?;
        }
        if let Some(v) = get("COUNTRY_DB") {
            c.country_db = Some(v).filter(|v| !v.is_empty());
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
        if let Some(v) = get("QUEUE_EXCHANGE") {
            c.queue_exchange = v;
        }
        if let Some(v) = get("QUEUE_REQUIRED_QUEUES") {
            c.queue_required_queues = list(&v);
        }
        if let Some(v) = get("POSTGRES_URL") {
            c.postgres_url = Some(Secret(v)).filter(|v| !v.0.is_empty());
        }
        if let Some(v) = get("IDENTITY_KEY") {
            c.identity_key = Some(Secret(v)).filter(|v| !v.0.is_empty());
        }
        if let Some(v) = get("POSTGRES_TLS") {
            c.postgres_tls = matches!(v.as_str(), "1" | "true" | "yes" | "on");
        }
        if let Some(v) = get("REGISTRY_REFRESH_SECONDS") {
            c.registry_refresh_seconds = number("REGISTRY_REFRESH_SECONDS", &v)?;
        }
        if let Some(v) = get("REGISTRY_GRACE_SECONDS") {
            c.registry_grace_seconds = number("REGISTRY_GRACE_SECONDS", &v)?;
        }
        if let Some(v) = get("SITES") {
            c.sites = sites(&v)?;
        }
        c.validate()?;
        Ok(c)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.listen
            .parse::<SocketAddr>()
            .map_err(|e| format!("listen `{}`: {e}", self.listen))?;
        self.metrics_listen
            .parse::<SocketAddr>()
            .map_err(|e| format!("metrics_listen `{}`: {e}", self.metrics_listen))?;
        self.trusted()?;
        if let Some(key) = &self.identity_key {
            kurzhaar_identity::IdentityKey::from_hex(key.expose())
                .map_err(|e| format!("identity_key: {e}"))?;
        }
        match self.queue.as_str() {
            "memory" => {}
            name @ ("redis" | "kafka" | "rabbitmq") => {
                if self.queue_url.is_none() {
                    return Err(format!("queue `{name}` needs KURZHAAR_COLLECTOR_QUEUE_URL"));
                }
            }
            other => {
                return Err(format!(
                    "unknown queue `{other}`; known names: memory, redis, kafka, rabbitmq"
                ))
            }
        }
        if !(1..=64).contains(&self.queue_shards) {
            return Err("queue_shards must be between 1 and 64".into());
        }
        if self.queue_stream_prefix.is_empty() {
            return Err("queue_stream_prefix must not be empty".into());
        }
        if self.queue_exchange.is_empty() {
            return Err("queue_exchange must not be empty".into());
        }
        if self.queue_required_queues.is_empty() {
            return Err("queue_required_queues must name at least one queue".into());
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
        if !(1..=60).contains(&self.registry_refresh_seconds) {
            return Err("registry_refresh_seconds must be between 1 and 60".into());
        }
        if self.registry_grace_seconds == 0 {
            return Err("registry_grace_seconds must be greater than zero".into());
        }
        for (name, value) in [
            ("max_body_bytes", self.max_body_bytes),
            ("max_events_per_batch", self.max_events_per_batch),
            ("rate_limit_per_minute", self.rate_limit_per_minute as usize),
            ("rate_limit_burst", self.rate_limit_burst as usize),
            ("rate_limit_max_entries", self.rate_limit_max_entries),
            ("detector_cache_entries", self.detector_cache_entries),
            (
                "detector_cache_seconds",
                self.detector_cache_seconds as usize,
            ),
        ] {
            if value == 0 {
                return Err(format!("{name} must be greater than zero"));
            }
        }
        if let Some(s) = self
            .sites
            .iter()
            .find(|s| s.key.is_empty() || s.id.is_empty())
        {
            return Err(format!("site `{}` needs a key and an id", s.id));
        }
        Ok(())
    }

    pub fn trusted(&self) -> Result<Vec<IpNet>, String> {
        self.trusted_proxies
            .iter()
            .map(|r| {
                r.parse::<IpNet>()
                    .or_else(|_| r.parse::<std::net::IpAddr>().map(IpNet::from))
                    .map_err(|_| {
                        format!("trusted proxy range `{r}` is not an address or a CIDR range")
                    })
            })
            .collect()
    }
}

fn list(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn number<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, String> {
    v.trim()
        .parse()
        .map_err(|_| format!("{name} `{v}` is not a number"))
}

/// `key=id,key=id`
fn sites(v: &str) -> Result<Vec<Site>, String> {
    list(v)
        .into_iter()
        .map(|p| match p.split_once('=') {
            Some((k, i)) => Ok(Site {
                key: k.into(),
                id: i.into(),
            }),
            None => Err(format!("site `{p}` must be written key=id")),
        })
        .collect()
}
