#[path = "../../../crates/clickhouse/tests/support.rs"]
mod ch;
mod support;

use kurzhaar_clickhouse::Client;
use kurzhaar_consumer::clickhouse_store::ClickhouseStore;
use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{run, Settings};
use kurzhaar_consumer::store::Store;
use kurzhaar_queue::redis::RedisQueue;
use kurzhaar_queue::redis_consumer::{ConsumerConfig, RedisConsumer};
use kurzhaar_queue::{Consumer, Queue};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;
use support::redis_env::env as redis_env;
use support::until;
use tokio::sync::watch;

const MIN: i64 = 60_000;

fn store(c: &ch::Env) -> ClickhouseStore {
    ClickhouseStore::new(Client::new(&kurzhaar_clickhouse::Settings {
        url: c.url.clone(),
        user: None,
        password: None,
        database: c.database.clone(),
        async_insert: true,
    }))
}

// verifies: REQ-INGEST-DX9Z.S6 (the rebuild window ends at the newest stored event, not at now)
#[tokio::test]
async fn the_window_ends_at_the_newest_stored_event() {
    let Some(c) = ch::env("raw").await else {
        return;
    };
    // The cluster's newest event is five hours old: the consumer was down since then.
    let newest = ch::now_ms() - 5 * 3_600_000;
    let at = |back_min: i64, session: &str, visit: u64| {
        let mut r = ch::row("s1", session, newest - back_min * MIN);
        r.visit_id = visit;
        r
    };
    let client = c.client();
    client
        .insert_events(
            &[
                at(10, "active", 111),
                at(45, "quiet", 222),
                at(0, "newest", 333),
                at(5, "unassigned", 0),
            ],
            "seed",
        )
        .await
        .unwrap();
    let mut seeds = store(&c).recent_visits().await.unwrap();
    seeds.sort_by(|a, b| a.session.cmp(&b.session));
    let seen: Vec<(&str, u64)> = seeds
        .iter()
        .map(|s| (s.session.as_str(), s.visit_id))
        .collect();
    assert_eq!(seen, [("active", 111), ("newest", 333)]);
    assert_eq!(seeds[0].last_ts, (newest - 10 * MIN) as u64);
}

#[tokio::test]
async fn an_empty_cluster_has_no_state() {
    let Some(c) = ch::env("raw").await else {
        return;
    };
    assert!(store(&c).recent_visits().await.unwrap().is_empty());
}

fn envelope(token: &str, session: &str, ts: i64) -> String {
    format!(
        r#"{{"v":1,"token":"{token}","site":"s1","received_at":{ts},"session":"{session}","events":[{{"ts":{ts},"type":0,"url":"/","props":{{}}}}]}}"#
    )
}

// verifies: REQ-INGEST-DX9Z.S2 (after a restart in the middle of a visit the next event continues it)
// verifies: REQ-INGEST-DX9Z.S4 (a new instance of the same events gets the same ids)
#[tokio::test]
async fn a_restart_in_the_middle_of_a_visit_continues_it() {
    let Some(r) = redis_env().await else { return };
    let Some(c) = ch::env("raw").await else {
        return;
    };
    let queue = RedisQueue::new(&r.url, &r.prefix, 1).unwrap();
    let now = ch::now_ms();
    let config = || ConsumerConfig {
        prefix: r.prefix.clone(),
        shards: 1,
        group: "kz-raw".into(),
        consumer: "a".into(),
        dead_stream: format!("{}:dead:kz-raw", r.prefix),
        claim_idle: Duration::from_secs(60),
    };
    let settings = || Settings {
        batch_size: 10,
        max_unacked: 10,
        block: Duration::from_millis(50),
        concurrency: 2,
        retry_min: Duration::from_millis(50),
        retry_max: Duration::from_millis(500),
    };
    // One instance lives only as long as it takes to handle what has been published so far.
    let instance = |expected: u64| {
        let consumer: Arc<dyn Consumer> = Arc::new(RedisConsumer::new(&r.url, config()).unwrap());
        let metrics = Arc::new(Metrics::new("raw"));
        let (stop, rx) = watch::channel(false);
        let task = tokio::spawn(run(
            consumer,
            Arc::new(store(&c)),
            settings(),
            metrics.clone(),
            rx,
        ));
        async move {
            until("handled", || {
                metrics.inserted_messages.load(Relaxed) == expected
            })
            .await;
            stop.send(true).unwrap();
            task.await.unwrap();
        }
    };
    queue
        .publish("x", envelope("e1", "x", now - 40 * MIN).into_bytes())
        .await
        .unwrap();
    instance(1).await;
    // The first instance is gone. The second continues the visit 10 minutes later...
    queue
        .publish("x", envelope("e2", "x", now - 30 * MIN).into_bytes())
        .await
        .unwrap();
    instance(1).await;
    // ...and a third, 40 minutes after that, starts a new one.
    queue
        .publish("x", envelope("e3", "x", now + 10 * MIN).into_bytes())
        .await
        .unwrap();
    instance(1).await;

    assert_eq!(c.count("SELECT count() FROM {db}.events").await, 3);
    assert_eq!(
        c.count("SELECT uniqExact(visit_id) FROM {db}.events").await,
        2
    );
    assert_eq!(
        c.count(
            "SELECT uniqExact(visit_id) FROM {db}.events WHERE ts < now() - INTERVAL 20 MINUTE"
        )
        .await,
        1,
        "the first two events share the visit across the restart"
    );
    assert_eq!(
        c.count("SELECT count() FROM {db}.events WHERE visit_id = 0")
            .await,
        0
    );
}
