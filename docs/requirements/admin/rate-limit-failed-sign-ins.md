---
id: REQ-ADMIN-PFAE
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-0GM5
---
### Requirement: Rate limit failed sign-ins
The system SHALL limit failed sign-in attempts per client address and per account.

#### Scenario: Guessing one account {#S1}
- **WHEN** many sign-ins for one account fail within a short time
- **THEN** further attempts for that account are answered with 429 for a while, even with the right password

#### Scenario: Many accounts from one address {#S2}
- **WHEN** one address fails sign-ins for many accounts
- **THEN** further attempts from that address are answered with 429
