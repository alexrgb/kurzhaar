// spec: REQ-API-QKF2, REQ-API-GWXX, REQ-API-G0T1, REQ-API-M0SM, REQ-AUTH-BS03
//! The statistics endpoints of one site (ADR-12D0).

use crate::dates::Day;
use crate::error::ApiError;
use crate::queries::{Failed, Range};
use crate::{AppState, READ_STATS};
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::OwnedSemaphorePermit;

/// Days one request may cover; an hourly series covers fewer.
pub const MAX_DAYS: i64 = 400;
pub const MAX_HOURLY_DAYS: i64 = 31;
/// Rows of a top list.
pub const DEFAULT_LIMIT: u32 = 10;
pub const MAX_LIMIT: u32 = 1000;

type Parameters = Query<HashMap<String, String>>;

/// A request that may read `site`, with its parameters.
struct Allowed {
    site: String,
    parameters: HashMap<String, String>,
    _permit: OwnedSemaphorePermit,
}

impl Allowed {
    fn new(
        state: &AppState,
        peer: SocketAddr,
        headers: &HeaderMap,
        site: String,
        Query(parameters): Parameters,
    ) -> Result<Allowed, ApiError> {
        let (key, permit) = state.authenticate(peer.ip(), headers)?;
        // A key learns nothing about sites it may not read, not even whether they exist.
        if !key.has_scope(READ_STATS) || !key.may_read_site(&site) {
            return Err(ApiError::Forbidden);
        }
        let sites = state
            .keys
            .sites_for(&key, (state.clock)())
            .map_err(|_| ApiError::Unavailable)?;
        if !sites.iter().any(|s| s.id == site) {
            return Err(ApiError::NotFound);
        }
        Ok(Allowed {
            site,
            parameters,
            _permit: permit,
        })
    }

    fn day(&self, name: &str, problem: &'static str) -> Result<Day, ApiError> {
        self.parameters
            .get(name)
            .and_then(|v| Day::parse(v))
            .ok_or(ApiError::BadRequest(problem))
    }

    fn range(&self) -> Result<Range<'_>, ApiError> {
        let from = self.day("from", "from must be a date, YYYY-MM-DD")?;
        let to = self.day("to", "to must be a date, YYYY-MM-DD")?;
        if to < from {
            return Err(ApiError::BadRequest("to must not be before from"));
        }
        if to.0 - from.0 + 1 > MAX_DAYS {
            return Err(ApiError::BadRequest("a range covers at most 400 days"));
        }
        Ok(Range {
            site: &self.site,
            from,
            to,
        })
    }

    fn limit(&self) -> Result<u32, ApiError> {
        match self.parameters.get("limit") {
            None => Ok(DEFAULT_LIMIT),
            Some(v) => v
                .parse()
                .ok()
                .filter(|n| (1..=MAX_LIMIT).contains(n))
                .ok_or(ApiError::BadRequest(
                    "limit must be a number from 1 to 1000",
                )),
        }
    }
}

impl From<Failed> for ApiError {
    fn from(_: Failed) -> ApiError {
        ApiError::QueryFailed
    }
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    /// Distinct daily visitors: a returning person counts once per day.
    visitors: u64,
    views: u64,
    custom_events: u64,
    visits: u64,
    /// Share of visits with one pageview and no custom event, from 0 to 1.
    bounce_rate: f64,
    avg_visit_duration_ms: u64,
}

