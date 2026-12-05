// spec: REQ-QUEUE-W0XV, REQ-QUEUE-QV8G, REQ-QUEUE-85RB, REQ-INGEST-XS9C
//! The RabbitMQ consumer (ADR-P57F): manual acknowledgement with a prefetch as back pressure, a
//! dead-letter queue, and statistics from the sink's queue. It declares nothing; whether only one
//! instance receives is a property of the queue the operator declared.

use crate::rabbitmq::{parse_url, KEY_HEADER, TIME_HEADER};
use crate::{BoxFuture, Consumer, Delivery, QueueError, Stats};
use futures_util::StreamExt;
use lapin::options::{
    BasicAckOptions, BasicConsumeOptions, BasicPublishOptions, BasicQosOptions,
    ConfirmSelectOptions, QueueDeclareOptions,
};
use lapin::types::{AMQPValue, FieldTable};
use lapin::{BasicProperties, Channel, Confirmation, Connection, ConnectionProperties};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

/// A message handed out and neither acknowledged nor set aside is handed out again after this.
pub const REDELIVER_AFTER: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_SLICE: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct RabbitConsumerConfig {
    /// The queue of the sink, for example `kz.raw`.
    pub queue: String,
    /// The queue for messages that are set aside, for example `kz.dead.raw`.
    pub dead_queue: String,
    /// The prefetch: the broker sends no more than this many unacknowledged messages.
    pub max_unacked: usize,
    pub redeliver_after: Duration,
}

/// One message held and not acknowledged.
struct Held {
    attempt: u32,
    handed: Option<Instant>,
    key: String,
    payload: Vec<u8>,
    timestamp_ms: u64,
}

#[derive(Default)]
struct State {
    /// Counts connections: a delivery tag means something only on the channel that gave it.
    generation: u64,
    /// By delivery tag, which is also the order of arrival.
    held: BTreeMap<u64, Held>,
    /// The consumer stream of the current connection has ended.
    broken: bool,
}

type SharedState = Arc<Mutex<State>>;

fn lock(state: &SharedState) -> MutexGuard<'_, State> {
    state.lock().expect("rabbitmq consumer state")
}

struct Link {
    connection: Connection,
    /// Consumes and acknowledges.
    channel: Channel,
    /// Publishes dead letters, in confirm mode.
    publisher: Channel,
    reader: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

pub struct RabbitConsumer {
    url: String,
    password: String,
    config: RabbitConsumerConfig,
    state: SharedState,
    arrived: Arc<Notify>,
    /// Counts connections that received something: a standby's first delivery is the moment it
    /// becomes active (ADR-EEQX).
    activations: Arc<AtomicU64>,
    /// Made by the first read.
    link: tokio::sync::Mutex<Option<Arc<Link>>>,
}

impl RabbitConsumer {
    pub fn new(url: &str, config: RabbitConsumerConfig) -> Result<RabbitConsumer, QueueError> {
        let password = parse_url(url)?;
        for name in [&config.queue, &config.dead_queue] {
            if name.is_empty() || name.len() > 255 {
                return Err(QueueError(
                    "the RabbitMQ queue names must have 1 to 255 bytes".into(),
                ));
            }
        }
        Ok(RabbitConsumer {
            url: url.to_string(),
            password,
            config,
            state: SharedState::default(),
            arrived: Arc::new(Notify::new()),
            activations: Arc::default(),
            link: tokio::sync::Mutex::new(None),
        })
    }

    fn error(&self, e: impl std::fmt::Display) -> QueueError {
        let mut text = e.to_string();
        if !self.password.is_empty() {
            text = text.replace(&self.password, "<hidden>");
        }
        QueueError(format!("rabbitmq: {text}"))
    }

    /// The live connection, or a new one. After a lost connection the broker redelivers every
    /// unacknowledged message, so what was held is forgotten.
    async fn link(&self) -> Result<Arc<Link>, QueueError> {
        let mut slot = self.link.lock().await;
        if let Some(link) = slot.as_ref() {
            if link.connection.status().connected()
                && link.channel.status().connected()
                && link.publisher.status().connected()
                && !lock(&self.state).broken
            {
                return Ok(link.clone());
            }
        }
        *slot = None;
        let link = tokio::time::timeout(REQUEST_TIMEOUT, self.connect())
            .await
            .map_err(|_| self.error("no answer while connecting"))??;
        let link = Arc::new(link);
        *slot = Some(link.clone());
        Ok(link)
    }

