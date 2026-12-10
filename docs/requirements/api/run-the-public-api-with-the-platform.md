---
id: REQ-API-Q6JR
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
    - ADR-131K
---
### Requirement: Run the public API with the platform
The system SHALL publish the image `kurzhaar-public-api` with every platform release and SHALL start the service in compose with its read-only accounts.

#### Scenario: Compose {#S1}
- **WHEN** the `minimal` profile is started from an empty volume, a site and a key are created and a batch is collected
- **THEN** the summary of that site shows the view

#### Scenario: Release {#S2}
- **WHEN** a platform tag is pushed
- **THEN** the image is built, smoke tested and published with the others
