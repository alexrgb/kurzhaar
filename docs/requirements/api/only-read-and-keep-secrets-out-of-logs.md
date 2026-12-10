---
id: REQ-API-YKTC
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
    - ADR-XET8
---
### Requirement: Only read, and keep secrets out of logs
The system SHALL work with a ClickHouse account that can only select from the API database and a Postgres login that is a member of `kurzhaar_service_reader` only, SHALL read connection strings from the environment only, and SHALL never write a key, password or connection string to logs, metrics or error answers.

#### Scenario: Least privilege {#S1}
- **WHEN** the service runs with those two accounts
- **THEN** every endpoint works

#### Scenario: Logs {#S2}
- **WHEN** requests with valid and invalid keys are made and a database fails
- **THEN** logs, metrics and answers hold no key, password or connection string
