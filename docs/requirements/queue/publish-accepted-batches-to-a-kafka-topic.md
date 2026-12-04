---
id: REQ-QUEUE-JKGV
type: requirement
status: draft
links:
  decided-by:
    - ADR-AYWJ
---
### Requirement: Publish accepted batches to a Kafka topic
The system SHALL write each accepted batch to the Kafka topic with the session hash as the record key and acknowledge the batch to the tracker only after every in-sync replica required by the cluster has acknowledged the record.

#### Scenario: Written before 202 {#S1}
- **WHEN** the collector accepts a batch and the queue is Kafka
- **THEN** the answer 202 is sent after the broker acknowledged the record, and the record key is the session hash

#### Scenario: Broker down {#S2}
- **WHEN** the broker does not acknowledge within two seconds
- **THEN** the collector answers 503 with Retry-After and nothing is reported as accepted

#### Scenario: No URL {#S3}
- **WHEN** `queue` is `kafka` and no URL is set
- **THEN** the collector refuses to start and names the setting
