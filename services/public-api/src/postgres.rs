// spec: REQ-API-YKTC, REQ-API-RQEX, REQ-AUTH-TNJR
//! Keeps the copy of the keys and sites current through two views (ADR-12D0). It only reads:
//! `SELECT`, `LISTEN` and a check of its own privileges.

use crate::config::Secret;
use crate::keys::{KeyRecord, KeyStore, Site};
use crate::Clock;
use futures_util::StreamExt;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_postgres::{AsyncMessage, Client, Config, Connection};

/// Time between reloads when no notification arrives.
pub const REFRESH: Duration = Duration::from_secs(30);

/// Everything this module sends to Postgres. A test checks that none of it writes.
pub const STATEMENTS: [&str; 4] = [PRIVILEGES, LISTEN, KEYS, SITES];

const LISTEN: &str = "LISTEN kurzhaar_api_keys; LISTEN kurzhaar_sites";
const KEYS: &str = "SELECT prefix::text, hash::text, scopes, site_ids, \
    (extract(epoch FROM expires_at) * 1000)::bigint, \
    to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
    revoked_at IS NOT NULL \
    FROM service_api_keys";
const SITES: &str = "SELECT id::text, name::text, timezone::text FROM service_sites";
/// Can the role write to or create anything it can see; is it a superuser.
const PRIVILEGES: &str = "SELECT \
    COALESCE((SELECT bool_or(has_table_privilege(c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE')) \
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
        WHERE c.relkind IN ('r','p','v','m','f') \
        AND n.nspname NOT IN ('pg_catalog','information_schema') AND n.nspname !~ '^pg_'), false), \
    COALESCE((SELECT bool_or(has_schema_privilege(n.oid, 'CREATE')) FROM pg_namespace n \
        WHERE n.nspname NOT IN ('pg_catalog','information_schema') AND n.nspname !~ '^pg_'), false) \
        OR has_database_privilege(current_database(), 'CREATE'), \
    COALESCE((SELECT rolsuper FROM pg_roles WHERE rolname = current_user), false)";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const QUERY_TIMEOUT: Duration = Duration::from_secs(15);

pub struct Settings {
    pub url: Secret,
    pub tls: bool,
    pub refresh: Duration,
}

enum OpenError {
    /// The role can do more than read: the service must not run with it.
    Privileges(String),
    Unreachable(String),
}

enum Event {
    Notify,
    Closed,
}

struct Session {
    client: Client,
    events: UnboundedReceiver<Event>,
}

fn tls_config() -> Result<tokio_postgres_rustls::MakeRustlsConnect, String> {
    let mut roots = rustls::RootCertStore::empty();
    for cert in rustls_native_certs::load_native_certs().certs {
        // A certificate the library cannot parse is skipped; the others still count.
        let _ = roots.add(cert);
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| format!("tls: {e}"))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(tokio_postgres_rustls::MakeRustlsConnect::new(config))
}

