// spec: REQ-PRIVACY-0RVD
//! Deleting from one database (ADR-HKV7): find the sessions that had the hash, count what would
//! go, run one `ALTER TABLE ... DELETE`, wait for it and count again.

use crate::audit::ClusterEntry;
use crate::config::ClusterConfig;
use clickhouse::{Client, Row};
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize, Row)]
struct Mutation {
    is_done: u8,
    latest_fail_reason: String,
}

fn client(c: &ClusterConfig) -> Client {
    let mut client = Client::default()
        .with_url(&c.url)
        .with_database(&c.database);
    if let Some(user) = &c.user {
        client = client.with_user(user);
    }
    if let Some(password) = &c.password {
        client = client.with_password(password);
    }
    client
}

/// Error texts can carry the request URL; drop anything that looks like credentials in it.
fn hide(text: String) -> String {
    match (text.find("://"), text.find('@')) {
        (Some(start), Some(at)) if start < at && !text[start..at].contains(char::is_whitespace) => {
            format!("{}://<hidden>@{}", &text[..start], &text[at + 1..])
        }
        _ => text,
    }
}

fn failed(c: &ClusterConfig, before: u64, sessions: u64, error: impl ToString) -> ClusterEntry {
    ClusterEntry {
        cluster: c.name.into(),
        status: "failed".into(),
        sessions,
        rows_before: before,
        rows_after: before,
        error: Some(hide(error.to_string())),
    }
}

/// The sessions of the site that have an event with one of the hashes.
async fn sessions(client: &Client, site: &str, hashes: &[String]) -> Result<Vec<String>, String> {
    client
        .query("SELECT DISTINCT session_hash FROM events WHERE site_id = ? AND uid_hash IN ?")
        .bind(site)
        .bind(hashes)
        .fetch_all::<String>()
        .await
        .map_err(|e| e.to_string())
}

/// What the request removes: events with a hash, and every event of a session that had one.
/// The empty session list is left out, since `IN []` is not valid on every server.
fn condition(sessions: &[String]) -> &'static str {
    if sessions.is_empty() {
        "site_id = ? AND uid_hash IN ?"
    } else {
        "site_id = ? AND (uid_hash IN ? OR session_hash IN ?)"
    }
}

fn bind<'a>(
    q: clickhouse::query::Query,
    site: &'a str,
    hashes: &'a [String],
    sessions: &'a [String],
) -> clickhouse::query::Query {
    let q = q.bind(site).bind(hashes);
    if sessions.is_empty() {
        q
    } else {
        q.bind(sessions)
    }
}

async fn count(
    client: &Client,
    site: &str,
    hashes: &[String],
    sessions: &[String],
) -> Result<u64, String> {
    bind(
        client.query(&format!(
            "SELECT count() FROM events WHERE {}",
            condition(sessions)
        )),
        site,
        hashes,
        sessions,
    )
    .fetch_one::<u64>()
    .await
    .map_err(|e| e.to_string())
}

/// Waits until the mutation tagged with `marker` is done, failed or out of time.
async fn wait(
    client: &Client,
    database: &str,
    marker: &str,
    timeout: Duration,
) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let found = client
            .query(
                "SELECT is_done, latest_fail_reason FROM system.mutations \
                 WHERE database = ? AND table = 'events' AND position(command, ?) > 0",
            )
            .bind(database)
            .bind(marker)
            .fetch_all::<Mutation>()
            .await
            .map_err(|e| e.to_string())?;
        match found.first() {
            Some(m) if m.is_done == 1 => return Ok(()),
            Some(m) if !m.latest_fail_reason.is_empty() => {
                return Err(format!("the mutation failed: {}", m.latest_fail_reason))
            }
            _ => {}
        }
        if started.elapsed() > timeout {
            return Err(format!(
                "the mutation did not finish within {} seconds; it keeps running on the server, run the request again later",
                timeout.as_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

pub async fn erase(
    c: &ClusterConfig,
    site: &str,
    hashes: &[String],
    dry_run: bool,
    request_id: &str,
    timeout: Duration,
) -> ClusterEntry {
    let client = client(c);
    let found = match sessions(&client, site, hashes).await {
        Ok(s) => s,
        Err(e) => return failed(c, 0, 0, e),
    };
    let n_sessions = found.len() as u64;
    let before = match count(&client, site, hashes, &found).await {
        Ok(n) => n,
        Err(e) => return failed(c, 0, n_sessions, e),
    };
    let entry = |status: &str, after: u64| ClusterEntry {
        cluster: c.name.into(),
        status: status.into(),
        sessions: n_sessions,
        rows_before: before,
        rows_after: after,
        error: None,
    };
    if dry_run {
        return entry("dry-run", before);
    }
    if before == 0 {
        return entry("nothing", 0);
    }
    // The request id is part of the statement, so the mutation can be found in system.mutations.
    let marker = format!("erase-{request_id}");
    let delete = format!(
        "ALTER TABLE events DELETE WHERE {} AND ? != ''",
        condition(&found)
    );
    if let Err(e) = bind(client.query(&delete), site, hashes, &found)
        .bind(marker.as_str())
        .execute()
        .await
    {
        return failed(c, before, n_sessions, e);
    }
    if let Err(e) = wait(&client, &c.database, &marker, timeout).await {
        return failed(c, before, n_sessions, e);
    }
    // Look again from the start: sessions and hashes that arrived meanwhile count too.
    let again = match sessions(&client, site, hashes).await {
        Ok(s) => s,
        Err(e) => return failed(c, before, n_sessions, e),
    };
    match count(&client, site, hashes, &again).await {
        Ok(0) => entry("done", 0),
        Ok(left) => failed(
            c,
            before,
            n_sessions,
            format!("{left} matching rows are still there after the mutation"),
        ),
        Err(e) => failed(c, before, n_sessions, e),
    }
}
