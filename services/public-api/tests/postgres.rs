//! The key loader against a real Postgres with the admin migrations. Set
//! KURZHAAR_TEST_POSTGRES_URL to a superuser connection string. Without it the tests are
//! skipped, except in CI, where a missing variable fails them.

use kurzhaar_public_api::config::{Config, Secret};
use kurzhaar_public_api::keys::{KeyStore, Refused};
use kurzhaar_public_api::postgres::{self, Settings, STATEMENTS};
use kurzhaar_public_api::system_clock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio_postgres::{Client, NoTls};

static COUNTER: AtomicU64 = AtomicU64::new(0);

async fn connect(url: &str) -> Client {
    let (client, connection) = tokio_postgres::connect(url, NoTls).await.expect("connect");
    tokio::spawn(connection);
    client
}

fn url_for(admin_url: &str, user: &str, database: &str) -> String {
    let c: tokio_postgres::Config = admin_url.parse().unwrap();
    let host = match &c.get_hosts()[0] {
        tokio_postgres::config::Host::Tcp(h) => h.clone(),
        _ => panic!("tcp host expected"),
    };
    format!(
        "postgres://{user}:pw@{host}:{}/{database}",
        c.get_ports()[0]
    )
}

/// A database of its own built by the admin migrations, and a login of the service group.
struct Db {
    admin: Client,
    reader_url: String,
    superuser_url: String,
}

impl Db {
    async fn setup() -> Option<Db> {
        let Ok(admin_url) = std::env::var("KURZHAAR_TEST_POSTGRES_URL") else {
            assert!(
                std::env::var("CI").is_err(),
                "KURZHAAR_TEST_POSTGRES_URL must be set in CI"
            );
            eprintln!("skipped: KURZHAAR_TEST_POSTGRES_URL is not set");
            return None;
        };
        let n = format!(
            "{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let name = format!("kz_api_test_{n}");
        let role = format!("kz_api_reader_{n}");
        let server = connect(&admin_url).await;
        server
            .batch_execute(&format!("CREATE DATABASE {name}"))
            .await
            .unwrap();
        let c: tokio_postgres::Config = admin_url.parse().unwrap();
        let superuser = c.get_user().unwrap().to_string();
        let password = String::from_utf8(c.get_password().unwrap().to_vec()).unwrap();
        let superuser_url =
            url_for(&admin_url, &superuser, &name).replace(":pw@", &format!(":{password}@"));
        let admin = connect(&superuser_url).await;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/admin/api/migrations");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("admin migrations")
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "sql"))
            .collect();
        files.sort();
        for file in files {
            admin
                .batch_execute(&std::fs::read_to_string(file).unwrap())
                .await
                .unwrap();
        }
        admin
            .batch_execute(&format!(
                "CREATE ROLE {role} LOGIN PASSWORD 'pw';
                 GRANT CONNECT ON DATABASE {name} TO {role};
                 GRANT kurzhaar_service_reader TO {role};"
            ))
            .await
            .unwrap();
        Some(Db {
            admin,
            reader_url: url_for(&admin_url, &role, &name),
            superuser_url,
        })
    }
}

fn settings(url: &str, refresh: Duration) -> Settings {
    Settings {
        url: Secret::new(url),
        tls: false,
        refresh,
    }
}

const KEY: &str = "kz_live_0123456789abcdefghijklmnopqrstuv";

async fn eventually(what: &str, check: impl Fn() -> bool) {
    for _ in 0..100 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not happen within five seconds");
}

