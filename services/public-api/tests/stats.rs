//! The statistics endpoints against a real ClickHouse (KURZHAAR_TEST_CLICKHOUSE_URL), with the
//! golden datasets of `contracts/golden`, read with an account that can only select.

#[path = "../../../crates/clickhouse/tests/support.rs"]
mod support;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use kurzhaar_public_api::config::{ClickHouse, Secret};
use kurzhaar_public_api::dates::Day;
use kurzhaar_public_api::keys::{KeyRecord, KeyStore, Site};
use kurzhaar_public_api::queries::{Queries, Range, UNIQ};
use kurzhaar_public_api::{router, AppState};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const NOW: u64 = 1_800_000_000_000;
const KEY: &str = "kz_live_0123456789abcdefghijklmnopqrstuv";
const RESTRICTED: &str = "kz_live_ZZZZ456789abcdefghijklmnopqrstuv";

fn record(key: &str, sites: &[&str]) -> KeyRecord {
    KeyRecord {
        prefix: kurzhaar_auth::prefix(key).unwrap().into(),
        hash: kurzhaar_auth::hash(key).unwrap(),
        scopes: vec!["read:stats".into()],
        site_ids: sites.iter().map(|s| s.to_string()).collect(),
        expires_at_ms: None,
        expires_at: None,
        revoked: false,
    }
}

fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn golden(dataset: &str, file: &str) -> String {
    let path = repository()
        .join("contracts/golden")
        .join(dataset)
        .join(file);
    std::fs::read_to_string(path).unwrap()
}

struct Rig {
    state: Arc<AppState>,
    queries: Queries,
}

impl Rig {
    /// An API database with both golden datasets and a user that may only select from it.
    /// `nobody` is a site without any event.
    async fn new() -> Option<Rig> {
        let env = support::env("api").await?;
        for dataset in ["basic", "visits"] {
            let events = golden(dataset, "events.ndjson");
            env.admin
                .query(&format!(
                    "INSERT INTO {}.events SETTINGS date_time_input_format = 'best_effort' \
                     FORMAT JSONEachRow {events}",
                    env.database
                ))
                .execute()
                .await
                .unwrap();
        }
        let user = format!("{}_reader", env.database);
        for statement in [
            format!("CREATE USER {user} IDENTIFIED BY 'reader-password'"),
            format!("GRANT SELECT ON {}.* TO {user}", env.database),
        ] {
            env.admin.query(&statement).execute().await.unwrap();
        }
        let queries = Queries::new(&ClickHouse {
            url: Secret::new(env.url.clone()),
            user: Some(user),
            password: Some(Secret::new("reader-password")),
            database: env.database.clone(),
        });
        let keys = Arc::new(KeyStore::new());
        let sites = ["acme", "other", "vis", "vis2", "nobody"]
            .iter()
            .map(|id| Site {
                id: id.to_string(),
                name: id.to_string(),
                timezone: "UTC".into(),
            })
            .collect();
        keys.replace(
            vec![record(KEY, &[]), record(RESTRICTED, &["acme"])],
            sites,
            NOW,
        );
        let state = Arc::new(AppState::new(
            keys,
            queries.clone(),
            Vec::new(),
            Arc::new(|| NOW),
        ));
        Some(Rig { state, queries })
    }

    async fn get_with(&self, key: &str, path: &str) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .body(Body::empty())
            .unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([10, 0, 0, 1], 4000))));
        let response = router(Arc::clone(&self.state))
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.get_with(KEY, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body
    }
}

/// `[from, to)` of a golden case as the API's first and last day.
fn days(params: &Value) -> (String, String) {
    let date = |name: &str| Day::parse(&params[name].as_str().unwrap()[..10]).unwrap();
    (date("from").to_string(), Day(date("to").0 - 1).to_string())
}

