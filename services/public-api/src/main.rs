use kurzhaar_public_api::config::Config;
use kurzhaar_public_api::keys::KeyStore;
use kurzhaar_public_api::queries::Queries;
use kurzhaar_public_api::{postgres, router, system_clock, AppState};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

#[tokio::main]
async fn main() {
    match std::env::args().nth(1).as_deref() {
        // The release workflow and CI start each image with `--version` as a smoke test.
        Some("--version") => {
            println!("public-api {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("openapi") => {
            print!("{}", kurzhaar_public_api::openapi::json());
            return;
        }
        // Images without curl use this as their container health check.
        Some("--healthcheck") => std::process::exit(healthcheck()),
        _ => {}
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .json()
        .init();

    let config = match Config::load(|k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => fail(&e),
    };
    let keys = Arc::new(KeyStore::new());
    let clock = system_clock();
    let settings = postgres::Settings {
        url: config.postgres_url.clone(),
        tls: config.postgres_tls,
        refresh: postgres::REFRESH,
    };
    if let Err(e) = postgres::start(settings, Arc::clone(&keys), Arc::clone(&clock)).await {
        fail(&e);
    }
    let state = Arc::new(AppState::new(
        keys,
        Queries::new(&config.clickhouse),
        config.trusted_proxies.clone(),
        clock,
    ));
    let listener = match tokio::net::TcpListener::bind(config.listen).await {
        Ok(l) => l,
        Err(e) => fail(&format!("cannot listen on {}: {e}", config.listen)),
    };
    tracing::info!(listen = %config.listen, "public API started");
    let served = axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await;
    if let Err(e) = served {
        fail(&e.to_string());
    }
}

fn fail(message: &str) -> ! {
    tracing::error!("{message}");
    eprintln!("public-api: {message}");
    std::process::exit(1);
}

async fn shutdown() {
    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

/// Asks the instance on this host for `/readyz`; 0 when it answers 200.
fn healthcheck() -> i32 {
    let port = std::env::var("KURZHAAR_PUBLIC_API_LISTEN")
        .ok()
        .and_then(|a| a.parse::<SocketAddr>().ok())
        .map_or(8081, |a| a.port());
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let timeout = Duration::from_secs(3);
    let ok = TcpStream::connect_timeout(&address, timeout).and_then(|mut s| {
        s.set_read_timeout(Some(timeout))?;
        s.write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut head = [0u8; 12];
        s.read_exact(&mut head)?;
        Ok(head.ends_with(b"200"))
    });
    i32::from(!matches!(ok, Ok(true)))
}
