---
id: REQ-QUEUE-5CF4
type: requirement
status: draft
links:
  decided-by:
    - ADR-AYWJ
---
### Requirement: Report Kafka consumer lag and the age of the oldest uncommitted message
The system SHALL report the group's lag, the number of messages read and not done, and the age of the oldest uncommitted message, in the same fields as for Redis.

#### Scenario: Lag {#S1}
- **WHEN** a topic holds messages the group has not read
- **THEN** `lag` is their number

#### Scenario: Oldest uncommitted {#S2}
- **WHEN** a message has been read and not committed for ten seconds
- **THEN** the oldest age is about ten seconds

#### Scenario: Retention does not trim {#S3}
- **WHEN** the retention job runs on a Kafka queue
- **THEN** it removes nothing and reports 0
