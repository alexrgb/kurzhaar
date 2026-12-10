// spec: REQ-API-QKF2, REQ-API-GWXX, REQ-API-2FME, REQ-METRICS-FNX4
//! Runs the query templates of `schema/templates/queries` (ADR-S22Y). No metric is defined
//! here, and values travel as query parameters, never inside the SQL.

use crate::config::ClickHouse;
use crate::dates::Day;
use clickhouse::Row;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The unique-visitor aggregate of the rollups; the same as in `schema/migrate/src/render.ts`.
pub const UNIQ: &str = "uniqCombined64";

/// Limits of every query, enforced by ClickHouse.
const MAX_SECONDS: &str = "10";
const MAX_MEMORY_BYTES: &str = "1000000000";
/// How long we wait for an answer, a little longer than the server may take.
const TIMEOUT: Duration = Duration::from_secs(15);

macro_rules! template {
    ($name:literal) => {
        include_str!(concat!("../../../schema/templates/queries/", $name, ".sql"))
    };
}

#[derive(Debug, Row, Deserialize)]
pub struct Totals {
    pub views: u64,
    pub custom_events: u64,
    pub visitors: u64,
}

#[derive(Debug, Row, Deserialize)]
pub struct VisitTotals {
    pub visits: u64,
    pub bounces: u64,
    pub duration_ms: i64,
}

#[derive(Debug, Row, Deserialize)]
pub struct HourPoint {
    /// Seconds since the Unix epoch.
    pub hour: u32,
    pub views: u64,
    pub custom_events: u64,
    pub visitors: u64,
}

#[derive(Debug, Row, Deserialize)]
pub struct DayPoint {
    /// Days since the Unix epoch.
    pub day: u16,
    pub views: u64,
    pub custom_events: u64,
    pub visitors: u64,
}

macro_rules! view_row {
    ($type:ident, $column:ident) => {
        #[derive(Debug, Row, Serialize, Deserialize, utoipa::ToSchema)]
        pub struct $type {
            pub $column: String,
            pub views: u64,
            pub visitors: u64,
        }
    };
}
view_row!(PageRow, path);
view_row!(ReferrerRow, referrer);
view_row!(CountryRow, country);

#[derive(Debug, Row, Serialize, Deserialize, utoipa::ToSchema)]
pub struct VisitPageRow {
    pub path: String,
    pub visits: u64,
    pub bounces: u64,
}

/// A query did not give an answer. The reason has been logged.
#[derive(Debug)]
pub struct Failed;

/// One site and the days `[from, to]`, both included.
#[derive(Debug, Clone, Copy)]
pub struct Range<'a> {
    pub site: &'a str,
    pub from: Day,
    pub to: Day,
}

#[derive(Clone)]
pub struct Queries {
    client: clickhouse::Client,
    database: String,
}

impl Queries {
    pub fn new(settings: &ClickHouse) -> Queries {
        let mut client = clickhouse::Client::default()
            .with_url(settings.url.expose())
            .with_setting("max_execution_time", MAX_SECONDS)
            .with_setting("max_memory_usage", MAX_MEMORY_BYTES);
        if let Some(user) = &settings.user {
            client = client.with_user(user);
        }
        if let Some(password) = &settings.password {
            client = client.with_password(password.expose());
        }
        Queries {
            client,
            database: settings.database.clone(),
        }
    }

    /// The template with its placeholders filled and its comments dropped.
    pub fn render(&self, template: &str) -> String {
        template
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n")
            .replace("{{database}}", &self.database)
            .replace("{{uniq}}", UNIQ)
    }

    async fn fetch<T>(
        &self,
        template: &str,
        range: Range<'_>,
        limit: Option<u32>,
    ) -> Result<Vec<T>, Failed>
    where
        T: clickhouse::RowOwned + clickhouse::RowRead,
    {
        // The templates take [from, to), so the end is the day after the last one.
        let mut query = self
            .client
            .query(&self.render(template))
            .param("site", range.site)
            .param("from", format!("{} 00:00:00", range.from))
            .param("to", format!("{} 00:00:00", range.to.next()));
        if let Some(limit) = limit {
            query = query.param("limit", limit);
        }
        match tokio::time::timeout(TIMEOUT, query.fetch_all::<T>()).await {
            Ok(Ok(rows)) => Ok(rows),
            Ok(Err(e)) => {
                // A server answer is safe to log; other errors may carry the address.
                match e {
                    clickhouse::error::Error::BadResponse(reason) => {
                        tracing::error!(reason, "a query failed");
                    }
                    _ => tracing::error!("cannot read from ClickHouse"),
                }
                Err(Failed)
            }
            Err(_) => {
                tracing::error!("a query timed out");
                Err(Failed)
            }
        }
    }

    pub async fn totals(&self, range: Range<'_>) -> Result<Totals, Failed> {
        let rows = self.fetch(template!("totals"), range, None).await?;
        rows.into_iter().next().ok_or(Failed)
    }

    pub async fn visit_totals(&self, range: Range<'_>) -> Result<VisitTotals, Failed> {
        let rows = self.fetch(template!("visit_totals"), range, None).await?;
        rows.into_iter().next().ok_or(Failed)
    }

    pub async fn by_hour(&self, range: Range<'_>) -> Result<Vec<HourPoint>, Failed> {
        self.fetch(template!("traffic_by_hour"), range, None).await
    }

    pub async fn by_day(&self, range: Range<'_>) -> Result<Vec<DayPoint>, Failed> {
        self.fetch(template!("traffic_by_day"), range, None).await
    }

    pub async fn pages(&self, range: Range<'_>, limit: u32) -> Result<Vec<PageRow>, Failed> {
        self.fetch(template!("top_pages"), range, Some(limit)).await
    }

    pub async fn referrers(
        &self,
        range: Range<'_>,
        limit: u32,
    ) -> Result<Vec<ReferrerRow>, Failed> {
        self.fetch(template!("top_referrers"), range, Some(limit))
            .await
    }

    pub async fn countries(&self, range: Range<'_>, limit: u32) -> Result<Vec<CountryRow>, Failed> {
        self.fetch(template!("top_countries"), range, Some(limit))
            .await
    }

    pub async fn entry_pages(
        &self,
        range: Range<'_>,
        limit: u32,
    ) -> Result<Vec<VisitPageRow>, Failed> {
        self.fetch(template!("entry_pages"), range, Some(limit))
            .await
    }

    pub async fn exit_pages(
        &self,
        range: Range<'_>,
        limit: u32,
    ) -> Result<Vec<VisitPageRow>, Failed> {
        self.fetch(template!("exit_pages"), range, Some(limit))
            .await
    }
}
