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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    visitors: u64,
    views: u64,
    custom_events: u64,
    visits: u64,
    /// Share of visits with one pageview and no custom event, from 0 to 1.
    bounce_rate: f64,
    avg_visit_duration_ms: u64,
}

async fn summary(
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

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Point {
    /// `YYYY-MM-DD`, or `YYYY-MM-DDTHH:00:00Z` in an hourly series.
    time: String,
    views: u64,
    visitors: u64,
    custom_events: u64,
}

#[derive(Serialize)]
struct Series {
    interval: &'static str,
    points: Vec<Point>,
}

/// Every hour or day of the range has a point; one without events is all zeros.
async fn timeseries(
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

#[derive(Serialize)]
struct Rows<T> {
    rows: Vec<T>,
}

macro_rules! top_list {
    ($name:ident, $query:ident, $row:ty) => {
        async fn $name(
            State(state): State<Arc<AppState>>,
            ConnectInfo(peer): ConnectInfo<SocketAddr>,
            headers: HeaderMap,
            Path(site): Path<String>,
            parameters: Parameters,
        ) -> Result<Json<Rows<$row>>, ApiError> {
            let request = Allowed::new(&state, peer, &headers, site, parameters)?;
            let rows = state
                .queries
                .$query(request.range()?, request.limit()?)
                .await?;
            Ok(Json(Rows { rows }))
        }
    };
}
top_list!(pages, pages, crate::queries::PageRow);
top_list!(entry_pages, entry_pages, crate::queries::VisitPageRow);
top_list!(exit_pages, exit_pages, crate::queries::VisitPageRow);
top_list!(referrers, referrers, crate::queries::ReferrerRow);
top_list!(countries, countries, crate::queries::CountryRow);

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
