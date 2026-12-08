---
id: REQ-ADMIN-8YFB
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-0GM5
    - ADR-83V0
---
### Requirement: Record every change in an append-only audit log
The system SHALL write an audit entry with time, actor, action and target in the same transaction as every change to sites, site keys, API keys and users and for every sign-in, SHALL never write a secret into it, and SHALL give the service role no right to change or delete entries.

#### Scenario: Change recorded {#S1}
- **WHEN** an administrator disables a site
- **THEN** the audit log has an entry with the actor, the action, the site id and the time

#### Scenario: Failed change {#S2}
- **WHEN** a change is rejected or rolled back
- **THEN** no audit entry for it remains

#### Scenario: No secrets {#S3}
- **WHEN** an API key or a user is created
- **THEN** the entry holds the key prefix or the e-mail, never the key, a hash or a password

#### Scenario: Append-only {#S4}
- **WHEN** the service role tries to update or delete an audit entry
- **THEN** Postgres refuses it
