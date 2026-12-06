---
id: REQ-PRIVACY-0RVD
type: requirement
status: draft
links:
  decided-by:
    - ADR-WXH3
    - ADR-XET8
    - ADR-83V0
    - ADR-HKV7
---
### Requirement: Delete data by identity
The system SHALL delete all events of an identified user in the RAW, API and dashboard clusters through an audited job.

#### Scenario: Deletion request {#S1}
- **WHEN** an administrator requests deletion for an identify id
- **THEN** events with the matching uid_hash are removed from all three clusters and the request is recorded in the audit log

#### Scenario: Events before the identify call {#S2}
- **WHEN** a session sent events, then called identify, and deletion is requested for its id
- **THEN** the events of that session hash on that site are removed in every cluster, including those without a `uid_hash`

#### Scenario: Others untouched {#S3}
- **WHEN** deletion is requested for one id on one site
- **THEN** events of other ids, other sessions and other sites are unchanged

#### Scenario: Retired key {#S4}
- **WHEN** the id was hashed with an earlier master key that is among the keys given to the tool
- **THEN** its events are removed as well

#### Scenario: Physical removal {#S5}
- **WHEN** the tool reports success
- **THEN** the mutation has finished and a count of matching rows in each cluster is zero

#### Scenario: One cluster fails {#S6}
- **WHEN** one cluster is unreachable
- **THEN** the other two are still deleted, the command exits with an error naming the cluster, and running it again after the cluster is back finishes the job

#### Scenario: The record holds no id {#S7}
- **WHEN** a request is run
- **THEN** the audit file gains one line with the outcome per cluster and neither it nor the output contains the id or the full hash

#### Scenario: Dry run {#S8}
- **WHEN** the tool runs with the dry-run option
- **THEN** it reports the counts per cluster and deletes nothing

#### Scenario: Id not on the command line {#S9}
- **WHEN** the id is given
- **THEN** it is read from standard input; the tool has no option that takes the id as an argument, and it never prints the id
