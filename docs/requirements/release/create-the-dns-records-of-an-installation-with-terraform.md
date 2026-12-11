---
id: REQ-RELEASE-3WHM
type: requirement
status: draft
links:
  decided-by:
    - ADR-EPS8
---
### Requirement: Create the DNS records of an installation with Terraform
The repository SHALL provide a Terraform module that creates the DNS records of one installation, run in Docker, with the provider token taken only from the environment.

#### Scenario: Records {#S1}
- **WHEN** the module is given a domain and a server address
- **THEN** it plans `A` (and `AAAA` if given) records for `app`, `collect` and `api`, unproxied, and one `CAA` record for Let's Encrypt

#### Scenario: No secrets in files {#S2}
- **WHEN** the module and its documentation are read
- **THEN** no token, state file or credential is stored in them, and the token is read from `CLOUDFLARE_API_TOKEN`

#### Scenario: Checked in CI {#S3}
- **WHEN** a change touches the module
- **THEN** CI runs `terraform fmt -check` and `terraform validate` in a pinned Docker image, without a token and without applying
