---
id: REQ-ADMIN-Y9T1
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-DW71
---
### Requirement: Run the admin backend and the collector in compose
The system SHALL start, in the `minimal` and `full` compose profiles, a one-shot `admin-migrate`, the `admin` service and the `collector`, built from the repository's Dockerfiles, with the collector reading Postgres through a login that is a member of `kurzhaar_collector` only.

#### Scenario: Start {#S1}
- **WHEN** `docker compose --profile minimal up` runs on an empty volume
- **THEN** the migrations are applied, the admin service is ready, today's and tomorrow's salts exist and the collector is ready

#### Scenario: Site created through the API {#S2}
- **WHEN** an owner creates a site through the admin API
- **THEN** the collector accepts batches for its key within a few seconds without a restart

#### Scenario: Passwords from the environment {#S3}
- **WHEN** the stack starts
- **THEN** every Postgres login password comes from `.env` or its development default, and no secret is in the compose file other than those defaults
