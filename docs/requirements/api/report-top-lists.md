---
id: REQ-API-GWXX
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
    - ADR-S22Y
---
### Requirement: Report top lists
The system SHALL return the top pages, entry pages, exit pages, referrers and countries of a site for a date range, in the order the query templates define, with 10 rows by default and at most 1000.

#### Scenario: Lists {#S1}
- **WHEN** the golden dataset is loaded and each list is requested
- **THEN** rows, order and numbers equal the expected values of the golden dataset

#### Scenario: Limit {#S2}
- **WHEN** a list is requested with `limit=3`
- **THEN** at most three rows are returned

#### Scenario: Limit out of range {#S3}
- **WHEN** `limit` is 0, 1001 or not a number
- **THEN** the request is rejected with 400
