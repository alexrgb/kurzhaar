---
id: REQ-API-RQEX
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
---
### Requirement: Fail closed when the keys cannot be refreshed
The system SHALL answer requests that need a key with 503 when its copy of `service_api_keys` has not been refreshed for 60 seconds, and SHALL serve again after the next successful refresh.

#### Scenario: Short outage {#S1}
- **WHEN** Postgres is unreachable for less than 60 seconds
- **THEN** known keys keep working

#### Scenario: Long outage {#S2}
- **WHEN** Postgres has been unreachable for more than 60 seconds
- **THEN** requests get 503 and readiness fails

#### Scenario: Recovery {#S3}
- **WHEN** Postgres is reachable again
- **THEN** requests succeed without a restart, and a key revoked during the outage gets 401

#### Scenario: Never loaded {#S4}
- **WHEN** the service starts while Postgres is unreachable
- **THEN** requests get 503, not 401
