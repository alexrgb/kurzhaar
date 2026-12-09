use kurzhaar_collector::config::Config;
use kurzhaar_collector::country::CountryDb;
use kurzhaar_collector::{metrics_router, public_router, refresh_country, system_clock, AppState};
use kurzhaar_core::detect::{CachedDetector, UaparserDetector};
use kurzhaar_queue::MemoryQueue;
use std::net::SocketAddr;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    // spec: REQ-RELEASE-TY1R
    // The release workflow and CI start each image with `--version` as a smoke test.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("collector {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // spec: REQ-ADMIN-Y9T1
    // `collector --healthcheck` asks a running instance on this host for /readyz; images
    // without curl use it as their container health check.
    if std::env::args().nth(1).as_deref() == Some("--healthcheck") {
        std::process::exit(healthcheck());
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .json()
        .init();

    // The file path comes from the first argument or KURZHAAR_COLLECTOR_CONFIG.
    let path = std::env::args()
        .nth(1)
        .or_else(|| std::env::var("KURZHAAR_COLLECTOR_CONFIG").ok());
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

    let public: SocketAddr = config.listen.parse().expect("validated");
    let metrics: SocketAddr = config.metrics_listen.parse().expect("validated");
    let queue: Arc<dyn kurzhaar_queue::Queue> = match (config.queue.as_str(), &config.queue_url) {
        ("redis", Some(url)) => match kurzhaar_queue::redis::RedisQueue::new(
            url.expose(),
            &config.queue_stream_prefix,
            config.queue_shards,
        ) {
            Ok(q) => Arc::new(q),
            Err(e) => fail(&e.to_string()),
        },
        ("kafka", Some(url)) => match kurzhaar_queue::kafka::KafkaQueue::new(
            url.expose(),
            &config.queue_topic,
            &config.queue_sasl_mechanism,
        ) {
            Ok(q) => Arc::new(q),
            Err(e) => fail(&e.to_string()),
        },
        ("rabbitmq", Some(url)) => match kurzhaar_queue::rabbitmq::RabbitQueue::new(
            url.expose(),
            &config.queue_exchange,
            &config.queue_required_queues,
        ) {
            Ok(q) => Arc::new(q),
            Err(e) => fail(&e.to_string()),
        },
        _ => {
            tracing::warn!(
                "using the in-memory queue: accepted batches are not delivered anywhere"
            );
            Arc::new(MemoryQueue::new())
        }
    };
    let detector = match UaparserDetector::builtin() {
        Ok(d) => CachedDetector::new(
            d,
            config.detector_cache_entries,
            std::time::Duration::from_secs(config.detector_cache_seconds),
        ),
        Err(e) => fail(&e),
    };
    if config.postgres_url.is_none() {
        tracing::warn!(
            "salts are kept in memory: sessions are not shared between replicas and restart with the process"
        );
    }
    let country = match &config.country_db {
        Some(path) => match CountryDb::open(path) {
            Ok(db) => Arc::new(db),
            Err(e) => fail(&format!("country_db: {e}")),
        },
        None => {
            tracing::warn!("no country database configured: events carry no country");
            Arc::new(CountryDb::disabled())
        }
    };
    if config.identity_key.is_none() {
        tracing::warn!(
            "no identity key configured: identify ids are dropped (set KURZHAAR_COLLECTOR_IDENTITY_KEY)"
        );
    }
    let postgres = config.postgres_url.clone().map(|url| {
        (
            kurzhaar_collector::postgres::Settings {
                url,
                tls: config.postgres_tls,
                refresh: std::time::Duration::from_secs(config.registry_refresh_seconds),
            },
            config.registry_grace_seconds,
        )
    });
    let state = match AppState::new(config, queue, Arc::new(detector), system_clock()) {
        Ok(s) => Arc::new(s.with_country(country.clone())),
        Err(e) => fail(&e),
    };
    let state = match postgres {
        Some((settings, grace)) => {
            let registry = Arc::new(
                kurzhaar_collector::registry::Registry::loaded_from_postgres(grace * 1000),
            );
            let salts = Arc::new(kurzhaar_collector::session::PgSalts::new(
                state.metrics.salt_fallbacks.clone(),
            ));
            let targets = kurzhaar_collector::postgres::Targets {
                registry: registry.clone(),
                salts: salts.clone(),
                metrics: state.metrics.clone(),
                clock: system_clock(),
            };
            if let Err(e) = kurzhaar_collector::postgres::start(settings, targets).await {
                fail(&format!("postgres: {e}"));
            }
            let mut state = Arc::into_inner(state).expect("state is not shared yet");
            state.registry = registry;
            state.salts = salts;
            Arc::new(state)
        }
        None => state,
    };
    if country.is_enabled() {
        let metrics = state.metrics.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                tick.tick().await;
                refresh_country(&country, &metrics);
            }
        });
    }

    let metrics_app = metrics_router(state.metrics.clone());
    let metrics_listener = tokio::net::TcpListener::bind(metrics)
        .await
        .unwrap_or_else(|e| fail(&format!("metrics_listen: {e}")));
    tokio::spawn(async move {
        let _ = axum::serve(metrics_listener, metrics_app).await;
    });

    let listener = tokio::net::TcpListener::bind(public)
        .await
        .unwrap_or_else(|e| fail(&format!("listen: {e}")));
    tracing::info!(%public, %metrics, "collector started");
    axum::serve(
        listener,
        public_router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .expect("server");
}

fn healthcheck() -> i32 {
    use std::io::{Read, Write};
    let listen =
        std::env::var("KURZHAAR_COLLECTOR_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let port = listen.rsplit(':').next().unwrap_or("8080");
    let Ok(mut stream) = std::net::TcpStream::connect(format!("127.0.0.1:{port}")) else {
        return 1;
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    let request = "GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    if stream.write_all(request.as_bytes()).is_err() {
        return 1;
    }
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    i32::from(!reply.starts_with("HTTP/1.1 200"))
}

fn fail(message: &str) -> ! {
    eprintln!("collector: {message}");
    std::process::exit(1)
}
