//! Helpers for the tests that need a real Kafka broker. Set KURZHAAR_TEST_KAFKA_URL
//! (kafka://host:port). Without it the tests are skipped, except in CI.
#![allow(dead_code)]

use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::client::DefaultClientContext;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{BaseConsumer, Consumer};
use rdkafka::message::{Headers, Message};
use rdkafka::{Offset, TopicPartitionList};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct KafkaEnv {
    pub url: String,
    pub brokers: String,
    pub topic: String,
    pub dead: String,
    pub group: String,
}

pub async fn kafka_env() -> Option<KafkaEnv> {
    let url = match std::env::var("KURZHAAR_TEST_KAFKA_URL") {
        Ok(url) => url,
        Err(_) if std::env::var_os("CI").is_some() => panic!("KURZHAAR_TEST_KAFKA_URL is not set"),
        Err(_) => return None,
    };
    let brokers = url.trim_start_matches("kafka://").to_string();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = format!("kz-t-{nanos}-{n}");
    let env = KafkaEnv {
        url,
        brokers,
        topic: name.clone(),
        dead: format!("{name}-dead"),
        group: format!("{name}-group"),
    };
    let admin: AdminClient<DefaultClientContext> = env.config().create().unwrap();
    let topics = [
        NewTopic::new(&env.topic, 1, TopicReplication::Fixed(1)),
        NewTopic::new(&env.dead, 1, TopicReplication::Fixed(1)),
    ];
    for result in admin
        .create_topics(&topics, &AdminOptions::new())
        .await
        .unwrap()
    {
        result.unwrap();
    }
    Some(env)
}

/// One record: payload and the `reason` header, if any.
pub type Found = (Vec<u8>, Option<String>);

impl KafkaEnv {
    fn config(&self) -> ClientConfig {
        let mut c = ClientConfig::new();
        c.set("bootstrap.servers", &self.brokers);
        c
    }

    /// Reads a one-partition topic from the beginning until `expected` records or five seconds.
    pub fn records(&self, topic: &str, expected: usize) -> Vec<Found> {
        let consumer: BaseConsumer = self
            .config()
            .set("group.id", "kz-test-reader")
            .create()
            .unwrap();
        let mut assignment = TopicPartitionList::new();
        assignment
            .add_partition_offset(topic, 0, Offset::Beginning)
            .unwrap();
        consumer.assign(&assignment).unwrap();
        let mut out = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while out.len() < expected && Instant::now() < deadline {
            if let Some(message) = consumer.poll(Duration::from_millis(100)) {
                let m = message.unwrap();
                let reason = m.headers().and_then(|h| {
                    h.iter()
                        .find(|h| h.key == "reason")
                        .and_then(|h| h.value)
                        .map(|v| String::from_utf8_lossy(v).into_owned())
                });
                out.push((m.payload().unwrap_or_default().to_vec(), reason));
            }
        }
        out
    }
}
