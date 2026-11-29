use kurzhaar_consumer::envelope::{parse, Envelope};
use kurzhaar_consumer::visits::{visit_id, Seed, Visits, GAP_MS};

const MIN: u64 = 60_000;

fn envelope(site: &str, session: &str, times: &[u64]) -> Envelope {
    let events: Vec<String> = times
        .iter()
        .map(|t| format!(r#"{{"ts":{t},"type":0,"props":{{}}}}"#))
        .collect();
    let json = format!(
        r#"{{"v":1,"token":"t","site":"{site}","received_at":1,"session":"{session}","events":[{}]}}"#,
        events.join(",")
    );
    parse(json.as_bytes()).unwrap()
}

fn assign(v: &mut Visits, session: &str, times: &[u64]) -> Vec<u64> {
    let mut env = envelope("s", session, times);
    v.assign(&mut env);
    env.events.iter().map(|e| e.visit_id).collect()
}

const T0: u64 = 1_800_000_000_000;

// verifies: REQ-METRICS-CHAM.S1 (events 29 minutes apart carry the same visit id)
// verifies: REQ-INGEST-DX9Z.S1 (within 30 minutes one visit, after a longer gap a new one)
#[test]
fn a_gap_within_the_limit_keeps_the_visit() {
    let mut v = Visits::new();
    let ids = assign(&mut v, "a", &[T0, T0 + 29 * MIN, T0 + 29 * MIN + 30 * MIN]);
    assert_eq!(ids[0], ids[1]);
    assert_eq!(ids[1], ids[2], "exactly 30 minutes is still one visit");
    assert_ne!(ids[0], 0);
    let next = assign(&mut v, "a", &[T0 + 29 * MIN + 30 * MIN + 31 * MIN]);
    assert_ne!(next[0], ids[0]);
}

// verifies: REQ-METRICS-JEEQ.S1 (events 31 minutes apart carry different visit ids)
#[test]
fn a_longer_gap_starts_a_new_visit() {
    let mut v = Visits::new();
    let ids = assign(&mut v, "a", &[T0, T0 + 31 * MIN]);
    assert_ne!(ids[0], ids[1]);
}

// verifies: REQ-INGEST-DX9Z.S1 (the state carries over between envelopes of one session)
#[test]
fn the_visit_continues_across_envelopes() {
    let mut v = Visits::new();
    let a = assign(&mut v, "a", &[T0]);
    let b = assign(&mut v, "a", &[T0 + 10 * MIN]);
    let c = assign(&mut v, "a", &[T0 + 20 * MIN, T0 + 21 * MIN]);
    assert_eq!([b[0], c[0], c[1]], [a[0]; 3]);
}

#[test]
fn sessions_and_sites_have_their_own_visits() {
    let mut v = Visits::new();
    let a = assign(&mut v, "a", &[T0]);
    let b = assign(&mut v, "b", &[T0]);
    assert_ne!(a[0], b[0]);
    let mut other_site = envelope("other", "a", &[T0 + MIN]);
    v.assign(&mut other_site);
    assert_eq!(
        other_site.events[0].visit_id,
        visit_id("a", T0 + MIN),
        "a new visit, not the first site's"
    );
}

// verifies: REQ-INGEST-DX9Z.S5 (a changed session hash starts a new visit)
#[test]
fn a_salt_rotation_starts_a_new_visit() {
    let mut v = Visits::new();
    let before = assign(&mut v, "hash-day-1", &[T0]);
    let after = assign(&mut v, "hash-day-2", &[T0 + MIN]);
    assert_ne!(before[0], after[0]);
}

// verifies: REQ-INGEST-DX9Z.S3 (an event delivered again after later ones joins the session's visit)
#[test]
fn a_redelivered_earlier_event_keeps_the_visit() {
    let mut v = Visits::new();
    let first = assign(&mut v, "a", &[T0, T0 + MIN]);
    let later = assign(&mut v, "a", &[T0 + 5 * MIN]);
    let again = assign(&mut v, "a", &[T0, T0 + MIN]);
    assert_eq!(again, first);
    assert_eq!(later[0], first[0]);
    // And it does not move the session's clock back: the next event is measured from the newest.
    let next = assign(&mut v, "a", &[T0 + 5 * MIN + 29 * MIN]);
    assert_eq!(next[0], first[0]);
}

// verifies: REQ-INGEST-DX9Z.S4 (the same events replayed in the same order get the same ids)
#[test]
fn replaying_gives_the_same_ids() {
    let run = || {
        let mut v = Visits::new();
        let mut all = Vec::new();
        for (s, t) in [
            ("a", T0),
            ("b", T0 + 3),
            ("a", T0 + 40 * MIN),
            ("a", T0 + 41 * MIN),
            ("b", T0 + 5 * MIN),
        ] {
            all.extend(assign(&mut v, s, &[t]));
        }
        all
    };
    assert_eq!(run(), run());
    assert_eq!(visit_id("a", T0), visit_id("a", T0));
    assert_ne!(visit_id("a", T0), visit_id("a", T0 + 1));
}

// verifies: REQ-INGEST-DX9Z.S2 (after a restart the seeded state continues the visit)
#[test]
fn seeded_state_continues_the_visit() {
    let mut before = Visits::new();
    let ids = assign(&mut before, "a", &[T0]);
    let mut after = Visits::new();
    after.seed([Seed {
        site: "s".into(),
        session: "a".into(),
        last_ts: T0,
        visit_id: ids[0],
    }]);
    assert_eq!(assign(&mut after, "a", &[T0 + 10 * MIN])[0], ids[0]);
    // A session that was quiet for longer than the gap before the restart starts again.
    let mut quiet = Visits::new();
    quiet.seed([Seed {
        site: "s".into(),
        session: "a".into(),
        last_ts: T0,
        visit_id: ids[0],
    }]);
    assert_ne!(assign(&mut quiet, "a", &[T0 + GAP_MS + 1])[0], ids[0]);
}

#[test]
fn finished_sessions_are_swept_by_event_time() {
    let mut v = Visits::new();
    let mut env = envelope("s", "x", &[T0]);
    for i in 0..100_001u64 {
        env.session = format!("old{i}");
        v.assign(&mut env);
    }
    // Events more than 30 minutes of event time later; once the map outgrows its threshold the
    // sweep drops the old sessions and keeps the ones that are still within the gap.
    let mut late = envelope("s", "x", &[T0 + 60 * MIN]);
    for i in 0..100_100u64 {
        late.session = format!("new{i}");
        v.assign(&mut late);
    }
    assert_eq!(
        v.len(),
        100_100,
        "only the sessions active within 30 minutes of the newest event stay"
    );
}
