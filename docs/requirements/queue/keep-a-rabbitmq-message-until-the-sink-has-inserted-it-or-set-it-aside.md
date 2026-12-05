---
id: REQ-QUEUE-W0XV
type: requirement
status: draft
links:
  decided-by:
    - ADR-P57F
---
### Requirement: Keep a RabbitMQ message until the sink has inserted it or set it aside
The system SHALL acknowledge a message only after the sink has confirmed its insert or after the broker has confirmed its copy in the dead-letter queue.

#### Scenario: Crash before acknowledge {#S1}
- **WHEN** a consumer stops after inserting and before acknowledging
- **THEN** the message is delivered again and counted once

#### Scenario: Dead letter {#S2}
- **WHEN** a message cannot be read or is rejected as bad data after five deliveries
- **THEN** it is in the dead-letter queue with its bytes and the reason, and no longer in the sink queue

#### Scenario: Back pressure {#S3}
- **WHEN** `max_unacked` messages are unacknowledged
- **THEN** no further message is delivered until one is acknowledged

#### Scenario: Many redeliveries {#S4}
- **WHEN** a message is redelivered more than twenty times because the store is down
- **THEN** it is still in the queue
