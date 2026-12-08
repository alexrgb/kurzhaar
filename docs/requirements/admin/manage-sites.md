---
id: REQ-ADMIN-A5AQ
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-DW71
    - ADR-S32J
---
### Requirement: Manage sites
The system SHALL let an administrator create, list, read, rename, enable, disable and delete sites, SHALL generate a site id once at creation and never change it, and SHALL delete a site by setting its deletion time.

#### Scenario: Create {#S1}
- **WHEN** an administrator creates a site with a name and a time zone
- **THEN** the response holds a generated id, the site is enabled and it has one site key

#### Scenario: Id never changes {#S2}
- **WHEN** a site is renamed or its time zone changes
- **THEN** its id stays the same, and a request that tries to set the id is rejected

#### Scenario: Disable {#S3}
- **WHEN** a site is disabled
- **THEN** its keys disappear from `collector_site_keys`, and enabling it brings them back

#### Scenario: Delete {#S4}
- **WHEN** a site is deleted
- **THEN** it has a deletion time, is no longer listed, its keys disappear from `collector_site_keys`, and its events are not touched

#### Scenario: Invalid time zone {#S5}
- **WHEN** a site is created with a time zone that is not an IANA name
- **THEN** the request is rejected with 400
