// spec: REQ-INGEST-J5R5, REQ-INGEST-XS9C, REQ-INGEST-2FH3, REQ-INGEST-45RE, REQ-QUEUE-YATM
//! The read loop of one sink: read a batch, set aside what cannot be read, insert the rest under
//! their tokens in parallel, acknowledge what the store confirmed (ADR-HB8W).

use crate::envelope::{self, Envelope};
use crate::metrics::Metrics;
use crate::store::{Store, StoreError};
use crate::visits::Visits;
use futures_util::stream::{self, StreamExt};
use kurzhaar_queue::{Consumer, Delivery};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// Deliveries after which a message the store rejects as bad data is set aside
/// (REQ-INGEST-XS9C S4).
pub const MAX_ATTEMPTS: u32 = 5;

#[derive(Debug, Clone)]
pub struct Settings {
    /// Messages read at once.
    pub batch_size: usize,
    /// Most messages read and not yet acknowledged. A batch is read only after the previous one
    /// is finished, so this bounds the batch (REQ-INGEST-2FH3 S2).
    pub max_unacked: usize,
    pub block: Duration,
    pub concurrency: usize,
    /// First wait after a failure; it doubles up to `retry_max`.
    pub retry_min: Duration,
    pub retry_max: Duration,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

enum Outcome {
    Stored(Delivery, usize),
    Dead(Delivery, String),
    /// Stopped while the store was down: the message stays pending.
    Abandoned,
}

/// Runs until `stop` turns true, then finishes the batch in hand (REQ-INGEST-2FH3 S4).
pub async fn run(
    consumer: Arc<dyn Consumer>,
    store: Arc<dyn Store>,
    settings: Settings,
    metrics: Arc<Metrics>,
    stop: watch::Receiver<bool>,
) {
    // The visit state comes from the sink's own cluster before the first message is read
    // (REQ-INGEST-DX9Z S2, S6).
    let mut visits = Visits::new();
    if !rebuild(&*store, &settings, &metrics, &stop, &mut visits).await {
        return;
    }
    let mut generation = 0;
    let mut wait = settings.retry_min;
    while !*stop.borrow() {
        let n = settings.batch_size.min(settings.max_unacked).max(1);
        let batch = match consumer.read(n, settings.block).await {
            Ok(b) => {
                metrics.queue_ok.store(true, Relaxed);
                wait = settings.retry_min;
                b
            }
            Err(e) => {
                metrics.queue_ok.store(false, Relaxed);
                tracing::warn!(error = %e, "cannot read the queue");
                pause(wait, stop.clone()).await;
                wait = (wait * 2).min(settings.retry_max);
                continue;
            }
        };
        if !batch.is_empty() {
            // Sessions this instance did not receive before may be in the batch: their open
            // visits are in the cluster (REQ-INGEST-THQ5). Until the state is rebuilt nothing is
            // assigned, and a stop leaves the batch unacknowledged.
            let current = consumer.generation();
            if current != generation {
                if !rebuild(&*store, &settings, &metrics, &stop, &mut visits).await {
                    break;
                }
                generation = current;
            }
            process(
                &*consumer,
                &store,
                &settings,
                &metrics,
                &stop,
                &mut visits,
                batch,
            )
            .await;
        }
    }
    if let Err(e) = consumer.release().await {
        tracing::warn!(error = %e, "cannot release the queue; it expires by itself");
    }
}

/// Adds the recent visits of the sink's cluster to the state, retrying until it can. Returns
/// false when asked to stop first.
async fn rebuild(
    store: &dyn Store,
    settings: &Settings,
    metrics: &Metrics,
    stop: &watch::Receiver<bool>,
    visits: &mut Visits,
) -> bool {
    let mut wait = settings.retry_min;
    loop {
        match store.recent_visits().await {
            Ok(seeds) => {
                tracing::info!(sessions = seeds.len(), "visit state rebuilt");
                visits.seed(seeds);
                return true;
            }
            Err(e) => {
                metrics.store_ok.store(false, Relaxed);
                tracing::warn!(error = ?e, "cannot rebuild the visit state; will retry");
                if *stop.borrow() {
                    return false;
                }
                pause(wait, stop.clone()).await;
                wait = (wait * 2).min(settings.retry_max);
            }
        }
    }
}

async fn process(
    consumer: &dyn Consumer,
    store: &Arc<dyn Store>,
    settings: &Settings,
    metrics: &Metrics,
    stop: &watch::Receiver<bool>,
    visits: &mut Visits,
    batch: Vec<Delivery>,
) {
    let mut readable = Vec::new();
    for delivery in batch {
        match envelope::parse(&delivery.payload) {
            // Visits are assigned here, one envelope after the other in read order, so the
            // parallel inserts below cannot change them.
            Ok(mut env) => {
                visits.assign(&mut env);
                readable.push((delivery, env));
            }
            Err(reject) => set_aside(consumer, metrics, &delivery, &reject.0).await,
        }
    }
    let outcomes: Vec<Outcome> = stream::iter(readable)
        .map(|(delivery, env)| insert(store, settings, metrics, stop, delivery, env))
        .buffer_unordered(settings.concurrency.max(1))
        .collect()
        .await;
    let mut stored = Vec::new();
    let mut events = 0;
    for outcome in outcomes {
        match outcome {
            Outcome::Stored(d, n) => {
                events += n;
                stored.push(d);
            }
            Outcome::Dead(d, reason) => set_aside(consumer, metrics, &d, &reason).await,
            Outcome::Abandoned => {}
        }
    }
    if stored.is_empty() {
        return;
    }
    // A failed acknowledgement leaves the messages pending; their redelivery is dropped by the
    // store's deduplication (REQ-INGEST-C5GW S2).
    match consumer.ack(&stored).await {
        Ok(()) => {
            metrics
                .inserted_messages
                .fetch_add(stored.len() as u64, Relaxed);
            metrics.inserted_events.fetch_add(events as u64, Relaxed);
        }
        Err(e) => {
            metrics.queue_ok.store(false, Relaxed);
            tracing::warn!(error = %e, "cannot acknowledge");
        }
    }
}

async fn set_aside(consumer: &dyn Consumer, metrics: &Metrics, delivery: &Delivery, reason: &str) {
    match consumer.dead_letter(delivery, reason).await {
        Ok(()) => {
            metrics.dead_lettered.fetch_add(1, Relaxed);
            tracing::warn!(id = %delivery.id, reason, "message set aside");
        }
        Err(e) => {
            metrics.queue_ok.store(false, Relaxed);
            tracing::warn!(error = %e, "cannot set a message aside; it stays pending");
        }
    }
}

async fn insert(
    store: &Arc<dyn Store>,
    settings: &Settings,
    metrics: &Metrics,
    stop: &watch::Receiver<bool>,
    delivery: Delivery,
    env: Envelope,
) -> Outcome {
    let mut attempt = delivery.attempt.max(1);
    let mut wait = settings.retry_min;
    loop {
        match store.insert(&env).await {
            Ok(()) => {
                metrics.store_ok.store(true, Relaxed);
                return Outcome::Stored(delivery, env.events.len());
            }
            Err(StoreError::BadData(why)) => {
                metrics.insert_failures.fetch_add(1, Relaxed);
                if attempt >= MAX_ATTEMPTS {
                    return Outcome::Dead(
                        delivery,
                        format!("rejected as bad data after {attempt} deliveries: {why}"),
                    );
                }
                attempt += 1;
                pause(settings.retry_min, stop.clone()).await;
            }
            Err(StoreError::Unavailable(why)) => {
                metrics.insert_failures.fetch_add(1, Relaxed);
                metrics.store_ok.store(false, Relaxed);
                tracing::warn!(error = %why, "cannot insert; will retry");
                if *stop.borrow() {
                    return Outcome::Abandoned;
                }
                pause(wait, stop.clone()).await;
                wait = (wait * 2).min(settings.retry_max);
            }
        }
    }
}

/// Sleeps, or returns early when asked to stop.
async fn pause(wait: Duration, mut stop: watch::Receiver<bool>) {
    tokio::select! {
        () = tokio::time::sleep(wait) => {}
        _ = stop.changed() => {}
    }
}

/// Refreshes the queue and store gauges every `every` (REQ-INGEST-45RE).
pub async fn watch_health(
    consumer: Arc<dyn Consumer>,
    store: Arc<dyn Store>,
    metrics: Arc<Metrics>,
    every: Duration,
    stop: watch::Receiver<bool>,
) {
    while !*stop.borrow() {
        match consumer.stats(now_ms()).await {
            Ok(s) => {
                metrics.queue_ok.store(true, Relaxed);
                metrics.pending.store(s.pending, Relaxed);
                metrics.lag.store(s.lag, Relaxed);
                metrics
                    .oldest_pending_age_ms
                    .store(s.oldest_pending_age_ms, Relaxed);
            }
            Err(e) => {
                metrics.queue_ok.store(false, Relaxed);
                tracing::warn!(error = %e, "cannot read queue statistics");
            }
        }
        metrics.store_ok.store(store.ping().await, Relaxed);
        pause(every, stop.clone()).await;
    }
}

/// Trims the queue every `every`; the trim is idempotent, so every instance runs it
/// (REQ-QUEUE-YATM).
pub async fn retain(
    consumer: Arc<dyn Consumer>,
    retention: Duration,
    every: Duration,
    stop: watch::Receiver<bool>,
) {
    while !*stop.borrow() {
        if let Err(e) = consumer.trim(retention, now_ms()).await {
            tracing::warn!(error = %e, "cannot trim the queue");
        }
        pause(every, stop.clone()).await;
    }
}
