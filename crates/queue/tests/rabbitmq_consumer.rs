// The RabbitMQ consumer against a real broker (see rabbit_support).
mod rabbit_support;

use kurzhaar_queue::rabbitmq::RabbitQueue;
use kurzhaar_queue::rabbitmq_consumer::{RabbitConsumer, RabbitConsumerConfig};
use kurzhaar_queue::{Consumer, Delivery, Queue};
use lapin::types::FieldTable;
use rabbit_support::{rabbit_env, RabbitEnv};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn consumer(url: &str, queue: &str, dead: &str, max_unacked: usize) -> RabbitConsumer {
    RabbitConsumer::new(
        url,
        RabbitConsumerConfig {
            queue: queue.into(),
            dead_queue: dead.into(),
            max_unacked,
            redeliver_after: Duration::from_secs(30),
        },
    )
    .unwrap()
}

async fn publish(e: &RabbitEnv, required: &str, n: u8) {
    let q = RabbitQueue::new(&e.url, &e.exchange, &[required.to_string()]).unwrap();
    for i in 0..n {
        q.publish("session", vec![i]).await.unwrap();
    }
}

/// A sink queue and its dead-letter queue.
async fn queues(e: &RabbitEnv) -> (String, String) {
    let sink = e.sink_queue("raw").await;
    let dead = e.queue("dead", false, FieldTable::default()).await;
    (sink, dead)
}

async fn read_n(c: &RabbitConsumer, n: usize) -> Vec<Delivery> {
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while out.len() < n {
        assert!(Instant::now() < deadline, "got {} of {n}", out.len());
        out.extend(
            c.read(n - out.len(), Duration::from_millis(200))
                .await
                .unwrap(),
        );
    }
    out
}

/// Whatever arrives within a second.
async fn read_rest(c: &RabbitConsumer) -> Vec<Delivery> {
    let mut out = Vec::new();
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until {
        out.extend(c.read(100, Duration::from_millis(100)).await.unwrap());
    }
    out
}

fn bytes(d: &[Delivery]) -> Vec<u8> {
    d.iter().map(|d| d.payload[0]).collect()
}

/// The broker notices a closed connection after a moment.
async fn leave(c: RabbitConsumer) {
    drop(c);
    tokio::time::sleep(Duration::from_millis(300)).await;
}

// verifies: REQ-QUEUE-W0XV.S1 (not acknowledged before a stop: delivered again; acknowledged: gone)
#[tokio::test]
async fn only_acknowledged_messages_are_gone() {
    let Some(e) = rabbit_env().await else { return };
    let (sink, dead) = queues(&e).await;
    publish(&e, &sink, 3).await;
    let first = consumer(&e.url, &sink, &dead, 100);
    let d = read_n(&first, 3).await;
    assert_eq!(bytes(&d), [0, 1, 2]);
    assert_eq!(d[0].partition_key, "session");
    assert_eq!(d[0].attempt, 1);
    first.ack(&d[..1]).await.unwrap();
    leave(first).await;

    let second = consumer(&e.url, &sink, &dead, 100);
    let again = read_n(&second, 2).await;
    assert_eq!(bytes(&again), [1, 2]);
    assert!(again[0].attempt > 1, "{}", again[0].attempt);
    // A tag of the earlier connection changes nothing.
    second.ack(&d[1..]).await.unwrap();
    second.ack(&again).await.unwrap();
    leave(second).await;

    let third = consumer(&e.url, &sink, &dead, 100);
    assert!(read_rest(&third).await.is_empty());
}

// verifies: REQ-QUEUE-W0XV.S4 (more than twenty redeliveries: the message is still there)
#[tokio::test]
async fn many_redeliveries_do_not_lose_a_message() {
    let Some(e) = rabbit_env().await else { return };
    let (sink, dead) = queues(&e).await;
    publish(&e, &sink, 1).await;
    let mut last = 0;
    for _ in 0..25 {
        let c = consumer(&e.url, &sink, &dead, 10);
        let d = read_n(&c, 1).await;
        assert!(d[0].attempt >= last);
        last = d[0].attempt;
        drop(c);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(last > 20, "the broker counted {last} deliveries");
    let c = consumer(&e.url, &sink, &dead, 10);
    assert_eq!(bytes(&read_n(&c, 1).await), [0]);
}

// verifies: REQ-QUEUE-W0XV.S2 (a message set aside is in the dead-letter queue with its reason and gone from the sink's)
#[tokio::test]
async fn a_dead_letter_moves_to_its_queue() {
    let Some(e) = rabbit_env().await else { return };
    let (sink, dead) = queues(&e).await;
    publish(&e, &sink, 1).await;
    let first = consumer(&e.url, &sink, &dead, 10);
    let d = read_n(&first, 1).await;
    first.dead_letter(&d[0], "not an envelope").await.unwrap();
    leave(first).await;
    let second = consumer(&e.url, &sink, &dead, 10);
    assert!(read_rest(&second).await.is_empty());
    let found = e.drain(&dead).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].payload, [0]);
    assert_eq!(found[0].key, "session");
}

