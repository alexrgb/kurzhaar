---
id: ADR-AYWJ
type: adr
status: accepted
links:
  refines:
    - ADR-GTN9
    - ADR-HB8W
---
# ADR-AYWJ: Use Kafka as a queue backend with offset commits after the insert

## Context

ADR-GTN9 makes the queue selectable and names Kafka for installs that outgrow Redis (see "When to move to Kafka" in `deploy/README.md`). ADR-9FWC fixed the Redis layout and ADR-HB8W fixed how a consumer behaves through the `Consumer` trait: read, acknowledge after a durable insert, dead-letter bad data, back pressure, statistics, retention. Kafka has no per-message acknowledgement, no pending list and no delivery counter, so each of those needs a deliberate mapping. This record fixes the mapping so that the collector, the consumer binary and the operator documentation agree. RabbitMQ gets its own record.

## Decision

- **Topic.** Messages go to one topic, `kurzhaar.events` (the name is configurable). The record value is the envelope bytes of ADR-K8N9 as they are, and the record key is the partition key (the session hash). The operator creates the topic with the number of partitions they want; Kurzhaar never creates or alters topics. Documentation gives the command and the settings to use (`retention.ms`, `min.insync.replicas`).
- **Order.** Kafka keeps the order inside a partition and sends equal keys to one partition, which is what `Queue::publish` promises (REQ-QUEUE-TNA9). Adding partitions moves keys, so it is a deployment change made after the consumers have drained the topic, like a shard-count change on Redis. `queue_shards` is ignored for Kafka.
- **Write.** The collector produces with `acks=all` and `enable.idempotence=true` and answers 202 only after the broker has acknowledged the record (REQ-QUEUE-JKGV). The write has a two second timeout; a timeout or an error makes the publish fail and the collector answers `503` with `Retry-After`. Readiness is a metadata request with a short timeout. Durability then depends on the cluster (`min.insync.replicas`), and the documentation says so.
- **Groups.** Each sink has its own Kafka consumer group, `kz-<sink>` (ADR-HB8W). Auto commit is off and the offset reset is `earliest`, so a new group starts from the oldest retained record. Rebalancing replaces `XAUTOCLAIM`: a partition whose consumer died goes to another consumer of the group and its uncommitted records are read again.
- **Acknowledge.** `ack` marks records done in memory. The consumer commits, per partition, only the offset after the longest run of done records starting at the committed offset (REQ-QUEUE-6YA5). A record is therefore never skipped over a gap, so a crash can only cause redelivery and never loss. Commits are sent synchronously after each batch and on shutdown and on partition revoke.
- **Redelivery.** After a rebalance or a crash, records after the committed offset come again. The batch token in the envelope makes the insert idempotent (ADR-HB8W, ADR-D3BB); the visit state is rebuilt from ClickHouse at start as before (ADR-RWB4).
- **Failed records.** A record that was read but neither inserted nor set aside (for example because the dead-letter topic could not be written) is handed to the sink again after five seconds, since Kafka will not send it again within the same assignment.
- **Delivery count.** Kafka does not count deliveries. The consumer counts failed attempts per (partition, offset) in memory, so the limit of five from ADR-HB8W holds for one process lifetime and starts again after a restart or a rebalance. A message that keeps failing is therefore dead-lettered after at most five attempts per lifetime, not five in total. This is accepted and documented.
- **Dead letters.** A message that cannot be inserted is produced to `kurzhaar.dead.<sink>` with the reason in a header and then marked done. The topic is created by the operator, like the main one, and its retention is theirs to set; the cap of 10,000 from Redis does not apply.
- **Back pressure.** With `max_unacked` records read and not done, the consumer pauses the assigned partitions and resumes them when the count falls, instead of reading on.
- **Statistics.** `lag` is the end offset minus the committed offset, summed over the assigned partitions; `pending` is the records read and not yet done by this process; the age of the oldest pending message is the record timestamp of the first uncommitted record (REQ-QUEUE-5CF4).
- **Retention.** Kafka removes records by the topic's own `retention.ms` and `retention.bytes`, not by what consumers have finished. Unlike Redis, a consumer that falls behind by more than the retention loses records. The consumer's `trim` therefore does nothing and reports 0, and the documentation tells operators to set retention well above the longest outage they accept and to alert on lag. This is the one place where Kafka is less safe than Redis with `noeviction`.
- **Access.** The connection string is read from the environment only and has the form `kafka://[user:password@]host:port[,host:port]`; `kafkas://` turns on TLS, and a user and password select SASL (PLAIN or SCRAM, set by a separate option). The documentation gives ACLs: the collector needs `Write` and `Describe` on the topic; a consumer needs `Read` and `Describe` on the topic, `Read` on its group, and `Write` on its dead-letter topic (REQ-QUEUE-12SP).
- **Selection.** `queue = "kafka"` joins `memory` and `redis`; a missing URL stops the start (REQ-QUEUE-BMGT).
- **Driver.** The `rdkafka` crate on librdkafka, with the static build and TLS. A pure Rust client was rejected because the ones available do not offer consumer groups with rebalancing. librdkafka is a C library and only it is built and linked; its C++ wrapper `librdkafka++` is neither built nor used. Linking a system librdkafka instead (the crate's `dynamic-linking` feature) was rejected: the crate needs version 2.16.0 or later, Debian bookworm has 2.0.2 and trixie 2.8.0, so images and Linux hosts would need a third-party package source.

## Consequences

- The Rust build compiles librdkafka and OpenSSL from source with a C compiler, make and perl; builds get slower. A C++ compiler must also be installed, only because librdkafka's `configure` script checks for one; no C++ is compiled into the binary, and the runtime image needs no compiler. The librdkafka build script fails in a directory path that contains spaces, so such a checkout sets `CARGO_TARGET_DIR` to a path without them.
- The same integration tests run against a real single-node Kafka (the `queue-kafka` compose profile), in CI beside Redis.
- A consumer that falls behind the topic retention loses messages; Redis does not. Operators need lag alerts and generous retention.
- Moving between queues needs the old queue drained first.
- Per-lifetime delivery counting means a poison message can be tried up to five times after each restart.
- Commits wait for gaps, so one slow record holds the committed offset of its partition and the lag number; this is intended.
