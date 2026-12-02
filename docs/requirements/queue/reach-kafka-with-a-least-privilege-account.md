---
id: REQ-QUEUE-12SP
type: requirement
status: draft
links:
  decided-by:
    - ADR-AYWJ
---
### Requirement: Reach Kafka with a least-privilege account
The system SHALL read the Kafka connection string from the environment only, hide its password in logs, errors and debug output, and document the ACLs each component needs.

#### Scenario: Secret hidden {#S1}
- **WHEN** a connection string with a password is logged or printed in an error
- **THEN** the password does not appear

#### Scenario: Documented ACLs {#S2}
- **WHEN** an operator reads the deployment guide
- **THEN** it lists the ACLs for the collector, a consumer and the dead-letter topic

#### Scenario: TLS {#S3}
- **WHEN** the scheme is `kafkas`
- **THEN** the connection uses TLS
