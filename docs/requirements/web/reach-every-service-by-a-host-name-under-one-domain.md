---
id: REQ-WEB-G7M4
type: requirement
status: draft
links:
  decided-by:
    - ADR-EPS8
---
### Requirement: Reach every service by a host name under one domain
The web image SHALL serve the `app.`, `api.`, `admin.`, `admin-api.`, `collect.` and `public-api.` hosts of the configured domain, send each to its service, and default to `kurzhaar.localhost` so that local development needs no DNS.

#### Scenario: Routing by host {#S1}
- **WHEN** a request for each of the six hosts reaches the web image
- **THEN** it reaches the dashboard web app, the dashboard backend, the admin web app, the admin backend, the collector and the public API, in that order

#### Scenario: Local default {#S2}
- **WHEN** compose is started with no domain set and no port set
- **THEN** the six `kurzhaar.localhost` hosts answer on the local machine at their plain addresses, with no port number, DNS or hosts-file change

#### Scenario: Cookie never reaches the machine hosts {#S3}
- **WHEN** a signed-in browser calls the `collect.` or `public-api.` host
- **THEN** the service behind it receives no `Cookie` header

#### Scenario: Real client address {#S4}
- **WHEN** a request reaches the collector through the web image
- **THEN** the collector sees the real client address from `X-Forwarded-For`, and trusts that header only from the compose network

#### Scenario: Certificates for a real domain {#S5}
- **WHEN** a real domain is set and ports 80 and 443 are reachable
- **THEN** the web image obtains a certificate for each of the six hosts and serves HTTPS
