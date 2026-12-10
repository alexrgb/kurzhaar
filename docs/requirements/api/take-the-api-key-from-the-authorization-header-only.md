---
id: REQ-API-AG5D
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
    - ADR-0GM5
---
### Requirement: Take the API key from the Authorization header only
The system SHALL accept an API key only as `Authorization: Bearer <key>`, SHALL answer a missing, malformed, unknown, revoked or expired key with the same 401, and SHALL require the scope `read:stats` for sites and statistics.

#### Scenario: Same answer {#S1}
- **WHEN** a request has no key, an unknown key, a revoked key or an expired key
- **THEN** each gets 401 with the same body

#### Scenario: Key in the URL {#S2}
- **WHEN** a valid key is sent as a query parameter only
- **THEN** the answer is 401

#### Scenario: Missing scope {#S3}
- **WHEN** a valid key without `read:stats` requests statistics
- **THEN** the answer is 403
