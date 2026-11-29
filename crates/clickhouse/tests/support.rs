//! Helpers for the tests that need a real ClickHouse. Set KURZHAAR_TEST_CLICKHOUSE_URL (for
//! example http://127.0.0.1:58123). Without it the tests are skipped, except in CI, where a
//! missing variable fails them. The tables come from the real templates in `schema/`.
#![allow(dead_code)]

use kurzhaar_clickhouse::{Client, EventRow, Settings};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct Env {
    pub url: String,
    pub database: String,
    pub admin: clickhouse::Client,
    /// The `raw` sink inserts asynchronously, the sinks with rollups do not.
    pub async_insert: bool,
}

pub async fn env(target: &str) -> Option<Env> {
    let Ok(url) = std::env::var("KURZHAAR_TEST_CLICKHOUSE_URL") else {
        assert!(
            std::env::var("CI").is_err(),
            "KURZHAAR_TEST_CLICKHOUSE_URL must be set in CI"
        );
        eprintln!("skipped: KURZHAAR_TEST_CLICKHOUSE_URL is not set");
        return None;
    };
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let database = format!("kz_test_{}_{n}", std::process::id());
    let admin = clickhouse::Client::default().with_url(&url);
    admin
        .query(&format!("CREATE DATABASE {database}"))
        .execute()
        .await
        .expect("create the test database");
    let env = Env {
        url,
        database,
        admin,
        async_insert: target == "raw",
    };
    for statement in statements(target, &env.database) {
        env.admin
            .query(&statement)
            .execute()
            .await
            .unwrap_or_else(|e| panic!("{e}: {statement}"));
    }
    Some(env)
}

/// The statements of every template of a target (`raw`, `api`, `dashboard`), as the migration
/// tool renders them.
fn statements(target: &str, database: &str) -> Vec<String> {
    let schema = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema");
    let targets: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(schema.join("targets.json")).unwrap())
            .unwrap();
    let cfg = &targets[target];
    let mut out = Vec::new();
    for name in cfg["templates"].as_array().unwrap() {
        let mut sql = std::fs::read_to_string(
            schema
                .join("templates")
                .join(format!("{}.sql", name.as_str().unwrap())),
        )
        .unwrap()
        .replace("{{database}}", database)
        .replace("{{uniq}}", "uniqCombined64");
        for (k, v) in cfg["params"].as_object().unwrap() {
            sql = sql.replace(&format!("{{{{{k}}}}}"), v.as_str().unwrap());
        }
        let cleaned: String = sql
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        out.extend(
            cleaned
                .split(";\n")
                .map(|s| s.trim().trim_end_matches(';').trim().to_string())
                .filter(|s| !s.is_empty()),
        );
    }
    out
}

impl Env {
    pub fn client(&self) -> Client {
        Client::new(&Settings {
            url: self.url.clone(),
            user: None,
            password: None,
            database: self.database.clone(),
            async_insert: self.async_insert,
        })
    }

    pub async fn count(&self, sql: &str) -> u64 {
        self.admin
            .query(&sql.replace("{db}", &self.database))
            .fetch_one::<u64>()
            .await
            .unwrap()
    }
}

pub fn row(site: &str, session: &str, ts: i64) -> EventRow {
    EventRow {
        site_id: site.into(),
        ts,
        kind: 0,
        name: String::new(),
        path: "/".into(),
        title: String::new(),
        referrer: String::new(),
        country: "DE".into(),
        session_hash: session.into(),
        uid_hash: String::new(),
        screen: String::new(),
        lang: String::new(),
        props: Vec::new(),
        visit_id: 0,
        browser: String::new(),
        browser_major: 0,
        os: String::new(),
        os_major: 0,
        device: String::new(),
        bot: false,
        tags: Vec::new(),
        utm_source: String::new(),
        utm_medium: String::new(),
        utm_campaign: String::new(),
        utm_term: String::new(),
        utm_content: String::new(),
        gclid: String::new(),
        fbclid: String::new(),
        msclkid: String::new(),
        ttclid: String::new(),
        li_fat_id: String::new(),
        twclid: String::new(),
        gad_source: String::new(),
        dclid: String::new(),
        wbraid: String::new(),
        gbraid: String::new(),
        mc_cid: String::new(),
        igshid: String::new(),
        engaged_ms: None,
        scroll_pct: None,
        lcp_ms: None,
        inp_ms: None,
        cls: None,
        fcp_ms: None,
        ttfb_ms: None,
    }
}

/// A time inside the 30 day TTL of the api and dashboard databases.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}
