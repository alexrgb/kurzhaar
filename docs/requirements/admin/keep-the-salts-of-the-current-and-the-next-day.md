---
id: REQ-ADMIN-2F2V
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-D3BB
    - ADR-DW71
---
### Requirement: Keep the salts of the current and the next day
The system SHALL make sure, at least once a minute, that the unlogged table `session_salts` holds a salt of 32 random bytes for the current and the next UTC day, SHALL run the salt jobs under an advisory lock, and SHALL count every run and failure.

#### Scenario: Empty table {#S1}
- **WHEN** the job runs on an empty table
- **THEN** it inserts salts for today and tomorrow, each 32 bytes from a cryptographic random generator

#### Scenario: Existing salt kept {#S2}
- **WHEN** today's salt already exists
- **THEN** the job leaves it unchanged

#### Scenario: Two replicas {#S3}
- **WHEN** two admin services run the job at the same moment
- **THEN** each day has exactly one salt and both runs succeed

#### Scenario: Unlogged {#S4}
- **WHEN** the schema is inspected
- **THEN** `session_salts` is an unlogged table

#### Scenario: Run counted {#S5}
- **WHEN** a run fails because Postgres is unreachable
- **THEN** the failure is logged and counted, and the next run is attempted a minute later