// verifies: REQ-API-YKTC.S1 (a member of kurzhaar_service_reader loads keys and sites)
// verifies: REQ-AUTH-TNJR.S1 (a revoked key stops working long before 60 seconds)
// verifies: REQ-AUTH-B798.S1 (a key revoked in the database is rejected)
#[tokio::test]
async fn keys_and_sites_follow_the_database() {
    let Some(db) = Db::setup().await else { return };
    db.admin
        .execute(
            "INSERT INTO sites (id, name, timezone) VALUES ('shop', 'Shop', 'Europe/Kyiv')",
            &[],
        )
        .await
        .unwrap();
    db.admin
        .execute(
            "INSERT INTO api_keys (prefix, hash, name, scopes, expires_at)
             VALUES ($1, $2, 'k', '{read:stats}', '2099-01-02T03:04:05Z')",
            &[
                &kurzhaar_auth::prefix(KEY).unwrap(),
                &kurzhaar_auth::hash(KEY).unwrap(),
            ],
        )
        .await
        .unwrap();

    let keys = Arc::new(KeyStore::new());
    let clock = system_clock();
    // A refresh far longer than the test: every change must arrive by notification.
    postgres::start(
        settings(&db.reader_url, Duration::from_secs(3600)),
        Arc::clone(&keys),
        Arc::clone(&clock),
    )
    .await
    .unwrap();
    let record = keys.check(KEY, clock()).expect("loaded at start");
    assert_eq!(record.expires_at.as_deref(), Some("2099-01-02T03:04:05Z"));
    let sites = keys.sites_for(&record, clock()).unwrap();
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].timezone, "Europe/Kyiv");

    db.admin
        .execute("UPDATE sites SET deleted_at = now() WHERE id = 'shop'", &[])
        .await
        .unwrap();
    eventually("the deleted site to disappear", || {
        keys.sites_for(&record, clock()).unwrap().is_empty()
    })
    .await;

    db.admin
        .execute("UPDATE api_keys SET revoked_at = now()", &[])
        .await
        .unwrap();
    eventually("the revoked key to be refused", || {
        keys.check(KEY, clock()).err() == Some(Refused::Invalid)
    })
    .await;
}

#[tokio::test]
async fn a_role_that_can_write_stops_the_start() {
    let Some(db) = Db::setup().await else { return };
    let error = postgres::start(
        settings(&db.superuser_url, Duration::from_secs(30)),
        Arc::new(KeyStore::new()),
        system_clock(),
    )
    .await
    .unwrap_err();
    assert!(error.contains("superuser"), "{error}");
    assert!(!error.contains("postgres://"), "{error}");
}

// verifies: REQ-API-RQEX.S4 (an unreachable Postgres does not stop the start, keys are refused)
#[tokio::test]
async fn an_unreachable_postgres_leaves_the_keys_unavailable() {
    let keys = Arc::new(KeyStore::new());
    let clock = system_clock();
    postgres::start(
        settings("postgres://u:pw@127.0.0.1:1/none", Duration::from_secs(30)),
        Arc::clone(&keys),
        Arc::clone(&clock),
    )
    .await
    .unwrap();
    assert_eq!(keys.check(KEY, clock()).err(), Some(Refused::Unavailable));
}

#[test]
fn nothing_sent_to_postgres_writes() {
    for statement in STATEMENTS {
        for one in statement.split(';') {
            let first = one.split_whitespace().next().unwrap_or("");
            assert!(["SELECT", "LISTEN"].contains(&first), "{one}");
        }
    }
}

// verifies: REQ-API-YKTC.S2 (the connection string stays out of debug output and errors)
#[test]
fn the_connection_string_is_hidden() {
    let config = Config::load(|k| match k {
        "KURZHAAR_PUBLIC_API_POSTGRES_URL" => Some("postgres://u:hunter2@db/kurzhaar".into()),
        "KURZHAAR_PUBLIC_API_CLICKHOUSE_URL" => Some("http://ch:8123".into()),
        "KURZHAAR_PUBLIC_API_CLICKHOUSE_PASSWORD" => Some("hunter2".into()),
        _ => None,
    })
    .unwrap();
    assert!(!format!("{config:?}").contains("hunter2"));
    let error = Config::load(|k| match k {
        "KURZHAAR_PUBLIC_API_POSTGRES_URL" => Some("postgres://u:hunter2@db/kurzhaar".into()),
        "KURZHAAR_PUBLIC_API_LISTEN" => Some("nonsense".into()),
        _ => None,
    })
    .unwrap_err();
    assert!(!error.contains("hunter2"));
}
