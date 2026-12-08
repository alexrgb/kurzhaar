---
id: REQ-ADMIN-NP2N
type: requirement
status: draft
links:
  decided-by:
    - ADR-5F8M
    - ADR-0GM5
---
### Requirement: Issue API keys in the shared format
The system SHALL issue API keys as `kz_live_` followed by 32 random base62 characters, SHALL store only the first 12 characters as the prefix and the SHA-256 of the whole key as 64 lowercase hex characters, SHALL accept only known scopes, and SHALL pass the shared vectors in `contracts/api-keys`.

#### Scenario: Vectors {#S1}
- **WHEN** the admin's key code and `crates/auth` run the vectors in `contracts/api-keys`
- **THEN** both give the expected prefix and hash for every vector

#### Scenario: Create {#S2}
- **WHEN** an administrator creates a key with a name, scopes, sites and an optional expiry
- **THEN** the response contains the full key, and the database holds only its prefix and hash

#### Scenario: Unknown scope {#S3}
- **WHEN** a key is requested with a scope that is not in the list
- **THEN** the request is rejected with 400 and no key is created

#### Scenario: Unknown site {#S4}
- **WHEN** a key is restricted to a site that does not exist
- **THEN** the request is rejected with 400
