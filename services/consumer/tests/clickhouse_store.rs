#[path = "../../../crates/clickhouse/tests/support.rs"]
mod ch;
mod support;

use kurzhaar_clickhouse::Client;
use kurzhaar_consumer::clickhouse_store::{rows, ClickhouseStore};
use kurzhaar_consumer::envelope::parse;
use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{run, Settings};
use kurzhaar_queue::redis::RedisQueue;
use kurzhaar_queue::redis_consumer::{ConsumerConfig, RedisConsumer};
use kurzhaar_queue::{Consumer, Queue};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;
use support::redis_env::env as redis_env;
use support::until;
use tokio::sync::watch;

fn envelope(token: &str, now: i64, events: &str) -> String {
    format!(
        r#"{{"v":1,"token":"{token}","site":"acme","received_at":{now},"session":"abc","country":"DE",
        "identity":"uid1","screen":"1920x1080","lang":"de","browser":"Firefox","browser_major":130,
        "os":"Linux","os_major":6,"device":"desktop","bot":false,"events":[{events}]}}"#
    )
}

// verifies: REQ-COLLECT-H4Q0.S1 (campaign parameters of the page URL go to their own fields)
// verifies: REQ-COLLECT-H4Q0.S2 (the stored path has no query string, so every campaign link counts for one page)
#[test]
fn campaign_parameters_leave_the_path() {
    let json = envelope(
        "t",
        5,
        r#"{"ts":4,"type":0,"url":"/pricing?utm_source=news&utm_medium=mail&gclid=abc&other=1&utm_source=again#top",
            "referrer":"https://example.org/x","props":{}}"#,
    );
    let env = parse(json.as_bytes()).unwrap();
    let r = &rows(&env)[0];
    assert_eq!(r.path, "/pricing");
    assert_eq!(r.utm_source, "news", "the first occurrence wins");
    assert_eq!((r.utm_medium.as_str(), r.gclid.as_str()), ("mail", "abc"));
    assert_eq!(r.fbclid, "");
    assert_eq!(r.referrer, "https://example.org/x");
}

