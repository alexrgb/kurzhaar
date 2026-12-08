---
id: REQ-ADMIN-M6W0
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-DW71
    - ADR-0GM5
---
### Requirement: Notify listeners of site and key changes on commit
The system SHALL send `NOTIFY kurzhaar_sites` in every transaction that changes a site or a site key, and `NOTIFY kurzhaar_api_keys` in every transaction that changes an API key.

#### Scenario: Site disabled {#S1}
- **WHEN** an administrator disables a site
- **THEN** a listener on `kurzhaar_sites` receives a notification after the commit

#### Scenario: Rolled back {#S2}
- **WHEN** a change fails and its transaction is rolled back
- **THEN** no notification is delivered

#### Scenario: Key revoked {#S3}
- **WHEN** an API key is revoked
- **THEN** a listener on `kurzhaar_api_keys` receives a notification
