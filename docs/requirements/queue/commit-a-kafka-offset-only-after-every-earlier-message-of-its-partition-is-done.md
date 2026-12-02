---
id: REQ-QUEUE-6YA5
type: requirement
status: draft
links:
  decided-by:
    - ADR-AYWJ
---
### Requirement: Commit a Kafka offset only after every earlier message of its partition is done
The system SHALL commit a partition offset only up to the end of the longest run of messages that the sink has confirmed, so that no message is skipped.

#### Scenario: Gap holds the commit {#S1}
- **WHEN** messages 1 and 3 of a partition are done and message 2 is not
- **THEN** the committed offset points at message 2

#### Scenario: Redelivery after a crash {#S2}
- **WHEN** a consumer stops after inserting but before committing
- **THEN** the messages are read again and the batch token keeps the insert from counting twice

#### Scenario: Retry limit per lifetime {#S3}
- **WHEN** one message fails five times in one process lifetime
- **THEN** it goes to the dead-letter topic with the reason and is marked done

#### Scenario: Back pressure {#S4}
- **WHEN** the number of messages read and not done reaches `max_unacked`
- **THEN** the consumer stops reading until the number falls
