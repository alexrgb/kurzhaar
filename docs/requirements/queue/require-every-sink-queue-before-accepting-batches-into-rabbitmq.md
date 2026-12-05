---
id: REQ-QUEUE-FT7W
type: requirement
status: draft
links:
  decided-by:
    - ADR-P57F
---
### Requirement: Require every sink queue before accepting batches into RabbitMQ
The system SHALL be not ready and SHALL refuse batches while any of the configured sink queues does not exist, and SHALL never declare exchanges or queues itself.

#### Scenario: Missing queue {#S1}
- **WHEN** one required queue does not exist
- **THEN** readiness is red, batches get 503, and the queue is not created

#### Scenario: All present {#S2}
- **WHEN** every required queue exists
- **THEN** readiness is green
