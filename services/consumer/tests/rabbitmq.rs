// The read loop on a real RabbitMQ and a real ClickHouse (see the support modules).
#[path = "../../../crates/clickhouse/tests/support.rs"]
mod ch;
#[path = "../../../crates/queue/tests/rabbit_support/mod.rs"]
mod rabbit_support;
mod support;

use kurzhaar_clickhouse::Client;
use kurzhaar_consumer::clickhouse_store::ClickhouseStore;
use kurzhaar_consumer::envelope::parse;
use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{run, Settings};
use kurzhaar_consumer::store::Store;
use kurzhaar_queue::rabbitmq::RabbitQueue;
use kurzhaar_queue::rabbitmq_consumer::{RabbitConsumer, RabbitConsumerConfig};
use kurzhaar_queue::{Consumer, Queue};
use lapin::types::FieldTable;
use rabbit_support::{rabbit_env, RabbitEnv};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{until, FakeStore, Mode};
use tokio::sync::watch;

fn consumer(e: &RabbitEnv, sink: &str, dead: &str) -> Arc<RabbitConsumer> {
    Arc::new(
        RabbitConsumer::new(
            &e.url,
            RabbitConsumerConfig {
                queue: sink.into(),
                dead_queue: dead.into(),
                max_unacked: 100,
                redeliver_after: Duration::from_secs(5),
            },
        )
        .unwrap(),
    )
}

async fn publish(e: &RabbitEnv, sink: &str, payloads: &[Vec<u8>]) {
    let q = RabbitQueue::new(&e.url, &e.exchange, &[sink.to_string()]).unwrap();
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

/// Runs the loop until `done`, then stops it.
async fn run_until(
    c: Arc<RabbitConsumer>,
    store: Arc<dyn Store>,
    metrics: Arc<Metrics>,
    what: &str,
    done: impl FnMut() -> bool,
) {
    let (stop, rx) = watch::channel(false);
    let settings = Settings {
        batch_size: 10,
        max_unacked: 100,
        block: Duration::from_millis(100),
        concurrency: 2,
        retry_min: Duration::from_millis(5),
        retry_max: Duration::from_millis(40),
    };
    let task = tokio::spawn(run(c, store, settings, metrics, rx));
    until(what, done).await;
    stop.send(true).unwrap();
    task.await.unwrap();
}

// verifies: REQ-QUEUE-W0XV.S1 (inserted but not acknowledged: delivered again and counted once)
// verifies: REQ-INGEST-C5GW.S2 (the token keeps a redelivery from counting twice)
#[tokio::test(flavor = "multi_thread")]
async fn a_redelivery_after_a_crash_counts_once() {
    let Some(e) = rabbit_env().await else { return };
    let Some(c) = ch::env("api").await else {
        return;
    };
    let sink = e.sink_queue("api").await;
    publish(&e, &sink, &[envelope("t1")]).await;
    let store = Arc::new(ClickhouseStore::new(Client::new(
        &kurzhaar_clickhouse::Settings {
            url: c.url.clone(),
            user: None,
            password: None,
            database: c.database.clone(),
            async_insert: false,
        },
    )));
    // A consumer that inserts and stops before it acknowledges.
    let crashed = consumer(&e, &sink, "unused");
    let deadline = Instant::now() + Duration::from_secs(20);
    let d = loop {
        assert!(Instant::now() < deadline, "no delivery");
        let d = crashed.read(1, Duration::from_millis(200)).await.unwrap();
        if !d.is_empty() {
            break d;
        }
    };
    store.insert(&parse(&d[0].payload).unwrap()).await.unwrap();
    drop(crashed);

    let metrics = Arc::new(Metrics::new("api"));
    let next = consumer(&e, &sink, "unused");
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
    let s = next.stats(0).await.unwrap();
    assert_eq!((s.lag, s.pending), (0, 0));
}

// verifies: REQ-QUEUE-W0XV.S2 (unreadable, or bad data five times: in the dead-letter queue and gone)
// verifies: REQ-INGEST-XS9C.S1 (a message that is not JSON is set aside with its bytes)
#[tokio::test(flavor = "multi_thread")]
async fn bad_messages_end_in_the_dead_letter_queue() {
    let Some(e) = rabbit_env().await else { return };
    let sink = e.sink_queue("raw").await;
    let dead = e.queue("dead", false, FieldTable::default()).await;
    let not_json = b"\xff not json".to_vec();
    publish(&e, &sink, &[not_json.clone(), envelope("rejected")]).await;
    let store = Arc::new(FakeStore::new(Mode::Bad));
    let metrics = Arc::new(Metrics::new("raw"));
    let c = consumer(&e, &sink, &dead);
    run_until(
        c.clone(),
        store.clone(),
        metrics.clone(),
        "both set aside",
        || metrics.dead_lettered.load(Relaxed) == 2,
    )
    .await;
    assert_eq!(*store.attempts.lock().unwrap(), 5);
    let found = e.drain(&dead).await;
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].payload, not_json);
    let s = c.stats(0).await.unwrap();
    assert_eq!((s.lag, s.pending), (0, 0));
}
