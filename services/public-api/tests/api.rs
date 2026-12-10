//! The HTTP behaviour with a controlled clock and a copy of the keys filled by hand.

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use kurzhaar_public_api::config::{ClickHouse, Secret};
use kurzhaar_public_api::keys::{KeyRecord, KeyStore, Site, MAX_AGE_MS};
use kurzhaar_public_api::limits::{
    Concurrency, CONCURRENT_REQUESTS, FAILURES_PER_MINUTE, REQUESTS_PER_MINUTE,
};
use kurzhaar_public_api::queries::Queries;
use kurzhaar_public_api::{router, AppState};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tower::ServiceExt;

const NOW: u64 = 1_800_000_000_000;

/// A well-formed key made of one repeated character.
fn key(c: char) -> String {
    format!("kz_live_{}", c.to_string().repeat(32))
}

fn record(c: char, scopes: &[&str], sites: &[&str]) -> KeyRecord {
    let key = key(c);
    KeyRecord {
        prefix: kurzhaar_auth::prefix(&key).unwrap().into(),
        hash: kurzhaar_auth::hash(&key).unwrap(),
        scopes: scopes.iter().map(|s| s.to_string()).collect(),
        site_ids: sites.iter().map(|s| s.to_string()).collect(),
        expires_at_ms: None,
        expires_at: None,
        revoked: false,
    }
}

fn site(id: &str) -> Site {
    Site {
        id: id.into(),
        name: format!("Site {id}"),
        timezone: "UTC".into(),
    }
}

/// Statistics are tested in `stats.rs`; nothing here reaches ClickHouse.
fn no_clickhouse() -> Queries {
    Queries::new(&ClickHouse {
        url: Secret::new("http://127.0.0.1:1"),
        user: None,
        password: None,
        database: "none".into(),
    })
}

struct Rig {
    state: Arc<AppState>,
    now: Arc<AtomicU64>,
}

impl Rig {
    /// Keys: `a` reads every site, `b` only `beta`, `c` has no read:stats, `r` is revoked,
    /// `e` expired a second ago.
    fn new() -> Rig {
        let keys = Arc::new(KeyStore::new());
        let mut revoked = record('r', &["read:stats"], &[]);
        revoked.revoked = true;
        let mut expired = record('e', &["read:stats"], &[]);
        expired.expires_at_ms = Some(NOW as i64 - 1000);
        keys.replace(
            vec![
                record('a', &["read:stats"], &[]),
                record('b', &["read:stats"], &["beta"]),
                record('c', &["stream:read"], &[]),
                revoked,
                expired,
            ],
            vec![site("beta"), site("alpha")],
            NOW,
        );
        let now = Arc::new(AtomicU64::new(NOW));
        let clock = Arc::clone(&now);
        let state = Arc::new(AppState::new(
            keys,
            no_clickhouse(),
            Vec::new(),
            Arc::new(move || clock.load(Ordering::Relaxed)),
        ));
        Rig { state, now }
    }

    fn advance(&self, ms: u64) {
        self.now.fetch_add(ms, Ordering::Relaxed);
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        authorization: Option<String>,
        source: [u8; 4],
    ) -> (StatusCode, axum::http::HeaderMap, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(a) = authorization {
            request = request.header(header::AUTHORIZATION, a);
        }
        let mut request = request.body(Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from((source, 4000))));
        let response = router(Arc::clone(&self.state))
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, headers, body)
    }

    async fn get(&self, path: &str, c: char) -> (StatusCode, Value) {
        let (status, _, body) = self
            .send(
                Method::GET,
                path,
                Some(format!("Bearer {}", key(c))),
                [10, 0, 0, 1],
            )
            .await;
        (status, body)
    }
}

// verifies: REQ-AUTH-M491.S1 (the validation endpoint reports status, scopes and sites)
#[tokio::test]
async fn a_valid_key_reports_its_status() {
    let (status, body) = Rig::new().get("/v1/key", 'b').await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"status": "active", "prefix": "kz_live_bbbb", "scopes": ["read:stats"],
               "siteIds": ["beta"], "expiresAt": null})
    );
}

