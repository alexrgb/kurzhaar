// Visits across several instances of one sink and across changes of ownership, on real queues.
#[path = "../../../crates/queue/tests/kafka_support/mod.rs"]
mod kafka_support;
#[path = "../../../crates/queue/tests/rabbit_support/mod.rs"]
mod rabbit_support;
mod support;

use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{run, Settings};
use kurzhaar_consumer::visits::{Seed, Visits};
use kurzhaar_queue::kafka::KafkaQueue;
use kurzhaar_queue::kafka_consumer::{KafkaConsumer, KafkaConsumerConfig};
use kurzhaar_queue::rabbitmq::RabbitQueue;
use kurzhaar_queue::rabbitmq_consumer::{RabbitConsumer, RabbitConsumerConfig};
use kurzhaar_queue::redis::RedisQueue;
use kurzhaar_queue::redis_consumer::{ConsumerConfig, RedisConsumer};
use kurzhaar_queue::{Consumer, Queue};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::redis_env::env as redis_env;
use support::{until, Cluster};
use tokio::sync::watch;
use tokio::task::JoinHandle;

struct Instance {
    metrics: Arc<Metrics>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

fn start(consumer: Arc<dyn Consumer>, cluster: Arc<Cluster>) -> Instance {
    let metrics = Arc::new(Metrics::new("api"));
    let (stop, rx) = watch::channel(false);
    let settings = Settings {
        batch_size: 1,
        max_unacked: 100,
        block: Duration::from_millis(50),
        concurrency: 1,
        retry_min: Duration::from_millis(5),
        retry_max: Duration::from_millis(40),
    };
    let task = tokio::spawn(run(consumer, cluster, settings, metrics.clone(), rx));
    Instance {
        metrics,
        stop,
        task,
    }
}

impl Instance {
    async fn stop(self) {
        self.stop.send(true).unwrap();
        self.task.await.unwrap();
    }
}

fn pageview(n: u64) -> Vec<u8> {
    format!(
        r#"{{"v":1,"token":"t{n}","site":"s1","received_at":1,"session":"abc","events":[{{"ts":{},"type":0,"props":{{}}}}]}}"#,
        1_000_000 + n * 1000
    )
    .into_bytes()
}

async fn publish(queue: &dyn Queue, n: u64) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while queue.ping().await.is_err() {
        assert!(Instant::now() < deadline, "the queue did not become ready");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    queue.publish("abc", pageview(n)).await.unwrap();
}

/// Two instances run, one of them receives; it is stopped in the middle of a visit and the other
/// one carries on with the same visit.
async fn visit_survives_a_takeover(queue: &dyn Queue, make: impl Fn(&str) -> Arc<dyn Consumer>) {
    let cluster = Arc::new(Cluster::default());
    let a = start(make("a"), cluster.clone());
    let b = start(make("b"), cluster.clone());
    // Both have started and, on Kafka, the group has settled.
    tokio::time::sleep(Duration::from_secs(5)).await;
    for n in 0..5 {
        publish(queue, n).await;
    }
    // The count rises after the acknowledgement, a moment after the insert.
    until("the first events", || {
        a.metrics.inserted_messages.load(Relaxed) + b.metrics.inserted_messages.load(Relaxed) == 5
    })
    .await;
    assert_eq!(cluster.tokens(), 5);
    let a_received = a.metrics.inserted_messages.load(Relaxed);
    assert!(
        a_received == 0 || a_received == 5,
        "one reader, got {a_received}"
    );
    let (active, standby) = if a_received == 5 { (a, b) } else { (b, a) };
    active.stop().await;
    for n in 5..10 {
        publish(queue, n).await;
    }
    until("the later events", || cluster.tokens() == 10).await;
    standby.stop().await;
    assert_eq!(
        cluster.visit_ids().len(),
        1,
        "{:?}",
        cluster.events.lock().unwrap()
    );
}

// verifies: REQ-INGEST-93JB.S1 (two instances, one shard: one reader and one visit id)
// verifies: REQ-INGEST-THQ5.S1 (a Redis takeover in the middle of a visit keeps its id)
#[tokio::test(flavor = "multi_thread")]
async fn redis_takeover_keeps_the_visit() {
    let Some(e) = redis_env().await else { return };
    let queue = RedisQueue::new(&e.url, &e.prefix, 1).unwrap();
    visit_survives_a_takeover(&queue, |name| {
        Arc::new(
            RedisConsumer::new(
                &e.url,
                ConsumerConfig {
                    prefix: e.prefix.clone(),
                    shards: 1,
                    group: "kz-api".into(),
                    consumer: name.into(),
                    dead_stream: format!("{}:dead", e.prefix),
                    lease_ttl: Duration::from_secs(2),
                },
            )
            .unwrap(),
        )
    })
    .await;
}

// verifies: REQ-INGEST-THQ5.S2 (a Kafka partition moves in the middle of a visit)
#[tokio::test(flavor = "multi_thread")]
async fn kafka_rebalance_keeps_the_visit() {
    let Some(e) = kafka_support::kafka_env().await else {
        return;
    };
    let queue = KafkaQueue::new(&e.url, &e.topic, "PLAIN").unwrap();
    visit_survives_a_takeover(&queue, |_| {
        Arc::new(
            KafkaConsumer::new(
                &e.url,
                KafkaConsumerConfig {
                    topic: e.topic.clone(),
                    group: e.group.clone(),
                    dead_topic: e.dead.clone(),
                    sasl_mechanism: "PLAIN".into(),
                    max_unacked: 100,
                    redeliver_after: Duration::from_secs(5),
                },
            )
            .unwrap(),
        )
    })
    .await;
}

// verifies: REQ-INGEST-THQ5.S3 (a RabbitMQ standby becomes active in the middle of a visit)
#[tokio::test(flavor = "multi_thread")]
async fn rabbitmq_standby_keeps_the_visit() {
    let Some(e) = rabbit_support::rabbit_env().await else {
        return;
    };
    let sink = e.sink_queue("api").await;
    let queue = RabbitQueue::new(&e.url, &e.exchange, std::slice::from_ref(&sink)).unwrap();
    visit_survives_a_takeover(&queue, |_| {
        Arc::new(
            RabbitConsumer::new(
                &e.url,
                RabbitConsumerConfig {
                    queue: sink.clone(),
                    dead_queue: "unused".into(),
                    max_unacked: 100,
                    redeliver_after: Duration::from_secs(5),
                },
            )
            .unwrap(),
        )
    })
    .await;
}

// verifies: REQ-INGEST-THQ5.S4 (a stored state older than the one held changes nothing)
#[test]
fn a_rebuild_keeps_newer_state() {
    let seed = |last_ts, visit_id| Seed {
        site: "s1".into(),
        session: "abc".into(),
        last_ts,
        visit_id,
    };
    let mut visits = Visits::new();
    visits.seed([seed(5_000, 7)]);
    visits.seed([seed(1_000, 3)]);
    let mut env = kurzhaar_consumer::envelope::parse(&pageview(0)).unwrap();
    env.events[0].ts = 6_000;
    visits.assign(&mut env);
    assert_eq!(env.events[0].visit_id, 7);
    visits.seed([seed(9_000, 11)]);
    env.events[0].ts = 9_500;
    visits.assign(&mut env);
    assert_eq!(env.events[0].visit_id, 11);
}
