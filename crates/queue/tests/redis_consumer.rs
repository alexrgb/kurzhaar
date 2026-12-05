mod support;

use kurzhaar_queue::redis::RedisQueue;
use kurzhaar_queue::redis_consumer::{ConsumerConfig, RedisConsumer};
use kurzhaar_queue::{Consumer, Queue};
use std::time::Duration;
use support::{env, Env};

const NO_WAIT: Duration = Duration::from_millis(50);

fn consumer(e: &Env, group: &str, name: &str, lease_ttl: Duration) -> RedisConsumer {
    sharded(e, 1, group, name, lease_ttl)
}

fn sharded(e: &Env, shards: u32, group: &str, name: &str, lease_ttl: Duration) -> RedisConsumer {
    RedisConsumer::new(
        &e.url,
        ConsumerConfig {
            prefix: e.prefix.clone(),
            shards,
            group: group.to_string(),
            consumer: name.to_string(),
            dead_stream: format!("{}:dead:{group}", e.prefix),
            lease_ttl,
        },
    )
    .unwrap()
}

async fn publish(e: &Env, n: usize) {
    let q = RedisQueue::new(&e.url, &e.prefix, 1).unwrap();
    for i in 0..n {
        q.publish("s", format!("m{i}").into_bytes()).await.unwrap();
    }
}

fn payloads(d: &[kurzhaar_queue::Delivery]) -> Vec<String> {
    d.iter()
        .map(|d| String::from_utf8(d.payload.clone()).unwrap())
        .collect()
}

fn far_future() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 48 * 3_600_000
}

// verifies: REQ-INGEST-J5R5.S1 (two sinks read the same stream and each gets every message)
#[tokio::test]
async fn every_sink_gets_every_message() {
    let Some(e) = env().await else { return };
    publish(&e, 3).await;
    let raw = consumer(&e, "kz-raw", "a", Duration::from_secs(60));
    let api = consumer(&e, "kz-api", "a", Duration::from_secs(60));
    assert_eq!(
        payloads(&raw.read(10, NO_WAIT).await.unwrap()),
        ["m0", "m1", "m2"]
    );
    assert_eq!(
        payloads(&api.read(10, NO_WAIT).await.unwrap()),
        ["m0", "m1", "m2"]
    );
}

// verifies: REQ-INGEST-J5R5.S2 (an insert not confirmed: the messages stay pending)
// verifies: REQ-INGEST-J5R5.S3 (a restart reads its pending entries first and inserts them)
#[tokio::test]
async fn unacknowledged_messages_come_back_first_after_a_restart() {
    let Some(e) = env().await else { return };
    publish(&e, 3).await;
    let first = consumer(&e, "kz-raw", "a", Duration::from_secs(60));
    let got = first.read(2, NO_WAIT).await.unwrap();
    assert_eq!(payloads(&got), ["m0", "m1"]);
    first.ack(&got[..1]).await.unwrap();
    drop(first);
    // The same instance name starts again.
    let again = consumer(&e, "kz-raw", "a", Duration::from_secs(60));
    let got = again.read(10, NO_WAIT).await.unwrap();
    assert_eq!(payloads(&got), ["m1"]);
    assert_eq!(got[0].attempt, 2);
    again.ack(&got).await.unwrap();
    // Then the new entries.
    assert_eq!(payloads(&again.read(10, NO_WAIT).await.unwrap()), ["m2"]);
}

const SHORT: Duration = Duration::from_millis(600);

/// The shards of a group whose lease this instance holds.
async fn leased(e: &Env, shards: u32, group: &str, name: &str) -> usize {
    let mut held = 0;
    for n in 0..shards {
        let owner: Option<String> = redis::cmd("GET")
            .arg(format!("kurzhaar:lease:{group}:{}:{n}", e.prefix))
            .query_async(&mut e.admin.clone())
            .await
            .unwrap();
        held += usize::from(owner.as_deref() == Some(name));
    }
    held
}

// verifies: REQ-INGEST-J5R5.S4 (entries left by a dead instance are taken over)
// verifies: REQ-INGEST-93JB.S3 (after the lease time another instance takes the shard, pending entries first)
#[tokio::test]
async fn the_shard_of_a_dead_instance_is_taken_over() {
    let Some(e) = env().await else { return };
    publish(&e, 2).await;
    let dead = consumer(&e, "kz-raw", "dead", SHORT);
    assert_eq!(dead.read(10, NO_WAIT).await.unwrap().len(), 2);
    let live = consumer(&e, "kz-raw", "live", SHORT);
    assert!(live.read(10, NO_WAIT).await.unwrap().is_empty());
    assert_eq!(live.generation(), 0);
    drop(dead);
    publish(&e, 1).await;
    tokio::time::sleep(SHORT * 2).await;
    let got = live.read(10, NO_WAIT).await.unwrap();
    assert_eq!(payloads(&got), ["m0", "m1"], "pending before new");
    assert_eq!(got[0].attempt, 2);
    assert_eq!(live.generation(), 1);
    live.ack(&got).await.unwrap();
    assert_eq!(payloads(&live.read(10, NO_WAIT).await.unwrap()), ["m0"]);
}

