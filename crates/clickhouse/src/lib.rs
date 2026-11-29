// spec: REQ-INGEST-C5GW, REQ-INGEST-XS9C
//! ClickHouse client for the consumer: one insert per envelope under a deduplication token
//! (ADR-HB8W). The password never appears in `Debug` output or in errors.

use clickhouse::Row;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// One row of the `events` table. Columns of the table that are not listed here keep their
/// defaults. Field order and names follow the table (`schema/templates/events*.sql`).
#[derive(Debug, Clone, PartialEq, Row, Serialize)]
pub struct EventRow {
    pub site_id: String,
    /// Milliseconds since the Unix epoch (`DateTime64(3, 'UTC')`).
    pub ts: i64,
    #[serde(rename = "type")]
    pub kind: u8,
    pub name: String,
    pub path: String,
    pub title: String,
    pub referrer: String,
    pub country: String,
    pub session_hash: String,
    pub uid_hash: String,
    pub screen: String,
    pub lang: String,
    pub props: Vec<(String, String)>,
    pub visit_id: u64,
    pub browser: String,
    pub browser_major: u16,
    pub os: String,
    pub os_major: u16,
    pub device: String,
    pub bot: bool,
    pub tags: Vec<String>,
    pub utm_source: String,
    pub utm_medium: String,
    pub utm_campaign: String,
    pub utm_term: String,
    pub utm_content: String,
    pub gclid: String,
    pub fbclid: String,
    pub msclkid: String,
    pub ttclid: String,
    pub li_fat_id: String,
    pub twclid: String,
    pub gad_source: String,
    pub dclid: String,
    pub wbraid: String,
    pub gbraid: String,
    pub mc_cid: String,
    pub igshid: String,
    pub engaged_ms: Option<u32>,
    pub scroll_pct: Option<u8>,
    pub lcp_ms: Option<u32>,
    pub inp_ms: Option<u32>,
    pub cls: Option<f32>,
    pub fcp_ms: Option<u32>,
    pub ttfb_ms: Option<u32>,
}

/// The newest visit of one session, read back to rebuild the consumer's state (ADR-RWB4).
#[derive(Debug, Clone, PartialEq, Eq, Row, Deserialize)]
pub struct VisitRow {
    pub site_id: String,
    pub session_hash: String,
    /// Milliseconds since the Unix epoch of the session's newest stored event.
    pub last_ts: i64,
    #[serde(rename = "newest_visit")]
    pub visit_id: u64,
}

#[derive(Clone)]
pub struct Settings {
    pub url: String,
    pub user: Option<String>,
    pub password: Option<String>,
    pub database: String,
    /// Let the server merge many small inserts into large parts (the `raw` sink). The reply
    /// still means the data is stored. ClickHouse cannot deduplicate in dependent materialized
    /// views together with asynchronous inserts (error 344), so the sinks that have rollups
    /// (`api`, `dash`) insert synchronously.
    pub async_insert: bool,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("url", &self.url)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .field("database", &self.database)
            .field("async_insert", &self.async_insert)
            .finish()
    }
}

/// Why an insert failed, in the terms the consumer acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertError {
    /// The server cannot be reached, is overloaded or is not set up: keep the message and retry.
    Unavailable(String),
    /// The server or the client rejected the rows themselves: retrying the same bytes is useless.
    BadData(String),
}

/// Server error codes that mean the data is wrong, not the server: parsing and type errors.
const BAD_DATA_CODES: [u32; 9] = [6, 26, 27, 38, 41, 53, 117, 321, 349];

pub struct Client {
    inner: clickhouse::Client,
    table: String,
}

impl Client {
    pub fn new(settings: &Settings) -> Client {
        let mut inner = clickhouse::Client::default()
            .with_url(&settings.url)
            .with_database(&settings.database);
        inner = if settings.async_insert {
            inner
                .with_setting("async_insert", "1")
                .with_setting("wait_for_async_insert", "1")
                .with_setting("async_insert_deduplicate", "1")
        } else {
            // A repeated token must also stop the rollups from counting twice.
            inner.with_setting("deduplicate_blocks_in_dependent_materialized_views", "1")
        };
        if let Some(user) = &settings.user {
            inner = inner.with_user(user);
        }
        if let Some(password) = &settings.password {
            inner = inner.with_password(password);
        }
        Client {
            inner,
            table: "events".into(),
        }
    }

