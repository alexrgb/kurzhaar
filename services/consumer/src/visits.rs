// spec: REQ-METRICS-CHAM, REQ-METRICS-JEEQ, REQ-INGEST-DX9Z
//! Visit assignment (ADR-RWB4). A visit is a run of events of one session whose gaps do not
//! exceed 30 minutes. The consumer assigns the id before the insert, in read order, and keeps the
//! last event time and visit id per session in memory.

use crate::envelope::Envelope;
use std::collections::HashMap;

/// The longest gap inside a visit: 30 minutes.
pub const GAP_MS: u64 = 30 * 60 * 1000;

/// Entries are swept when the map grows past this many sessions (and then past twice the
/// survivors), so memory follows the sessions active in the last 30 minutes of event time.
const SWEEP_FROM: usize = 100_000;

/// The newest visit of one session, read back from the sink's cluster at start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seed {
    pub site: String,
    pub session: String,
    pub last_ts: u64,
    pub visit_id: u64,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    last_ts: u64,
    visit_id: u64,
}

#[derive(Default)]
pub struct Visits {
    sessions: HashMap<(String, String), Entry>,
    /// The newest event time seen; sweeping is measured against it, not the clock.
    newest: u64,
    sweep_at: usize,
}

/// The id is a hash of the session hash and the time of the visit's first event, so the same
/// events in the same order always get the same ids. Never 0, which means "not assigned".
pub fn visit_id(session: &str, first_ts: u64) -> u64 {
    let mut h = blake3::Hasher::new();
    h.update(session.as_bytes());
    h.update(&[0]);
    h.update(&first_ts.to_le_bytes());
    let id = u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().expect("8 bytes"));
    id.max(1)
}

impl Visits {
    pub fn new() -> Visits {
        Visits {
            sweep_at: SWEEP_FROM,
            ..Visits::default()
        }
    }

    /// Takes the state read from the cluster, at start or after a change of ownership. What is
    /// held and newer than the stored state stays (REQ-INGEST-THQ5 S4).
    pub fn seed(&mut self, seeds: impl IntoIterator<Item = Seed>) {
        for s in seeds {
            self.newest = self.newest.max(s.last_ts);
            let stored = Entry {
                last_ts: s.last_ts,
                visit_id: s.visit_id,
            };
            let held = self.sessions.entry((s.site, s.session)).or_insert(stored);
            if held.last_ts < stored.last_ts {
                *held = stored;
            }
        }
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Sets `visit_id` on every event of the envelope. An event earlier than the newest one seen
    /// for its session (a redelivery) joins the session's current visit.
    pub fn assign(&mut self, env: &mut Envelope) {
        let key = (env.site.clone(), env.session.clone());
        let mut current = self.sessions.get(&key).copied();
        for event in &mut env.events {
            let entry = match current {
                Some(c) if event.ts < c.last_ts => c,
                Some(c) if event.ts - c.last_ts <= GAP_MS => Entry {
                    last_ts: event.ts,
                    ..c
                },
                _ => Entry {
                    last_ts: event.ts,
                    visit_id: visit_id(&env.session, event.ts),
                },
            };
            event.visit_id = entry.visit_id;
            self.newest = self.newest.max(event.ts);
            current = Some(entry);
        }
        if let Some(entry) = current {
            self.sessions.insert(key, entry);
        }
        if self.sessions.len() > self.sweep_at.max(SWEEP_FROM) {
            let newest = self.newest;
            self.sessions
                .retain(|_, e| newest.saturating_sub(e.last_ts) <= GAP_MS);
            self.sweep_at = self.sessions.len() * 2;
        }
    }
}
