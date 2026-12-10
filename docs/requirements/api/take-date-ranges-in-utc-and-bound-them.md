---
id: REQ-API-G0T1
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
---
### Requirement: Take date ranges in UTC and bound them
The system SHALL read `from` and `to` as UTC dates in the form `YYYY-MM-DD`, both included, SHALL allow at most 31 days for an hourly series and at most 400 days for every other request, and SHALL pass them to ClickHouse as query parameters.

#### Scenario: One day {#S1}
- **WHEN** `from` and `to` are the same date
- **THEN** events from 00:00:00 to 23:59:59 UTC of that date are counted

#### Scenario: Bad range {#S2}
- **WHEN** a date is missing or malformed, or `to` is before `from`
- **THEN** the request is rejected with 400 and no query runs

#### Scenario: Too long {#S3}
- **WHEN** an hourly series spans 32 days, or a summary spans 401 days
- **THEN** the request is rejected with 400

#### Scenario: Injection {#S4}
- **WHEN** a parameter or a site id holds SQL
- **THEN** it is treated as a value and changes nothing in the query
