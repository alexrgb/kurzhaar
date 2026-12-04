// The Kafka consumer against a real broker (see kafka_support).
mod kafka_support;

use kafka_support::{kafka_env, KafkaEnv};
use kurzhaar_queue::kafka::KafkaQueue;
use kurzhaar_queue::kafka_consumer::{KafkaConsumer, KafkaConsumerConfig};
use kurzhaar_queue::{Consumer, Delivery, Queue};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn consumer(e: &KafkaEnv, max_unacked: usize) -> KafkaConsumer {
    KafkaConsumer::new(
        &e.url,
        KafkaConsumerConfig {
            topic: e.topic.clone(),
            group: e.group.clone(),
            dead_topic: e.dead.clone(),
            sasl_mechanism: "PLAIN".into(),
            max_unacked,
            redeliver_after: Duration::from_secs(30),
        },
    )
    .unwrap()
}

async fn publish(e: &KafkaEnv, n: u8) {
    let q = KafkaQueue::new(&e.url, &e.topic, "PLAIN").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while q.ping().await.is_err() {
        assert!(Instant::now() < deadline, "kafka did not become ready");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    for i in 0..n {
        q.publish("session", vec![i]).await.unwrap();
    }
}

/// Reads until `n` deliveries have arrived.
async fn read_n(c: &KafkaConsumer, n: usize) -> Vec<Delivery> {
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    while out.len() < n {
        assert!(Instant::now() < deadline, "got {} of {n}", out.len());
        out.extend(
            c.read(n - out.len(), Duration::from_millis(200))
                .await
                .unwrap_or_default(),
        );
    }
    out
}

/// Whatever else arrives within two seconds.
async fn read_rest(c: &KafkaConsumer) -> Vec<Delivery> {
    let mut out = Vec::new();
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        out.extend(
            c.read(100, Duration::from_millis(200))
                .await
                .unwrap_or_default(),
        );
    }
    out
}

fn bytes(d: &[Delivery]) -> Vec<u8> {
    d.iter().map(|d| d.payload[0]).collect()
}

/// Leaving the group takes a moment; a new member waits for the rebalance.
async fn leave(c: KafkaConsumer) {
    drop(c);
    tokio::time::sleep(Duration::from_millis(500)).await;
}

// verifies: REQ-QUEUE-6YA5.S1 (the offset stays at the first record that is not done)
// verifies: REQ-QUEUE-6YA5.S2 (records after the committed offset are read again)
#[tokio::test(flavor = "multi_thread")]
async fn only_the_offsets_before_a_gap_are_committed() {
    let Some(e) = kafka_env().await else { return };
    publish(&e, 3).await;
    let first = consumer(&e, 100);
    let d = read_n(&first, 3).await;
    assert_eq!(bytes(&d), [0, 1, 2]);
    assert_eq!(d[0].partition_key, "session");
    first.ack(&[d[0].clone(), d[2].clone()]).await.unwrap();
    leave(first).await;

    let second = consumer(&e, 100);
    let again = read_n(&second, 2).await;
    assert_eq!(bytes(&again), [1, 2]);
    second.ack(&again).await.unwrap();
    leave(second).await;

    let third = consumer(&e, 100);
    assert!(read_rest(&third).await.is_empty());
}

// verifies: REQ-INGEST-XS9C.S1 (a record set aside is in the dead-letter topic with its bytes and not read again)
// verifies: REQ-QUEUE-6YA5.S3 (the dead-letter record carries the reason and the original is done)
#[tokio::test(flavor = "multi_thread")]
async fn a_dead_letter_goes_to_its_topic_and_is_done() {
    let Some(e) = kafka_env().await else { return };
    publish(&e, 1).await;
    let first = consumer(&e, 100);
    let d = read_n(&first, 1).await;
    first.dead_letter(&d[0], "not an envelope").await.unwrap();
    assert_eq!(
        e.records(&e.dead, 1),
        vec![(vec![0u8], Some("not an envelope".to_string()))]
    );
    leave(first).await;
    let second = consumer(&e, 100);
    assert!(read_rest(&second).await.is_empty());
}

