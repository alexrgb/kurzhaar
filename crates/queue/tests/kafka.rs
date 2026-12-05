// Needs a Kafka broker: set KURZHAAR_TEST_KAFKA_URL (kafka://host:port). Skipped when unset,
// except in CI. Automatic topic creation should be off on that broker.
use kurzhaar_queue::kafka::{connection_settings, KafkaQueue};
use kurzhaar_queue::Queue;
use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::client::DefaultClientContext;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{BaseConsumer, Consumer};
use rdkafka::message::Message;
use rdkafka::{Offset, TopicPartitionList};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Env {
    url: String,
    brokers: String,
    topic: String,
}

async fn env(partitions: i32) -> Option<Env> {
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
    // The counter keeps two tests apart that start within one tick of the clock.
    static TOPICS: AtomicU64 = AtomicU64::new(0);
    let topic = format!("kz-test-{nanos}-{}", TOPICS.fetch_add(1, Ordering::Relaxed));
    let admin: AdminClient<DefaultClientContext> = ClientConfig::new()
        .set("bootstrap.servers", &brokers)
        .create()
        .unwrap();
    let new = NewTopic::new(&topic, partitions, TopicReplication::Fixed(1));
    for result in admin
        .create_topics([&new], &AdminOptions::new())
        .await
        .unwrap()
    {
        result.unwrap();
    }
    Some(Env {
        url,
        brokers,
        topic,
    })
}

/// All records of the topic, per partition in offset order: (partition, key, payload).
fn records(e: &Env, partitions: i32, expected: usize) -> Vec<(i32, String, Vec<u8>)> {
    let consumer: BaseConsumer = ClientConfig::new()
        .set("bootstrap.servers", &e.brokers)
        .set("group.id", "kz-test-reader")
        .create()
        .unwrap();
    let mut assignment = TopicPartitionList::new();
    for p in 0..partitions {
        assignment
            .add_partition_offset(&e.topic, p, Offset::Beginning)
            .unwrap();
    }
    consumer.assign(&assignment).unwrap();
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while out.len() < expected && Instant::now() < deadline {
        if let Some(message) = consumer.poll(Duration::from_millis(200)) {
            let m = message.unwrap();
            out.push((
                m.partition(),
                String::from_utf8(m.key().unwrap().to_vec()).unwrap(),
                m.payload().unwrap().to_vec(),
            ));
        }
    }
    out
}

