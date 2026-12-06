---
id: ADR-EEQX
type: adr
status: accepted
links:
  refines:
    - ADR-HB8W
    - ADR-9FWC
    - ADR-RWB4
    - ADR-AYWJ
    - ADR-P57F
---
# ADR-EEQX: Give every Redis shard one reader per sink and rebuild visit state when ownership changes

## Context

ADR-HB8W says that more instances of a sink can share a Redis group because the partition key keeps a session's events in one stream shard. That is wrong: Redis hands the entries of one stream to the members of a group in turn, with no regard to the key. Two instances of one sink on one shard therefore each hold part of a session's visit state. A test with two instances, one session and twenty pageviews one second apart gave two visit ids instead of one (RISK-8ZGK).

A second gap shows once one instance reads a session at a time: the visit state (ADR-RWB4) is rebuilt only when a process starts. An instance that takes over sessions later, after a Redis takeover, a Kafka rebalance or a RabbitMQ standby becoming active, does not know their open visits.

## Decision

This amends ADR-HB8W: instances of a sink share a Redis queue by shard, not by message.

- **A lease per shard and group.** An instance reads a shard only while it holds the lease `kurzhaar:lease:<group>:<stream>`, a key holding the instance name, taken with `SET NX PX` and 15 seconds to live, renewed every 5 seconds and released on a clean stop. Renewal and release act only if the key still holds the instance's name (one atomic script).
- **Fair share.** Instances of a group note a heartbeat in `kurzhaar:members:<group>:<first stream of the sink>`. Each takes free leases up to the number of shards divided by the number of live members, rounded up, and releases leases above that share between two batches, when nothing is in flight. With more instances than shards the extra ones are standbys. The number of shards is therefore the limit of a sink's parallelism; an operator who wants more instances raises `queue_shards` (with the drain of ADR-9FWC).
- **Taking a shard over.** A new holder first claims every pending entry of the stream (`XAUTOCLAIM` with no idle time, since the previous holder no longer has the lease), processes them, and only then reads new entries, so the order of a session is kept. This replaces the takeover of entries idle for 60 seconds.
- **Losing a lease.** An instance that cannot renew a lease stops reading that shard at once and does not acknowledge entries of it that it has not yet inserted. An instance that stalls for longer than the lease and then finishes an insert may repeat work of the new holder; the batch token drops the duplicate rows (ADR-HB8W). Visit ids of such a batch may differ from the new holder's; this is accepted as rare.
- **Ownership generation.** The `Consumer` trait gets a generation number that rises whenever the set of sessions the instance may receive grows: a Redis lease taken, a Kafka partition assigned, the first RabbitMQ delivery on a connection (a standby that becomes active gets its first delivery then). When the read loop sees a new generation it rebuilds the visit state from its ClickHouse cluster, as at start, before it assigns a visit to the deliveries of that generation. Rebuilding adds to the state held and never replaces a newer entry with an older one.
- **Access.** A consumer's Redis account additionally needs `SET`, `GET`, `EVAL`, `PEXPIRE`, `DEL`, `TIME`, `ZADD`, `ZREM`, `ZCARD` and `ZREMRANGEBYSCORE` on the lease and member keys.
- **Upgrade.** Instances from before this change ignore leases. All instances of a sink are stopped before the new version starts.

## Consequences

- Visits stay whole with several instances on Redis, and scaling is by shard, as on Kafka by partition.
- With the default of one shard, a second Redis instance adds failover and no throughput.
- A crashed holder's shard waits up to 15 seconds for a new reader.
- Every change of ownership costs one query to ClickHouse; if ClickHouse is down the instance waits, as at start.
- Clock-independent: leases use Redis expiry. A Redis restart or failover can lose a lease early, giving two readers for up to one renewal period.
- Rejected: visit state shared in Redis (a round trip per event and a second source of truth) and a single active instance per sink (no way to scale Redis at all).
