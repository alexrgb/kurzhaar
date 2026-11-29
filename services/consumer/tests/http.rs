mod support;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use kurzhaar_consumer::http::router;
use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::watch_health;
use kurzhaar_queue::{Consumer, Stats};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;
use support::{until, FakeQueue, FakeStore, Mode};
use tokio::sync::watch;
use tower::ServiceExt;

async fn get(m: &Arc<Metrics>, path: &str) -> (StatusCode, String) {
    let res = router(m.clone())
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

// verifies: REQ-INGEST-45RE.S1 (the metrics show lag, pending, inserted events and dead letters of the sink)
// verifies: REQ-INGEST-45RE.S5 (the metrics show the age of the oldest pending message)
#[tokio::test]
async fn metrics_show_the_sink() {
    let queue = Arc::new(FakeQueue::default());
    queue.state.lock().unwrap().stats = Stats {
        pending: 7,
        lag: 40,
        oldest_pending_age_ms: 90_000,
    };
    let store = Arc::new(FakeStore::new(Mode::Ok));
    let m = Arc::new(Metrics::new("raw"));
    m.inserted_events.store(12, Relaxed);
    m.dead_lettered.store(2, Relaxed);
    let (stop, rx) = watch::channel(false);
    let consumer: Arc<dyn Consumer> = queue;
    let task = tokio::spawn(watch_health(
        consumer,
        store,
        m.clone(),
        Duration::from_millis(10),
        rx,
    ));
    until("stats read", || m.pending.load(Relaxed) == 7).await;
    let (status, body) = get(&m, "/metrics").await;
    assert_eq!(status, StatusCode::OK);
    for line in [
        r#"kurzhaar_consumer_lag{sink="raw"} 40"#,
        r#"kurzhaar_consumer_pending{sink="raw"} 7"#,
        r#"kurzhaar_consumer_inserted_events_total{sink="raw"} 12"#,
        r#"kurzhaar_consumer_dead_lettered_total{sink="raw"} 2"#,
        r#"kurzhaar_consumer_oldest_pending_age_ms{sink="raw"} 90000"#,
    ] {
        assert!(body.contains(line), "missing {line} in {body}");
    }
    stop.send(true).unwrap();
    task.await.unwrap();
}

// verifies: REQ-INGEST-45RE.S2 (the queue cannot be reached: /readyz is red)
// verifies: REQ-INGEST-45RE.S3 (ClickHouse cannot be reached: /readyz is red and /healthz stays green)
#[tokio::test]
async fn readiness_follows_the_queue_and_the_store() {
    let queue = Arc::new(FakeQueue::default());
    let store = Arc::new(FakeStore::new(Mode::Ok));
    let m = Arc::new(Metrics::new("raw"));
    let (stop, rx) = watch::channel(false);
    let q: Arc<dyn Consumer> = queue.clone();
    let task = tokio::spawn(watch_health(
        q,
        store.clone(),
        m.clone(),
        Duration::from_millis(10),
        rx,
    ));
    until("ready", || m.ready()).await;
    assert_eq!(get(&m, "/readyz").await.0, StatusCode::OK);

    queue.set_down(true);
    until("queue seen down", || !m.queue_ok.load(Relaxed)).await;
    assert_eq!(get(&m, "/readyz").await.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(get(&m, "/healthz").await.0, StatusCode::OK);
    queue.set_down(false);
    until("ready again", || m.ready()).await;

    *store.reachable.lock().unwrap() = false;
    until("store seen down", || !m.store_ok.load(Relaxed)).await;
    assert_eq!(get(&m, "/readyz").await.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(get(&m, "/healthz").await.0, StatusCode::OK);
    stop.send(true).unwrap();
    task.await.unwrap();
}

// verifies: REQ-INGEST-45RE.S4 (the listener serves only the three operational paths, nothing public)
#[tokio::test]
async fn only_operational_paths_are_served() {
    let m = Arc::new(Metrics::new("raw"));
    for path in ["/", "/v1/collect", "/admin"] {
        assert_eq!(get(&m, path).await.0, StatusCode::NOT_FOUND, "{path}");
    }
}
