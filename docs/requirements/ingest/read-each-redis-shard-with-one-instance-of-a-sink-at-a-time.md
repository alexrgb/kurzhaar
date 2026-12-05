---
id: REQ-INGEST-93JB
type: requirement
status: draft
links:
  decided-by:
    - ADR-EEQX
---
### Requirement: Read each Redis shard with one instance of a sink at a time
The system SHALL let only one instance of a sink read a Redis shard at a time, spread the shards over the live instances, and let another instance take a shard over when its holder stops or dies.

#### Scenario: One shard, two instances {#S1}
- **WHEN** two instances of one sink read a queue with one shard
- **THEN** only one receives messages and a session of many messages gets one visit id

#### Scenario: Several shards {#S2}
- **WHEN** two instances read a queue with four shards
- **THEN** each holds two shards

#### Scenario: Holder dies {#S3}
- **WHEN** the holder of a shard stops renewing its lease
- **THEN** within the lease time another instance takes the shard and processes its pending entries before new ones

#### Scenario: Clean stop {#S4}
- **WHEN** an instance stops cleanly
- **THEN** its leases are free at once

#### Scenario: Lease lost {#S5}
- **WHEN** an instance cannot renew a lease
- **THEN** it stops reading that shard and does not acknowledge unfinished entries of it
