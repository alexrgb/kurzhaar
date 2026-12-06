// spec: REQ-PRIVACY-0RVD
//! Deletes one person's events from the raw, api and dashboard databases (ADR-HKV7). The tool
//! finds the person by `uid_hash` and removes those events and every event of the sessions that
//! had one, in each database on its own, and keeps an append-only record of the outcome.

pub mod audit;
pub mod cluster;
pub mod config;

use audit::{ClusterEntry, Entry};
use config::Settings;

/// What to delete: one site and the hashes the person may have under any of the keys.
pub struct Request {
    pub site: String,
    pub hashes: Vec<String>,
    pub actor: String,
    pub dry_run: bool,
    /// How many master keys the hashes come from, for the record.
    pub keys_tried: usize,
}

/// 32 lowercase hexadecimal characters, the shape of `uid_hash` (ADR-S32J).
pub fn is_hash(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn request_id() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("the operating system's random generator");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Runs the request in every database, writes the audit line and returns it. The databases are
/// independent: one that fails does not stop the others. Fails before deleting anything if the
/// audit file cannot be written.
pub async fn run(settings: &Settings, request: &Request) -> Result<Entry, String> {
    if request.hashes.is_empty() || !request.hashes.iter().all(|h| is_hash(h)) {
        return Err("the request has no valid hash".into());
    }
    audit::check_writable(&settings.audit_file)?;
    let id = request_id();
    let mut clusters = Vec::new();
    for c in &settings.clusters {
        clusters.push(
            cluster::erase(
                c,
                &request.site,
                &request.hashes,
                request.dry_run,
                &id,
                settings.timeout,
            )
            .await,
        );
    }
    let at_ms = now_ms();
    let entry = Entry {
        request_id: id,
        at: audit::iso(at_ms),
        at_ms,
        actor: request.actor.clone(),
        site: request.site.clone(),
        hash_prefix: request.hashes[0][..8].to_string(),
        keys_tried: request.keys_tried,
        dry_run: request.dry_run,
        clusters,
    };
    audit::append(&settings.audit_file, &entry)?;
    Ok(entry)
}

/// Whether every database ended well.
pub fn succeeded(entry: &Entry) -> bool {
    entry.clusters.iter().all(|c| c.status != "failed")
}

/// The lines the command prints. They hold no id and no hash.
pub fn render(entry: &Entry) -> String {
    let mut out = format!(
        "request {} for site {}{}\n",
        entry.request_id,
        entry.site,
        if entry.dry_run { " (dry run)" } else { "" }
    );
    for ClusterEntry {
        cluster,
        status,
        sessions,
        rows_before,
        rows_after,
        error,
    } in &entry.clusters
    {
        out.push_str(&format!(
            "  {cluster}: {status}; {rows_before} events in {sessions} sessions, {rows_after} left"
        ));
        if let Some(e) = error {
            out.push_str(&format!("; error: {e}"));
        }
        out.push('\n');
    }
    if !entry.dry_run {
        out.push_str("Messages still in the queue or in dead letters are not touched. Run the request again after the queues have drained.\n");
    }
    out
}
