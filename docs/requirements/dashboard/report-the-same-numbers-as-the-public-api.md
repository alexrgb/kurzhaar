---
id: REQ-DASHBOARD-PMGN
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-S22Y
---
### Requirement: Report the same numbers as the public API
The dashboard backend SHALL serve a site's summary, time series and top lists from the dashboard database with the shared query templates, with the same names, parameters and limits as the public API.

#### Scenario: Golden numbers {#S1}
- **WHEN** the golden datasets are loaded into the dashboard database and every report is requested
- **THEN** every number equals the expected value of the golden dataset

#### Scenario: Bad parameters {#S2}
- **WHEN** a date is missing or malformed, the range is too long, or a limit is out of bounds
- **THEN** the answer is 400 and no query runs

#### Scenario: Unknown site {#S3}
- **WHEN** a report is asked for a deleted or unknown site
- **THEN** the answer is 404
