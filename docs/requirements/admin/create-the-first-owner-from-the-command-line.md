---
id: REQ-ADMIN-0FJJ
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
---
### Requirement: Create the first owner from the command line
The system SHALL create owners only through `kurzhaar-admin create-owner`, which reads the password from standard input, and SHALL offer no sign-up and no default account in the HTTP API.

#### Scenario: Bootstrap {#S1}
- **WHEN** an operator runs the command with an e-mail and types a password
- **THEN** an owner exists, an audit entry with actor `system` records it, and the password appears in no output

#### Scenario: Weak password {#S2}
- **WHEN** the password is shorter than 12 characters
- **THEN** no user is created and the command exits with an error

#### Scenario: Empty installation {#S3}
- **WHEN** the service runs with no user
- **THEN** every API request except health checks is rejected, and no account can be created over HTTP
