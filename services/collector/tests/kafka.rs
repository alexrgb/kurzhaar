// Needs a Kafka broker: set KURZHAAR_TEST_KAFKA_URL (kafka://host:port). Skipped when unset,
// except in CI.
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use kurzhaar_collector::config::{Config, Site};
use kurzhaar_collector::{public_router, system_clock, AppState};
use kurzhaar_core::detect::{Detection, Detector, DeviceClass, Signals};
use kurzhaar_queue::kafka::KafkaQueue;
use kurzhaar_queue::Queue;
use rdkafka::admin::{AdminClient, AdminOptions, NewTopic, TopicReplication};
use rdkafka::client::DefaultClientContext;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{BaseConsumer, Consumer};
use rdkafka::message::Message;
use rdkafka::{Offset, TopicPartitionList};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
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

// verifies: REQ-QUEUE-JKGV.S1 (202 after the record is acknowledged; its key is the session hash)
#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_batch_is_in_the_topic() {
    let url = match std::env::var("KURZHAAR_TEST_KAFKA_URL") {
        Ok(url) => url,
        Err(_) if std::env::var_os("CI").is_some() => panic!("KURZHAAR_TEST_KAFKA_URL is not set"),
        Err(_) => return,
    };
    let brokers = url.trim_start_matches("kafka://").to_string();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let topic = format!("kz-test-collector-{nanos}");
    let admin: AdminClient<DefaultClientContext> = ClientConfig::new()
        .set("bootstrap.servers", &brokers)
        .create()
        .unwrap();
    let new = NewTopic::new(&topic, 1, TopicReplication::Fixed(1));
    admin
        .create_topics([&new], &AdminOptions::new())
        .await
        .unwrap();

    let queue = Arc::new(KafkaQueue::new(&url, &topic, "SCRAM-SHA-512").unwrap());
    let deadline = Instant::now() + Duration::from_secs(20);
    while queue.ping().await.is_err() {
        assert!(Instant::now() < deadline, "kafka did not become ready");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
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

    let consumer: BaseConsumer = ClientConfig::new()
        .set("bootstrap.servers", &brokers)
        .set("group.id", "kz-test-reader")
        .create()
        .unwrap();
    let mut assignment = TopicPartitionList::new();
    assignment
        .add_partition_offset(&topic, 0, Offset::Beginning)
        .unwrap();
    consumer.assign(&assignment).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let message = loop {
        assert!(Instant::now() < deadline, "no record arrived");
        if let Some(m) = consumer.poll(Duration::from_millis(200)) {
            break m.unwrap().detach();
        }
    };
    let key = std::str::from_utf8(message.key().unwrap()).unwrap();
    let payload: serde_json::Value = serde_json::from_slice(message.payload().unwrap()).unwrap();
    assert_eq!(payload["session"], key);
    assert_eq!(key.len(), 32);
}
