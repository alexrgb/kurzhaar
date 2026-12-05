---
id: ADR-P57F
type: adr
status: proposed
links:
  refines:
    - ADR-GTN9
    - ADR-TDFQ
    - ADR-HB8W
---
# ADR-P57F: Use RabbitMQ quorum queues as a queue backend with one active consumer per sink

## Context

ADR-GTN9 names RabbitMQ for operators who already run it, and ADR-TDFQ says each sink gets its own queue bound to a fanout exchange. ADR-HB8W fixed how a consumer behaves through the `Consumer` trait, and ADR-AYWJ mapped Kafka onto it. RabbitMQ differs from both: a message is gone once it is acknowledged, so there is no replay; a fanout exchange silently drops what no queue is bound to receive; and several consumers of one queue take messages in turn, so a session's events would not stay with one instance, which the visit state of ADR-RWB4 needs.

## Decision

- **Topology.** One durable fanout exchange, `kurzhaar.events` (the name is configurable), and one durable **quorum queue** per sink, `kz.raw`, `kz.api` and `kz.dash`, bound to it. Each sink also has a dead-letter queue, `kz.dead.<sink>`, reached through the default exchange. The operator declares all of it; Kurzhaar never declares, changes or deletes exchanges, queues or policies. The documentation gives the definitions file, and compose loads it with a one-shot container.
- **Required queue settings.** `x-single-active-consumer`, and no delivery limit (`delivery-limit` of -1). RabbitMQ 4 gives quorum queues a default delivery limit after which a message is dropped; a long ClickHouse outage with consumer restarts must not lose messages that way. A length or byte limit, if set, uses `overflow: reject-publish`.
- **Write.** The collector publishes persistent messages (envelope bytes as the body, the session hash and a millisecond timestamp as headers) with publisher confirms and the `mandatory` flag, and answers 202 only after the confirm. A negative confirm, a returned (unroutable) message, or no answer within two seconds makes the publish fail with `503` and `Retry-After` (REQ-QUEUE-A66Y).
- **No sink may be missed.** A fanout publish succeeds when any queue is bound, so a missing sink queue would lose that sink's data without an error. The collector is configured with the queues it expects (`queue_required_queues`, default the three above) and is not ready, and refuses batches, while one is missing; it checks them with a passive declare at start, after a reconnect and with each readiness check (REQ-QUEUE-FT7W). A queue that exists but is not bound cannot be detected without management rights; the definitions file is the guard, and the documentation says so.
- **One active consumer per sink.** Each sink queue has one active consumer. A second instance of a sink is an idle standby, not extra throughput (REQ-QUEUE-QV8G). This keeps a session's events in one process and in publish order. A standby that takes over has the visit state of its own start, so visits open at the takeover can be split; the same risk as a restart with an incomplete rebuild (RISK-RFN7). Scaling a sink beyond one process needs several queues per sink and is left to a later record.
- **Read and acknowledge.** The consumer uses manual acknowledgement with a prefetch of `max_unacked` (at most 65,535), which is the back pressure: the broker sends no more until messages are acknowledged. A message is acknowledged on its own delivery tag after the insert is confirmed. A message that was neither inserted nor set aside is handed to the sink again after five seconds, as for Kafka. After a lost channel the broker redelivers everything unacknowledged, old tags are ignored, and the batch token makes the insert idempotent (REQ-QUEUE-W0XV). RabbitMQ's consumer timeout (30 minutes by default) closes the channel of a consumer that holds a message that long; this causes redelivery, not loss.
- **Delivery count.** The `x-delivery-count` header of quorum queues, plus one, so the limit of five for bad data (ADR-HB8W) survives restarts.
- **Dead letters.** A message that cannot be inserted is published, with a confirm, to `kz.dead.<sink>` with `reason` and `source` headers, and only then acknowledged. RabbitMQ's own dead-letter exchanges are not used for this.
- **Statistics.** `pending` is the messages held and not acknowledged by this process; `lag` is the ready count of the sink queue from a passive declare; the oldest pending age comes from the timestamp header of the oldest held message (REQ-QUEUE-85RB).
- **Retention.** There is none: an acknowledged message is gone. `trim` does nothing and reports 0. A sink can only be rebuilt from the RAW cluster (ADR-GTN9). An outage is survived as long as the broker has disk and the queue limits allow; then the collector answers 503.
- **Access.** The connection string, `amqp://user:password@host:5672/vhost` or `amqps://` for TLS, is read from the environment only. The documentation gives the permissions: the collector may write to the exchange and passively declare the sink queues; a consumer may read its queue and write to the default exchange for its dead-letter queue (REQ-QUEUE-H0KY). The exact permission patterns are fixed against a real broker during implementation.
- **Selection.** `queue = "rabbitmq"`; a missing URL stops the start (REQ-QUEUE-BMGT).
- **Driver.** The `lapin` crate, a pure Rust AMQP 0-9-1 client, with rustls.
- **Order of work.** The collector's write side, then the consumer, then compose, each its own pull request.

## Consequences

- The same integration tests run against a real RabbitMQ in CI, beside Redis and Kafka.
- One process per sink caps the throughput of a RabbitMQ install; larger installs should use Kafka.
- No replay: a lost or wrongly processed sink is rebuilt from RAW, and RAW itself cannot be rebuilt from the queue.
- Correctness depends on settings the operator controls (bindings, delivery limit, queue type). Readiness catches a missing queue, not a missing binding or a wrong policy.
