mod support;

use clickhouse::Row;
use kurzhaar_clickhouse::{Client, InsertError, Settings};
use serde::Deserialize;
use support::{env, now_ms, row};

// verifies: REQ-INGEST-C5GW.S1 (one insert carries all events of an envelope)
// verifies: REQ-INGEST-C5GW.S3 (the insert returns only after the data is stored)
#[tokio::test]
async fn one_insert_stores_all_rows_before_it_returns() {
    let Some(e) = env("raw").await else { return };
    let rows: Vec<_> = (0..5)
        .map(|i| row("s1", "abc", 1_772_323_200_000 + i))
        .collect();
    e.client().insert_events(&rows, "env-1").await.unwrap();
    // No waiting here: async inserts are acknowledged only once stored.
    assert_eq!(e.count("SELECT count() FROM {db}.events").await, 5);
    let parts = e.count("SELECT uniqExact(_part) FROM {db}.events").await;
    assert_eq!(parts, 1, "one insert makes one part");
}

#[derive(Debug, Row, Deserialize)]
struct Stored {
    visit_id: u64,
    browser: String,
    browser_major: u16,
    device: String,
    bot: bool,
    tags: Vec<String>,
    utm_source: String,
    gclid: String,
    props: Vec<(String, String)>,
    engaged_ms: Option<u32>,
    lcp_ms: Option<u32>,
    inp_ms: Option<u32>,
    cls: Option<f32>,
}

// verifies: REQ-COLLECT-H4Q0.S1 (campaign fields and dimensions land in their own columns)
#[tokio::test]
async fn every_column_round_trips() {
    let Some(e) = env("raw").await else { return };
    let mut r = row("s1", "abc", 1_772_323_200_000);
    r.visit_id = u64::MAX - 1;
    r.browser = "Firefox".into();
    r.browser_major = 130;
    r.device = "desktop".into();
    r.bot = true;
    r.tags = vec!["a".into(), "b".into()];
    r.utm_source = "news".into();
    r.gclid = "abc".into();
    r.props = vec![("k".into(), "v".into())];
    r.engaged_ms = Some(4200);
    r.lcp_ms = Some(1800);
    r.cls = Some(0.25);
    e.client().insert_events(&[r], "env-1").await.unwrap();
    let got = e
        .admin
        .query(&format!(
            "SELECT visit_id, browser, browser_major, device, bot, tags, utm_source, gclid, \
             props, engaged_ms, lcp_ms, inp_ms, cls FROM {}.events",
            e.database
        ))
        .fetch_one::<Stored>()
        .await
        .unwrap();
    assert_eq!(got.visit_id, u64::MAX - 1);
    assert_eq!((got.browser.as_str(), got.browser_major), ("Firefox", 130));
    assert_eq!(got.device, "desktop");
    assert!(got.bot);
    assert_eq!(got.tags, ["a", "b"]);
    assert_eq!(
        (got.utm_source.as_str(), got.gclid.as_str()),
        ("news", "abc")
    );
    assert_eq!(got.props, [("k".to_string(), "v".to_string())]);
    assert_eq!(
        (got.engaged_ms, got.lcp_ms, got.inp_ms),
        (Some(4200), Some(1800), None)
    );
    assert_eq!(got.cls, Some(0.25));
    assert_eq!(
        e.count("SELECT toUInt64(toUnixTimestamp64Milli(ts)) FROM {db}.events")
            .await,
        1_772_323_200_000
    );
}

// verifies: REQ-INGEST-C5GW.S2 (the same envelope inserted twice, even among others, adds no rows, also in the rollups)
#[tokio::test]
async fn a_redelivered_envelope_adds_nothing() {
    let Some(e) = env("api").await else { return };
    let c = e.client();
    let t = now_ms();
    let a = vec![row("s1", "abc", t), row("s1", "abc", t + 1)];
    let b = vec![row("s1", "def", t + 2)];
    c.insert_events(&a, "token-a").await.unwrap();
    c.insert_events(&b, "token-b").await.unwrap();
    c.insert_events(&a, "token-a").await.unwrap();
    assert_eq!(e.count("SELECT count() FROM {db}.events").await, 3);
    assert_eq!(
        e.count("SELECT sum(views) FROM {db}.traffic_hourly").await,
        3,
        "the rollup counts the redelivery once as well"
    );
    c.insert_events(&b, "token-c").await.unwrap();
    assert_eq!(
        e.count("SELECT count() FROM {db}.events").await,
        4,
        "a new token counts"
    );
}

// verifies: REQ-INGEST-XS9C.S4 (failures are classified: unreachable is retried, bad data is not)
#[tokio::test]
async fn an_unreachable_server_is_unavailable() {
    let c = Client::new(&Settings {
        url: "http://127.0.0.1:1".into(),
        user: None,
        password: None,
        database: "x".into(),
        async_insert: false,
    });
    assert!(!c.ping().await);
    let err = c.insert_events(&[row("s", "a", 0)], "t").await.unwrap_err();
    assert!(matches!(err, InsertError::Unavailable(_)), "{err:?}");
}

#[tokio::test]
async fn a_missing_table_is_unavailable_not_bad_data() {
    let Some(e) = env("raw").await else { return };
    e.admin
        .query(&format!("DROP TABLE {}.events", e.database))
        .execute()
        .await
        .unwrap();
    let err = e
        .client()
        .insert_events(&[row("s", "a", 0)], "t")
        .await
        .unwrap_err();
    assert!(matches!(err, InsertError::Unavailable(_)), "{err:?}");
}

#[tokio::test]
async fn ping_answers_on_a_live_server() {
    let Some(e) = env("raw").await else { return };
    assert!(e.client().ping().await);
}
