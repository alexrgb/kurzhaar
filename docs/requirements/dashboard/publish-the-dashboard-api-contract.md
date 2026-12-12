---
id: REQ-DASHBOARD-KMCX
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-KHRB
---
### Requirement: Publish the dashboard API contract
The OpenAPI document of the dashboard backend SHALL be generated from its code into `contracts/openapi/dashboard-api.json`.

#### Scenario: Stale document {#S1}
- **WHEN** an endpoint changes and the committed document is not regenerated
- **THEN** a test fails
