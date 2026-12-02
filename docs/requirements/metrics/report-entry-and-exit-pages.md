---
id: REQ-METRICS-R6AA
type: requirement
status: draft
links:
  decided-by:
    - ADR-RWB4
---
### Requirement: Report entry and exit pages
The system SHALL report the path of the first pageview of a visit as its entry page and the path of the last pageview as its exit page.

#### Scenario: Three page visit {#S1}
- **WHEN** a visit views /a then /b then /c
- **THEN** the entry page is /a and the exit page is /c

#### Scenario: Events arrive out of order {#S2}
- **WHEN** the events of a visit are inserted in several batches and not in time order
- **THEN** the entry page is still the path of the earliest pageview and the exit page the path of the latest
