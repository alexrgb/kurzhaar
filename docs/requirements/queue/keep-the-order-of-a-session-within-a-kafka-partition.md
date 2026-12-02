---
id: REQ-QUEUE-TNA9
type: requirement
status: draft
links:
  decided-by:
    - ADR-AYWJ
---
### Requirement: Keep the order of a session within a Kafka partition
The system SHALL use the partition key as the Kafka record key so that all messages of one session go to one partition in the order they were written.

#### Scenario: Same key, same partition {#S1}
- **WHEN** several batches have the same session hash
- **THEN** they are in one partition, in the order they were published

#### Scenario: Spread {#S2}
- **WHEN** many different keys are published to a topic with several partitions
- **THEN** more than one partition receives messages