// verifies: REQ-API-AG5D.S1 (missing, unknown, revoked and expired keys get the same answer)
// verifies: REQ-AUTH-B798.S1 (a revoked key is rejected with 401)
// verifies: REQ-AUTH-3FX4.S1 (an expired key is rejected with 401)
#[tokio::test]
async fn every_bad_key_gets_the_same_401() {
    let rig = Rig::new();
    let mut wrong_secret = key('a');
    wrong_secret.replace_range(wrong_secret.len() - 1.., "z");
    let cases = [
        None,
        Some("Bearer nonsense".to_string()),
        Some(format!("Basic {}", key('a'))),
        Some(format!("Bearer {}", key('u'))),
        Some(format!("Bearer {wrong_secret}")),
        Some(format!("Bearer {}", key('r'))),
        Some(format!("Bearer {}", key('e'))),
    ];
    for (i, authorization) in cases.into_iter().enumerate() {
        for path in ["/v1/key", "/v1/sites"] {
            let source = [10, 0, 1, i as u8];
            let (status, headers, body) = rig
                .send(Method::GET, path, authorization.clone(), source)
                .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "case {i} {path}");
            assert_eq!(headers[header::WWW_AUTHENTICATE], "Bearer");
            assert_eq!(body["code"], "unauthorized");
        }
    }
}

