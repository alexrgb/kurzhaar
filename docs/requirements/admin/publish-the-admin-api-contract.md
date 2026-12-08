---
id: REQ-ADMIN-1D0D
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-KHRB
---
### Requirement: Publish the admin API contract
The system SHALL generate the OpenAPI document of the admin API from the service into `contracts/openapi/admin-api.json`, and a test SHALL fail when the committed document differs from the generated one.

#### Scenario: Endpoint added {#S1}
- **WHEN** an endpoint is added without regenerating the document
- **THEN** the contract test fails and names the difference
