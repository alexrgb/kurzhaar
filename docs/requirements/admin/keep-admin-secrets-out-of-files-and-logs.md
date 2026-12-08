---
id: REQ-ADMIN-KB5M
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
---
### Requirement: Keep admin secrets out of files and logs
The system SHALL read the database URLs and the session signing key from the environment only, SHALL refuse to start without them or with an invalid key, and SHALL never write them, passwords, tokens or full API keys to logs or error responses.

#### Scenario: Missing key {#S1}
- **WHEN** `KURZHAAR_ADMIN_SESSION_KEY` is missing or not a valid Ed25519 private key
- **THEN** the service refuses to start and names the variable without printing its value

#### Scenario: Printing the configuration {#S2}
- **WHEN** the configuration object is converted to a string or logged
- **THEN** passwords in the database URLs and the key are replaced by a mask

#### Scenario: Request logging {#S3}
- **WHEN** a sign-in or a key creation is logged
- **THEN** the log has no password, cookie, token or full key
