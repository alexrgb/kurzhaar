---
id: REQ-API-M0SM
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
---
### Requirement: List the sites a key may read
The system SHALL list the id, name and time zone of the sites the key may read from the view `service_sites`, and SHALL answer 404 for a site that is unknown or deleted.

#### Scenario: Restricted key {#S1}
- **WHEN** a key restricted to one site lists sites
- **THEN** only that site is returned

#### Scenario: Unrestricted key {#S2}
- **WHEN** a key without a site restriction lists sites
- **THEN** every site that is not deleted is returned

#### Scenario: Deleted site {#S3}
- **WHEN** statistics of a deleted or unknown site are requested with a key that may read every site
- **THEN** the answer is 404