// verifies: REQ-INGEST-93JB.S1 (one shard: only one of two instances receives)
// verifies: REQ-INGEST-J5R5.S5 (each message goes to exactly one instance)
#[tokio::test]
async fn one_shard_has_one_reader() {
    let Some(e) = env().await else { return };
    let ttl = Duration::from_secs(15);
    let a = consumer(&e, "kz-raw", "a", ttl);
    let b = consumer(&e, "kz-raw", "b", ttl);
    assert!(a.read(10, NO_WAIT).await.unwrap().is_empty());
    assert!(b.read(10, NO_WAIT).await.unwrap().is_empty());
    publish(&e, 6).await;
    assert!(b.read(10, NO_WAIT).await.unwrap().is_empty());
    assert_eq!(a.read(10, NO_WAIT).await.unwrap().len(), 6);
}

// verifies: REQ-INGEST-93JB.S2 (four shards, two instances: two each)
#[tokio::test]
async fn shards_are_shared_between_instances() {
    let Some(e) = env().await else { return };
    let ttl = Duration::from_millis(900);
    let a = sharded(&e, 4, "kz-raw", "a", ttl);
    let b = sharded(&e, 4, "kz-raw", "b", ttl);
    a.read(10, NO_WAIT).await.unwrap();
    assert_eq!(leased(&e, 4, "kz-raw", "a").await, 4);
    for _ in 0..6 {
        b.read(10, NO_WAIT).await.unwrap();
        a.read(10, NO_WAIT).await.unwrap();
        tokio::time::sleep(ttl / 3).await;
    }
    assert_eq!(leased(&e, 4, "kz-raw", "a").await, 2);
    assert_eq!(leased(&e, 4, "kz-raw", "b").await, 2);
}

// verifies: REQ-INGEST-93JB.S4 (a clean stop frees the shards at once)
#[tokio::test]
async fn a_released_shard_is_free_at_once() {
    let Some(e) = env().await else { return };
    let ttl = Duration::from_secs(60);
    let a = consumer(&e, "kz-raw", "a", ttl);
    publish(&e, 1).await;
    let got = a.read(10, NO_WAIT).await.unwrap();
    a.release().await.unwrap();
    let b = consumer(&e, "kz-raw", "b", ttl);
    assert_eq!(payloads(&b.read(10, NO_WAIT).await.unwrap()), ["m0"]);
    assert_eq!(leased(&e, 1, "kz-raw", "b").await, 1);
    drop(got);
}

// verifies: REQ-INGEST-93JB.S5 (a lease that is lost stops the reading)
#[tokio::test]
async fn a_lost_lease_stops_the_reading() {
    let Some(e) = env().await else { return };
    let a = consumer(&e, "kz-raw", "a", SHORT);
    a.read(10, NO_WAIT).await.unwrap();
    let key = format!("kurzhaar:lease:kz-raw:{}:0", e.prefix);
    redis::cmd("SET")
        .arg(&key)
        .arg("someone-else")
        .arg("PX")
        .arg(60_000)
        .query_async::<String>(&mut e.admin.clone())
        .await
        .unwrap();
    tokio::time::sleep(SHORT).await;
    publish(&e, 2).await;
    assert!(a.read(10, NO_WAIT).await.unwrap().is_empty());
    assert_eq!(leased(&e, 1, "kz-raw", "someone-else").await, 1);
}

// verifies: REQ-INGEST-XS9C.S1 (a message that cannot be read goes to the dead-letter stream)
#[tokio::test]
async fn dead_letter_keeps_the_bytes_and_the_reason() {
    let Some(e) = env().await else { return };
    let q = RedisQueue::new(&e.url, &e.prefix, 1).unwrap();
    q.publish("s", vec![0xff, 0x00, b'{']).await.unwrap();
    q.publish("s", b"next".to_vec()).await.unwrap();
    let c = consumer(&e, "kz-raw", "a", Duration::from_secs(60));
    let got = c.read(10, NO_WAIT).await.unwrap();
    c.dead_letter(&got[0], "not valid JSON").await.unwrap();
    c.ack(&got[1..]).await.unwrap();
    let dead = format!("{}:dead:kz-raw", e.prefix);
    assert_eq!(
        e.entries(&dead).await,
        vec![(vec![0xff, 0x00, b'{'], "s".to_string())]
    );
    let rows: Vec<(String, Vec<(String, redis::Value)>)> = redis::cmd("XRANGE")
        .arg(&dead)
        .arg("-")
        .arg("+")
        .query_async(&mut e.admin.clone())
        .await
        .unwrap();
    assert!(rows[0].1.contains(&(
        "reason".into(),
        redis::Value::BulkString(b"not valid JSON".to_vec())
    )));
    // Nothing is left pending, and the next read finds nothing.
    assert!(c.read(10, NO_WAIT).await.unwrap().is_empty());
}

