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
