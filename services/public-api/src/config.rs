// spec: REQ-API-YKTC
//! Settings, from the environment only.

use ipnet::IpNet;
use std::net::SocketAddr;

const PREFIX: &str = "KURZHAAR_PUBLIC_API_";

/// A value that must not appear in logs.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Secret {
        Secret(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub listen: SocketAddr,
    /// A login that is a member of `kurzhaar_service_reader` only.
    pub postgres_url: Secret,
    /// Connect to Postgres over TLS, verifying the server against the system's roots.
    pub postgres_tls: bool,
    /// Proxy ranges whose `X-Forwarded-For` is believed.
    pub trusted_proxies: Vec<IpNet>,
    pub clickhouse: ClickHouse,
}

/// The API database, read with an account that can only select from it.
#[derive(Debug, Clone)]
pub struct ClickHouse {
    pub url: Secret,
    pub user: Option<String>,
    pub password: Option<Secret>,
    pub database: String,
}

impl Config {
    /// Reads `KURZHAAR_PUBLIC_API_*` through `env`. Errors name the setting, never its value.
    pub fn load(env: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
        let get = |name: &str| env(&format!("{PREFIX}{name}")).filter(|v| !v.is_empty());
        let listen = get("LISTEN")
            .unwrap_or_else(|| "0.0.0.0:8081".into())
            .parse()
            .map_err(|_| format!("{PREFIX}LISTEN is not an address and port"))?;
        let postgres_url = get("POSTGRES_URL")
            .map(Secret::new)
            .ok_or_else(|| format!("{PREFIX}POSTGRES_URL is required"))?;
        let postgres_tls = match get("POSTGRES_TLS").as_deref() {
            None | Some("false") => false,
            Some("true") => true,
            Some(_) => return Err(format!("{PREFIX}POSTGRES_TLS must be true or false")),
        };
        let trusted_proxies = get("TRUSTED_PROXIES")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| {
                p.parse::<IpNet>()
                    .map_err(|_| format!("{PREFIX}TRUSTED_PROXIES: {p} is not an address range"))
            })
            .collect::<Result<_, _>>()?;
        let url =
            get("CLICKHOUSE_URL").ok_or_else(|| format!("{PREFIX}CLICKHOUSE_URL is required"))?;
        let database = get("CLICKHOUSE_DATABASE").unwrap_or_else(|| "kurzhaar_api".into());
        // The name is written into the queries, so it must be a plain identifier.
        if !database
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(format!(
                "{PREFIX}CLICKHOUSE_DATABASE is not a database name"
            ));
        }
        let clickhouse = ClickHouse {
            url: Secret::new(url),
            user: get("CLICKHOUSE_USER"),
            password: get("CLICKHOUSE_PASSWORD").map(Secret::new),
            database,
        };
        Ok(Config {
            clickhouse,
            listen,
            postgres_url,
            postgres_tls,
            trusted_proxies,
        })
    }
}
