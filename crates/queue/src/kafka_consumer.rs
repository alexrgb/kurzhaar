// spec: REQ-QUEUE-6YA5, REQ-QUEUE-5CF4, REQ-INGEST-J5R5, REQ-INGEST-XS9C, REQ-INGEST-2FH3
//! The Kafka consumer (ADR-AYWJ): one group per sink, offsets committed only up to the first
//! record that is not done, a dead-letter topic, and partitions paused when too much is unfinished.

use crate::kafka::connection_settings;
use crate::offsets::Tracker;
use crate::{BoxFuture, Consumer, Delivery, QueueError, Stats};
use rdkafka::client::ClientContext;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{
    BaseConsumer, CommitMode, Consumer as _, ConsumerContext, Rebalance, StreamConsumer,
};
use rdkafka::message::{Header, Message, OwnedHeaders};
use rdkafka::producer::{FutureProducer, FutureRecord};
use rdkafka::util::Timeout;
use rdkafka::{Offset, TopicPartitionList};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

/// A record handed out and neither acknowledged nor set aside is handed out again after this.
pub const REDELIVER_AFTER: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_SLICE: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct KafkaConsumerConfig {
    /// The topic the collector writes to.
    pub topic: String,
    /// The group of the sink, for example `kz-raw`.
    pub group: String,
    /// The topic for records that are set aside, for example `kurzhaar.dead.raw`.
    pub dead_topic: String,
    pub sasl_mechanism: String,
    /// With this many records read and not done, the partitions are paused.
    pub max_unacked: usize,
    pub redeliver_after: Duration,
}

#[derive(Default)]
struct State {
    tracker: Tracker,
    /// Why the queue cannot be read, until a record or a good statistics request clears it.
    down: Option<String>,
}

#[derive(Clone, Default)]
struct Shared {
    state: Arc<Mutex<State>>,
    arrived: Arc<Notify>,
    /// Counts assignments of partitions (ADR-EEQX).
    generation: Arc<AtomicU64>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("kafka consumer state")
    }
}

struct Context {
    shared: Shared,
}

impl ClientContext for Context {}

