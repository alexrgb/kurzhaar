// spec: REQ-QUEUE-6YA5, REQ-QUEUE-5CF4
//! Which records of each partition are unfinished, and how far the offset may be committed
//! (ADR-AYWJ). Kept apart from the client so that the rules can be tested without a broker.

use crate::{Delivery, QueueError};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

struct Record {
    done: bool,
    attempt: u32,
    handed: Option<Instant>,
    key: String,
    payload: Vec<u8>,
    timestamp_ms: u64,
}

#[derive(Default)]
struct Partition {
    /// Records read and not yet covered by the offset to commit.
    records: BTreeMap<i64, Record>,
    /// The offset to commit, when it has moved and is not yet committed.
    commit: Option<i64>,
}

#[derive(Default)]
pub struct Tracker {
    partitions: BTreeMap<i32, Partition>,
}

impl Tracker {
    pub fn arrived(&mut self, partition: i32, offset: i64, key: &[u8], payload: &[u8], ms: u64) {
        self.partitions
            .entry(partition)
            .or_default()
            .records
            .entry(offset)
            .or_insert_with(|| Record {
                done: false,
                attempt: 0,
                handed: None,
                key: String::from_utf8_lossy(key).into_owned(),
                payload: payload.to_vec(),
                timestamp_ms: ms,
            });
    }

    /// Up to `max` records: first those handed out `again_after` ago and still unfinished, then
    /// new ones, in offset order within a partition.
    pub fn take(
        &mut self,
        topic: &str,
        max: usize,
        again_after: Duration,
        now: Instant,
    ) -> Vec<Delivery> {
        let mut out = Vec::new();
        for again in [true, false] {
            for (partition, p) in &mut self.partitions {
                for (offset, r) in &mut p.records {
                    if out.len() >= max {
                        return out;
                    }
                    let due = match r.handed {
                        Some(at) => again && now.duration_since(at) >= again_after,
                        None => !again,
                    };
                    if r.done || !due {
                        continue;
                    }
                    r.attempt += 1;
                    r.handed = Some(now);
                    out.push(Delivery {
                        stream: format!("{topic}/{partition}"),
                        id: offset.to_string(),
                        partition_key: r.key.clone(),
                        payload: r.payload.clone(),
                        attempt: r.attempt,
                    });
                }
            }
        }
        out
    }

    /// Marks a record done and moves the offset to commit past the leading done records. A record
    /// of a partition that has been taken away is ignored.
    pub fn done(&mut self, delivery: &Delivery) -> Result<(), QueueError> {
        let parsed = delivery
            .stream
            .rsplit_once('/')
            .and_then(|(_, p)| Some((p.parse::<i32>().ok()?, delivery.id.parse::<i64>().ok()?)));
        let Some((partition, offset)) = parsed else {
            return Err(QueueError("kafka: not a delivery of this queue".into()));
        };
        let Some(p) = self.partitions.get_mut(&partition) else {
            return Ok(());
        };
        if let Some(r) = p.records.get_mut(&offset) {
            r.done = true;
            r.payload = Vec::new();
        }
        while let Some(first) = p.records.first_entry() {
            if !first.get().done {
                break;
            }
            p.commit = Some(first.key() + 1);
            first.remove();
        }
        Ok(())
    }

    /// The offsets that are ready to commit, as (partition, next offset to read).
    pub fn to_commit(&self) -> Vec<(i32, i64)> {
        self.partitions
            .iter()
            .filter_map(|(n, p)| Some((*n, p.commit?)))
            .collect()
    }

    pub fn committed(&mut self, offsets: &[(i32, i64)]) {
        for (partition, next) in offsets {
            if let Some(p) = self.partitions.get_mut(partition) {
                if p.commit == Some(*next) {
                    p.commit = None;
                }
            }
        }
    }

    pub fn forget(&mut self, partition: i32) {
        self.partitions.remove(&partition);
    }

    fn open(&self) -> impl Iterator<Item = &Record> {
        self.partitions
            .values()
            .flat_map(|p| p.records.values())
            .filter(|r| !r.done)
    }

    /// Records read and not done, handed out or not.
    pub fn unfinished(&self) -> usize {
        self.open().count()
    }

    /// Records handed out and not done.
    pub fn pending(&self) -> usize {
        self.open().filter(|r| r.handed.is_some()).count()
    }

    /// The time of the oldest record that has been handed out and is not covered by a commit.
    pub fn oldest_ms(&self) -> Option<u64> {
        self.partitions
            .values()
            .filter_map(|p| p.records.values().next())
            .filter(|r| r.handed.is_some())
            .map(|r| r.timestamp_ms)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(n: i64) -> Tracker {
        let mut t = Tracker::default();
        for offset in 0..n {
            t.arrived(0, offset, b"k", b"p", 1000 + offset as u64);
        }
        t
    }

    fn take(t: &mut Tracker, max: usize, now: Instant) -> Vec<Delivery> {
        t.take("t", max, Duration::from_secs(5), now)
    }

    // verifies: REQ-QUEUE-6YA5.S1 (a gap holds the offset to commit)
    #[test]
    fn a_gap_holds_the_commit() {
        let mut t = filled(4);
        let d = take(&mut t, 10, Instant::now());
        t.done(&d[1]).unwrap();
        t.done(&d[3]).unwrap();
        assert!(t.to_commit().is_empty());
        t.done(&d[0]).unwrap();
        assert_eq!(t.to_commit(), vec![(0, 2)]);
        t.committed(&[(0, 2)]);
        assert!(t.to_commit().is_empty());
        t.done(&d[2]).unwrap();
        assert_eq!(t.to_commit(), vec![(0, 4)]);
        assert_eq!(t.unfinished(), 0);
    }

    #[test]
    fn an_unfinished_record_comes_back_later_with_a_higher_attempt() {
        let mut t = filled(2);
        let start = Instant::now();
        let first = take(&mut t, 1, start);
        assert_eq!((first[0].id.as_str(), first[0].attempt), ("0", 1));
        assert_eq!(take(&mut t, 1, start)[0].id, "1");
        assert!(take(&mut t, 10, start).is_empty());
        let again = take(&mut t, 10, start + Duration::from_secs(6));
        assert_eq!(again.iter().map(|d| d.attempt).collect::<Vec<_>>(), [2, 2]);
    }

    #[test]
    fn a_partition_taken_away_is_forgotten() {
        let mut t = filled(2);
        let d = take(&mut t, 10, Instant::now());
        t.forget(0);
        t.done(&d[0]).unwrap();
        assert!(t.to_commit().is_empty());
        assert_eq!(t.unfinished(), 0);
    }

    // verifies: REQ-QUEUE-5CF4.S2 (the age comes from the oldest uncommitted record)
    #[test]
    fn the_oldest_record_gives_the_age() {
        let mut t = filled(3);
        assert_eq!(t.oldest_ms(), None);
        let d = take(&mut t, 10, Instant::now());
        t.done(&d[1]).unwrap();
        assert_eq!(t.oldest_ms(), Some(1000));
        t.done(&d[0]).unwrap();
        assert_eq!(t.oldest_ms(), Some(1002));
        assert_eq!(t.pending(), 1);
    }
}
