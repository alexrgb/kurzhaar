---
id: REQ-WEB-GM5B
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-5F8M
---
### Requirement: Manage sites, keys and users in the browser
The admin web app SHALL let a user do in the browser what their role allows in the admin API for sites, site keys, API keys and users.

#### Scenario: Sites {#S1}
- **WHEN** an admin creates, renames and deletes a site and adds or revokes a site key
- **THEN** the change is stored and shown

#### Scenario: API key shown once {#S2}
- **WHEN** an admin creates an API key
- **THEN** the key is shown once and never again, and it can be revoked

#### Scenario: Roles {#S3}
- **WHEN** a viewer or an admin opens the app
- **THEN** controls their role may not use are not offered

#### Scenario: Users {#S4}
- **WHEN** an owner adds a user, changes a role or disables a user
- **THEN** the change is stored and shown
