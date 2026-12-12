---
id: REQ-DASHBOARD-1GGW
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-5F8M
---
### Requirement: Accept the admin's session and nothing else
The dashboard backend SHALL answer only a request that carries an unexpired access token signed by the admin backend, and SHALL verify it with the public key alone.

#### Scenario: Signed in {#S1}
- **WHEN** a user signs in through the admin backend and calls the dashboard backend with the shared access cookie that was set
- **THEN** the request is answered, for every role

#### Scenario: Not signed in {#S2}
- **WHEN** the token is missing, expired, signed by another key, changed, or names another algorithm
- **THEN** the answer is 401 and no query runs

#### Scenario: Only the public key {#S3}
- **WHEN** the dashboard backend is configured
- **THEN** it needs the public key, which the admin command prints, and works without the session key