fn number(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

// verifies: REQ-API-QKF2.S1 (the totals equal the golden dataset)
// verifies: REQ-API-QKF2.S2 (the series hold each day's and hour's numbers in time order)
// verifies: REQ-API-GWXX.S1 (every top list equals the golden dataset)
// verifies: REQ-API-GWXX.S2 (a limit bounds the rows)
// verifies: REQ-API-YKTC.S1 (an account that can only select serves every endpoint)
#[tokio::test]
async fn every_golden_case_gives_the_same_numbers_through_the_api() {
    let Some(rig) = Rig::new().await else { return };
    let mut checked = 0;
    for dataset in ["basic", "visits"] {
        let expected: Value = serde_json::from_str(&golden(dataset, "expected.json")).unwrap();
        for case in expected["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let query = case["query"].as_str().unwrap();
            let params = &case["params"];
            let site = params["site"].as_str().unwrap();
            let (from, to) = days(params);
            let mut path = format!("/v1/sites/{site}/stats");
            let rows = case["rows"].as_array().unwrap();
            let range = format!("from={from}&to={to}");
            match query {
                "totals" => {
                    let body = rig.get(&format!("{path}/summary?{range}")).await;
                    assert_eq!(body["views"], rows[0]["views"], "{name}");
                    assert_eq!(body["customEvents"], rows[0]["custom_events"], "{name}");
                    assert_eq!(body["visitors"], rows[0]["visitors"], "{name}");
                }
                "visit_totals" => {
                    let body = rig.get(&format!("{path}/summary?{range}")).await;
                    let visits = number(&rows[0]["visits"]);
                    assert_eq!(number(&body["visits"]), visits, "{name}");
                    let (rate, duration) = match visits {
                        0 => (0.0, 0),
                        n => (
                            number(&rows[0]["bounces"]) as f64 / n as f64,
                            number(&rows[0]["duration_ms"]) / n,
                        ),
                    };
                    assert_eq!(body["bounceRate"].as_f64().unwrap(), rate, "{name}");
                    assert_eq!(number(&body["avgVisitDurationMs"]), duration, "{name}");
                }
                "traffic_by_hour" | "traffic_by_day" => {
                    let hourly = query == "traffic_by_hour";
                    let interval = if hourly { "hour" } else { "day" };
                    let body = rig
                        .get(&format!("{path}/timeseries?{range}&interval={interval}"))
                        .await;
                    let points = body["points"].as_array().unwrap();
                    let days = Day::parse(&to).unwrap().0 - Day::parse(&from).unwrap().0 + 1;
                    assert_eq!(points.len() as i64, days * if hourly { 24 } else { 1 });
                    let times: Vec<_> = points.iter().map(|p| p["time"].as_str()).collect();
                    assert!(times.windows(2).all(|w| w[0] < w[1]), "{name}: order");
                    let with_events: Vec<Value> = points
                        .iter()
                        .filter(|p| number(&p["views"]) + number(&p["customEvents"]) > 0)
                        .cloned()
                        .collect();
                    let wanted: Vec<Value> = rows
                        .iter()
                        .map(|r| {
                            let time = if hourly {
                                format!("{}Z", r["hour"].as_str().unwrap().replace(' ', "T"))
                            } else {
                                r["day"].as_str().unwrap().to_string()
                            };
                            json!({"time": time, "views": r["views"], "visitors": r["visitors"],
                                   "customEvents": r["custom_events"]})
                        })
                        .collect();
                    assert_eq!(with_events, wanted, "{name}");
                }
                list => {
                    path.push_str(match list {
                        "top_pages" => "/pages",
                        "top_referrers" => "/referrers",
                        "top_countries" => "/countries",
                        "entry_pages" => "/entry-pages",
                        "exit_pages" => "/exit-pages",
                        other => panic!("no endpoint for the golden query {other}"),
                    });
                    let limit = &params["limit"];
                    let body = rig.get(&format!("{path}?{range}&limit={limit}")).await;
                    assert_eq!(body["rows"], case["rows"], "{name}");
                }
            }
            checked += 1;
        }
    }
    assert!(checked >= 18, "only {checked} cases ran");
}

// verifies: REQ-API-QKF2.S3 (a range without events is all zeros)
// verifies: REQ-API-G0T1.S1 (one day counts from its first to its last second, in UTC)
#[tokio::test]
async fn empty_ranges_are_zero_and_a_day_is_a_utc_day() {
    let Some(rig) = Rig::new().await else { return };
    let body = rig
        .get("/v1/sites/nobody/stats/summary?from=2026-03-01&to=2026-03-02")
        .await;
    assert_eq!(
        body,
        json!({"visitors": 0, "views": 0, "customEvents": 0, "visits": 0,
               "bounceRate": 0.0, "avgVisitDurationMs": 0})
    );
    // The golden data has views at 23:xx of the first day and 00:xx of the second.
    let first = rig
        .get("/v1/sites/acme/stats/summary?from=2026-03-01&to=2026-03-01")
        .await;
    assert_eq!(first["views"], 8);
    let second = rig
        .get("/v1/sites/acme/stats/summary?from=2026-03-02&to=2026-03-02")
        .await;
    assert_eq!(second["views"], 2);
}

// verifies: REQ-API-G0T1.S2 (a missing, malformed or reversed range is 400)
// verifies: REQ-API-G0T1.S3 (an hourly series over 31 days and a range over 400 days are 400)
// verifies: REQ-API-GWXX.S3 (a limit out of range is 400)
#[tokio::test]
async fn bad_parameters_are_refused() {
    let Some(rig) = Rig::new().await else { return };
    let base = "/v1/sites/acme/stats";
    for query in [
        "summary",
        "summary?from=2026-03-01",
        "summary?to=2026-03-01",
        "summary?from=yesterday&to=2026-03-01",
        "summary?from=2026-02-30&to=2026-03-01",
        "summary?from=2026-03-02&to=2026-03-01",
        "summary?from=2025-01-01&to=2026-02-05",
        "timeseries?from=2026-03-01&to=2026-04-01&interval=hour",
        "timeseries?from=2026-03-01&to=2026-03-02&interval=minute",
        "pages?from=2026-03-01&to=2026-03-02&limit=0",
        "pages?from=2026-03-01&to=2026-03-02&limit=1001",
        "pages?from=2026-03-01&to=2026-03-02&limit=ten",
    ] {
        let (status, body) = rig.get_with(KEY, &format!("{base}/{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(body["code"], "bad_request");
    }
    // The longest ranges that are allowed.
    for query in [
        "summary?from=2025-01-01&to=2026-02-04",
        "timeseries?from=2026-03-01&to=2026-03-31&interval=hour",
        "pages?from=2026-03-01&to=2026-03-02&limit=1000",
    ] {
        rig.get(&format!("{base}/{query}")).await;
    }
}

// verifies: REQ-AUTH-BS03.S1 (a key restricted to one site gets 403 for another)
// verifies: REQ-API-M0SM.S3 (an unknown or deleted site is 404)
#[tokio::test]
async fn a_key_reads_only_its_sites() {
    let Some(rig) = Rig::new().await else { return };
    let range = "from=2026-03-01&to=2026-03-02";
    let summary = |site: &str| format!("/v1/sites/{site}/stats/summary?{range}");
    let (status, _) = rig.get_with(RESTRICTED, &summary("acme")).await;
    assert_eq!(status, StatusCode::OK);
    for site in ["other", "does-not-exist"] {
        let (status, _) = rig.get_with(RESTRICTED, &summary(site)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{site}");
    }
    let (status, _) = rig.get_with(KEY, &summary("does-not-exist")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// verifies: REQ-API-G0T1.S4 (SQL in a parameter or a site id stays a value)
#[tokio::test]
async fn sql_in_a_value_changes_nothing() {
    let Some(rig) = Rig::new().await else { return };
    let (status, _) = rig
        .get_with(
            KEY,
            "/v1/sites/acme/stats/summary?from=2026-03-01'%20OR%201=1--&to=2026-03-02",
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = rig
        .get_with(
            KEY,
            "/v1/sites/acme'%20OR%20'1'='1/stats/summary?from=2026-03-01&to=2026-03-02",
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Even a site id that reached the database would only be compared, not run.
    let totals = rig
        .queries
        .totals(Range {
            site: "acme' OR '1'='1",
            from: Day::parse("2026-03-01").unwrap(),
            to: Day::parse("2026-03-02").unwrap(),
        })
        .await
        .unwrap();
    assert_eq!(totals.views, 0);
}

// verifies: REQ-API-2FME.S3 (a failing query shows no SQL, address or credential)
#[tokio::test]
async fn a_failing_query_says_nothing_about_the_database() {
    let keys = Arc::new(KeyStore::new());
    keys.replace(
        vec![record(KEY, &[])],
        vec![Site {
            id: "acme".into(),
            name: "acme".into(),
            timezone: "UTC".into(),
        }],
        NOW,
    );
    let queries = Queries::new(&ClickHouse {
        url: Secret::new("http://127.0.0.1:1"),
        user: Some("reader".into()),
        password: Some(Secret::new("hunter2")),
        database: "secretdb".into(),
    });
    let rig = Rig {
        state: Arc::new(AppState::new(
            keys,
            queries.clone(),
            Vec::new(),
            Arc::new(|| NOW),
        )),
        queries,
    };
    let (status, body) = rig
        .get_with(
            KEY,
            "/v1/sites/acme/stats/summary?from=2026-03-01&to=2026-03-02",
        )
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let text = body.to_string();
    for secret in ["SELECT", "127.0.0.1", "hunter2", "secretdb"] {
        assert!(!text.contains(secret), "{text}");
    }
}

#[test]
fn the_unique_aggregate_is_the_one_of_the_schema_tool() {
    let render =
        std::fs::read_to_string(repository().join("schema/migrate/src/render.ts")).unwrap();
    assert!(render.contains(&format!("export const UNIQ = '{UNIQ}';")));
}