// verifies: REQ-QUEUE-YATM.S2 (a pending entry is not removed, nor anything after it)
// verifies: REQ-QUEUE-YATM.S3 (a group that has not read an entry keeps it)
// verifies: REQ-QUEUE-YATM.S4 (an old entry every group acknowledged is removed)
#[tokio::test]
async fn retention_removes_only_what_every_group_has_finished() {
    let Some(e) = env().await else { return };
    publish(&e, 4).await;
    let stream = format!("{}:0", e.prefix);
    let fast = consumer(&e, "kz-raw", "a", Duration::from_secs(60));
    let slow = consumer(&e, "kz-api", "a", Duration::from_secs(60));
    let day = Duration::from_secs(24 * 3600);

    // The slow group has read nothing: all four entries stay although they are "old".
    let got = fast.read(10, NO_WAIT).await.unwrap();
    slow.read(0, NO_WAIT).await.ok();
    fast.ack(&got).await.unwrap();
    assert_eq!(fast.trim(day, far_future()).await.unwrap(), 0);
    assert_eq!(e.xlen(&stream).await, 4);

    // The slow group takes all four and acknowledges only the first one: one entry goes.
    let slow_got = slow.read(10, NO_WAIT).await.unwrap();
    slow.ack(&slow_got[..1]).await.unwrap();
    assert_eq!(fast.trim(day, far_future()).await.unwrap(), 1);
    assert_eq!(e.xlen(&stream).await, 3);

    // The pending m1 holds back m2 and m3 even though m2 is acknowledged.
    slow.ack(&slow_got[2..]).await.unwrap();
    assert_eq!(fast.trim(day, far_future()).await.unwrap(), 0);
    assert_eq!(e.xlen(&stream).await, 3);

    // Everything acknowledged: the rest goes, but nothing newer than the retention period.
    slow.ack(&slow_got[1..2]).await.unwrap();
    assert_eq!(fast.trim(day, 0).await.unwrap(), 0);
    assert_eq!(e.xlen(&stream).await, 3);
    assert_eq!(fast.trim(day, far_future()).await.unwrap(), 3);
}

// verifies: REQ-INGEST-93JB.S1 (the documented consumer account can do all a consumer does)
#[tokio::test]
async fn the_documented_account_is_enough() {
    let Some(e) = env().await else { return };
    let user = format!("kz-consumer-{}", std::process::id());
    // The rules of deploy/README.md, with this test's key names.
    let mut acl = redis::cmd("ACL");
    acl.arg("SETUSER")
        .arg(&user)
        .arg("reset")
        .arg("on")
        .arg(">pw");
    for key in [
        format!("~{}:*", e.prefix),
        format!("~kurzhaar:lease:kz-raw:{}:*", e.prefix),
        format!("~kurzhaar:members:kz-raw:{}:*", e.prefix),
    ] {
        acl.arg(key);
    }
    acl.arg("-@all");
    for command in [
        "xreadgroup",
        "xack",
        "xautoclaim",
        "xgroup|create",
        "xpending",
        "xinfo|groups",
        "xtrim",
        "xadd",
        "ping",
        "eval",
        "get",
        "set",
        "del",
        "pexpire",
        "time",
        "zadd",
        "zrem",
        "zcard",
        "zremrangebyscore",
    ] {
        acl.arg(format!("+{command}"));
    }
    acl.query_async::<String>(&mut e.admin.clone())
        .await
        .unwrap();
    publish(&e, 3).await;
    let c = RedisConsumer::new(
        &e.url_for(&user, "pw"),
        ConsumerConfig {
            prefix: e.prefix.clone(),
            shards: 1,
            group: "kz-raw".into(),
            consumer: "a".into(),
            dead_stream: format!("{}:dead:kz-raw", e.prefix),
            lease_ttl: SHORT,
        },
    )
    .unwrap();
    let got = c.read(10, NO_WAIT).await.unwrap();
    assert_eq!(got.len(), 3);
    c.dead_letter(&got[0], "x").await.unwrap();
    c.ack(&got[1..2]).await.unwrap();
    tokio::time::sleep(SHORT).await;
    // Renewal, the pending entry again, statistics, retention and release.
    assert_eq!(c.read(10, NO_WAIT).await.unwrap().len(), 0);
    assert_eq!(c.stats(far_future()).await.unwrap().pending, 1);
    c.trim(Duration::ZERO, far_future()).await.unwrap();
    c.release().await.unwrap();
    redis::cmd("ACL")
        .arg("DELUSER")
        .arg(&user)
        .query_async::<i64>(&mut e.admin.clone())
        .await
        .unwrap();
}
