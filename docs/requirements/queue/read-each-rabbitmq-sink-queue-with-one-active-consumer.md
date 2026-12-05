---
id: REQ-QUEUE-QV8G
type: requirement
status: draft
links:
  decided-by:
    - ADR-P57F
---
### Requirement: Read each RabbitMQ sink queue with one active consumer
The system SHALL have at most one instance of a sink receiving messages from its queue at a time, with any other instance as a standby.

#### Scenario: Second instance {#S1}
- **WHEN** two instances of one sink are connected
- **THEN** only one receives messages, in publish order

#### Scenario: Takeover {#S2}
- **WHEN** the active instance stops
- **THEN** the standby receives the unacknowledged and the new messages

#### Scenario: Independent sinks {#S3}
- **WHEN** two sinks read
- **THEN** each receives every message
