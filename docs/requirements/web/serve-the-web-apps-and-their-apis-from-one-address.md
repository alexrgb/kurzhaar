---
id: REQ-WEB-8PST
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
---
### Requirement: Serve the web apps and route the APIs by host
The web image SHALL serve the dashboard and the admin web app as static files on their own hosts and forward the dashboard API host and the admin API host to their backends.

#### Scenario: Routing {#S1}
- **WHEN** the two web apps and the two API hosts are requested
- **THEN** each host reaches its app or backend, and a reload of a page inside an app shows that page

#### Scenario: Cross-origin rules {#S2}
- **WHEN** a web app calls its API with cookies, and when any other origin does
- **THEN** the exact origins of the two web apps are answered with credentials allowed, and every other origin gets no CORS permission

#### Scenario: Nothing from other hosts {#S3}
- **WHEN** every screen of both apps is used
- **THEN** the browser makes no request to a host outside the installation's domain

#### Scenario: Compose and release {#S4}
- **WHEN** compose is started and a release is made
- **THEN** the web apps answer on ports 80 and 443, a collected view appears on the dashboard, and the release publishes `kurzhaar-web` and `kurzhaar-dashboard-api`
