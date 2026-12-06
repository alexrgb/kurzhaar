// spec: REQ-PRIVACY-0RVD
//! Settings of the erasure tool, all from the environment (ADR-HKV7). Passwords and keys never
//! appear in `Debug` output or in errors.

use kurzhaar_identity::IdentityKey;
use std::path::PathBuf;
use std::time::Duration;

/// One of the three databases, with its own address and account.
#[derive(Clone)]
pub struct ClusterConfig {
    pub name: &'static str,
    pub url: String,
    pub user: Option<String>,
    pub password: Option<String>,
    pub database: String,
}

impl std::fmt::Debug for ClusterConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClusterConfig")
            .field("name", &self.name)
            .field("url", &"<hidden>")
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "<hidden>"))
            .field("database", &self.database)
            .finish()
    }
}

/// The database names of `schema/targets.json`.
const CLUSTERS: [(&str, &str, &str); 3] = [
    ("raw", "RAW", "kurzhaar_raw"),
    ("api", "API", "kurzhaar_api"),
    ("dashboard", "DASHBOARD", "kurzhaar_dashboard"),
];

#[derive(Debug)]
pub struct Settings {
    pub clusters: Vec<ClusterConfig>,
    pub audit_file: PathBuf,
    /// Master keys, current first (ADR-S32J). Empty when the request names a hash.
    pub keys: Vec<IdentityKey>,
    /// How long to wait for one mutation to finish.
    pub timeout: Duration,
}

impl Settings {
    pub fn load(env: impl Fn(&str) -> Option<String>, need_keys: bool) -> Result<Settings, String> {
        let get = |k: &str| env(k).filter(|v| !v.is_empty());
        let audit_file = get("KURZHAAR_ERASE_AUDIT_FILE")
            .ok_or("KURZHAAR_ERASE_AUDIT_FILE must name the audit file; nothing is deleted without a record")?;
        let mut keys = Vec::new();
        if let Some(list) = get("KURZHAAR_ERASE_IDENTITY_KEYS") {
            for (i, part) in list.split(',').enumerate() {
                keys.push(
                    IdentityKey::from_hex(part.trim())
                        .map_err(|e| format!("KURZHAAR_ERASE_IDENTITY_KEYS, key {}: {e}", i + 1))?,
                );
            }
        }
        if need_keys && keys.is_empty() {
            return Err("KURZHAAR_ERASE_IDENTITY_KEYS must hold the master key or keys (current first), or pass --hash".into());
        }
        let clusters = CLUSTERS
            .iter()
            .map(|(name, upper, database)| {
                let own = |suffix: &str| get(&format!("KURZHAAR_ERASE_{upper}_{suffix}"));
                ClusterConfig {
                    name,
                    url: own("URL")
                        .or_else(|| get("CLICKHOUSE_URL"))
                        .unwrap_or_else(|| "http://127.0.0.1:8123".into()),
                    user: own("USER").or_else(|| get("CLICKHOUSE_USER")),
                    password: own("PASSWORD").or_else(|| get("CLICKHOUSE_PASSWORD")),
                    database: own("DATABASE").unwrap_or_else(|| (*database).into()),
                }
            })
            .collect();
        let timeout = match get("KURZHAAR_ERASE_TIMEOUT_SECONDS") {
            Some(v) => Duration::from_secs(
                v.parse::<u64>()
                    .ok()
                    .filter(|s| *s > 0)
                    .ok_or("KURZHAAR_ERASE_TIMEOUT_SECONDS must be a positive number")?,
            ),
            None => Duration::from_secs(3600),
        };
        Ok(Settings {
            clusters,
            audit_file: audit_file.into(),
            keys,
            timeout,
        })
    }
}
