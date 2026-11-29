mod support;

use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{run, Settings};
use kurzhaar_consumer::store::DiscardStore;
use kurzhaar_queue::redis::RedisQueue;
use kurzhaar_queue::redis_consumer::{ConsumerConfig, RedisConsumer};
use kurzhaar_queue::{Consumer, Queue};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;
use support::redis_env::env;
use support::{envelope_json, until};
use tokio::sync::watch;

// verifies: REQ-INGEST-XS9C.S1 (a message that is not JSON reaches the dead-letter stream with its original bytes, acknowledged)
// verifies: REQ-INGEST-J5R5.S2 (a message is acknowledged after its insert and not before)
#[tokio::test]
async fn real_stream_end_to_end() {
    let Some(e) = env().await else { return };
    let queue = RedisQueue::new(&e.url, &e.prefix, 1).unwrap();
    let bad: &[u8] = b"\xff not json \x00";
    queue.publish("k", bad.to_vec()).await.unwrap();
    queue
        .publish("k", envelope_json("t1", 2).into_bytes())
        .await
        .unwrap();

    let dead = format!("{}:dead:kz-raw", e.prefix);
    let consumer: Arc<dyn Consumer> = Arc::new(
        RedisConsumer::new(
            &e.url,
            ConsumerConfig {
                prefix: e.prefix.clone(),
                shards: 1,
                group: "kz-raw".into(),
                consumer: "a".into(),
                dead_stream: dead.clone(),
                claim_idle: Duration::from_secs(60),
            },
        )
        .unwrap(),
    );
    let metrics = Arc::new(Metrics::new("raw"));
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(run(
        consumer.clone(),
        Arc::new(DiscardStore),
        Settings {
            batch_size: 10,
            max_unacked: 10,
            block: Duration::from_millis(50),
            concurrency: 2,
            retry_min: Duration::from_millis(5),
            retry_max: Duration::from_millis(40),
        },
        metrics.clone(),
        rx,
    ));
    until("both handled", || {
        metrics.dead_lettered.load(Relaxed) == 1 && metrics.inserted_messages.load(Relaxed) == 1
    })
    .await;
    stop.send(true).unwrap();
    task.await.unwrap();

    let entries = e.entries(&dead).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, bad);
    let stats = consumer.stats(0).await.unwrap();
    assert_eq!(stats.pending, 0);
    assert_eq!(stats.lag, 0);
}
