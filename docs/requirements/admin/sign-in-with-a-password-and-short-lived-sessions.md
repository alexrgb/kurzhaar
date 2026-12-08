---
id: REQ-ADMIN-ZSQR
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-0GM5
---
### Requirement: Sign in with a password and short-lived sessions
The system SHALL sign users in with e-mail and password hashed with argon2id, SHALL issue an Ed25519-signed access token valid for 15 minutes and a refresh token valid for 7 days that is stored only as a hash and replaced at each use, SHALL send both in `HttpOnly`, `Secure`, `SameSite=Strict` cookies, and SHALL require a CSRF header on requests that change state.

#### Scenario: Wrong password {#S1}
- **WHEN** a user signs in with a wrong password or an unknown e-mail
- **THEN** the response is 401 with the same body and similar timing in both cases

#### Scenario: Access token expired {#S2}
- **WHEN** a request carries an access token older than 15 minutes
- **THEN** it is rejected with 401, and a refresh with a valid refresh token issues a new pair

#### Scenario: Refresh token reused {#S3}
- **WHEN** a refresh token that was already used is presented again
- **THEN** it is rejected and every refresh session of that user is revoked

#### Scenario: Sign-out and disabled user {#S4}
- **WHEN** a user signs out or is disabled
- **THEN** their refresh sessions are revoked and no new access token is issued

#### Scenario: Missing CSRF header {#S5}
- **WHEN** a request that changes state has a valid session cookie but no CSRF header
- **THEN** it is rejected with 403
