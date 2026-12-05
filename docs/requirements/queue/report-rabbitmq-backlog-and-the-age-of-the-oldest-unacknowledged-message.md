---
id: REQ-QUEUE-85RB
type: requirement
status: draft
links:
  decided-by:
    - ADR-P57F
---
### Requirement: Report RabbitMQ backlog and the age of the oldest unacknowledged message
The system SHALL report the ready count of the sink queue as `lag`, the unacknowledged messages of the process as `pending` and the age of the oldest of them.

#### Scenario: Backlog {#S1}
- **WHEN** a queue holds messages nobody has received
- **THEN** `lag` is their number

#### Scenario: Oldest unacknowledged {#S2}
- **WHEN** a message has been held for ten seconds since it was published
- **THEN** the oldest age is about ten seconds

#### Scenario: No retention job {#S3}
- **WHEN** the retention job runs on a RabbitMQ queue
- **THEN** it removes nothing and reports 0