    async fn connect(&self) -> Result<Link, QueueError> {
        let generation = {
            let mut state = lock(&self.state);
            state.generation += 1;
            state.held.clear();
            state.broken = false;
            state.generation
        };
        let properties =
            ConnectionProperties::default().with_connection_name("kurzhaar-consumer".into());
        let connection = Connection::connect(&self.url, properties)
            .await
            .map_err(|e| self.error(e))?;
        let channel = connection
            .create_channel()
            .await
            .map_err(|e| self.error(e))?;
        let publisher = connection
            .create_channel()
            .await
            .map_err(|e| self.error(e))?;
        publisher
            .confirm_select(ConfirmSelectOptions::default())
            .await
            .map_err(|e| self.error(e))?;
        let prefetch = u16::try_from(self.config.max_unacked.max(1)).unwrap_or(u16::MAX);
        channel
            .basic_qos(prefetch, BasicQosOptions::default())
            .await
            .map_err(|e| self.error(e))?;
        let mut consumer = channel
            .basic_consume(
                self.config.queue.as_str().into(),
                "".into(),
                BasicConsumeOptions::default(),
                FieldTable::default(),
            )
            .await
            .map_err(|e| self.error(e))?;
        let state = self.state.clone();
        let arrived = self.arrived.clone();
        let activations = self.activations.clone();
        let reader = tokio::spawn(async move {
            let mut active = false;
            while let Some(Ok(delivery)) = consumer.next().await {
                let (key, timestamp_ms, redelivered) = headers(&delivery.properties);
                let mut s = lock(&state);
                if s.generation != generation {
                    return;
                }
                if !active {
                    active = true;
                    activations.fetch_add(1, Ordering::SeqCst);
                }
                s.held.insert(
                    delivery.delivery_tag,
                    Held {
                        attempt: redelivered,
                        handed: None,
                        key,
                        payload: delivery.data,
                        timestamp_ms,
                    },
                );
                drop(s);
                arrived.notify_one();
            }
            let mut s = lock(&state);
            if s.generation == generation {
                s.broken = true;
            }
        });
        Ok(Link {
            connection,
            channel,
            publisher,
            reader,
        })
    }

    /// Up to `max` messages: first those handed out a while ago and still held, then new ones.
    fn take(&self, max: usize) -> Vec<Delivery> {
        let now = Instant::now();
        let mut state = lock(&self.state);
        let generation = state.generation;
        let mut out = Vec::new();
        for again in [true, false] {
            for (tag, held) in &mut state.held {
                if out.len() >= max {
                    return out;
                }
                let due = match held.handed {
                    Some(at) => again && now.duration_since(at) >= self.config.redeliver_after,
                    None => !again,
                };
                if !due {
                    continue;
                }
                held.attempt += 1;
                held.handed = Some(now);
                out.push(Delivery {
                    stream: self.config.queue.clone(),
                    id: format!("{generation}:{tag}"),
                    partition_key: held.key.clone(),
                    payload: held.payload.clone(),
                    attempt: held.attempt,
                });
            }
        }
        out
    }

    /// The delivery tag, when the delivery belongs to the current connection and is still held.
    fn held_tag(&self, delivery: &Delivery) -> Result<Option<u64>, QueueError> {
        let (generation, tag) = delivery
            .id
            .split_once(':')
            .and_then(|(g, t)| Some((g.parse::<u64>().ok()?, t.parse::<u64>().ok()?)))
            .ok_or_else(|| self.error("not a delivery of this queue"))?;
        let state = lock(&self.state);
        Ok((state.generation == generation && state.held.contains_key(&tag)).then_some(tag))
    }

    async fn acknowledge(&self, link: &Link, delivery: &Delivery) -> Result<(), QueueError> {
        // A tag of an earlier connection is ignored: the broker sends that message again.
        let Some(tag) = self.held_tag(delivery)? else {
            return Ok(());
        };
        link.channel
            .basic_ack(tag, BasicAckOptions::default())
            .await
            .map_err(|e| self.error(e))?;
        lock(&self.state).held.remove(&tag);
        Ok(())
    }

    async fn set_aside(&self, delivery: &Delivery, reason: &str) -> Result<(), QueueError> {
        let link = self.link().await?;
        if self.held_tag(delivery)?.is_none() {
            return Ok(());
        }
        let mut headers = FieldTable::default();
        headers.insert(
            KEY_HEADER.into(),
            AMQPValue::LongString(delivery.partition_key.as_str().into()),
        );
        headers.insert("reason".into(), AMQPValue::LongString(reason.into()));
        headers.insert(
            "source".into(),
            AMQPValue::LongString(delivery.stream.as_str().into()),
        );
        let options = BasicPublishOptions {
            mandatory: true,
            ..BasicPublishOptions::default()
        };
        // The default exchange delivers to the queue named by the routing key.
        let confirmation = link
            .publisher
            .basic_publish(
                "".into(),
                self.config.dead_queue.as_str().into(),
                options,
                &delivery.payload,
                BasicProperties::default()
                    .with_delivery_mode(2)
                    .with_headers(headers),
            )
            .await
            .map_err(|e| self.error(e))?
            .await
            .map_err(|e| self.error(e))?;
        if !matches!(confirmation, Confirmation::Ack(None)) {
            return Err(self.error(format!(
                "the dead-letter queue `{}` did not take the message",
                self.config.dead_queue
            )));
        }
        self.acknowledge(&link, delivery).await
    }

