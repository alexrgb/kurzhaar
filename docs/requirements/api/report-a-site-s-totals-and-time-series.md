---
id: REQ-API-QKF2
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
    - ADR-S22Y
---
### Requirement: Report a site's totals and time series
The system SHALL return, for a site and a date range, the totals (visitors, views, custom events, visits, bounce rate, average visit duration) and a series of views, visitors and custom events per hour or per day, computed with the query templates of `schema/templates/queries`.

#### Scenario: Totals {#S1}
- **WHEN** the golden dataset is loaded and the summary of a site is requested for its dates
- **THEN** every number equals the expected value of the golden dataset

#### Scenario: Series {#S2}
- **WHEN** a series is requested per day and per hour
- **THEN** each point holds the views, visitors and custom events of that day or hour, in time order

#### Scenario: No data {#S3}
- **WHEN** a range without events is requested
- **THEN** the totals are zero and the bounce rate and average duration are zero, not an error
