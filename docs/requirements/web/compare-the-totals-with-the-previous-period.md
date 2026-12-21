---
id: REQ-WEB-4BVA
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-S22Y
---
### Requirement: Compare the totals with the previous period
The dashboard web app SHALL let the user switch on a comparison of the totals with the previous period, the period of the same length that ends the day before the chosen one, SHALL keep the choice in the address, and SHALL show for each total the previous value and the change.

#### Scenario: Previous period defined {#S1}
- **WHEN** the chosen period is today, 7 days, 30 days or two dates
- **THEN** the previous period is the same number of days ending the day before the first day, and its dates are shown in UTC

#### Scenario: Change shown {#S2}
- **WHEN** the comparison is on and both periods are loaded
- **THEN** each total shows the previous value and the change: a percentage for counts and the visit duration, and percentage points for the bounce rate; a change from zero is shown as new, and zero against zero as no change

#### Scenario: Previous period cannot be loaded {#S3}
- **WHEN** the previous period cannot be loaded or lies before 1970
- **THEN** the totals of the chosen period are still shown, with a note that the comparison is unavailable

#### Scenario: Choice kept {#S4}
- **WHEN** the user switches the comparison on and reloads or shares the address
- **THEN** the comparison is on again; when it is off the address carries no mention of it
