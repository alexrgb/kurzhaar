---
id: REQ-ADMIN-91Y8
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-M1DT
---
### Requirement: Apply schema migrations with a separate command
The system SHALL change the Postgres schema only through numbered SQL migrations applied in order by `kurzhaar-admin migrate`, SHALL record each applied migration with a checksum, and SHALL NOT change the schema from the running service.

#### Scenario: Fresh database {#S1}
- **WHEN** the command runs against an empty database
- **THEN** every migration is applied in order and recorded in `admin_schema_migrations` with its checksum

#### Scenario: Second run {#S2}
- **WHEN** the command runs again with no new migration
- **THEN** it changes nothing and exits successfully

#### Scenario: Applied file changed {#S3}
- **WHEN** the content of an applied migration differs from its recorded checksum
- **THEN** the command stops before applying anything and names the file

#### Scenario: Failed migration {#S4}
- **WHEN** a migration fails
- **THEN** its changes are rolled back, it is not recorded, and the command exits with an error

#### Scenario: Service cannot change the schema {#S5}
- **WHEN** the running service connects as a member of `kurzhaar_admin_app`
- **THEN** it cannot create, alter or drop any object or role
