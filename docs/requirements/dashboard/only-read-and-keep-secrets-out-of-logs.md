---
id: REQ-DASHBOARD-XPJ4
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
---
### Requirement: Only read, and keep secrets out of logs
The dashboard backend SHALL work with a ClickHouse account that can only select from the dashboard database and a Postgres login that can only read the site list, and SHALL NOT write secrets to logs or answers.

#### Scenario: Least privilege {#S1}
- **WHEN** every endpoint is called with those two accounts
- **THEN** each works, and the Postgres login cannot read API keys or users

#### Scenario: No secrets {#S2}
- **WHEN** requests succeed and fail, including with the databases unreachable
- **THEN** logs and answers hold no token, password or connection string, and no SQL