// verifies: REQ-PRIVACY-4P6B.S1 (the stored value is the collector's hash)
// verifies: REQ-PRIVACY-4P6B.S6 (a value that is not a hash is not stored)
#[test]
fn only_a_hash_is_stored_as_uid_hash() {
    let event = r#"{"ts":4,"type":0,"url":"/","props":{}}"#;
    let with = |value: &str| {
        let json = envelope("t", 5, event)
            .replace(r#""identity":"uid1""#, &format!(r#""uid_hash":{value}"#));
        rows(&parse(json.as_bytes()).unwrap())[0].uid_hash.clone()
    };
    let hash = "94635342bea812c9b1559bdf76762e41";
    assert_eq!(with(&format!("\"{hash}\"")), hash);
    for bad in [
        "\"jane@example.com\"",
        "\"94635342BEA812C9B1559BDF76762E41\"",
        "\"94635342bea812c9b1559bdf76762e4\"",
        "\"94635342bea812c9b1559bdf76762e411\"",
        "\"\"",
        "null",
    ] {
        assert_eq!(with(bad), "", "{bad}");
    }
}

// verifies: REQ-PRIVACY-4P6B.S6 (a message with the old `identity` field stores no id)
#[test]
fn every_field_of_the_envelope_reaches_the_row() {
    let json = envelope(
        "t",
        5,
        r#"{"ts":4,"type":3,"url":"/a","props":{"k":"v"},"tags":["x"],"engagedMs":4200,"scrollPct":80},
           {"ts":6,"type":4,"url":"/a","props":{},"lcp":1800,"cls":0.25}"#,
    );
    let env = parse(json.as_bytes()).unwrap();
    let rows = rows(&env);
    assert_eq!(rows.len(), 2);
    let a = &rows[0];
    assert_eq!((a.site_id.as_str(), a.ts, a.kind), ("acme", 4, 3));
    assert_eq!(
        (
            a.country.as_str(),
            a.session_hash.as_str(),
            a.uid_hash.as_str()
        ),
        ("DE", "abc", "")
    );
    assert_eq!((a.screen.as_str(), a.lang.as_str()), ("1920x1080", "de"));
    assert_eq!(
        (
            a.browser.as_str(),
            a.browser_major,
            a.os.as_str(),
            a.os_major
        ),
        ("Firefox", 130, "Linux", 6)
    );
    assert_eq!(
        (a.device.as_str(), a.bot, a.visit_id),
        ("desktop", false, 0)
    );
    assert_eq!(a.props, [("k".to_string(), "v".to_string())]);
    assert_eq!(a.tags, ["x"]);
    assert_eq!(
        (a.engaged_ms, a.scroll_pct, a.lcp_ms),
        (Some(4200), Some(80), None)
    );
    let b = &rows[1];
    assert_eq!(
        (b.lcp_ms, b.cls, b.engaged_ms),
        (Some(1800), Some(0.25), None)
    );
}

#[test]
fn long_campaign_values_are_cut() {
    let long = "x".repeat(1000);
    let json = envelope(
        "t",
        5,
        &format!(r#"{{"ts":4,"type":0,"url":"/?utm_term={long}","props":{{}}}}"#),
    );
    let r = &rows(&parse(json.as_bytes()).unwrap())[0];
    assert_eq!(r.utm_term.chars().count(), 256);
}

// verifies: REQ-INGEST-C5GW.S1 (all events of one envelope go in one insert, here one part)
// verifies: REQ-INGEST-C5GW.S2 (the same envelope delivered twice among others leaves its events once)
// verifies: REQ-INGEST-J5R5.S2 (acknowledged only after the insert: the pending count is 0 once stored)
#[tokio::test]
async fn envelopes_flow_from_redis_to_clickhouse_once() {
    let Some(r) = redis_env().await else { return };
    let Some(c) = ch::env("raw").await else {
        return;
    };
    let now = ch::now_ms();
    let queue = RedisQueue::new(&r.url, &r.prefix, 1).unwrap();
    let three = format!(
        r#"{{"ts":{now},"type":0,"url":"/a?utm_source=n","props":{{}}}},{{"ts":{},"type":1,"name":"signup","props":{{"plan":"pro"}}}},{{"ts":{},"type":3,"url":"/a","props":{{}},"engagedMs":900}}"#,
        now + 1,
        now + 2
    );
    let first = envelope("tok-1", now, &three);
    let other = envelope(
        "tok-2",
        now,
        &format!(r#"{{"ts":{now},"type":0,"url":"/b","props":{{}}}}"#),
    );
    for payload in [&first, &other, &first] {
        queue
            .publish("abc", payload.clone().into_bytes())
            .await
            .unwrap();
    }

    let consumer: Arc<dyn Consumer> = Arc::new(
        RedisConsumer::new(
            &r.url,
            ConsumerConfig {
                prefix: r.prefix.clone(),
                shards: 1,
                group: "kz-raw".into(),
                consumer: "a".into(),
                dead_stream: format!("{}:dead:kz-raw", r.prefix),
                lease_ttl: Duration::from_secs(15),
            },
        )
        .unwrap(),
    );
    let metrics = Arc::new(Metrics::new("raw"));
    let (stop, rx) = watch::channel(false);
    let store = Arc::new(ClickhouseStore::new(Client::new(
        &kurzhaar_clickhouse::Settings {
            url: c.url.clone(),
            user: None,
            password: None,
            database: c.database.clone(),
            async_insert: true,
        },
    )));
    let task = tokio::spawn(run(
        consumer.clone(),
        store,
        Settings {
            batch_size: 1,
            max_unacked: 10,
            block: Duration::from_millis(50),
            concurrency: 1,
            retry_min: Duration::from_millis(50),
            retry_max: Duration::from_millis(500),
        },
        metrics.clone(),
        rx,
    ));
    until("all three acknowledged", || {
        metrics.inserted_messages.load(Relaxed) == 3
    })
    .await;
    stop.send(true).unwrap();
    task.await.unwrap();

    assert_eq!(
        c.count("SELECT count() FROM {db}.events").await,
        4,
        "3 + 1 events, the repeat adds none"
    );
    assert_eq!(
        c.count("SELECT count() FROM {db}.events WHERE utm_source = 'n' AND path = '/a'")
            .await,
        1
    );
    assert_eq!(
        c.count("SELECT count() FROM {db}.events WHERE name = 'signup' AND props['plan'] = 'pro'")
            .await,
        1
    );
    assert_eq!(
        c.count("SELECT toUInt64(ifNull(sum(engaged_ms), 0)) FROM {db}.events")
            .await,
        900
    );
    assert_eq!(consumer.stats(0).await.unwrap().pending, 0);
}

// verifies: REQ-INGEST-2FH3.S1 (ClickHouse down: nothing is acknowledged or lost)
// verifies: REQ-INGEST-45RE.S3 (ClickHouse down: the store reports itself unreachable)
#[tokio::test]
async fn clickhouse_down_loses_nothing() {
    let Some(r) = redis_env().await else { return };
    let queue = RedisQueue::new(&r.url, &r.prefix, 1).unwrap();
    queue
        .publish(
            "abc",
            envelope("tok-1", 5, r#"{"ts":4,"type":0,"url":"/a","props":{}}"#).into_bytes(),
        )
        .await
        .unwrap();
    let consumer: Arc<dyn Consumer> = Arc::new(
        RedisConsumer::new(
            &r.url,
            ConsumerConfig {
                prefix: r.prefix.clone(),
                shards: 1,
                group: "kz-raw".into(),
                consumer: "a".into(),
                dead_stream: format!("{}:dead:kz-raw", r.prefix),
                lease_ttl: Duration::from_secs(15),
            },
        )
        .unwrap(),
    );
    let down = Arc::new(ClickhouseStore::new(Client::new(
        &kurzhaar_clickhouse::Settings {
            url: "http://127.0.0.1:1".into(),
            user: None,
            password: None,
            database: "x".into(),
            async_insert: true,
        },
    )));
    let metrics = Arc::new(Metrics::new("raw"));
    let (stop, rx) = watch::channel(false);
    let task = tokio::spawn(run(
        consumer.clone(),
        down.clone(),
        Settings {
            batch_size: 1,
            max_unacked: 10,
            block: Duration::from_millis(50),
            concurrency: 1,
            retry_min: Duration::from_millis(20),
            retry_max: Duration::from_millis(100),
        },
        metrics.clone(),
        rx,
    ));
    // Without ClickHouse the visit state cannot be rebuilt, so the consumer does not even read:
    // the message is neither lost nor acknowledged, and the consumer is not ready.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!metrics.store_ok.load(Relaxed));
    assert_eq!(metrics.inserted_messages.load(Relaxed), 0);
    assert!(!kurzhaar_consumer::store::Store::ping(&*down).await);
    let stats = consumer.stats(0).await.unwrap();
    assert_eq!((stats.pending, stats.lag), (0, 1));
    stop.send(true).unwrap();
    task.await.unwrap();
    assert_eq!(
        consumer.stats(0).await.unwrap().lag,
        1,
        "still waiting after the stop"
    );
}