    /// Inserts all rows in one insert whose deduplication token is `token`. Returns when the
    /// server has stored them (REQ-INGEST-C5GW S3).
    pub async fn insert_events(&self, rows: &[EventRow], token: &str) -> Result<(), InsertError> {
        let client = self
            .inner
            .clone()
            .with_setting("insert_deduplication_token", token);
        let mut insert = client
            .insert::<EventRow>(&self.table)
            .await
            .map_err(classify)?
            .with_timeouts(Some(Duration::from_secs(10)), Some(Duration::from_secs(60)));
        for row in rows {
            insert.write(row).await.map_err(classify)?;
        }
        insert.end().await.map_err(classify)
    }

    /// The newest visit of every session that had an event in the `window_ms` before the newest
    /// event in the table, not before now, so the state is not empty after a long outage
    /// (REQ-INGEST-DX9Z S6). Events without a visit id are ignored.
    pub async fn recent_visits(&self, window_ms: u64) -> Result<Vec<VisitRow>, InsertError> {
        let sql = format!(
            "SELECT site_id, session_hash, \
                    toInt64(toUnixTimestamp64Milli(max(ts))) AS last_ts, \
                    argMax(visit_id, ts) AS newest_visit \
             FROM {} \
             WHERE visit_id != 0 \
               AND ts >= (SELECT max(ts) FROM {}) - toIntervalMillisecond({window_ms}) \
             GROUP BY site_id, session_hash",
            self.table, self.table
        );
        self.inner
            .query(&sql)
            .fetch_all::<VisitRow>()
            .await
            .map_err(classify)
    }

    /// Whether the server answers a trivial query within a few seconds.
    pub async fn ping(&self) -> bool {
        let query = self.inner.query("SELECT 1").fetch_one::<u8>();
        matches!(
            tokio::time::timeout(Duration::from_secs(5), query).await,
            Ok(Ok(1))
        )
    }
}

fn classify(e: clickhouse::error::Error) -> InsertError {
    use clickhouse::error::Error as E;
    let text = hide_secrets(e.to_string());
    match &e {
        E::Custom(_) | E::InvalidUtf8Encoding(_) | E::InvalidTagEncoding(_) => {
            InsertError::BadData(text)
        }
        E::BadResponse(message) => match server_code(message) {
            Some(code) if BAD_DATA_CODES.contains(&code) => InsertError::BadData(text),
            _ => InsertError::Unavailable(text),
        },
        _ => InsertError::Unavailable(text),
    }
}

/// `Code: 27. DB::Exception: ...` → 27.
fn server_code(message: &str) -> Option<u32> {
    let rest = &message[message.find("Code: ")? + "Code: ".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Error texts can carry the request URL; drop anything that looks like credentials in it.
fn hide_secrets(text: String) -> String {
    match (text.find("://"), text.find('@')) {
        (Some(start), Some(at)) if start < at && !text[start..at].contains(char::is_whitespace) => {
            format!("{}://<hidden>@{}", &text[..start], &text[at + 1..])
        }
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_codes_are_read() {
        assert_eq!(
            server_code("Code: 27. DB::Exception: Cannot parse"),
            Some(27)
        );
        assert_eq!(server_code("no code here"), None);
    }

    #[test]
    fn credentials_in_error_text_are_hidden() {
        let t = hide_secrets("error sending request for url http://u:pw@host:8123/".into());
        assert!(!t.contains("pw"), "{t}");
    }

    #[test]
    fn password_is_hidden_in_debug_output() {
        let s = Settings {
            url: "http://h".into(),
            user: Some("u".into()),
            password: Some("pw".into()),
            database: "d".into(),
            async_insert: false,
        };
        assert!(!format!("{s:?}").contains("pw"));
    }
}