async fn wait_ready(q: &KafkaQueue) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while q.ping().await.is_err() {
        assert!(Instant::now() < deadline, "kafka did not become ready");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

// verifies: REQ-QUEUE-JKGV.S1 (an acknowledged record with the payload bytes and the session hash as key)
#[tokio::test(flavor = "multi_thread")]
async fn record_is_in_the_topic() {
    let Some(e) = env(1).await else { return };
    let q = KafkaQueue::new(&e.url, &e.topic, "SCRAM-SHA-512").unwrap();
    wait_ready(&q).await;
    let payload = vec![0u8, 1, 2, 255, b'{', b'\n'];
    q.publish("session-1", payload.clone()).await.unwrap();
    assert_eq!(
        records(&e, 1, 1),
        vec![(0, "session-1".to_string(), payload)]
    );
}

// verifies: REQ-QUEUE-TNA9.S1 (one session: one partition, publish order)
// verifies: REQ-QUEUE-TNA9.S2 (many sessions: more than one partition)
#[tokio::test(flavor = "multi_thread")]
async fn a_session_keeps_its_partition_and_order() {
    let Some(e) = env(4).await else { return };
    let q = KafkaQueue::new(&e.url, &e.topic, "SCRAM-SHA-512").unwrap();
    wait_ready(&q).await;
    for n in 0..10u8 {
        q.publish("session-a", vec![n]).await.unwrap();
    }
    for n in 0..40u8 {
        q.publish(&format!("other-{n}"), vec![n]).await.unwrap();
    }
    let all = records(&e, 4, 50);
    assert_eq!(all.len(), 50);
    let one: Vec<_> = all.iter().filter(|r| r.1 == "session-a").collect();
    assert!(one.iter().all(|r| r.0 == one[0].0));
    assert_eq!(
        one.iter().map(|r| r.2[0]).collect::<Vec<_>>(),
        (0..10).collect::<Vec<_>>()
    );
    let used: std::collections::HashSet<i32> = all.iter().map(|r| r.0).collect();
    assert!(used.len() > 1);
}

// verifies: REQ-QUEUE-JKGV.S2 (no acknowledgement in time: the write fails and readiness is red)
#[tokio::test(flavor = "multi_thread")]
async fn unreachable_kafka_fails_the_write_and_readiness() {
    // Nothing listens on this port.
    let q = KafkaQueue::new("kafka://127.0.0.1:1", "kurzhaar.events", "PLAIN").unwrap();
    let start = Instant::now();
    assert!(q.publish("k", b"x".to_vec()).await.is_err());
    assert!(start.elapsed() < Duration::from_secs(4));
    assert!(q.ping().await.is_err());
}

// verifies: REQ-QUEUE-JKGV.S2 (a topic that does not exist is not created: the write fails)
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_topic_is_not_created() {
    let Some(e) = env(1).await else { return };
    let missing = format!("{}-missing", e.topic);
    let q = KafkaQueue::new(&e.url, &missing, "PLAIN").unwrap();
    assert!(q.publish("k", b"x".to_vec()).await.is_err());
    let error = q.ping().await.unwrap_err();
    assert!(error.0.contains("is missing"), "{error}");
}

fn setting<'a>(settings: &'a [(&str, String)], key: &str) -> Option<&'a str> {
    settings.iter().find(|s| s.0 == key).map(|s| s.1.as_str())
}

// verifies: REQ-QUEUE-12SP.S3 (kafkas selects TLS, with or without SASL)
#[test]
fn the_url_selects_tls_and_sasl() {
    let plain = connection_settings("kafka://a:9092,b:9093", "PLAIN").unwrap();
    assert_eq!(setting(&plain, "security.protocol"), Some("plaintext"));
    assert_eq!(setting(&plain, "bootstrap.servers"), Some("a:9092,b:9093"));
    let tls = connection_settings("kafkas://a:9092", "PLAIN").unwrap();
    assert_eq!(setting(&tls, "security.protocol"), Some("ssl"));
    let sasl = connection_settings("kafkas://us%40er:p%3Aw@a:9092", "SCRAM-SHA-256").unwrap();
    assert_eq!(setting(&sasl, "security.protocol"), Some("sasl_ssl"));
    assert_eq!(setting(&sasl, "sasl.mechanism"), Some("SCRAM-SHA-256"));
    assert_eq!(setting(&sasl, "sasl.username"), Some("us@er"));
    assert_eq!(setting(&sasl, "sasl.password"), Some("p:w"));
    // The TLS client can be built: the library has TLS and SCRAM.
    assert!(KafkaQueue::new("kafkas://u:p@a:9092", "t", "SCRAM-SHA-512").is_ok());
}

// verifies: REQ-QUEUE-12SP.S1 (no error repeats the password)
#[test]
fn errors_do_not_show_the_password() {
    for url in [
        "redis://u:hunter2@a:9092",
        "kafka://u:hunter2@a",
        "kafka://u:hunter2@a:9092/path",
        "kafka://hunter2@a:9092",
        "kafka://u:hunter2%zz@a:9092",
    ] {
        let error = connection_settings(url, "PLAIN").unwrap_err();
        assert!(!error.to_string().contains("hunter2"), "{error}");
    }
    let error = connection_settings("kafka://u:hunter2@a:9092", "hunter2").unwrap_err();
    assert!(!error.to_string().contains("hunter2"));
}
