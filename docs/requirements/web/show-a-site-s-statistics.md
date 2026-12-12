---
id: REQ-WEB-NC60
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-S22Y
---
### Requirement: Show a site's statistics
The dashboard web app SHALL show, for a chosen site and period, the totals, a chart over time, the top lists and the freshness of the data, in UTC and labelled as such.

#### Scenario: A period {#S1}
- **WHEN** a user chooses a site and today, 7 days, 30 days or two dates
- **THEN** every part of the screen shows that site and period

#### Scenario: No data {#S2}
- **WHEN** the period has no events
- **THEN** the screen says so and shows zeros

#### Scenario: A failure {#S3}
- **WHEN** a report cannot be loaded
- **THEN** the screen says so and offers to try again, without showing old numbers as current