/// Totals of a site: visitors, views, visits, bounce rate and visit duration.
#[utoipa::path(
    get,
    path = "/v1/sites/{site}/stats/summary",
    tag = "statistics",
    params(
        ("site" = String, Path, description = "Site id"),
        ("from" = String, Query, description = "First day, YYYY-MM-DD, UTC"),
        ("to" = String, Query, description = "Last day, included, YYYY-MM-DD, UTC; at most 400 days"),
    ),
    responses(
        (status = 200, body = Summary),
        (status = 400, body = crate::error::Body, description = "A parameter is missing or wrong"),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key may not read this site"),
        (status = 404, body = crate::error::Body, description = "No such site"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 502, body = crate::error::Body, description = "The statistics could not be read"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn summary(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(site): Path<String>,
    parameters: Parameters,
) -> Result<Json<Summary>, ApiError> {
    let request = Allowed::new(&state, peer, &headers, site, parameters)?;
    let range = request.range()?;
    let totals = state.queries.totals(range).await?;
    let visits = state.queries.visit_totals(range).await?;
    let (bounce_rate, avg) = match visits.visits {
        0 => (0.0, 0),
        n => (
            visits.bounces as f64 / n as f64,
            u64::try_from(visits.duration_ms).unwrap_or(0) / n,
        ),
    };
    Ok(Json(Summary {
        visitors: totals.visitors,
        views: totals.views,
        custom_events: totals.custom_events,
        visits: visits.visits,
        bounce_rate,
        avg_visit_duration_ms: avg,
    }))
}

#[derive(Serialize, Default, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Point {
    /// `YYYY-MM-DD`, or `YYYY-MM-DDTHH:00:00Z` in an hourly series.
    time: String,
    views: u64,
    visitors: u64,
    custom_events: u64,
}

#[derive(Serialize, utoipa::ToSchema)]
pub(crate) struct Series {
    /// `day` or `hour`.
    #[schema(value_type = String)]
    interval: &'static str,
    points: Vec<Point>,
}

/// Views, visitors and custom events per day or hour. Every day or hour of the range has a point.
#[utoipa::path(
    get,
    path = "/v1/sites/{site}/stats/timeseries",
    tag = "statistics",
    params(
        ("site" = String, Path, description = "Site id"),
        ("from" = String, Query, description = "First day, YYYY-MM-DD, UTC"),
        ("to" = String, Query, description = "Last day, included, YYYY-MM-DD, UTC; at most 400 days"),
        ("interval" = Option<String>, Query, description = "`day` (default) or `hour`; an hourly series covers at most 31 days"),
    ),
    responses(
        (status = 200, body = Series),
        (status = 400, body = crate::error::Body, description = "A parameter is missing or wrong"),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key may not read this site"),
        (status = 404, body = crate::error::Body, description = "No such site"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 502, body = crate::error::Body, description = "The statistics could not be read"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn timeseries(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(site): Path<String>,
    parameters: Parameters,
) -> Result<Json<Series>, ApiError> {
    let request = Allowed::new(&state, peer, &headers, site, parameters)?;
    let range = request.range()?;
    let days = range.from.0..=range.to.0;
    match request.parameters.get("interval").map(String::as_str) {
        None | Some("day") => {
            let mut found: HashMap<i64, Point> = state
                .queries
                .by_day(range)
                .await?
                .into_iter()
                .map(|r| {
                    let point = Point {
                        time: String::new(),
                        views: r.views,
                        visitors: r.visitors,
                        custom_events: r.custom_events,
                    };
                    (i64::from(r.day), point)
                })
                .collect();
            let points = days
                .map(|d| Point {
                    time: Day(d).to_string(),
                    ..found.remove(&d).unwrap_or_default()
                })
                .collect();
            Ok(Json(Series {
                interval: "day",
                points,
            }))
        }
        Some("hour") => {
            if range.to.0 - range.from.0 + 1 > MAX_HOURLY_DAYS {
                return Err(ApiError::BadRequest(
                    "an hourly series covers at most 31 days",
                ));
            }
            let mut found: HashMap<i64, Point> = state
                .queries
                .by_hour(range)
                .await?
                .into_iter()
                .map(|r| {
                    let point = Point {
                        time: String::new(),
                        views: r.views,
                        visitors: r.visitors,
                        custom_events: r.custom_events,
                    };
                    (i64::from(r.hour) / 3600, point)
                })
                .collect();
            let points = days
                .flat_map(|d| (0..24).map(move |h| (d, h)))
                .map(|(d, h)| Point {
                    time: format!("{}T{h:02}:00:00Z", Day(d)),
                    ..found.remove(&(d * 24 + h)).unwrap_or_default()
                })
                .collect();
            Ok(Json(Series {
                interval: "hour",
                points,
            }))
        }
        Some(_) => Err(ApiError::BadRequest("interval must be hour or day")),
    }
}

#[derive(Serialize, utoipa::ToSchema)]
pub(crate) struct Rows<T> {
    rows: Vec<T>,
}

/// Top pages by views.
#[utoipa::path(
    get,
    path = "/v1/sites/{site}/stats/pages",
    tag = "statistics",
    params(
        ("site" = String, Path, description = "Site id"),
        ("from" = String, Query, description = "First day, YYYY-MM-DD, UTC"),
        ("to" = String, Query, description = "Last day, included, YYYY-MM-DD, UTC; at most 400 days"),
        ("limit" = Option<u32>, Query, description = "Rows to return, 1 to 1000; 10 by default"),
    ),
    responses(
        (status = 200, body = Rows<crate::queries::PageRow>),
        (status = 400, body = crate::error::Body, description = "A parameter is missing or wrong"),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key may not read this site"),
        (status = 404, body = crate::error::Body, description = "No such site"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 502, body = crate::error::Body, description = "The statistics could not be read"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn pages(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(site): Path<String>,
    parameters: Parameters,
) -> Result<Json<Rows<crate::queries::PageRow>>, ApiError> {
    let request = Allowed::new(&state, peer, &headers, site, parameters)?;
    let rows = state
        .queries
        .pages(request.range()?, request.limit()?)
        .await?;
    Ok(Json(Rows { rows }))
}

/// Top entry pages: the first page of a visit.
#[utoipa::path(
    get,
    path = "/v1/sites/{site}/stats/entry-pages",
    tag = "statistics",
    params(
        ("site" = String, Path, description = "Site id"),
        ("from" = String, Query, description = "First day, YYYY-MM-DD, UTC"),
        ("to" = String, Query, description = "Last day, included, YYYY-MM-DD, UTC; at most 400 days"),
        ("limit" = Option<u32>, Query, description = "Rows to return, 1 to 1000; 10 by default"),
    ),
    responses(
        (status = 200, body = Rows<crate::queries::VisitPageRow>),
        (status = 400, body = crate::error::Body, description = "A parameter is missing or wrong"),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key may not read this site"),
        (status = 404, body = crate::error::Body, description = "No such site"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 502, body = crate::error::Body, description = "The statistics could not be read"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn entry_pages(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(site): Path<String>,
    parameters: Parameters,
) -> Result<Json<Rows<crate::queries::VisitPageRow>>, ApiError> {
    let request = Allowed::new(&state, peer, &headers, site, parameters)?;
    let rows = state
        .queries
        .entry_pages(request.range()?, request.limit()?)
        .await?;
    Ok(Json(Rows { rows }))
}

/// Top exit pages: the last page of a visit.
#[utoipa::path(
    get,
    path = "/v1/sites/{site}/stats/exit-pages",
    tag = "statistics",
    params(
        ("site" = String, Path, description = "Site id"),
        ("from" = String, Query, description = "First day, YYYY-MM-DD, UTC"),
        ("to" = String, Query, description = "Last day, included, YYYY-MM-DD, UTC; at most 400 days"),
        ("limit" = Option<u32>, Query, description = "Rows to return, 1 to 1000; 10 by default"),
    ),
    responses(
        (status = 200, body = Rows<crate::queries::VisitPageRow>),
        (status = 400, body = crate::error::Body, description = "A parameter is missing or wrong"),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key may not read this site"),
        (status = 404, body = crate::error::Body, description = "No such site"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 502, body = crate::error::Body, description = "The statistics could not be read"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn exit_pages(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(site): Path<String>,
    parameters: Parameters,
) -> Result<Json<Rows<crate::queries::VisitPageRow>>, ApiError> {
    let request = Allowed::new(&state, peer, &headers, site, parameters)?;
    let rows = state
        .queries
        .exit_pages(request.range()?, request.limit()?)
        .await?;
    Ok(Json(Rows { rows }))
}

/// Top external referrers by views.
#[utoipa::path(
    get,
    path = "/v1/sites/{site}/stats/referrers",
    tag = "statistics",
    params(
        ("site" = String, Path, description = "Site id"),
        ("from" = String, Query, description = "First day, YYYY-MM-DD, UTC"),
        ("to" = String, Query, description = "Last day, included, YYYY-MM-DD, UTC; at most 400 days"),
        ("limit" = Option<u32>, Query, description = "Rows to return, 1 to 1000; 10 by default"),
    ),
    responses(
        (status = 200, body = Rows<crate::queries::ReferrerRow>),
        (status = 400, body = crate::error::Body, description = "A parameter is missing or wrong"),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key may not read this site"),
        (status = 404, body = crate::error::Body, description = "No such site"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 502, body = crate::error::Body, description = "The statistics could not be read"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn referrers(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(site): Path<String>,
    parameters: Parameters,
) -> Result<Json<Rows<crate::queries::ReferrerRow>>, ApiError> {
    let request = Allowed::new(&state, peer, &headers, site, parameters)?;
    let rows = state
        .queries
        .referrers(request.range()?, request.limit()?)
        .await?;
    Ok(Json(Rows { rows }))
}

/// Top countries by views.
#[utoipa::path(
    get,
    path = "/v1/sites/{site}/stats/countries",
    tag = "statistics",
    params(
        ("site" = String, Path, description = "Site id"),
        ("from" = String, Query, description = "First day, YYYY-MM-DD, UTC"),
        ("to" = String, Query, description = "Last day, included, YYYY-MM-DD, UTC; at most 400 days"),
        ("limit" = Option<u32>, Query, description = "Rows to return, 1 to 1000; 10 by default"),
    ),
    responses(
        (status = 200, body = Rows<crate::queries::CountryRow>),
        (status = 400, body = crate::error::Body, description = "A parameter is missing or wrong"),
        (status = 401, body = crate::error::Body, description = "No valid key"),
        (status = 403, body = crate::error::Body, description = "The key may not read this site"),
        (status = 404, body = crate::error::Body, description = "No such site"),
        (status = 429, body = crate::error::Body, description = "Too many requests"),
        (status = 502, body = crate::error::Body, description = "The statistics could not be read"),
        (status = 503, body = crate::error::Body, description = "Keys cannot be checked right now"),
    )
)]
pub(crate) async fn countries(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(site): Path<String>,
    parameters: Parameters,
) -> Result<Json<Rows<crate::queries::CountryRow>>, ApiError> {
    let request = Allowed::new(&state, peer, &headers, site, parameters)?;
    let rows = state
        .queries
        .countries(request.range()?, request.limit()?)
        .await?;
    Ok(Json(Rows { rows }))
}

pub(crate) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/sites/{site}/stats/summary", get(summary))
        .route("/v1/sites/{site}/stats/timeseries", get(timeseries))
        .route("/v1/sites/{site}/stats/pages", get(pages))
        .route("/v1/sites/{site}/stats/entry-pages", get(entry_pages))
        .route("/v1/sites/{site}/stats/exit-pages", get(exit_pages))
        .route("/v1/sites/{site}/stats/referrers", get(referrers))
        .route("/v1/sites/{site}/stats/countries", get(countries))
}