// A dead-letter queue that does not exist keeps the message in the sink's queue.
#[tokio::test]
async fn without_a_dead_letter_queue_the_message_stays() {
    let Some(e) = rabbit_env().await else { return };
    let sink = e.sink_queue("raw").await;
    publish(&e, &sink, 1).await;
    let first = consumer(&e.url, &sink, &e.name("nowhere"), 10);
    let d = read_n(&first, 1).await;
    assert!(first.dead_letter(&d[0], "x").await.is_err());
    leave(first).await;
    let second = consumer(&e.url, &sink, "unused", 10);
    assert_eq!(bytes(&read_n(&second, 1).await), [0]);
}

// verifies: REQ-QUEUE-W0XV.S3 (with max_unacked unacknowledged nothing more is delivered)
// verifies: REQ-INGEST-2FH3.S2 (the unfinished messages are bounded)
#[tokio::test]
async fn the_prefetch_is_the_back_pressure() {
    let Some(e) = rabbit_env().await else { return };
    let (sink, dead) = queues(&e).await;
    publish(&e, &sink, 10).await;
    let c = consumer(&e.url, &sink, &dead, 3);
    let d = read_n(&c, 3).await;
    assert!(read_rest(&c).await.is_empty());
    c.ack(&d[..1]).await.unwrap();
    assert_eq!(bytes(&read_n(&c, 1).await), [3]);
}

// verifies: REQ-QUEUE-QV8G.S1 (two instances: one receives, in publish order)
// verifies: REQ-QUEUE-QV8G.S2 (the standby takes over unacknowledged and new messages)
#[tokio::test]
async fn one_consumer_is_active_and_the_other_takes_over() {
    let Some(e) = rabbit_env().await else { return };
    let (sink, dead) = queues(&e).await;
    let first = consumer(&e.url, &sink, &dead, 100);
    assert!(read_rest(&first).await.is_empty());
    let second = consumer(&e.url, &sink, &dead, 100);
    assert!(read_rest(&second).await.is_empty());
    publish(&e, &sink, 4).await;
    let d = read_n(&first, 4).await;
    assert_eq!(bytes(&d), [0, 1, 2, 3]);
    assert!(read_rest(&second).await.is_empty());
    first.ack(&d[..2]).await.unwrap();
    leave(first).await;
    publish(&e, &sink, 1).await;
    let mut got = bytes(&read_n(&second, 3).await);
    got.sort_unstable();
    assert_eq!(got, [0, 2, 3]);
}

// verifies: REQ-QUEUE-QV8G.S3 (two sinks each receive every message)
#[tokio::test]
async fn every_sink_gets_every_message() {
    let Some(e) = rabbit_env().await else { return };
    let raw = e.sink_queue("raw").await;
    let api = e.sink_queue("api").await;
    publish(&e, &raw, 3).await;
    for queue in [raw, api] {
        let c = consumer(&e.url, &queue, "unused", 10);
        assert_eq!(bytes(&read_n(&c, 3).await), [0, 1, 2]);
    }
}

// verifies: REQ-QUEUE-85RB.S1 (lag is the ready messages)
// verifies: REQ-QUEUE-85RB.S2 (the age of the oldest unacknowledged message follows its publish time)
// verifies: REQ-QUEUE-85RB.S3 (the retention job removes nothing)
#[tokio::test]
async fn statistics_describe_the_queue() {
    let Some(e) = rabbit_env().await else { return };
    let (sink, dead) = queues(&e).await;
    publish(&e, &sink, 10).await;
    let c = consumer(&e.url, &sink, &dead, 3);
    let d = read_n(&c, 3).await;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let s = c.stats(now + 10_000).await.unwrap();
    assert_eq!((s.lag, s.pending), (7, 3));
    assert!(
        (9_000..30_000).contains(&s.oldest_pending_age_ms),
        "{}",
        s.oldest_pending_age_ms
    );
    assert_eq!(c.trim(Duration::ZERO, now).await.unwrap(), 0);
    c.ack(&d).await.unwrap();
}

// verifies: REQ-INGEST-45RE.S2 (a queue that cannot be read is reported)
#[tokio::test]
async fn an_unreachable_broker_or_a_missing_queue_is_an_error() {
    let unreachable = consumer("amqp://u:p@127.0.0.1:1/%2f", "kz.raw", "kz.dead.raw", 1);
    assert!(unreachable.stats(0).await.is_err());
    assert!(unreachable
        .read(1, Duration::from_millis(200))
        .await
        .is_err());
    let Some(e) = rabbit_env().await else { return };
    let missing = e.name("missing");
    let c = consumer(&e.url, &missing, "unused", 1);
    assert!(c.read(1, Duration::from_millis(200)).await.is_err());
    // Nothing was declared, and the consumer works once the operator declares the queue.
    assert!(c.stats(0).await.is_err());
    e.sink_queue("missing").await;
    assert!(read_rest(&c).await.is_empty());
}
