// spec: REQ-PRIVACY-0RVD
//! The audit file: one line of JSON per request, only ever appended to (ADR-HKV7). It holds the
//! outcome and a short prefix of the hash, never the id or the full hash.

use serde::Serialize;
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct ClusterEntry {
    pub cluster: String,
    /// `done`, `nothing`, `dry-run` or `failed`.
    pub status: String,
    pub sessions: u64,
    pub rows_before: u64,
    pub rows_after: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub request_id: String,
    pub at: String,
    pub at_ms: u64,
    pub actor: String,
    pub site: String,
    pub hash_prefix: String,
    pub keys_tried: usize,
    pub dry_run: bool,
    pub clusters: Vec<ClusterEntry>,
}

/// Opens the file for appending, creating it, so a request fails before anything is deleted
/// if the record could not be kept.
pub fn check_writable(path: &Path) -> Result<(), String> {
    open(path).map(|_| ())
}

fn open(path: &Path) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("audit file {}: {e}", path.display()))
}

pub fn append(path: &Path, entry: &Entry) -> Result<(), String> {
    let mut line = serde_json::to_string(entry).map_err(|e| e.to_string())?;
    line.push('\n');
    let mut file = open(path)?;
    file.write_all(line.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("audit file {}: {e}", path.display()))
}

/// `2026-12-07T09:30:00.123Z` from milliseconds since the Unix epoch.
pub fn iso(ms: u64) -> String {
    let (days, rest) = (ms / 86_400_000, ms % 86_400_000);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1_000 % 60,
        rest % 1_000
    )
}

#[cfg(test)]
mod tests {
    use super::iso;

    #[test]
    fn dates_are_written_in_utc() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_800_000_000_123), "2027-01-15T08:00:00.123Z");
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }
}
