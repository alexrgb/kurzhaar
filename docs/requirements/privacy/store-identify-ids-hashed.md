---
id: REQ-PRIVACY-4P6B
type: requirement
status: draft
links:
  decided-by:
    - ADR-WXH3
    - ADR-83V0
---
### Requirement: Store identify ids hashed
The system SHALL store identify ids only as an HMAC keyed with a per-site secret.

#### Scenario: Identify event {#S1}
- **WHEN** a user is identified with id u1
- **THEN** the stored value is the keyed hash and not u1

#### Scenario: No per-site secret {#S2}
- **WHEN** a batch carries an identify id and no per-site secret is available to hash it
- **THEN** the id is neither in the queue message nor in the stored event
