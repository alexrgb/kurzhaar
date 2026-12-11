---
id: REQ-DASHBOARD-962Y
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-XET8
---
### Requirement: Show how fresh the data is
The dashboard backend SHALL return the time of the newest stored event of a site.

#### Scenario: With events {#S1}
- **WHEN** a site has events
- **THEN** the answer is the time of the newest one

#### Scenario: Without events {#S2}
- **WHEN** a site has no stored event of the last 30 days
- **THEN** the answer says there is none, not an error
