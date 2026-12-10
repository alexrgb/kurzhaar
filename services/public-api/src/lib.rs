// spec: REQ-API-AG5D, REQ-API-M0SM, REQ-API-2FME, REQ-AUTH-M491, REQ-AUTH-74ZF
//! The public API (ADR-12D0): read-only, authenticated with API keys.

pub mod config;
pub mod dates;
pub mod error;
pub mod keys;
pub mod limits;
pub mod openapi;
pub mod postgres;
pub mod queries;
pub(crate) mod stats;

use crate::error::ApiError;
use crate::keys::{KeyRecord, KeyStore, Refused, Site};
use crate::limits::{Buckets, Concurrency, FAILURES_PER_MINUTE, REQUESTS_PER_MINUTE};
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use ipnet::IpNet;
use kurzhaar_core::clientip;
use serde::Serialize;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::OwnedSemaphorePermit;

/// The scope that sites and statistics need.
pub const READ_STATS: &str = "read:stats";

/// Milliseconds since the Unix epoch; tests control it.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    })
}

pub struct AppState {
    pub keys: Arc<KeyStore>,
    pub clock: Clock,
    pub queries: queries::Queries,
    trusted: Vec<IpNet>,
    requests: Buckets<String>,
    concurrency: Concurrency,
    failed_by_source: Buckets<IpAddr>,
    failed_by_prefix: Buckets<String>,
}

impl AppState {
    pub fn new(
        keys: Arc<KeyStore>,
        queries: queries::Queries,
        trusted: Vec<IpNet>,
        clock: Clock,
    ) -> AppState {
        AppState {
            queries,
            keys,
            clock,
            trusted,
            requests: Buckets::per_minute(REQUESTS_PER_MINUTE),
            concurrency: Concurrency::default(),
            failed_by_source: Buckets::per_minute(FAILURES_PER_MINUTE),
            failed_by_prefix: Buckets::per_minute(FAILURES_PER_MINUTE),
        }
    }

    /// Checks the key of a request and counts it against the key's limits. The permit must
    /// live as long as the request is being served.
    pub fn authenticate(
        &self,
        peer: IpAddr,
        headers: &HeaderMap,
    ) -> Result<(Arc<KeyRecord>, OwnedSemaphorePermit), ApiError> {
        let now = (self.clock)();
        let forwarded = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok());
        // Used in memory only, never logged or stored.
        let source = clientip::resolve(peer, forwarded, &self.trusted);
        self.failed_by_source
            .peek(&source, now)
            .map_err(|retry_after| ApiError::TooManyRequests { retry_after })?;
        let key = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or("");
        let record = match self.keys.check(key, now) {
            Ok(record) => record,
            Err(Refused::Unavailable) => return Err(ApiError::Unavailable),
            Err(Refused::Invalid) => {
                let _ = self.failed_by_source.take(&source, now);
                // Only failures count against a prefix, so guessing cannot lock out the
                // owner of the real key.
                if let Some(prefix) = kurzhaar_auth::prefix(key) {
                    self.failed_by_prefix
                        .take(&prefix.to_string(), now)
                        .map_err(|retry_after| ApiError::TooManyRequests { retry_after })?;
                }
                return Err(ApiError::Unauthorized);
            }
        };
        self.requests
            .take(&record.prefix, now)
            .map_err(|retry_after| ApiError::TooManyRequests { retry_after })?;
        let permit = self
            .concurrency
            .enter(&record.prefix)
            .ok_or(ApiError::TooManyRequests { retry_after: 1 })?;
        Ok((record, permit))
    }
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KeyStatus {
    /// Always `active`: any other key gets 401.
    #[schema(value_type = String, example = "active")]
    status: &'static str,
    prefix: String,
    scopes: Vec<String>,
    /// Empty means every site.
    site_ids: Vec<String>,
    expires_at: Option<String>,
}

/// Reports the key used: status, scopes, sites and expiry.
#[utoipa::path(
    get,
    path = "/v1/key",
    tag = "key",
    responses(
        (status = 200, body = KeyStatus),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn key_status(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<KeyStatus>, ApiError> {
    let (key, _permit) = state.authenticate(peer.ip(), &headers)?;
    Ok(Json(KeyStatus {
        status: "active",
        prefix: key.prefix.clone(),
        scopes: key.scopes.clone(),
        site_ids: key.site_ids.clone(),
        expires_at: key.expires_at.clone(),
    }))
}

#[derive(Serialize, utoipa::ToSchema)]
pub(crate) struct Sites {
    sites: Vec<Site>,
}

/// Lists the sites the key may read. Needs `read:stats`.
#[utoipa::path(
    get,
    path = "/v1/sites",
    tag = "sites",
    responses(
        (status = 200, body = Sites),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key has no read:stats scope"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn sites(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<Sites>, ApiError> {
    let (key, _permit) = state.authenticate(peer.ip(), &headers)?;
    if !key.has_scope(READ_STATS) {
        return Err(ApiError::Forbidden);
    }
    let sites = state
        .keys
        .sites_for(&key, (state.clock)())
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(Sites { sites }))
}

async fn ready(State(state): State<Arc<AppState>>) -> StatusCode {
    if state.keys.is_fresh((state.clock)()) {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/healthz", get(|| async { StatusCode::OK }))
        .route("/readyz", get(ready))
        .route("/v1/key", get(key_status))
        .route("/v1/sites", get(sites))
        .merge(stats::routes())
        .fallback(|| async { ApiError::NotFound })
        .method_not_allowed_fallback(|| async { ApiError::MethodNotAllowed })
        .with_state(state)
}
