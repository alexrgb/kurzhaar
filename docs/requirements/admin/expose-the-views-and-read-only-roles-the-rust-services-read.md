---
id: REQ-ADMIN-7GC4
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-DW71
    - ADR-0GM5
---
### Requirement: Expose the views and read-only roles the Rust services read
The system SHALL provide the views `collector_site_keys`, `collector_salts` and `service_api_keys` with the columns of the data model, and the roles `kurzhaar_collector` and `kurzhaar_service_reader` that can only read their views.

#### Scenario: Collector view {#S1}
- **WHEN** a site is enabled and not deleted and one of its keys is not revoked
- **THEN** `collector_site_keys` has one row with that key and the site id, and no row for a disabled or deleted site or a revoked key

#### Scenario: Salt view {#S2}
- **WHEN** salts exist for yesterday, today and tomorrow
- **THEN** `collector_salts` returns only today's and tomorrow's

#### Scenario: API key view {#S3}
- **WHEN** an API key is revoked
- **THEN** `service_api_keys` still has its row with `revoked_at` set, and no column holds the full key

#### Scenario: Read-only roles {#S4}
- **WHEN** a login role is a member of `kurzhaar_collector` or `kurzhaar_service_reader` only
- **THEN** it can select its views and cannot select a table, write anything or create objects, and the collector's privilege check accepts it

#### Scenario: Contract in the collector's tests {#S5}
- **WHEN** the collector's registry tests run
- **THEN** they build the database with these migrations, not with a fixture of their own
