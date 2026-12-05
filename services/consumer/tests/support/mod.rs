//! Fakes for the runner tests: a queue that holds deliveries in memory and a store whose
//! behaviour a test can change while the consumer runs.
#![allow(dead_code)]

use kurzhaar_consumer::envelope::Envelope;
use kurzhaar_consumer::store::{Store, StoreError};
use kurzhaar_queue::{BoxFuture, Consumer, Delivery, QueueError, Stats};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Default)]
pub struct FakeQueue {
    pub state: Mutex<QueueState>,
}

#[derive(Default)]
pub struct QueueState {
    pub waiting: VecDeque<Delivery>,
    pub acked: Vec<String>,
    pub dead: Vec<(String, String)>,
    pub read_sizes: Vec<usize>,
    pub down: bool,
    pub stats: Stats,
}

pub fn delivery(id: &str, payload: impl Into<Vec<u8>>) -> Delivery {
    Delivery {
        stream: "s".into(),
        id: id.into(),
        partition_key: "k".into(),
        payload: payload.into(),
        attempt: 1,
    }
}

pub fn envelope_json(token: &str, events: usize) -> String {
    let events: Vec<String> = (0..events)
        .map(|i| format!(r#"{{"ts":{},"type":1,"props":{{}}}}"#, 1000 + i))
        .collect();
    format!(
        r#"{{"v":1,"token":"{token}","site":"s1","received_at":2000,"session":"abc","events":[{}]}}"#,
        events.join(",")
    )
}

impl FakeQueue {
    pub fn push(&self, d: Delivery) {
        self.state.lock().unwrap().waiting.push_back(d);
    }

    pub fn acked(&self) -> Vec<String> {
        self.state.lock().unwrap().acked.clone()
    }

    pub fn dead(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().dead.clone()
    }

    pub fn set_down(&self, down: bool) {
        self.state.lock().unwrap().down = down;
    }
}

impl Consumer for FakeQueue {
    fn read(
        &self,
        max: usize,
        block: Duration,
    ) -> BoxFuture<'_, Result<Vec<Delivery>, QueueError>> {
        Box::pin(async move {
            {
                let mut s = self.state.lock().unwrap();
                if s.down {
                    return Err(QueueError("down".into()));
                }
                s.read_sizes.push(max);
                let n = max.min(s.waiting.len());
                if n > 0 {
                    return Ok(s.waiting.drain(..n).collect());
                }
            }
            tokio::time::sleep(block).await;
            Ok(Vec::new())
        })
    }

    fn ack<'a>(&'a self, deliveries: &'a [Delivery]) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            let mut s = self.state.lock().unwrap();
            s.acked.extend(deliveries.iter().map(|d| d.id.clone()));
            Ok(())
        })
    }

    fn dead_letter<'a>(
        &'a self,
        delivery: &'a Delivery,
        reason: &'a str,
    ) -> BoxFuture<'a, Result<(), QueueError>> {
        Box::pin(async move {
            let mut s = self.state.lock().unwrap();
            s.dead.push((delivery.id.clone(), reason.to_string()));
            Ok(())
        })
    }

    fn stats(&self, _now_ms: u64) -> BoxFuture<'_, Result<Stats, QueueError>> {
        Box::pin(async move {
            let s = self.state.lock().unwrap();
            if s.down {
                return Err(QueueError("down".into()));
            }
            Ok(s.stats)
        })
    }

    fn trim(&self, _: Duration, _: u64) -> BoxFuture<'_, Result<usize, QueueError>> {
        Box::pin(async { Ok(0) })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Ok,
    Down,
    /// Every insert is rejected as bad data.
    Bad,
}

pub struct FakeStore {
    pub mode: Mutex<Mode>,
    /// Tokens of the inserts that succeeded, one entry per insert.
    pub stored: Mutex<Vec<String>>,
    pub attempts: Mutex<u32>,
    pub delay: Duration,
    pub reachable: Mutex<bool>,
    /// The visit ids of every inserted envelope, by token.
    pub visits: Mutex<Vec<(String, Vec<u64>)>>,
    pub seeds: Mutex<Vec<kurzhaar_consumer::visits::Seed>>,
}

impl FakeStore {
    pub fn new(mode: Mode) -> FakeStore {
        FakeStore {
            mode: Mutex::new(mode),
            stored: Mutex::new(Vec::new()),
            attempts: Mutex::new(0),
            delay: Duration::ZERO,
            reachable: Mutex::new(true),
            visits: Mutex::new(Vec::new()),
            seeds: Mutex::new(Vec::new()),
        }
    }

    pub fn set(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    pub fn stored(&self) -> Vec<String> {
        self.stored.lock().unwrap().clone()
    }
}

impl Store for FakeStore {
    fn insert<'a>(&'a self, envelope: &'a Envelope) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            *self.attempts.lock().unwrap() += 1;
            tokio::time::sleep(self.delay).await;
            match *self.mode.lock().unwrap() {
                Mode::Ok => {
                    self.stored.lock().unwrap().push(envelope.token.clone());
                    self.visits.lock().unwrap().push((
                        envelope.token.clone(),
                        envelope.events.iter().map(|e| e.visit_id).collect(),
                    ));
                    Ok(())
                }
                Mode::Down => Err(StoreError::Unavailable("down".into())),
                Mode::Bad => Err(StoreError::BadData("bad".into())),
            }
        })
    }

    fn ping(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move { *self.reachable.lock().unwrap() })
    }

    fn recent_visits(
        &self,
    ) -> BoxFuture<'_, Result<Vec<kurzhaar_consumer::visits::Seed>, StoreError>> {
        Box::pin(async move { Ok(self.seeds.lock().unwrap().clone()) })
    }
}

/// Token, site, session, time and visit id of a stored event.
pub type Stored = (String, String, String, u64, u64);

/// A store that remembers what it was given and answers `recent_visits` from it, as a cluster
/// shared by the instances of a sink would.
#[derive(Default)]
pub struct Cluster {
    pub events: Mutex<Vec<Stored>>,
}

impl Cluster {
    pub fn tokens(&self) -> usize {
        self.events.lock().unwrap().len()
    }

    pub fn visit_ids(&self) -> std::collections::BTreeSet<u64> {
        self.events.lock().unwrap().iter().map(|e| e.4).collect()
    }
}

impl Store for Cluster {
    fn insert<'a>(&'a self, envelope: &'a Envelope) -> BoxFuture<'a, Result<(), StoreError>> {
        Box::pin(async move {
            let mut events = self.events.lock().unwrap();
            for e in &envelope.events {
                events.push((
                    envelope.token.clone(),
                    envelope.site.clone(),
                    envelope.session.clone(),
                    e.ts,
                    e.visit_id,
                ));
            }
            Ok(())
        })
    }

    fn ping(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }

    fn recent_visits(
        &self,
    ) -> BoxFuture<'_, Result<Vec<kurzhaar_consumer::visits::Seed>, StoreError>> {
        Box::pin(async move {
            let mut newest = std::collections::BTreeMap::new();
            for (_, site, session, ts, visit) in self.events.lock().unwrap().iter() {
                let held = newest
                    .entry((site.clone(), session.clone()))
                    .or_insert((*ts, *visit));
                if *ts >= held.0 {
                    *held = (*ts, *visit);
                }
            }
            Ok(newest
                .into_iter()
                .map(
                    |((site, session), (last_ts, visit_id))| kurzhaar_consumer::visits::Seed {
                        site,
                        session,
                        last_ts,
                        visit_id,
                    },
                )
                .collect())
        })
    }
}

pub async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..400 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

pub mod redis_env;