impl ConsumerContext for Context {
    fn post_rebalance(&self, _: &BaseConsumer<Self>, rebalance: &Rebalance<'_>) {
        if let Rebalance::Assign(assigned) = rebalance {
            if assigned.count() > 0 {
                self.shared.generation.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    /// Commits what is done and forgets the partitions that are taken away; their unfinished
    /// records go to the next owner.
    fn pre_rebalance(&self, consumer: &BaseConsumer<Self>, rebalance: &Rebalance<'_>) {
        let Rebalance::Revoke(revoked) = rebalance else {
            return;
        };
        let partitions: Vec<(String, i32)> = revoked
            .elements()
            .iter()
            .map(|e| (e.topic().to_string(), e.partition()))
            .collect();
        let offsets = self.shared.lock().tracker.to_commit();
        if let Some((topic, _)) = partitions.first() {
            if let Some(list) = commit_list(topic, &offsets) {
                // A failure only means the records are read again.
                let _ = consumer.commit(&list, CommitMode::Sync);
            }
        }
        let mut state = self.shared.lock();
        for (_, partition) in &partitions {
            state.tracker.forget(*partition);
        }
    }
}

fn commit_list(topic: &str, offsets: &[(i32, i64)]) -> Option<TopicPartitionList> {
    if offsets.is_empty() {
        return None;
    }
    let mut list = TopicPartitionList::new();
    for (partition, next) in offsets {
        list.add_partition_offset(topic, *partition, Offset::Offset(*next))
            .ok()?;
    }
    Some(list)
}

fn err(e: impl std::fmt::Display) -> QueueError {
    QueueError(format!("kafka: {e}"))
}

pub struct KafkaConsumer {
    consumer: Arc<StreamConsumer<Context>>,
    producer: FutureProducer,
    config: KafkaConsumerConfig,
    shared: Shared,
    /// Started by the first read, so that building a consumer needs no runtime.
    poller: Mutex<Option<JoinHandle<()>>>,
}

impl KafkaConsumer {
    pub fn new(url: &str, config: KafkaConsumerConfig) -> Result<KafkaConsumer, QueueError> {
        if config.topic.is_empty() || config.dead_topic.is_empty() || config.group.is_empty() {
            return Err(QueueError(
                "the Kafka topic, dead-letter topic and group must not be empty".into(),
            ));
        }
        let mut base = ClientConfig::new();
        for (key, value) in connection_settings(url, &config.sasl_mechanism)? {
            base.set(key, value);
        }
        base.set("allow.auto.create.topics", "false");
        let shared = Shared::default();
        // The error of the library is not passed on: it can repeat a setting's value.
        let setup = |_| QueueError("the Kafka client could not be set up".into());
        let consumer: StreamConsumer<Context> = base
            .clone()
            .set("group.id", &config.group)
            .set("enable.auto.commit", "false")
            .set("enable.auto.offset.store", "false")
            // A new group starts from the oldest retained record.
            .set("auto.offset.reset", "earliest")
            .set("queued.max.messages.kbytes", "16384")
            .create_with_context(Context {
                shared: shared.clone(),
            })
            .map_err(setup)?;
        let producer: FutureProducer = base
            .set("acks", "all")
            .set("enable.idempotence", "true")
            .set("message.timeout.ms", "5000")
            .create()
            .map_err(setup)?;
        Ok(KafkaConsumer {
            consumer: Arc::new(consumer),
            producer,
            config,
            shared,
            poller: Mutex::new(None),
        })
    }

    fn start(&self) -> Result<(), QueueError> {
        let mut poller = self.poller.lock().expect("kafka poller");
        if poller.is_none() {
            self.consumer
                .subscribe(&[&self.config.topic])
                .map_err(err)?;
            *poller = Some(tokio::spawn(poll(
                self.consumer.clone(),
                self.shared.clone(),
                self.config.max_unacked.max(1),
            )));
        }
        Ok(())
    }

    /// Commits every offset that is ready.
    async fn flush(&self) -> Result<(), QueueError> {
        let offsets = self.shared.lock().tracker.to_commit();
        let Some(list) = commit_list(&self.config.topic, &offsets) else {
            return Ok(());
        };
        let consumer = self.consumer.clone();
        tokio::task::spawn_blocking(move || consumer.commit(&list, CommitMode::Sync))
            .await
            .map_err(err)?
            .map_err(err)?;
        self.shared.lock().tracker.committed(&offsets);
        Ok(())
    }

    async fn group_lag(&self) -> Result<u64, QueueError> {
        let consumer = self.consumer.clone();
        let topic = self.config.topic.clone();
        tokio::task::spawn_blocking(move || {
            let metadata = consumer
                .fetch_metadata(None, REQUEST_TIMEOUT)
                .map_err(err)?;
            if !metadata
                .topics()
                .iter()
                .any(|t| t.name() == topic && !t.partitions().is_empty())
            {
                return Err(QueueError(format!("kafka: the topic `{topic}` is missing")));
            }
            let assignment = consumer.assignment().map_err(err)?;
            if assignment.count() == 0 {
                return Ok(0);
            }
            let committed = consumer
                .committed_offsets(assignment, REQUEST_TIMEOUT)
                .map_err(err)?;
            let mut lag = 0;
            for element in committed.elements() {
                let (low, high) = consumer
                    .fetch_watermarks(&topic, element.partition(), REQUEST_TIMEOUT)
                    .map_err(err)?;
                let from = match element.offset() {
                    Offset::Offset(n) => n.max(low),
                    _ => low,
                };
                lag += u64::try_from(high - from).unwrap_or(0);
            }
            Ok(lag)
        })
        .await
        .map_err(err)?
    }
}

impl Drop for KafkaConsumer {
    fn drop(&mut self) {
        if let Some(task) = self.poller.lock().expect("kafka poller").take() {
            task.abort();
        }
    }
}

/// Keeps the client polled, so that a slow sink does not lose its place in the group, and pauses
/// the partitions while too much is unfinished (REQ-QUEUE-6YA5).
async fn poll(consumer: Arc<StreamConsumer<Context>>, shared: Shared, max_unacked: usize) {
    let mut paused = false;
    loop {
        let full = shared.lock().tracker.unfinished() >= max_unacked;
        if full || paused {
            if let Ok(assignment) = consumer.assignment() {
                // Repeated while full, because a rebalance hands out partitions that are not paused.
                let changed = if full {
                    consumer.pause(&assignment)
                } else {
                    consumer.resume(&assignment)
                };
                if changed.is_ok() {
                    paused = full;
                }
            }
        }
        match tokio::time::timeout(POLL_SLICE, consumer.recv()).await {
            Ok(Ok(message)) => {
                let mut state = shared.lock();
                state.down = None;
                state.tracker.arrived(
                    message.partition(),
                    message.offset(),
                    message.key().unwrap_or_default(),
                    message.payload().unwrap_or_default(),
                    message.timestamp().to_millis().unwrap_or(0).max(0) as u64,
                );
                drop(state);
                shared.arrived.notify_one();
            }
            Ok(Err(e)) => {
                shared.lock().down = Some(e.to_string());
                tokio::time::sleep(POLL_SLICE).await;
            }
            Err(_) => {}
        }
    }
}

impl Consumer for KafkaConsumer {
    fn read(
        &self,
        max: usize,
        block: Duration,
    ) -> BoxFuture<'_, Result<Vec<Delivery>, QueueError>> {
        Box::pin(async move {
            self.start()?;
            let deadline = Instant::now() + block;
            loop {
                let taken = self.shared.lock().tracker.take(
                    &self.config.topic,
                    max,
                    self.config.redeliver_after,
                    Instant::now(),
                );
                if !taken.is_empty() {
                    return Ok(taken);
                }
                let now = Instant::now();
                if now >= deadline {
                    return match &self.shared.lock().down {
                        Some(why) => Err(QueueError(format!("kafka: {why}"))),
                        None => Ok(Vec::new()),
                    };
                }
                let wait = (deadline - now).min(POLL_SLICE);
                let _ = tokio::time::timeout(wait, self.shared.arrived.notified()).await;
            }
        })
    }

    fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::SeqCst)
    }

