---
id: REQ-WEB-8PST
type: requirement
status: draft
links:
  decided-by:
    - ADR-FW1N
---
### Requirement: Serve the web apps and their APIs from one address
The web image SHALL serve both web apps as static files and forward `/admin/v1` and `/dashboard/v1` to their backends on one origin.

#### Scenario: Routing {#S1}
- **WHEN** the pages and both APIs are requested on the one address
- **THEN** each request reaches the app or backend of its path, and a reload of a page inside an app shows that page

#### Scenario: Nothing from other hosts {#S2}
- **WHEN** every screen of both apps is used
- **THEN** the browser makes no request to another host

#### Scenario: Compose and release {#S3}
- **WHEN** compose is started and a release is made
- **THEN** the web apps answer on ports 80 and 443, a collected view appears on the dashboard, and the release publishes `kurzhaar-web` and `kurzhaar-dashboard-api`