/// Drives the connection and turns its messages into events.
fn drive<S, T>(mut connection: Connection<S, T>) -> UnboundedReceiver<Event>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    T: tokio_postgres::tls::TlsStream + Unpin + Send + 'static,
{
    let (tx, rx) = unbounded_channel();
    tokio::spawn(async move {
        let mut messages = futures_util::stream::poll_fn(move |cx| connection.poll_message(cx));
        while let Some(message) = messages.next().await {
            match message {
                Ok(AsyncMessage::Notification(_)) => {
                    let _ = tx.send(Event::Notify);
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = tx.send(Event::Closed);
    });
    rx
}

async fn open(settings: &Settings) -> Result<Session, OpenError> {
    let unreachable = |e: tokio_postgres::Error| OpenError::Unreachable(e.to_string());
    let mut config: Config = settings.url.expose().parse().map_err(unreachable)?;
    config.connect_timeout(CONNECT_TIMEOUT);
    let (client, events) = if settings.tls {
        let tls = tls_config().map_err(OpenError::Unreachable)?;
        let (client, connection) = config.connect(tls).await.map_err(unreachable)?;
        (client, drive(connection))
    } else {
        let (client, connection) = config
            .connect(tokio_postgres::NoTls)
            .await
            .map_err(unreachable)?;
        (client, drive(connection))
    };

    let row = client
        .query_one(PRIVILEGES, &[])
        .await
        .map_err(unreachable)?;
    let (can_write, can_create, superuser): (bool, bool, bool) =
        (row.get(0), row.get(1), row.get(2));
    for (found, what) in [
        (superuser, "is a superuser"),
        (can_write, "can write to a table or view"),
        (can_create, "can create objects"),
    ] {
        if found {
            return Err(OpenError::Privileges(format!(
                "the Postgres role {what}; use a login that is a member of kurzhaar_service_reader only"
            )));
        }
    }
    client.batch_execute(LISTEN).await.map_err(unreachable)?;
    Ok(Session { client, events })
}

impl Session {
    /// Reads both views and replaces the copy.
    async fn reload(&self, keys: &KeyStore, clock: &Clock) -> Result<(), String> {
        // The age counts from before the read: a change made during it may be missing.
        let started = clock();
        let load = async {
            let k = self.client.query(KEYS, &[]).await?;
            let s = self.client.query(SITES, &[]).await?;
            Ok::<_, tokio_postgres::Error>((k, s))
        };
        let (key_rows, site_rows) = tokio::time::timeout(QUERY_TIMEOUT, load)
            .await
            .map_err(|_| "the query timed out".to_string())?
            .map_err(|e| e.to_string())?;
        let records = key_rows
            .iter()
            .map(|r| KeyRecord {
                prefix: r.get(0),
                hash: r.get(1),
                scopes: r.get(2),
                site_ids: r.get(3),
                expires_at_ms: r.get(4),
                expires_at: r.get(5),
                revoked: r.get(6),
            })
            .collect();
        let sites = site_rows
            .iter()
            .map(|r| Site {
                id: r.get(0),
                name: r.get(1),
                timezone: r.get(2),
            })
            .collect();
        keys.replace(records, sites, started);
        Ok(())
    }
}

fn failed(what: &str) {
    tracing::error!(reason = what, "cannot read the API keys from Postgres");
}

/// Connects once. A role with write privileges stops the start; an unreachable Postgres does
/// not, requests get 503 until the first load. After that the loader runs in the background.
pub async fn start(settings: Settings, keys: Arc<KeyStore>, clock: Clock) -> Result<(), String> {
    let first = match open(&settings).await {
        Ok(session) => Some(session),
        Err(OpenError::Privileges(e)) => return Err(e),
        Err(OpenError::Unreachable(e)) => {
            failed(&e);
            None
        }
    };
    if let Some(session) = &first {
        if let Err(e) = session.reload(&keys, &clock).await {
            failed(&e);
        }
    }
    tokio::spawn(run(settings, keys, clock, first));
    Ok(())
}

async fn run(settings: Settings, keys: Arc<KeyStore>, clock: Clock, mut session: Option<Session>) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let mut current = match session.take() {
            Some(s) => s,
            None => match open(&settings).await {
                Ok(s) => s,
                Err(OpenError::Privileges(e) | OpenError::Unreachable(e)) => {
                    failed(&e);
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(settings.refresh);
                    continue;
                }
            },
        };
        loop {
            if let Err(e) = current.reload(&keys, &clock).await {
                failed(&e);
                break;
            }
            backoff = Duration::from_secs(1);
            tokio::select! {
                event = current.events.recv() => match event {
                    Some(Event::Notify) => while current.events.try_recv().is_ok() {},
                    Some(Event::Closed) | None => {
                        failed("the connection closed");
                        break;
                    }
                },
                _ = tokio::time::sleep(settings.refresh) => {}
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(settings.refresh);
    }
}
