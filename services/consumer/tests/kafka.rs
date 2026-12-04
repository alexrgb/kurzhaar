// The read loop on a real Kafka broker and a real ClickHouse (see the support modules).
#[path = "../../../crates/clickhouse/tests/support.rs"]
mod ch;
#[path = "../../../crates/queue/tests/kafka_support/mod.rs"]
mod kafka_support;
mod support;

use kafka_support::{kafka_env, KafkaEnv};
use kurzhaar_clickhouse::Client;
use kurzhaar_consumer::clickhouse_store::ClickhouseStore;
use kurzhaar_consumer::envelope::parse;
use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{run, Settings};
use kurzhaar_consumer::store::Store;
use kurzhaar_queue::kafka::KafkaQueue;
use kurzhaar_queue::kafka_consumer::{KafkaConsumer, KafkaConsumerConfig};
use kurzhaar_queue::{Consumer, Queue};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{until, FakeStore, Mode};
use tokio::sync::watch;

fn consumer(e: &KafkaEnv) -> Arc<KafkaConsumer> {
    Arc::new(
        KafkaConsumer::new(
            &e.url,
            KafkaConsumerConfig {
                topic: e.topic.clone(),
                group: e.group.clone(),
                dead_topic: e.dead.clone(),
                sasl_mechanism: "PLAIN".into(),
                max_unacked: 100,
                redeliver_after: Duration::from_secs(5),
            },
        )
        .unwrap(),
    )
}

async fn publish(e: &KafkaEnv, payloads: &[Vec<u8>]) {
    let q = KafkaQueue::new(&e.url, &e.topic, "PLAIN").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while q.ping().await.is_err() {
        assert!(Instant::now() < deadline, "kafka did not become ready");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    for p in payloads {
        q.publish("abc", p.clone()).await.unwrap();
    }
}

fn envelope(token: &str) -> Vec<u8> {
    let now = ch::now_ms();
    format!(
        r#"{{"v":1,"token":"{token}","site":"acme","received_at":{now},"session":"abc","events":[{{"ts":{now},"type":0,"url":"/a","props":{{}}}}]}}"#
    )
    .into_bytes()
}

fn settings() -> Settings {
    Settings {
        batch_size: 10,
        max_unacked: 100,
        block: Duration::from_millis(100),
        concurrency: 2,
        retry_min: Duration::from_millis(5),
        retry_max: Duration::from_millis(40),
    }
}

/// Runs the loop until `done`, then stops it and drops the consumer.
async fn run_until(
    c: Arc<KafkaConsumer>,
    store: Arc<dyn Store>,
    metrics: Arc<Metrics>,
    what: &str,
    done: impl FnMut() -> bool,
) {
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(run(c, store, settings(), metrics, rx));
    until(what, done).await;
    stop.send(true).unwrap();
    task.await.unwrap();
}

// verifies: REQ-QUEUE-6YA5.S2 (inserted but not committed: read again, and counted once)
// verifies: REQ-INGEST-C5GW.S2 (the token keeps a redelivery from counting twice)
#[tokio::test(flavor = "multi_thread")]
async fn a_redelivery_after_a_crash_counts_once() {
    let Some(e) = kafka_env().await else { return };
    let Some(c) = ch::env("api").await else {
        return;
    };
    publish(&e, &[envelope("t1")]).await;
    let store = Arc::new(ClickhouseStore::new(Client::new(
        &kurzhaar_clickhouse::Settings {
            url: c.url.clone(),
            user: None,
            password: None,
            database: c.database.clone(),
            async_insert: false,
        },
    )));
    // A consumer that inserts and stops before it commits.
    let crashed = consumer(&e);
    let deadline = Instant::now() + Duration::from_secs(30);
    let d = loop {
        assert!(Instant::now() < deadline, "no delivery");
        let d = crashed
            .read(1, Duration::from_millis(200))
            .await
            .unwrap_or_default();
        if !d.is_empty() {
            break d;
        }
    };
    store.insert(&parse(&d[0].payload).unwrap()).await.unwrap();
    drop(crashed);

    let metrics = Arc::new(Metrics::new("api"));
    let next = consumer(&e);
    run_until(next.clone(), store, metrics.clone(), "redelivered", || {
        metrics.inserted_messages.load(Relaxed) == 1
    })
    .await;
    assert_eq!(c.count("SELECT count() FROM {db}.events").await, 1);
    assert_eq!(
        c.count("SELECT toUInt64(sum(views)) FROM {db}.traffic_hourly")
            .await,
        1
    );
    assert_eq!(next.stats(0).await.unwrap().lag, 0);
}

// verifies: REQ-QUEUE-6YA5.S3 (after five failures the message is in the dead-letter topic and done)
// verifies: REQ-INGEST-XS9C.S1 (a message that is not JSON reaches the dead-letter topic with its bytes)
#[tokio::test(flavor = "multi_thread")]
async fn bad_messages_end_in_the_dead_letter_topic() {
    let Some(e) = kafka_env().await else { return };
    let not_json = b"\xff not json".to_vec();
    publish(&e, &[not_json.clone(), envelope("rejected")]).await;
    let store = Arc::new(FakeStore::new(Mode::Bad));
    let metrics = Arc::new(Metrics::new("raw"));
    let c = consumer(&e);
    run_until(
        c.clone(),
        store.clone(),
        metrics.clone(),
        "both set aside",
        || metrics.dead_lettered.load(Relaxed) == 2,
    )
    .await;
    assert_eq!(*store.attempts.lock().unwrap(), 5);
    let dead = e.records(&e.dead, 2);
    assert_eq!(dead[0].0, not_json);
    assert!(
        dead[1].1.as_deref().unwrap().contains("after 5"),
        "{dead:?}"
    );
    let s = c.stats(0).await.unwrap();
    assert_eq!((s.lag, s.pending), (0, 0));
}