// verifies: REQ-API-AG5D.S2 (a key in the URL is not accepted)
#[tokio::test]
async fn a_key_in_the_url_is_ignored() {
    let rig = Rig::new();
    for parameter in ["key", "api_key", "token", "access_token"] {
        let path = format!("/v1/key?{parameter}={}", key('a'));
        let (status, _, _) = rig.send(Method::GET, &path, None, [10, 0, 0, 2]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

// verifies: REQ-API-AG5D.S3 (a key without read:stats gets 403)
#[tokio::test]
async fn sites_need_the_read_stats_scope() {
    let rig = Rig::new();
    let (status, body) = rig.get("/v1/sites", 'c').await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
    assert_eq!(rig.get("/v1/key", 'c').await.0, StatusCode::OK);
}

// verifies: REQ-API-M0SM.S1 (a restricted key lists only its site)
// verifies: REQ-API-M0SM.S2 (an unrestricted key lists every site)
#[tokio::test]
async fn a_key_lists_the_sites_it_may_read() {
    let rig = Rig::new();
    let (_, body) = rig.get("/v1/sites", 'b').await;
    assert_eq!(
        body,
        json!({"sites": [{"id": "beta", "name": "Site beta", "timezone": "UTC"}]})
    );
    let (_, body) = rig.get("/v1/sites", 'a').await;
    let ids: Vec<_> = body["sites"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["alpha", "beta"]);
}

// verifies: REQ-API-RQEX.S1 (a copy younger than 60 seconds still serves)
// verifies: REQ-API-RQEX.S2 (an older copy gives 503 and readiness fails)
#[tokio::test]
async fn an_old_copy_of_the_keys_is_not_trusted() {
    let rig = Rig::new();
    rig.advance(MAX_AGE_MS);
    assert_eq!(rig.get("/v1/key", 'a').await.0, StatusCode::OK);
    assert_eq!(rig.get("/readyz", 'a').await.0, StatusCode::OK);
    rig.advance(1);
    let (status, headers, body) = rig
        .send(
            Method::GET,
            "/v1/key",
            Some(format!("Bearer {}", key('a'))),
            [10, 0, 0, 1],
        )
        .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(headers.contains_key(header::RETRY_AFTER));
    assert_eq!(body["code"], "unavailable");
    assert_eq!(
        rig.get("/readyz", 'a').await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(rig.get("/healthz", 'a').await.0, StatusCode::OK);
}

// verifies: REQ-API-RQEX.S4 (nothing loaded yet is 503, not 401)
#[tokio::test]
async fn nothing_loaded_is_unavailable() {
    let state = Arc::new(AppState::new(
        Arc::new(KeyStore::new()),
        no_clickhouse(),
        Vec::new(),
        Arc::new(|| NOW),
    ));
    let rig = Rig {
        state,
        now: Arc::new(AtomicU64::new(NOW)),
    };
    assert_eq!(
        rig.get("/v1/key", 'a').await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

// verifies: REQ-API-2FME.S1 (the 601st request of a minute is refused, other keys are not)
#[tokio::test]
async fn one_key_has_a_request_limit() {
    let rig = Rig::new();
    for _ in 0..REQUESTS_PER_MINUTE {
        assert_eq!(rig.get("/v1/key", 'a').await.0, StatusCode::OK);
    }
    let (status, headers, _) = rig
        .send(
            Method::GET,
            "/v1/key",
            Some(format!("Bearer {}", key('a'))),
            [10, 0, 0, 1],
        )
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.contains_key(header::RETRY_AFTER));
    assert_eq!(rig.get("/v1/key", 'b').await.0, StatusCode::OK);
    rig.advance(1000);
    assert_eq!(rig.get("/v1/key", 'a').await.0, StatusCode::OK);
}

// verifies: REQ-API-2FME.S2 (an eleventh request at the same time is refused)
#[test]
fn one_key_has_a_concurrency_limit() {
    let concurrency = Concurrency::default();
    let mut held: Vec<_> = (0..CONCURRENT_REQUESTS)
        .map(|_| concurrency.enter("kz_live_aaaa").expect("a free place"))
        .collect();
    assert!(concurrency.enter("kz_live_aaaa").is_none());
    assert!(concurrency.enter("kz_live_bbbb").is_some());
    held.pop();
    assert!(concurrency.enter("kz_live_aaaa").is_some());
}

// verifies: REQ-AUTH-74ZF.S1 (many invalid keys from one source are throttled)
#[tokio::test]
async fn guessing_from_one_address_is_throttled() {
    let rig = Rig::new();
    let guesser = [10, 9, 9, 9];
    for i in 0..FAILURES_PER_MINUTE {
        let authorization = Some(format!("Bearer kz_live_{i:032}"));
        let (status, _, _) = rig
            .send(Method::GET, "/v1/key", authorization, guesser)
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    // Even a valid key waits, and only from that address.
    let valid = Some(format!("Bearer {}", key('a')));
    let (status, _, _) = rig.send(Method::GET, "/v1/key", valid, guesser).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(rig.get("/v1/key", 'a').await.0, StatusCode::OK);
}

// verifies: REQ-AUTH-74ZF.S1 (guesses at one prefix are throttled without locking out its key)
#[tokio::test]
async fn guessing_at_one_prefix_is_throttled_and_the_real_key_still_works() {
    let rig = Rig::new();
    let guess = |i: u32| Some(format!("Bearer kz_live_aaaa{i:028}"));
    for i in 0..FAILURES_PER_MINUTE {
        let source = [10, 2, 0, i as u8];
        let (status, _, _) = rig.send(Method::GET, "/v1/key", guess(i), source).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = rig
        .send(Method::GET, "/v1/key", guess(99), [10, 2, 1, 1])
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(rig.get("/v1/key", 'a').await.0, StatusCode::OK);
}

// verifies: REQ-API-A46S.S2 (errors are a JSON object with code and message)
#[tokio::test]
async fn unknown_paths_and_methods_use_the_error_shape() {
    let rig = Rig::new();
    for (method, path, expected) in [
        (Method::GET, "/v1/nothing", StatusCode::NOT_FOUND),
        (Method::POST, "/v1/sites", StatusCode::METHOD_NOT_ALLOWED),
    ] {
        let (status, headers, body) = rig.send(method, path, None, [10, 0, 0, 3]).await;
        assert_eq!(status, expected);
        assert!(body["code"].is_string() && body["message"].is_string());
        // Keys must not be used from browser code, so there is no CORS (ADR-12D0).
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }
}
