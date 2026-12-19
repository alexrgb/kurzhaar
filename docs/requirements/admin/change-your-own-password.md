---
id: REQ-ADMIN-73C6
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
---
### Requirement: Change your own password
The system SHALL let every signed-in user change their own password with `POST /admin/v1/me/password` after proving the current one, SHALL store the new password hashed with argon2id, SHALL end every other refresh session of the user, and SHALL write an audit entry that holds no password.

#### Scenario: Password changed {#S1}
- **WHEN** a signed-in user of any role sends the right current password and a new password of 12 characters or more that differs from it
- **THEN** the answer is 204, the old password no longer signs in and the new one does, the user stays signed in on this browser with new cookies, every other refresh session of the user is revoked, and the audit log has a `user.password_change` entry with the user as actor and target and no password

#### Scenario: Wrong current password {#S2}
- **WHEN** the current password is wrong
- **THEN** the answer is 403, nothing changes, no audit entry remains, and the attempt counts as a failed sign-in of that account

#### Scenario: Guessing through a stolen session {#S3}
- **WHEN** many changes for one account fail within a short time
- **THEN** further changes are answered with 429 for a while, even with the right current password

#### Scenario: Unusable new password {#S4}
- **WHEN** the new password has fewer than 12 characters or equals the current one
- **THEN** the answer is 400 and nothing changes

#### Scenario: Needs a session and the CSRF header {#S5}
- **WHEN** the request has no session, or has one but no CSRF header
- **THEN** the answer is 401 or 403 and nothing changes
