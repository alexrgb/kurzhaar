// spec: REQ-INGEST-C5GW, REQ-COLLECT-H4Q0
//! The ClickHouse store: one insert per envelope under the envelope's batch token (ADR-HB8W).

use crate::envelope::{Envelope, Event};
use crate::store::{Store, StoreError};
use crate::visits::{Seed, GAP_MS};
use kurzhaar_clickhouse::{Client, EventRow, InsertError};
use kurzhaar_queue::BoxFuture;

pub struct ClickhouseStore {
    client: Client,
}

impl ClickhouseStore {
    pub fn new(client: Client) -> ClickhouseStore {
        ClickhouseStore { client }
    }
}

impl Store for ClickhouseStore {
    fn insert<'a>(&'a self, envelope: &'a Envelope) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            let rows = rows(envelope);
            if rows.is_empty() {
                return Ok(());
            }
            self.client
                .insert_events(&rows, &envelope.token)
                .await
                .map_err(|e| match e {
                    InsertError::Unavailable(m) => StoreError::Unavailable(m),
                    InsertError::BadData(m) => StoreError::BadData(m),
                })
        })
    }

    fn ping(&self) -> BoxFuture<'_, bool> {
        Box::pin(self.client.ping())
    }

    fn recent_visits(&self) -> BoxFuture<'_, Result<Vec<Seed>, StoreError>> {
        Box::pin(async move {
            let rows = self
                .client
                .recent_visits(GAP_MS)
                .await
                .map_err(|e| match e {
                    InsertError::Unavailable(m) | InsertError::BadData(m) => {
                        StoreError::Unavailable(m)
                    }
                })?;
            Ok(rows
                .into_iter()
                .map(|r| Seed {
                    site: r.site_id,
                    session: r.session_hash,
                    last_ts: u64::try_from(r.last_ts).unwrap_or(0),
                    visit_id: r.visit_id,
                })
                .collect())
        })
    }
}

/// 32 lowercase hexadecimal characters (ADR-S32J).
fn is_hash(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The longest campaign value kept; longer ones are cut.
const MAX_CAMPAIGN_CHARS: usize = 256;

/// One row per event of the envelope, with the visit id the consumer assigned.
pub fn rows(env: &Envelope) -> Vec<EventRow> {
    env.events.iter().map(|e| row(env, e)).collect()
}

fn row(env: &Envelope, e: &Event) -> EventRow {
    let (path, query) = split_url(e.url.as_deref().unwrap_or(""));
    let mut r = EventRow {
        site_id: env.site.clone(),
        ts: i64::try_from(e.ts).unwrap_or(i64::MAX),
        kind: e.kind,
        name: e.name.clone().unwrap_or_default(),
        path: path.to_string(),
        title: e.title.clone().unwrap_or_default(),
        referrer: e.referrer.clone().unwrap_or_default(),
        country: env.country.clone().unwrap_or_default(),
        session_hash: env.session.clone(),
        // spec: REQ-PRIVACY-4P6B
        // Only a value shaped like the collector's hash is stored; anything else is dropped.
        uid_hash: env
            .uid_hash
            .as_deref()
            .filter(|h| is_hash(h))
            .unwrap_or_default()
            .to_string(),
        screen: env.screen.clone().unwrap_or_default(),
        lang: env.lang.clone().unwrap_or_default(),
        props: e
            .props
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        visit_id: e.visit_id,
        browser: env.browser.clone().unwrap_or_default(),
        browser_major: env
            .browser_major
            .map_or(0, |v| v.min(u32::from(u16::MAX)) as u16),
        os: env.os.clone().unwrap_or_default(),
        os_major: env
            .os_major
            .map_or(0, |v| v.min(u32::from(u16::MAX)) as u16),
        device: env.device.clone().unwrap_or_default(),
        bot: env.bot,
        tags: e.tags.clone(),
        utm_source: String::new(),
        utm_medium: String::new(),
        utm_campaign: String::new(),
        utm_term: String::new(),
        utm_content: String::new(),
        gclid: String::new(),
        fbclid: String::new(),
        msclkid: String::new(),
        ttclid: String::new(),
        li_fat_id: String::new(),
        twclid: String::new(),
        gad_source: String::new(),
        dclid: String::new(),
        wbraid: String::new(),
        gbraid: String::new(),
        mc_cid: String::new(),
        igshid: String::new(),
        engaged_ms: e.engaged_ms,
        scroll_pct: e.scroll_pct,
        lcp_ms: e.lcp,
        inp_ms: e.inp,
        cls: e.cls.map(|v| v as f32),
        fcp_ms: e.fcp,
        ttfb_ms: e.ttfb,
    };
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        let value: String = value.chars().take(MAX_CAMPAIGN_CHARS).collect();
        let slot = match key.as_ref() {
            "utm_source" => &mut r.utm_source,
            "utm_medium" => &mut r.utm_medium,
            "utm_campaign" => &mut r.utm_campaign,
            "utm_term" => &mut r.utm_term,
            "utm_content" => &mut r.utm_content,
            "gclid" => &mut r.gclid,
            "fbclid" => &mut r.fbclid,
            "msclkid" => &mut r.msclkid,
            "ttclid" => &mut r.ttclid,
            "li_fat_id" => &mut r.li_fat_id,
            "twclid" => &mut r.twclid,
            "gad_source" => &mut r.gad_source,
            "dclid" => &mut r.dclid,
            "wbraid" => &mut r.wbraid,
            "gbraid" => &mut r.gbraid,
            "mc_cid" => &mut r.mc_cid,
            "igshid" => &mut r.igshid,
            _ => continue,
        };
        // The first occurrence wins.
        if slot.is_empty() {
            *slot = value;
        }
    }
    r
}

/// Path without query and fragment, and the query text. Campaign parameters are stored in their
/// own columns, so the path is the same for every campaign link to a page.
fn split_url(url: &str) -> (&str, &str) {
    let url = url.split('#').next().unwrap_or("");
    url.split_once('?').unwrap_or((url, ""))
}
