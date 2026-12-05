// The RabbitMQ write side against a real broker (see rabbit_support).
mod rabbit_support;

use kurzhaar_queue::rabbitmq::RabbitQueue;
use kurzhaar_queue::Queue;
use lapin::types::{AMQPValue, FieldTable};
use rabbit_support::{rabbit_env, RabbitEnv};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn queue(e: &RabbitEnv, required: &[String]) -> RabbitQueue {
    RabbitQueue::new(&e.url, &e.exchange, required).unwrap()
}

// verifies: REQ-QUEUE-A66Y.S1 (confirmed, persistent, in every bound sink queue with key and time)
// verifies: REQ-QUEUE-FT7W.S2 (every required queue exists: ready)
#[tokio::test]
async fn a_message_reaches_every_sink_queue() {
    let Some(e) = rabbit_env().await else { return };
    let raw = e.queue("raw", true, FieldTable::default()).await;
    let api = e.queue("api", true, FieldTable::default()).await;
    let q = queue(&e, &[raw.clone(), api.clone()]);
    q.ping().await.unwrap();
    let payload = vec![0u8, 1, 2, 255, b'{', b'\n'];
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    q.publish("session-1", payload.clone()).await.unwrap();
    q.publish("session-1", b"second".to_vec()).await.unwrap();
    for name in [raw, api] {
        let found = e.drain(&name).await;
        assert_eq!(found.len(), 2, "{name}");
        assert_eq!(found[0].payload, payload);
        assert_eq!(found[1].payload, b"second");
        assert_eq!(found[0].key, "session-1");
        assert_eq!(found[0].delivery_mode, 2);
        assert!(found[0].timestamp_ms >= before);
    }
}

// verifies: REQ-QUEUE-FT7W.S1 (a missing queue: not ready, refused, and not created)
#[tokio::test]
async fn a_missing_sink_queue_refuses_batches() {
    let Some(e) = rabbit_env().await else { return };
    let raw = e.queue("raw", true, FieldTable::default()).await;
    let missing = e.name("api");
    let q = queue(&e, &[raw.clone(), missing.clone()]);
    let error = q.ping().await.unwrap_err();
    assert!(error.0.contains(&missing), "{error}");
    assert!(q.publish("k", b"x".to_vec()).await.is_err());
    assert!(e.drain(&raw).await.is_empty(), "nothing is published");
    // The refusal did not create it.
    assert!(queue(&e, std::slice::from_ref(&missing))
        .ping()
        .await
        .is_err());
    // Once the operator declares it, the same collector recovers.
    e.queue("api", true, FieldTable::default()).await;
    q.ping().await.unwrap();
    q.publish("k", b"x".to_vec()).await.unwrap();
}

// verifies: REQ-QUEUE-A66Y.S3 (no queue takes the message: the publish fails)
#[tokio::test]
async fn an_unroutable_message_fails_the_publish() {
    let Some(e) = rabbit_env().await else { return };
    let unbound = e.queue("raw", false, FieldTable::default()).await;
    let q = queue(&e, &[unbound]);
    let error = q.publish("k", b"x".to_vec()).await.unwrap_err();
    assert!(error.0.contains("no queue took"), "{error}");
}

// verifies: REQ-QUEUE-A66Y.S3 (a queue at its limit rejects: the publish fails)
#[tokio::test]
async fn a_full_queue_fails_the_publish() {
    let Some(e) = rabbit_env().await else { return };
    let mut limit = FieldTable::default();
    limit.insert("x-max-length".into(), AMQPValue::LongInt(1));
    limit.insert(
        "x-overflow".into(),
        AMQPValue::LongString("reject-publish".into()),
    );
    let full = e.queue("raw", true, limit).await;
    let q = queue(&e, std::slice::from_ref(&full));
    // A quorum queue may take a message or two past its limit before it rejects.
    let mut refused = None;
    for _ in 0..10 {
        if let Err(error) = q.publish("k", b"x".to_vec()).await {
            refused = Some(error);
            break;
        }
    }
    let error = refused.expect("the broker never rejected");
    assert!(error.0.contains("rejected"), "{error}");
    assert!(e.drain(&full).await.len() < 10);
}

// A publish to an exchange that does not exist fails and the next one works again.
#[tokio::test]
async fn a_missing_exchange_fails_and_the_connection_recovers() {
    let Some(e) = rabbit_env().await else { return };
    let raw = e.queue("raw", true, FieldTable::default()).await;
    let q = RabbitQueue::new(&e.url, &e.name("nowhere"), std::slice::from_ref(&raw)).unwrap();
    assert!(q.publish("k", b"x".to_vec()).await.is_err());
    assert!(q.publish("k", b"x".to_vec()).await.is_err());
    q.ping().await.unwrap();
}

fn required() -> Vec<String> {
    vec!["kz.raw".into()]
}

// verifies: REQ-QUEUE-A66Y.S2 (no broker, or one that never answers: the write fails in time)
#[tokio::test]
async fn unreachable_or_silent_broker_fails_in_time() {
    // A server that accepts connections and never answers.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            held.push(socket);
        }
    });
    for port in [1, silent] {
        let q = RabbitQueue::new(
            &format!("amqp://u:p@127.0.0.1:{port}/%2f"),
            "kurzhaar.events",
            &required(),
        )
        .unwrap();
        let start = Instant::now();
        assert!(q.publish("k", b"x".to_vec()).await.is_err());
        assert!(start.elapsed() < Duration::from_secs(4), "port {port}");
        assert!(q.ping().await.is_err());
    }
}

// verifies: REQ-QUEUE-H0KY.S1 (no error repeats the password)
#[tokio::test]
async fn errors_do_not_show_the_password() {
    for url in [
        "redis://u:hunter2@a:5672",
        "amqp://u:hunter2@a:notaport",
        "hunter2",
    ] {
        let error = RabbitQueue::new(url, "e", &required()).err().unwrap();
        assert!(!error.to_string().contains("hunter2"), "{error}");
    }
    let q = RabbitQueue::new("amqp://u:hunter2@127.0.0.1:1/%2f", "e", &required()).unwrap();
    let error = q.publish("k", b"x".to_vec()).await.unwrap_err();
    assert!(!error.to_string().contains("hunter2"), "{error}");
    // A wrong password against the real broker.
    if let Some(e) = rabbit_env().await {
        let host = e.url.rsplit('@').next().unwrap();
        let q = RabbitQueue::new(&format!("amqp://kz:hunter2@{host}"), "e", &required()).unwrap();
        let error = q.ping().await.unwrap_err();
        assert!(!error.to_string().contains("hunter2"), "{error}");
    }
}

// verifies: REQ-QUEUE-H0KY.S3 (amqps is accepted and uses TLS: a plain server cannot answer it)
#[tokio::test]
async fn amqps_speaks_tls() {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let first = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut byte = [0u8; 1];
        socket.read_exact(&mut byte).await.unwrap();
        byte[0]
    });
    let q = RabbitQueue::new(
        &format!("amqps://u:p@127.0.0.1:{port}/%2f"),
        "e",
        &required(),
    )
    .unwrap();
    assert!(q.publish("k", b"x".to_vec()).await.is_err());
    // 22 is the TLS handshake record type; plain AMQP would start with `A`.
    assert_eq!(first.await.unwrap(), 22);
}
