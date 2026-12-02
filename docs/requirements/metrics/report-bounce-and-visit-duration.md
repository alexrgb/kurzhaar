---
id: REQ-METRICS-C3TZ
type: requirement
status: draft
links:
  decided-by:
    - ADR-RWB4
---
### Requirement: Report bounce and visit duration
The system SHALL count a visit with one pageview and no custom events as a bounce and compute duration as the time between its first and last event plus the engaged time of the last page.

#### Scenario: Single page visit {#S1}
- **WHEN** a visit has one pageview and no custom events
- **THEN** it counts as a bounce

#### Scenario: Engaged time of the last page {#S2}
- **WHEN** the first and the last action of a visit are 10 minutes apart and the last engagement event reports 20 seconds
- **THEN** the duration of the visit is 10 minutes and 20 seconds

#### Scenario: A custom event is not a bounce {#S3}
- **WHEN** a visit has one pageview and one custom event
- **THEN** it does not count as a bounce

#### Scenario: Visit that crosses midnight {#S4}
- **WHEN** a visit starts at 23:50 and its last action is at 00:10 of the next day
- **THEN** it is counted once, on the day of its first action
