// spec: REQ-QUEUE-A66Y, REQ-QUEUE-FT7W, REQ-QUEUE-H0KY
//! The RabbitMQ backend, write side (ADR-P57F). The operator declares the exchange and the sink
//! queues; this code only publishes and checks that the queues exist.

use crate::{BoxFuture, Queue, QueueError};
use lapin::options::{BasicPublishOptions, ConfirmSelectOptions, QueueDeclareOptions};
use lapin::types::{AMQPValue, FieldTable};
use lapin::uri::AMQPUri;
use lapin::{BasicProperties, Channel, Confirmation, Connection, ConnectionProperties};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

/// A publish the broker has not confirmed within this time fails (REQ-QUEUE-A66Y).
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const PING_TIMEOUT: Duration = Duration::from_secs(2);
/// The headers every message carries: its partition key and the time it was published.
pub const KEY_HEADER: &str = "kz-key";
pub const TIME_HEADER: &str = "kz-ts-ms";

struct Link {
    connection: Connection,
    /// In confirm mode.
    channel: Channel,
    /// Every required queue existed at the last check.
    verified: AtomicBool,
}

pub struct RabbitQueue {
    url: String,
    /// Kept to cut it out of error texts.
    password: String,
    exchange: String,
    required: Vec<String>,
    /// Connected on first use, so a collector that starts before RabbitMQ is simply not ready.
    link: Mutex<Option<Arc<Link>>>,
}

/// Checks an `amqp://` or `amqps://` address and returns its password. No error text repeats the
/// address.
pub fn parse_url(url: &str) -> Result<String, QueueError> {
    if !url.starts_with("amqp://") && !url.starts_with("amqps://") {
        return Err(QueueError(
            "the RabbitMQ URL is not valid: it must start with amqp:// or amqps://".into(),
        ));
    }
    let parsed: AMQPUri = url
        .parse()
        .map_err(|_| QueueError("the RabbitMQ URL is not valid".into()))?;
    Ok(parsed.authority.userinfo.password)
}

impl RabbitQueue {
    pub fn new(url: &str, exchange: &str, required: &[String]) -> Result<RabbitQueue, QueueError> {
        let password = parse_url(url)?;
        let name_ok = |n: &str| !n.is_empty() && n.len() <= 255;
        if !name_ok(exchange) {
            return Err(QueueError(
                "the RabbitMQ exchange name must have 1 to 255 bytes".into(),
            ));
        }
        if required.is_empty() || !required.iter().all(|q| name_ok(q)) {
            return Err(QueueError(
                "the required RabbitMQ queues must be a list of names of 1 to 255 bytes".into(),
            ));
        }
        Ok(RabbitQueue {
            url: url.to_string(),
            password,
            exchange: exchange.to_string(),
            required: required.to_vec(),
            link: Mutex::new(None),
        })
    }

    fn error(&self, e: impl std::fmt::Display) -> QueueError {
        let mut text = e.to_string();
        if !self.password.is_empty() {
            text = text.replace(&self.password, "<hidden>");
        }
        QueueError(format!("rabbitmq: {text}"))
    }

    /// The open connection, or a new one.
    async fn link(&self) -> Result<Arc<Link>, QueueError> {
        let mut slot = self.link.lock().await;
        if let Some(link) = slot.as_ref() {
            if link.connection.status().connected() && link.channel.status().connected() {
                return Ok(link.clone());
            }
        }
        *slot = None;
        let properties =
            ConnectionProperties::default().with_connection_name("kurzhaar-collector".into());
        let connection = Connection::connect(&self.url, properties)
            .await
            .map_err(|e| self.error(e))?;
        let channel = connection
            .create_channel()
            .await
            .map_err(|e| self.error(e))?;
        channel
            .confirm_select(ConfirmSelectOptions::default())
            .await
            .map_err(|e| self.error(e))?;
        let link = Arc::new(Link {
            connection,
            channel,
            verified: AtomicBool::new(false),
        });
        *slot = Some(link.clone());
        Ok(link)
    }

    /// Looks for every required queue without declaring it (REQ-QUEUE-FT7W).
    async fn verify(&self, link: &Link) -> Result<(), QueueError> {
        for queue in &self.required {
            // A failed passive declare closes its channel, so each check has its own.
            let channel = link
                .connection
                .create_channel()
                .await
                .map_err(|e| self.error(e))?;
            let options = QueueDeclareOptions {
                passive: true,
                ..QueueDeclareOptions::default()
            };
            if let Err(e) = channel
                .queue_declare(queue.as_str().into(), options, FieldTable::default())
                .await
            {
                link.verified.store(false, Ordering::SeqCst);
                return Err(self.error(format!("the queue `{queue}` cannot be used: {e}")));
            }
            let _ = channel.close(200, "checked".into()).await;
        }
        link.verified.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn send(&self, partition_key: &str, payload: &[u8]) -> Result<(), QueueError> {
        let link = self.link().await?;
        if !link.verified.load(Ordering::SeqCst) {
            self.verify(&link).await?;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let mut headers = FieldTable::default();
        headers.insert(
            KEY_HEADER.into(),
            AMQPValue::LongString(partition_key.into()),
        );
        headers.insert(TIME_HEADER.into(), AMQPValue::LongLongInt(now));
        // Delivery mode 2: the message is written to disk.
        let properties = BasicProperties::default()
            .with_delivery_mode(2)
            .with_headers(headers);
        // Mandatory: a message no queue takes is returned instead of silently dropped.
        let options = BasicPublishOptions {
            mandatory: true,
            ..BasicPublishOptions::default()
        };
        let confirmation = link
            .channel
            .basic_publish(
                self.exchange.as_str().into(),
                "".into(),
                options,
                payload,
                properties,
            )
            .await
            .map_err(|e| self.error(e))?
            .await
            .map_err(|e| self.error(e))?;
        match confirmation {
            Confirmation::Ack(None) => Ok(()),
            Confirmation::Ack(Some(_)) => Err(self.error("no queue took the message")),
            Confirmation::Nack(_) => Err(self.error("the broker rejected the message")),
            Confirmation::NotRequested => Err(self.error("the channel gives no confirms")),
        }
    }

    /// Forgets the connection after a request that got no answer.
    async fn reset(&self) {
        if let Ok(mut slot) = self.link.try_lock() {
            *slot = None;
        }
    }
}

impl Queue for RabbitQueue {
    fn publish<'a>(
        &'a self,
        partition_key: &'a str,
        payload: Vec<u8>,
    ) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            match tokio::time::timeout(WRITE_TIMEOUT, self.send(partition_key, &payload)).await {
                Ok(result) => result,
                Err(_) => {
                    self.reset().await;
                    Err(self.error("the write timed out"))
                }
            }
        })
    }

    /// Ready when the broker answers and every required queue exists.
    fn ping(&self) -> BoxFuture<'_, Result<(), QueueError>> {
        Box::pin(async move {
            let check = async {
                let link = self.link().await?;
                self.verify(&link).await
            };
            match tokio::time::timeout(PING_TIMEOUT, check).await {
                Ok(result) => result,
                Err(_) => {
                    self.reset().await;
                    Err(self.error("no answer to the readiness check"))
                }
            }
        })
    }
}
