//! Helpers for the tests that need a real RabbitMQ. Set KURZHAAR_TEST_RABBITMQ_URL
//! (amqp://user:password@host:5672/%2f) to an account that may declare. Without it the tests are
//! skipped, except in CI.
#![allow(dead_code)]

use lapin::options::{
    BasicAckOptions, BasicGetOptions, ExchangeDeclareOptions, QueueBindOptions, QueueDeclareOptions,
};
use lapin::types::{AMQPValue, FieldTable};
use lapin::{Channel, Connection, ConnectionProperties, ExchangeKind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct RabbitEnv {
    pub url: String,
    pub exchange: String,
    /// Prefix of the queue names of this test.
    pub prefix: String,
    _connection: Connection,
    pub channel: Channel,
}

pub struct Found {
    pub payload: Vec<u8>,
    pub key: String,
    pub timestamp_ms: i64,
    pub delivery_mode: u8,
}

pub async fn rabbit_env() -> Option<RabbitEnv> {
    let url = match std::env::var("KURZHAAR_TEST_RABBITMQ_URL") {
        Ok(url) => url,
        Err(_) if std::env::var_os("CI").is_some() => {
            panic!("KURZHAAR_TEST_RABBITMQ_URL is not set")
        }
        Err(_) => return None,
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let prefix = format!("kz-t-{nanos}-{}", COUNTER.fetch_add(1, Ordering::Relaxed));
    let connection = Connection::connect(&url, ConnectionProperties::default())
        .await
        .expect("connect to RabbitMQ");
    let channel = connection.create_channel().await.unwrap();
    let exchange = format!("{prefix}-events");
    channel
        .exchange_declare(
            exchange.as_str().into(),
            ExchangeKind::Fanout,
            ExchangeDeclareOptions {
                durable: true,
                ..Default::default()
            },
            FieldTable::default(),
        )
        .await
        .unwrap();
    Some(RabbitEnv {
        url,
        exchange,
        prefix,
        _connection: connection,
        channel,
    })
}

impl RabbitEnv {
    pub fn name(&self, queue: &str) -> String {
        format!("{}-{queue}", self.prefix)
    }

    /// A durable quorum queue, bound to the exchange when asked.
    pub async fn queue(&self, queue: &str, bind: bool, mut arguments: FieldTable) -> String {
        let name = self.name(queue);
        arguments.insert(
            "x-queue-type".into(),
            AMQPValue::LongString("quorum".into()),
        );
        self.channel
            .queue_declare(
                name.as_str().into(),
                QueueDeclareOptions::durable(),
                arguments,
            )
            .await
            .unwrap();
        if bind {
            self.channel
                .queue_bind(
                    name.as_str().into(),
                    self.exchange.as_str().into(),
                    "".into(),
                    QueueBindOptions::default(),
                    FieldTable::default(),
                )
                .await
                .unwrap();
        }
        name
    }

    /// Takes every message that is in the queue now.
    pub async fn drain(&self, queue: &str) -> Vec<Found> {
        let mut out = Vec::new();
        while let Some(message) = self
            .channel
            .basic_get(queue.into(), BasicGetOptions::default())
            .await
            .unwrap()
        {
            let delivery = &message.delivery;
            let headers = delivery.properties.headers().clone().unwrap_or_default();
            let mut found = Found {
                payload: delivery.data.clone(),
                key: String::new(),
                timestamp_ms: 0,
                delivery_mode: delivery.properties.delivery_mode().unwrap_or(0),
            };
            for (name, value) in headers.inner() {
                match (name.as_str(), value) {
                    ("kz-key", AMQPValue::LongString(v)) => {
                        found.key = String::from_utf8_lossy(v.as_bytes()).into_owned()
                    }
                    ("kz-ts-ms", AMQPValue::LongLongInt(v)) => found.timestamp_ms = *v,
                    _ => {}
                }
            }
            delivery.ack(BasicAckOptions::default()).await.unwrap();
            out.push(found);
        }
        out
    }
}

impl RabbitEnv {
    /// A sink queue as the definitions file declares it: quorum, one active consumer, no delivery
    /// limit (given here as an argument, since the tests set no policy), bound to the exchange.
    pub async fn sink_queue(&self, queue: &str) -> String {
        let mut arguments = FieldTable::default();
        arguments.insert("x-single-active-consumer".into(), AMQPValue::Boolean(true));
        arguments.insert("x-delivery-limit".into(), AMQPValue::LongInt(-1));
        self.queue(queue, true, arguments).await
    }
}
