---
id: REQ-ADMIN-AQKQ
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-FW1N
---
### Requirement: Authorize requests by role
The system SHALL authorize every request of the admin API by the user's role: `viewer` has a session for the dashboard and may read only its own account (`/me`), `admin` reads and changes sites, site keys and API keys, and `owner` also manages users.

#### Scenario: Viewer uses the admin part {#S1}
- **WHEN** a viewer tries to list or read sites or keys, or to create, change or delete one
- **THEN** the request is rejected with 403 and nothing changes, while `/me` answers

#### Scenario: Admin manages users {#S2}
- **WHEN** an admin tries to create a user or change a role
- **THEN** the request is rejected with 403

#### Scenario: No session {#S3}
- **WHEN** a request has no valid access token
- **THEN** it is rejected with 401, except sign-in, refresh and the health endpoints

#### Scenario: Last owner {#S4}
- **WHEN** an owner tries to demote or disable the last active owner
- **THEN** the request is rejected with 409
