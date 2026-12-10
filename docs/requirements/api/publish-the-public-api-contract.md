---
id: REQ-API-A46S
type: requirement
status: draft
links:
  decided-by:
    - ADR-12D0
    - ADR-KHRB
---
### Requirement: Publish the public API contract
The system SHALL generate the OpenAPI document of the public API from its code into `contracts/openapi/public-api.json`, with one error shape of a `code` and a `message`.

#### Scenario: Stale file {#S1}
- **WHEN** the code changes an endpoint and the committed document is not regenerated
- **THEN** a test fails

#### Scenario: Errors {#S2}
- **WHEN** any request fails
- **THEN** the body is a JSON object with `code` and `message`
