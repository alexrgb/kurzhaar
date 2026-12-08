---
id: REQ-ADMIN-X930
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-DW71
---
### Requirement: Manage site keys
The system SHALL let an administrator add a public key to a site, list a site's keys and revoke a key, and SHALL allow several active keys per site.

#### Scenario: Replace a key {#S1}
- **WHEN** an administrator adds a second key and then revokes the first
- **THEN** both keys are accepted between the two steps, and only the second afterwards

#### Scenario: Key format {#S2}
- **WHEN** a key is generated
- **THEN** it is unique across all sites and made of random characters that are safe in a URL

#### Scenario: Revoked key {#S3}
- **WHEN** a key is revoked
- **THEN** it disappears from `collector_site_keys` and cannot be enabled again
