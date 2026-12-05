---
id: REQ-QUEUE-H0KY
type: requirement
status: draft
links:
  decided-by:
    - ADR-P57F
---
### Requirement: Reach RabbitMQ with a least-privilege account
The system SHALL read the RabbitMQ connection string from the environment only, hide its password in logs, errors and debug output, and document the permissions each component needs.

#### Scenario: Secret hidden {#S1}
- **WHEN** a connection string with a password is logged or printed in an error
- **THEN** the password does not appear

#### Scenario: Documented permissions {#S2}
- **WHEN** an operator follows the documented permissions
- **THEN** the collector and a consumer work with them and cannot declare queues

#### Scenario: TLS {#S3}
- **WHEN** the scheme is `amqps`
- **THEN** the connection uses TLS