    /// The ready messages of the sink's queue.
    async fn backlog(&self) -> Result<u64, QueueError> {
        let link = self.link().await?;
        // A failed passive declare closes its channel, so it gets one of its own.
        let channel = link
            .connection
            .create_channel()
            .await
            .map_err(|e| self.error(e))?;
        let options = QueueDeclareOptions {
            passive: true,
            ..QueueDeclareOptions::default()
        };
        let queue = channel
            .queue_declare(
                self.config.queue.as_str().into(),
                options,
                FieldTable::default(),
            )
            .await
            .map_err(|e| self.error(e))?;
        let _ = channel.close(200, "counted".into()).await;
        Ok(u64::from(queue.message_count()))
    }
}

/// The key, the publish time and the number of earlier deliveries of a message.
fn headers(properties: &BasicProperties) -> (String, u64, u32) {
    let mut key = String::new();
    let mut timestamp = 0;
    let mut earlier = 0;
    if let Some(table) = properties.headers() {
        for (name, value) in table.inner() {
            match (name.as_str(), value) {
                (KEY_HEADER, AMQPValue::LongString(v)) => {
                    key = String::from_utf8_lossy(v.as_bytes()).into_owned();
                }
                (TIME_HEADER, AMQPValue::LongLongInt(v)) => timestamp = (*v).max(0) as u64,
                // Set by quorum queues on a redelivery.
                ("x-delivery-count", v) => earlier = number(v),
                _ => {}
            }
        }
    }
    (key, timestamp, earlier)
}

fn number(value: &AMQPValue) -> u32 {
    let n: i64 = match value {
        AMQPValue::ShortShortInt(v) => i64::from(*v),
        AMQPValue::ShortShortUInt(v) => i64::from(*v),
        AMQPValue::ShortInt(v) => i64::from(*v),
        AMQPValue::ShortUInt(v) => i64::from(*v),
        AMQPValue::LongInt(v) => i64::from(*v),
        AMQPValue::LongUInt(v) => i64::from(*v),
        AMQPValue::LongLongInt(v) => *v,
        _ => 0,
    };
    u32::try_from(n).unwrap_or(0)
}

impl Consumer for RabbitConsumer {
    fn read(
        &self,
        max: usize,
        block: Duration,
    ) -> BoxFuture<'_, Result<Vec<Delivery>, QueueError>> {
        Box::pin(async move {
            let deadline = Instant::now() + block;
            loop {
                self.link().await?;
                let taken = self.take(max);
                if !taken.is_empty() {
                    return Ok(taken);
                }
                let now = Instant::now();
                if now >= deadline {
                    return Ok(Vec::new());
                }
                let wait = (deadline - now).min(POLL_SLICE);
                let _ = tokio::time::timeout(wait, self.arrived.notified()).await;
            }
        })
    }

    fn generation(&self) -> u64 {
        self.activations.load(Ordering::SeqCst)
    }

    fn ack<'a>(&'a self, deliveries: &'a [Delivery]) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            let link = self.link().await?;
            for delivery in deliveries {
                self.acknowledge(&link, delivery).await?;
            }
            Ok(())
        })
    }

    fn dead_letter<'a>(
        &'a self,
        delivery: &'a Delivery,
        reason: &'a str,
    ) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            tokio::time::timeout(REQUEST_TIMEOUT, self.set_aside(delivery, reason))
                .await
                .map_err(|_| self.error("the dead letter got no confirm in time"))?
        })
    }

    fn stats(&self, now_ms: u64) -> BoxFuture<'_, Result<Stats, QueueError>> {
        Box::pin(async move {
            let lag = tokio::time::timeout(REQUEST_TIMEOUT, self.backlog())
                .await
                .map_err(|_| self.error("no answer about the queue"))??;
            let state = lock(&self.state);
            let handed = state.held.values().filter(|h| h.handed.is_some());
            let pending = handed.clone().count() as u64;
            let oldest = handed
                .map(|h| h.timestamp_ms)
                .filter(|t| *t > 0)
                .min()
                .map_or(0, |t| now_ms.saturating_sub(t));
            Ok(Stats {
                pending,
                lag,
                oldest_pending_age_ms: oldest,
            })
        })
    }

    /// An acknowledged message is gone, so there is nothing to trim.
    fn trim(&self, _retention: Duration, _now_ms: u64) -> BoxFuture<'_, Result<usize, QueueError>> {
        Box::pin(async { Ok(0) })
    }
}
