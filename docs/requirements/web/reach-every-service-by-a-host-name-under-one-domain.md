---
id: REQ-WEB-G7M4
type: requirement
status: draft
links:
  decided-by:
    - ADR-EPS8
---
### Requirement: Reach every service by a host name under one domain
The web image SHALL serve `app.`, `collect.` and `api.` hosts of the configured domain, send each to its service, and default to `kurzhaar.localhost` so that local development needs no DNS.

#### Scenario: Routing by host {#S1}
- **WHEN** a request for each of the three hosts reaches the web image
- **THEN** `app.` serves the web apps and their APIs, `collect.` reaches the collector, and `api.` reaches the public API

#### Scenario: Local default {#S2}
- **WHEN** compose is started with no domain set and no port set
- **THEN** the three `kurzhaar.localhost` hosts answer on the local machine at their plain addresses, with no port number, DNS or hosts-file change

#### Scenario: Session cookie stays on the app host {#S3}
- **WHEN** a user signs in on the `app.` host
- **THEN** the session cookies have no `Domain` attribute and are not sent to the `collect.` or `api.` hosts

#### Scenario: Real client address {#S4}
- **WHEN** a request reaches the collector through the web image
- **THEN** the collector sees the real client address from `X-Forwarded-For`, and trusts that header only from the compose network

#### Scenario: Certificates for a real domain {#S5}
- **WHEN** a real domain is set and ports 80 and 443 are reachable
- **THEN** the web image obtains a certificate for each of the three hosts and serves HTTPS
