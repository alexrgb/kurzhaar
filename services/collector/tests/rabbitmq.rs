// Needs a RabbitMQ (see the queue crate's rabbit_support). Skipped when unset, except in CI.
#[path = "../../../crates/queue/tests/rabbit_support/mod.rs"]
mod rabbit_support;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use kurzhaar_collector::config::{Config, Site};
use kurzhaar_collector::{public_router, system_clock, AppState};
use kurzhaar_core::detect::{Detection, Detector, DeviceClass, Signals};
use kurzhaar_queue::rabbitmq::RabbitQueue;
use lapin::types::FieldTable;
use rabbit_support::rabbit_env;
use std::net::SocketAddr;
use std::sync::Arc;
use tower::ServiceExt;

struct Nothing;
impl Detector for Nothing {
    fn detect(&self, _: &Signals) -> Detection {
        Detection {
            browser: "Test".into(),
            browser_major: None,
            os: "Test".into(),
            os_major: None,
            device: DeviceClass::Other,
            bot: false,
        }
    }
}

// verifies: REQ-QUEUE-A66Y.S1 (202 after the confirm; the sink queue holds the envelope under the session hash)
#[tokio::test]
async fn an_accepted_batch_is_in_the_sink_queue() {
    let Some(e) = rabbit_env().await else { return };
    let raw = e.queue("raw", true, FieldTable::default()).await;
    let queue =
        Arc::new(RabbitQueue::new(&e.url, &e.exchange, std::slice::from_ref(&raw)).unwrap());
    let config = Config {
        sites: vec![Site {
            key: "abc".into(),
            id: "site-1".into(),
        }],
        ..Config::default()
    };
    let state = AppState::new(config, queue, Arc::new(Nothing), system_clock()).unwrap();
    let mut req = Request::builder()
        .method(Method::POST)
        .uri("/v1/collect")
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from("v::1|k::abc\nts::1000|u::/"))
        .unwrap();
    let addr: SocketAddr = "192.0.2.7:4000".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    let status = public_router(Arc::new(state))
        .oneshot(req)
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::ACCEPTED);
    let found = e.drain(&raw).await;
    assert_eq!(found.len(), 1);
    let payload: serde_json::Value = serde_json::from_slice(&found[0].payload).unwrap();
    assert_eq!(payload["session"], found[0].key.as_str());
    assert_eq!(found[0].key.len(), 32);
}
