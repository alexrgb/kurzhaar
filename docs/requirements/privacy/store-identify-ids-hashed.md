---
id: REQ-PRIVACY-4P6B
type: requirement
status: draft
links:
  decided-by:
    - ADR-WXH3
    - ADR-83V0
    - ADR-S32J
---
### Requirement: Store identify ids hashed
The system SHALL store identify ids only as an HMAC keyed with a per-site secret.

#### Scenario: Identify event {#S1}
- **WHEN** a user is identified with id u1
- **THEN** the stored value is the keyed hash and not u1

#### Scenario: No per-site secret {#S2}
- **WHEN** a batch carries an identify id and no per-site secret is available to hash it
- **THEN** the id is neither in the queue message nor in the stored event

#### Scenario: Key per site {#S3}
- **WHEN** the same id is identified on two sites by a collector with a master key
- **THEN** the two stored values differ, and each equals the value in the shared test vectors

#### Scenario: Same user on another replica or day {#S4}
- **WHEN** two collectors with the same master key receive one id for one site, on different days
- **THEN** the stored value is the same

#### Scenario: Unusable key {#S5}
- **WHEN** the collector starts with an identity key that is not 64 hex characters
- **THEN** it does not start, and neither its output nor its logs contain the value

#### Scenario: Raw id left in the queue {#S6}
- **WHEN** a consumer reads a message with an `identity` field, or a `uid_hash` that is not 32 lowercase hex characters
- **THEN** the stored event has an empty `uid_hash`