// verifies: REQ-QUEUE-6YA5.S4 (with max_unacked records unfinished nothing more is read)
// verifies: REQ-INGEST-2FH3.S2 (the unfinished records are bounded)
#[tokio::test(flavor = "multi_thread")]
async fn reading_stops_at_max_unacked() {
    let Some(e) = kafka_env().await else { return };
    publish(&e, 20).await;
    let c = consumer(&e, 5);
    let d = read_n(&c, 5).await;
    assert!(read_rest(&c).await.is_empty());
    c.ack(&d).await.unwrap();
    let more = read_n(&c, 5).await;
    assert_eq!(bytes(&more), [5, 6, 7, 8, 9]);
}

// verifies: REQ-QUEUE-5CF4.S1 (lag counts the records the group has not committed)
// verifies: REQ-QUEUE-5CF4.S2 (the age of the oldest uncommitted record grows with time)
// verifies: REQ-QUEUE-5CF4.S3 (the retention job removes nothing)
#[tokio::test(flavor = "multi_thread")]
async fn statistics_follow_the_commits() {
    let Some(e) = kafka_env().await else { return };
    publish(&e, 10).await;
    let c = consumer(&e, 100);
    let d = read_n(&c, 3).await;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let s = c.stats(now + 10_000).await.unwrap();
    assert_eq!((s.lag, s.pending), (10, 3));
    assert!(
        (9_000..40_000).contains(&s.oldest_pending_age_ms),
        "{}",
        s.oldest_pending_age_ms
    );
    c.ack(&d).await.unwrap();
    let s = c.stats(now).await.unwrap();
    assert_eq!((s.lag, s.pending, s.oldest_pending_age_ms), (7, 0, 0));
    assert_eq!(c.trim(Duration::ZERO, now).await.unwrap(), 0);
}

// verifies: REQ-INGEST-45RE.S2 (a queue that cannot be read is reported)
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_broker_or_a_missing_topic_is_an_error() {
    let unreachable = KafkaConsumer::new(
        "kafka://127.0.0.1:1",
        KafkaConsumerConfig {
            topic: "t".into(),
            group: "g".into(),
            dead_topic: "d".into(),
            sasl_mechanism: "PLAIN".into(),
            max_unacked: 1,
            redeliver_after: Duration::from_secs(5),
        },
    )
    .unwrap();
    assert!(unreachable.stats(0).await.is_err());
    assert!(unreachable
        .read(1, Duration::from_millis(200))
        .await
        .is_err());

    let Some(mut e) = kafka_env().await else {
        return;
    };
    e.topic = format!("{}-missing", e.topic);
    let c = consumer(&e, 1);
    let error = c.stats(0).await.unwrap_err();
    assert!(error.0.contains("is missing"), "{error}");
}

// verifies: REQ-QUEUE-6YA5.S2 (a rebalance moves the uncommitted records to the owner of the partition)
#[tokio::test(flavor = "multi_thread")]
async fn a_rebalance_loses_nothing() {
    let Some(e) = kafka_env().await else { return };
    publish(&e, 3).await;
    let first = consumer(&e, 100);
    let d = read_n(&first, 3).await;
    first.ack(&d[..1]).await.unwrap();
    // A second member joins; one of the two ends up with the only partition.
    let second = consumer(&e, 100);
    let mut again = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(40);
    while again.len() < 2 {
        assert!(Instant::now() < deadline, "got {:?}", bytes(&again));
        for c in [&first, &second] {
            again.extend(
                c.read(10, Duration::from_millis(200))
                    .await
                    .unwrap_or_default(),
            );
        }
    }
    assert_eq!(bytes(&again), [1, 2]);
}
