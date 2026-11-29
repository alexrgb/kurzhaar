// spec: REQ-INGEST-45RE
//! Counters and gauges of one sink, rendered in the Prometheus text format.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

pub struct Metrics {
    pub sink: String,
    pub inserted_messages: AtomicU64,
    pub inserted_events: AtomicU64,
    pub dead_lettered: AtomicU64,
    pub insert_failures: AtomicU64,
    pub pending: AtomicU64,
    pub lag: AtomicU64,
    pub oldest_pending_age_ms: AtomicU64,
    pub queue_ok: AtomicBool,
    pub store_ok: AtomicBool,
}

impl Metrics {
    pub fn new(sink: &str) -> Metrics {
        Metrics {
            sink: sink.to_string(),
            inserted_messages: AtomicU64::new(0),
            inserted_events: AtomicU64::new(0),
            dead_lettered: AtomicU64::new(0),
            insert_failures: AtomicU64::new(0),
            pending: AtomicU64::new(0),
            lag: AtomicU64::new(0),
            oldest_pending_age_ms: AtomicU64::new(0),
            queue_ok: AtomicBool::new(false),
            store_ok: AtomicBool::new(false),
        }
    }

    pub fn ready(&self) -> bool {
        self.queue_ok.load(Relaxed) && self.store_ok.load(Relaxed)
    }

    pub fn render(&self) -> String {
        let s = &self.sink;
        let rows: [(&str, &str, &str, u64); 9] = [
            (
                "kurzhaar_consumer_inserted_messages_total",
                "counter",
                "Envelopes inserted and acknowledged.",
                self.inserted_messages.load(Relaxed),
            ),
            (
                "kurzhaar_consumer_inserted_events_total",
                "counter",
                "Events inserted.",
                self.inserted_events.load(Relaxed),
            ),
            (
                "kurzhaar_consumer_dead_lettered_total",
                "counter",
                "Messages set aside in the dead-letter stream.",
                self.dead_lettered.load(Relaxed),
            ),
            (
                "kurzhaar_consumer_insert_failures_total",
                "counter",
                "Inserts that failed and will be retried or set aside.",
                self.insert_failures.load(Relaxed),
            ),
            (
                "kurzhaar_consumer_pending",
                "gauge",
                "Messages delivered to the group and not acknowledged.",
                self.pending.load(Relaxed),
            ),
            (
                "kurzhaar_consumer_lag",
                "gauge",
                "Messages not yet delivered to the group.",
                self.lag.load(Relaxed),
            ),
            (
                "kurzhaar_consumer_oldest_pending_age_ms",
                "gauge",
                "Age of the oldest pending message in milliseconds.",
                self.oldest_pending_age_ms.load(Relaxed),
            ),
            (
                "kurzhaar_consumer_queue_up",
                "gauge",
                "1 when the queue answers.",
                u64::from(self.queue_ok.load(Relaxed)),
            ),
            (
                "kurzhaar_consumer_store_up",
                "gauge",
                "1 when the sink's store answers.",
                u64::from(self.store_ok.load(Relaxed)),
            ),
        ];
        let mut out = String::new();
        for (name, kind, help, value) in rows {
            out.push_str(&format!(
                "# HELP {name} {help}\n# TYPE {name} {kind}\n{name}{{sink=\"{s}\"}} {value}\n"
            ));
        }
        out
    }
}
