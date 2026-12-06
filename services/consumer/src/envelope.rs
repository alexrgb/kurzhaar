// spec: REQ-INGEST-XS9C
//! Reads the collector's queue message (ADR-K8N9). The reader is lenient on purpose: fields it
//! does not know are ignored, so a newer minor version is read normally (REQ-COLLECT-SD26), and
//! only an unknown major version or a payload that is not an envelope is set aside.

use serde::Deserialize;
use std::collections::BTreeMap;

/// The envelope version this consumer understands. The collector bumps it on a change a
/// consumer cannot ignore.
pub const KNOWN_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Envelope {
    pub v: u32,
    pub token: String,
    pub site: String,
    pub received_at: u64,
    pub tracker_version: Option<String>,
    pub tz_offset: Option<i32>,
    pub screen: Option<String>,
    pub lang: Option<String>,
    /// Keyed hash of the identify id from the collector. A message from before ADR-S32J has an
    /// `identity` field instead; it is not read, so a raw id is never stored.
    pub uid_hash: Option<String>,
    pub session: String,
    pub country: Option<String>,
    pub browser: Option<String>,
    pub browser_major: Option<u32>,
    pub os: Option<String>,
    pub os_major: Option<u32>,
    pub device: Option<String>,
    #[serde(default)]
    pub bot: bool,
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Event {
    pub ts: u64,
    #[serde(rename = "type")]
    pub kind: u8,
    /// Set by the consumer before the insert, never read from the message.
    #[serde(skip)]
    pub visit_id: u64,
    pub name: Option<String>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub referrer: Option<String>,
    #[serde(default)]
    pub props: BTreeMap<String, String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(rename = "engagedMs")]
    pub engaged_ms: Option<u32>,
    #[serde(rename = "scrollPct")]
    pub scroll_pct: Option<u8>,
    pub lcp: Option<u32>,
    pub inp: Option<u32>,
    pub cls: Option<f64>,
    pub fcp: Option<u32>,
    pub ttfb: Option<u32>,
}

/// Why a message cannot be read; the text goes to the dead-letter stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reject(pub String);

pub fn parse(payload: &[u8]) -> Result<Envelope, Reject> {
    let value: serde_json::Value =
        serde_json::from_slice(payload).map_err(|e| Reject(format!("not json: {e}")))?;
    // The version is checked before the rest, so a future shape reports its version and not a
    // missing field.
    match value.get("v").and_then(|v| v.as_u64()) {
        Some(v) if v == u64::from(KNOWN_VERSION) => {}
        Some(v) => return Err(Reject(format!("unknown envelope version {v}"))),
        None => return Err(Reject("no envelope version".into())),
    }
    serde_json::from_value(value).map_err(|e| Reject(format!("invalid envelope: {e}")))
}
