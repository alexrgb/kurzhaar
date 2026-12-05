---
id: REQ-INGEST-THQ5
type: requirement
status: draft
links:
  decided-by:
    - ADR-EEQX
---
### Requirement: Rebuild the visit state when an instance takes over events of other sessions
The system SHALL rebuild the visit state from the sink's cluster before assigning visits to messages it may receive only since a change of ownership.

#### Scenario: Redis takeover {#S1}
- **WHEN** an instance takes over a shard in the middle of a visit
- **THEN** the later events of the visit get the same visit id

#### Scenario: Kafka rebalance {#S2}
- **WHEN** a partition with an open visit moves to another instance
- **THEN** the later events of the visit get the same visit id

#### Scenario: RabbitMQ standby {#S3}
- **WHEN** a standby becomes active in the middle of a visit
- **THEN** the later events of the visit get the same visit id

#### Scenario: Newer state kept {#S4}
- **WHEN** the state held for a session is newer than the stored one
- **THEN** the rebuild leaves it unchanged