    fn ack<'a>(&'a self, deliveries: &'a [Delivery]) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            {
                let mut state = self.shared.lock();
                for d in deliveries {
                    state.tracker.done(d)?;
                }
            }
            self.flush().await
        })
    }

    fn dead_letter<'a>(
        &'a self,
        delivery: &'a Delivery,
        reason: &'a str,
    ) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            let headers = OwnedHeaders::new()
                .insert(Header {
                    key: "reason",
                    value: Some(reason),
                })
                .insert(Header {
                    key: "source",
                    value: Some(&format!("{}:{}", delivery.stream, delivery.id)),
                });
            let record = FutureRecord::to(&self.config.dead_topic)
                .key(&delivery.partition_key)
                .payload(&delivery.payload)
                .headers(headers);
            self.producer
                .send(record, Timeout::After(Duration::ZERO))
                .await
                .map_err(|(e, _)| err(e))?;
            self.shared.lock().tracker.done(delivery)?;
            self.flush().await
        })
    }

    fn stats(&self, now_ms: u64) -> BoxFuture<'_, Result<Stats, QueueError>> {
        Box::pin(async move {
            let lag = match self.group_lag().await {
                Ok(lag) => lag,
                Err(e) => {
                    self.shared.lock().down = Some(e.0.clone());
                    return Err(e);
                }
            };
            self.shared.lock().down = None;
            // A commit that failed earlier is tried again even when nothing new arrives.
            self.flush().await?;
            let state = self.shared.lock();
            Ok(Stats {
                pending: state.tracker.pending() as u64,
                lag,
                oldest_pending_age_ms: state
                    .tracker
                    .oldest_ms()
                    .map_or(0, |t| now_ms.saturating_sub(t)),
            })
        })
    }

    /// Kafka removes records by the topic's own retention, so there is nothing to do here.
    fn trim(&self, _retention: Duration, _now_ms: u64) -> BoxFuture<'_, Result<usize, QueueError>> {
        Box::pin(async { Ok(0) })
    }
}
