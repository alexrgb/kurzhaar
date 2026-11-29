mod support;

use kurzhaar_consumer::metrics::Metrics;
use kurzhaar_consumer::runner::{run, Settings};
use kurzhaar_queue::Consumer;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;
use support::{delivery, envelope_json, until, FakeQueue, FakeStore, Mode};
use tokio::sync::watch;

fn settings() -> Settings {
    Settings {
        batch_size: 10,
        max_unacked: 10,
        block: Duration::from_millis(10),
        concurrency: 4,
        retry_min: Duration::from_millis(5),
        retry_max: Duration::from_millis(40),
    }
}

struct Running {
    queue: Arc<FakeQueue>,
    store: Arc<FakeStore>,
    metrics: Arc<Metrics>,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

fn start(store: FakeStore, settings: Settings) -> Running {
    let queue = Arc::new(FakeQueue::default());
    start_with(queue, store, settings)
}

fn start_with(queue: Arc<FakeQueue>, store: FakeStore, settings: Settings) -> Running {
    let store = Arc::new(store);
    let metrics = Arc::new(Metrics::new("raw"));
    let (stop, rx) = watch::channel(false);
    let consumer: Arc<dyn Consumer> = queue.clone();
    let task = tokio::spawn(run(consumer, store.clone(), settings, metrics.clone(), rx));
    Running {
        queue,
        store,
        metrics,
        stop,
        task,
    }
}

impl Running {
    async fn finish(self) {
        self.stop.send(true).unwrap();
        self.task.await.unwrap();
    }
}

// verifies: REQ-INGEST-XS9C.S1 (not JSON is set aside with the reason and the next message is read)
// verifies: REQ-INGEST-XS9C.S5 (the dead-letter counter rises)
#[tokio::test]
async fn unreadable_message_is_set_aside_and_the_next_is_read() {
    let r = start(FakeStore::new(Mode::Ok), settings());
    r.queue.push(delivery("1-0", "garbage"));
    r.queue.push(delivery("2-0", envelope_json("t2", 3)));
    until("both handled", || {
        r.queue.acked().len() == 1 && r.queue.dead().len() == 1
    })
    .await;
    assert_eq!(r.queue.dead()[0].0, "1-0");
    assert!(r.queue.dead()[0].1.starts_with("not json"));
    assert_eq!(r.queue.acked(), ["2-0"]);
    assert_eq!(r.store.stored(), ["t2"]);
    assert_eq!(r.metrics.dead_lettered.load(Relaxed), 1);
    assert_eq!(r.metrics.inserted_events.load(Relaxed), 3);
    r.finish().await;
}

// verifies: REQ-INGEST-XS9C.S2 (an unknown major version is set aside and not inserted)
#[tokio::test]
async fn unknown_version_is_not_inserted() {
    let r = start(FakeStore::new(Mode::Ok), settings());
    r.queue.push(delivery("1-0", r#"{"v":9}"#));
    until("set aside", || r.queue.dead().len() == 1).await;
    assert!(r.store.stored().is_empty());
    r.finish().await;
}

// verifies: REQ-INGEST-XS9C.S4 (bad data is set aside on the fifth delivery and the stream moves on)
#[tokio::test]
async fn bad_data_is_set_aside_on_the_fifth_delivery() {
    let r = start(FakeStore::new(Mode::Bad), settings());
    r.queue.push(delivery("1-0", envelope_json("t1", 1)));
    until("set aside", || r.queue.dead().len() == 1).await;
    assert_eq!(*r.store.attempts.lock().unwrap(), 5);
    assert!(r.queue.dead()[0].1.contains("bad data after 5"));
    assert!(r.queue.acked().is_empty());
    r.store.set(Mode::Ok);
    r.queue.push(delivery("2-0", envelope_json("t2", 1)));
    until("next one stored", || r.queue.acked() == ["2-0"]).await;
    r.finish().await;
}

// verifies: REQ-INGEST-XS9C.S4 (counts earlier deliveries: a message delivered four times before is set aside on its next failure)
#[tokio::test]
async fn earlier_deliveries_count() {
    let r = start(FakeStore::new(Mode::Bad), settings());
    let mut d = delivery("1-0", envelope_json("t1", 1));
    d.attempt = 4;
    r.queue.push(d);
    until("set aside", || r.queue.dead().len() == 1).await;
    assert_eq!(*r.store.attempts.lock().unwrap(), 2);
    r.finish().await;
}

// verifies: REQ-INGEST-J5R5.S2 (an insert that is not confirmed leaves the message pending)
// verifies: REQ-INGEST-2FH3.S1 (ClickHouse down: nothing is acknowledged and the consumer retries)
// verifies: REQ-INGEST-2FH3.S3 (ClickHouse back: pending messages are inserted and acknowledged once)
#[tokio::test]
async fn store_down_keeps_messages_pending_until_it_returns() {
    let r = start(FakeStore::new(Mode::Down), settings());
    for i in 0..3 {
        r.queue.push(delivery(
            &format!("{i}-0"),
            envelope_json(&format!("t{i}"), 2),
        ));
    }
    until("several retries", || *r.store.attempts.lock().unwrap() >= 6).await;
    assert!(r.queue.acked().is_empty());
    assert!(r.queue.dead().is_empty());
    assert!(!r.metrics.store_ok.load(Relaxed));
    assert!(r.metrics.insert_failures.load(Relaxed) >= 3);
    r.store.set(Mode::Ok);
    until("all acknowledged", || r.queue.acked().len() == 3).await;
    let mut stored = r.store.stored();
    stored.sort();
    assert_eq!(stored, ["t0", "t1", "t2"]);
    assert!(r.metrics.store_ok.load(Relaxed));
    r.finish().await;
}

// verifies: REQ-INGEST-2FH3.S2 (the consumer reads no more than the unacknowledged limit and no new batch while one is stuck)
#[tokio::test]
async fn the_unacknowledged_limit_bounds_what_is_read() {
    let mut s = settings();
    s.batch_size = 100;
    s.max_unacked = 2;
    let r = start(FakeStore::new(Mode::Down), s);
    for i in 0..6 {
        r.queue.push(delivery(
            &format!("{i}-0"),
            envelope_json(&format!("t{i}"), 1),
        ));
    }
    until("first batch stuck", || {
        *r.store.attempts.lock().unwrap() >= 4
    })
    .await;
    {
        let state = r.queue.state.lock().unwrap();
        assert_eq!(
            state.read_sizes,
            [2],
            "one read of at most the limit while stuck"
        );
        assert_eq!(state.waiting.len(), 4);
    }
    r.store.set(Mode::Ok);
    until("all done", || r.queue.acked().len() == 6).await;
    assert!(r
        .queue
        .state
        .lock()
        .unwrap()
        .read_sizes
        .iter()
        .all(|n| *n <= 2));
    r.finish().await;
}

// verifies: REQ-INGEST-2FH3.S4 (on a stop signal the inserts in flight finish and are acknowledged)
#[tokio::test]
async fn stop_finishes_the_inserts_in_flight() {
    let mut store = FakeStore::new(Mode::Ok);
    store.delay = Duration::from_millis(150);
    let r = start(store, settings());
    for i in 0..4 {
        r.queue.push(delivery(
            &format!("{i}-0"),
            envelope_json(&format!("t{i}"), 1),
        ));
    }
    until("inserts begun", || *r.store.attempts.lock().unwrap() >= 1).await;
    r.stop.send(true).unwrap();
    r.task.await.unwrap();
    let mut acked = r.queue.acked();
    acked.sort();
    assert_eq!(acked, ["0-0", "1-0", "2-0", "3-0"]);
}

// verifies: REQ-INGEST-2FH3.S4 (a stop while the store is down gives up and leaves the messages pending)
#[tokio::test]
async fn stop_while_the_store_is_down_leaves_messages_pending() {
    let r = start(FakeStore::new(Mode::Down), settings());
    r.queue.push(delivery("1-0", envelope_json("t1", 1)));
    until("a retry", || *r.store.attempts.lock().unwrap() >= 2).await;
    let queue = r.queue.clone();
    r.finish().await;
    assert!(queue.acked().is_empty());
}

// verifies: REQ-INGEST-45RE.S2 (the queue cannot be reached: the consumer is not ready)
#[tokio::test]
async fn queue_down_marks_the_consumer_not_ready() {
    let queue = Arc::new(FakeQueue::default());
    queue.set_down(true);
    let r = start_with(queue, FakeStore::new(Mode::Ok), settings());
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!r.metrics.ready());
    r.queue.set_down(false);
    until("ready again", || r.metrics.queue_ok.load(Relaxed)).await;
    r.finish().await;
}
