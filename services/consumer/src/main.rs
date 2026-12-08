use kurzhaar_consumer::clickhouse_store::ClickhouseStore;
use kurzhaar_consumer::config::Config;
use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{self, Settings};
use kurzhaar_consumer::store::{DiscardStore, Store};
use kurzhaar_queue::kafka_consumer::{KafkaConsumer, KafkaConsumerConfig};
use kurzhaar_queue::rabbitmq_consumer::{RabbitConsumer, RabbitConsumerConfig};
use kurzhaar_queue::redis_consumer::{ConsumerConfig, RedisConsumer};
use kurzhaar_queue::{Consumer, QueueError};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

#[tokio::main]
async fn main() {
    // spec: REQ-RELEASE-TY1R
    // The release workflow and CI start each image with `--version` as a smoke test.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("consumer {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .json()
        .init();

    // `consumer --healthcheck` asks a running instance on this host for /healthz; images
    // without curl use it as their container health check.
    if std::env::args().nth(1).as_deref() == Some("--healthcheck") {
        std::process::exit(healthcheck());
    }

    // The file path comes from the first argument or KURZHAAR_CONSUMER_CONFIG.
    let path = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("KURZHAAR_CONSUMER_CONFIG").ok());
    let file = path
        .as_deref()
        .map(|p| std::fs::read_to_string(p).map_err(|e| format!("cannot read {p}: {e}")));
    let file = match file.transpose() {
        Ok(f) => f,
        Err(e) => fail(&e),
    };
    let config = match Config::load(file.as_deref(), |k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => fail(&e),
    };

    let store: Arc<dyn Store> = match config.store.as_str() {
        "discard" => {
            tracing::warn!("store `discard`: events are read and thrown away; development only");
            Arc::new(DiscardStore)
        }
        _ => {
            let settings = match config.clickhouse_settings() {
                Ok(s) => s,
                Err(e) => fail(&e),
            };
            tracing::info!(database = %settings.database, async_insert = settings.async_insert, "inserting into ClickHouse");
            Arc::new(ClickhouseStore::new(kurzhaar_clickhouse::Client::new(
                &settings,
            )))
        }
    };
    let url = config.queue_url.as_ref().expect("validated").expose();
    let consumer: Arc<dyn Consumer> = match queue(&config, url) {
        Ok(c) => c,
        Err(e) => fail(&e.to_string()),
    };

    let metrics = Arc::new(Metrics::new(&config.sink));
    let (stop_tx, stop) = watch::channel(false);
    let listener = tokio::net::TcpListener::bind(&config.listen)
        .await
        .unwrap_or_else(|e| fail(&format!("listen: {e}")));
    let app = kurzhaar_consumer::http::router(metrics.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    tokio::spawn(runner::watch_health(
        consumer.clone(),
        store.clone(),
        metrics.clone(),
        Duration::from_secs(5),
        stop.clone(),
    ));
    tokio::spawn(runner::retain(
        consumer.clone(),
        Duration::from_secs(config.retention_hours * 3600),
        Duration::from_secs(60),
        stop.clone(),
    ));

    let settings = Settings {
        batch_size: config.batch_size,
        max_unacked: config.max_unacked,
        block: Duration::from_millis(config.batch_wait_ms),
        concurrency: config.insert_concurrency,
        retry_min: Duration::from_millis(500),
        retry_max: Duration::from_secs(30),
    };
    tracing::info!(sink = %config.sink, listen = %config.listen, "consumer started");
    let work = tokio::spawn(runner::run(consumer, store, settings, metrics, stop));
    stop_signal().await;
    tracing::info!("stopping: finishing the inserts in flight");
    let _ = stop_tx.send(true);
    let _ = work.await;
}

/// Waits for an interrupt or, on Unix, for the termination signal a container runtime sends, so
/// that a stop finishes the batch and releases the shards.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn queue(config: &Config, url: &str) -> Result<Arc<dyn Consumer>, QueueError> {
    if config.queue == "kafka" {
        let consumer = KafkaConsumer::new(
            url,
            KafkaConsumerConfig {
                topic: config.queue_topic.clone(),
                group: config.group(),
                dead_topic: config.dead_topic(),
                sasl_mechanism: config.queue_sasl_mechanism.clone(),
                max_unacked: config.max_unacked,
                redeliver_after: kurzhaar_queue::kafka_consumer::REDELIVER_AFTER,
            },
        )?;
        return Ok(Arc::new(consumer));
    }
    if config.queue == "rabbitmq" {
        let consumer = RabbitConsumer::new(
            url,
            RabbitConsumerConfig {
                queue: config.rabbit_queue(),
                dead_queue: config.rabbit_dead_queue(),
                max_unacked: config.max_unacked,
                redeliver_after: kurzhaar_queue::rabbitmq_consumer::REDELIVER_AFTER,
            },
        )?;
        return Ok(Arc::new(consumer));
    }
    let consumer = RedisConsumer::new(
        url,
        ConsumerConfig {
            prefix: config.queue_stream_prefix.clone(),
            shards: config.queue_shards,
            group: config.group(),
            consumer: instance_name(),
            dead_stream: config.dead_stream(),
            lease_ttl: kurzhaar_queue::redis_consumer::LEASE_TTL,
        },
    )?;
    Ok(Arc::new(consumer))
}

/// Host, process id and a random part, so two instances never share a name (ADR-HB8W).
fn instance_name() -> String {
    let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "host".into());
    let mut random = [0u8; 4];
    getrandom::fill(&mut random).expect("random bytes");
    let random: String = random.iter().map(|b| format!("{b:02x}")).collect();
    format!("{host}-{}-{random}", std::process::id())
}

fn healthcheck() -> i32 {
    use std::io::{Read, Write};
    let listen =
        std::env::var("KURZHAAR_CONSUMER_LISTEN").unwrap_or_else(|_| "127.0.0.1:9091".into());
    let port = listen.rsplit(':').next().unwrap_or("9091");
    let Ok(mut stream) = std::net::TcpStream::connect(format!("127.0.0.1:{port}")) else {
        return 1;
    };
    let timeout = Some(std::time::Duration::from_secs(3));
    let _ = stream.set_read_timeout(timeout);
    let request = "GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    if stream.write_all(request.as_bytes()).is_err() {
        return 1;
    }
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    i32::from(!reply.starts_with("HTTP/1.1 200"))
}

fn fail(message: &str) -> ! {
    eprintln!("consumer: {message}");
    std::process::exit(1)
}
