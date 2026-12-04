// spec: REQ-QUEUE-JKGV, REQ-QUEUE-TNA9, REQ-QUEUE-12SP
//! The Kafka backend, write side (ADR-AYWJ). The operator creates the topic; this code never
//! creates or alters topics.

use crate::{BoxFuture, Queue, QueueError};
use rdkafka::config::ClientConfig;
use rdkafka::producer::{FutureProducer, FutureRecord, Producer};
use rdkafka::util::Timeout;
use std::time::Duration;

/// A record the cluster has not acknowledged within this time makes the publish fail
/// (REQ-QUEUE-JKGV).
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const PING_TIMEOUT: Duration = Duration::from_secs(1);

/// The SASL mechanisms an operator may choose.
pub const SASL_MECHANISMS: [&str; 3] = ["PLAIN", "SCRAM-SHA-256", "SCRAM-SHA-512"];

/// The client settings that follow from a `kafka://[user:password@]host:port[,host:port]` or
/// `kafkas://` address. No error text repeats the address, which can carry a password.
pub fn connection_settings(
    url: &str,
    sasl_mechanism: &str,
) -> Result<Vec<(&'static str, String)>, QueueError> {
    let invalid = |what: &str| QueueError(format!("the Kafka URL is not valid: {what}"));
    let (tls, rest) = if let Some(rest) = url.strip_prefix("kafkas://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("kafka://") {
        (false, rest)
    } else {
        return Err(invalid("it must start with kafka:// or kafkas://"));
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    // The password may contain `@` only percent-encoded, so the last `@` ends the user part.
    let (user, hosts) = match rest.rsplit_once('@') {
        Some((user, hosts)) => (Some(user), hosts),
        None => (None, rest),
    };
    let host_ok = |h: &str| {
        h.rsplit_once(':')
            .is_some_and(|(name, port)| !name.is_empty() && port.parse::<u16>().is_ok())
    };
    if hosts.contains(['/', '?', '#']) || !hosts.split(',').all(host_ok) {
        return Err(invalid("every broker must be host:port"));
    }
    let protocol = match (tls, user.is_some()) {
        (false, false) => "plaintext",
        (true, false) => "ssl",
        (false, true) => "sasl_plaintext",
        (true, true) => "sasl_ssl",
    };
    let mut settings = vec![
        ("bootstrap.servers", hosts.to_string()),
        ("security.protocol", protocol.to_string()),
    ];
    if let Some(user) = user {
        let (name, password) = user
            .split_once(':')
            .ok_or_else(|| invalid("a user needs a password"))?;
        if !SASL_MECHANISMS.contains(&sasl_mechanism) {
            return Err(QueueError(format!(
                "unknown SASL mechanism; known: {}",
                SASL_MECHANISMS.join(", ")
            )));
        }
        let decode = |v: &str| percent_decode(v).ok_or_else(|| invalid("bad percent encoding"));
        settings.push(("sasl.mechanism", sasl_mechanism.to_string()));
        settings.push(("sasl.username", decode(name)?));
        settings.push(("sasl.password", decode(password)?));
    }
    Ok(settings)
}

fn percent_decode(v: &str) -> Option<String> {
    let mut out = Vec::with_capacity(v.len());
    let mut bytes = v.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let high = char::from(bytes.next()?).to_digit(16)?;
        let low = char::from(bytes.next()?).to_digit(16)?;
        out.push((high * 16 + low) as u8);
    }
    String::from_utf8(out).ok()
}

pub struct KafkaQueue {
    producer: FutureProducer,
    topic: String,
}

impl KafkaQueue {
    /// Checks the address; the client connects in the background, so a collector that starts
    /// before Kafka is simply not ready.
    pub fn new(url: &str, topic: &str, sasl_mechanism: &str) -> Result<KafkaQueue, QueueError> {
        if topic.is_empty() {
            return Err(QueueError("the Kafka topic must not be empty".into()));
        }
        let mut config = ClientConfig::new();
        for (key, value) in connection_settings(url, sasl_mechanism)? {
            config.set(key, value);
        }
        config
            .set("acks", "all")
            .set("enable.idempotence", "true")
            .set("linger.ms", "5")
            .set("message.timeout.ms", WRITE_TIMEOUT.as_millis().to_string())
            // The partition of a key is the one the Java client would choose.
            .set("partitioner", "murmur2_random")
            .set("allow.auto.create.topics", "false");
        // The error of the library is not passed on: it can repeat a setting's value.
        let producer: FutureProducer = config
            .create()
            .map_err(|_| QueueError("the Kafka client could not be set up".into()))?;
        Ok(KafkaQueue {
            producer,
            topic: topic.to_string(),
        })
    }
}

impl Queue for KafkaQueue {
    fn publish<'a>(
        &'a self,
        partition_key: &'a str,
        payload: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            let record = FutureRecord::to(&self.topic)
                .key(partition_key)
                .payload(&payload);
            // A zero queue timeout: a full local buffer fails the write at once.
            let send = self.producer.send(record, Timeout::After(Duration::ZERO));
            // The library gives up after `message.timeout.ms`; the outer limit is a safety net.
            match tokio::time::timeout(WRITE_TIMEOUT + Duration::from_millis(500), send).await {
                Ok(Ok(_)) => Ok(()),
                Ok(Err((e, _))) => Err(QueueError(format!("kafka: {e}"))),
                Err(_) => Err(QueueError("kafka: the write timed out".into())),
            }
        })
    }

    /// Ready when the brokers answer and the topic exists.
    fn ping(&self) -> BoxFuture<'_, Result<(), QueueError>> {
        Box::pin(async move {
            let producer = self.producer.clone();
            let topic = self.topic.clone();
            // The metadata request blocks, and asking for all topics never creates one.
            tokio::task::spawn_blocking(move || {
                let metadata = producer
                    .client()
                    .fetch_metadata(None, PING_TIMEOUT)
                    .map_err(|e| QueueError(format!("kafka: {e}")))?;
                let found = metadata.topics().iter().any(|t| {
                    t.name() == topic && t.error().is_none() && !t.partitions().is_empty()
                });
                if found {
                    Ok(())
                } else {
                    Err(QueueError(format!("kafka: the topic `{topic}` is missing")))
                }
            })
            .await
            .map_err(|_| QueueError("kafka: the readiness check failed".into()))?
        })
    }
}
