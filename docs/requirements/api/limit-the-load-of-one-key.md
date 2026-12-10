---
id: REQ-API-2FME
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
---
### Requirement: Limit the load of one key
The system SHALL limit each key to 600 requests a minute and 10 concurrent requests per instance, answering 429 with `Retry-After` beyond that, and SHALL limit the time and memory of every ClickHouse query.

#### Scenario: Too many requests {#S1}
- **WHEN** a key sends its 601st request within a minute
- **THEN** the answer is 429 with `Retry-After`, and other keys are not affected

#### Scenario: Too many at once {#S2}
- **WHEN** a key has 10 requests in progress and sends another
- **THEN** the answer is 429

#### Scenario: Slow query {#S3}
- **WHEN** a query exceeds its time limit
- **THEN** the request fails with an error that shows no SQL, address or credential
