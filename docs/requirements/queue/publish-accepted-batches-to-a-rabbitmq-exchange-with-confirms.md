---
id: REQ-QUEUE-A66Y
type: requirement
status: draft
links:
  decided-by:
    - ADR-P57F
---
### Requirement: Publish accepted batches to a RabbitMQ exchange with confirms
The system SHALL publish each accepted batch as a persistent message to the fanout exchange and acknowledge the batch to the tracker only after the broker has confirmed the publish.

#### Scenario: Confirmed before 202 {#S1}
- **WHEN** the collector accepts a batch and the queue is RabbitMQ
- **THEN** the answer 202 is sent after the confirm, and every bound sink queue holds the message

#### Scenario: Broker down or silent {#S2}
- **WHEN** no confirm arrives within two seconds
- **THEN** the collector answers 503 with Retry-After

#### Scenario: Unroutable or rejected {#S3}
- **WHEN** the broker returns the message or sends a negative confirm
- **THEN** the publish fails

#### Scenario: No URL {#S4}
- **WHEN** `queue` is `rabbitmq` and no URL is set
- **THEN** the collector refuses to start and names the setting
