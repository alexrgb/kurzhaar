---
id: REQ-WEB-BP8X
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
    - ADR-5F8M
---
### Requirement: Sign in once for both web apps
The web apps SHALL use the admin backend's sign-in and keep the session alive without asking again while it can be renewed.

#### Scenario: Sign in {#S1}
- **WHEN** a user signs in with the right e-mail and password
- **THEN** both web apps are usable; a wrong password shows an error

#### Scenario: Renewal {#S2}
- **WHEN** the access token has expired and the refresh token has not
- **THEN** the next action succeeds without a sign-in screen

#### Scenario: Sign out {#S3}
- **WHEN** the user signs out, or the session cannot be renewed
- **THEN** both web apps show the sign-in screen

#### Scenario: One token for both apps {#S4}
- **WHEN** a user signs in on one web app and opens the other
- **THEN** the other app is usable without a second sign-in, and the refresh cookie is sent only to the admin API host

#### Scenario: Admin needs a role {#S5}
- **WHEN** a user with the role `viewer` has a valid token and calls the admin web app or a management route of the admin API
- **THEN** the answer is 403, while the dashboard answers normally; `admin` and `owner` are let in

#### Scenario: Links between the apps {#S6}
- **WHEN** a user opens either app
- **THEN** the link to the other app is shown only if the user's role may use it
