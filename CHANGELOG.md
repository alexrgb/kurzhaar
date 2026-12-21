# Changelog

Platform releases of Kurzhaar (ADR-WJV8). The tracker and the SDKs have their own versions and notes.

A pull request that changes behaviour adds its line under **Unreleased**. The release pull request renames that heading to the version (`## 0.1.0 - 2026-12-31`) and sets the same version in the root `Cargo.toml`. Pushing the tag `platform@0.1.0` on the merged commit then publishes the images and a GitHub Release whose notes are that section (ADR-131K). The release workflow refuses a section without these two parts:

- `### Operator action`: every migration, new or renamed required setting, removed endpoint or changed default, or "None."
- `### Compatibility`: a table of the wire revisions accepted, the envelope version written and read, the schema version and the API versions, followed by the upgrade order.

A release candidate (`platform@0.2.0-rc.1`, with `0.2.0-rc.1` in `Cargo.toml`) uses the section of its final version. While candidates are out the heading is `## 0.1.0 (release candidate)` and fixes add their lines there; the final release replaces it with the date.

## 0.3.0 (release candidate)

The dashboard and the admin in the browser: the web edge, the dashboard backend and two web apps, each on its own host under one domain.

### Added

- DNS records with Terraform (ADR-EPS8, REQ-RELEASE-3WHM): `deploy/terraform/dns` creates, in Cloudflare, an unproxied `A` record (and `AAAA` with an IPv6 address) for each of the six hosts and a `CAA` record for Let's Encrypt. It runs in Docker from a pinned image, takes the token only from `CLOUDFLARE_API_TOKEN`, keeps no state in the repository, and is checked in CI (`fmt`, `validate`, a plan against a mock provider, a scan for credentials). See `deploy/terraform/README.md`.
- Admin web app (`admin.<domain>`, REQ-WEB-GM5B): sign in once for both apps; create, rename, disable and delete sites, and add and revoke site keys; create API keys (the key is shown once), see their state and revoke them; for an owner, add users, change roles and disable users. Each role is offered only what it may use: a `viewer` sees a notice and a link to the dashboard, an `admin` sees sites and API keys, an `owner` also sees users. It is static files inside the `kurzhaar-web` image, like the dashboard.
- Change your own password (REQ-ADMIN-73C6, REQ-WEB-4A00): `POST /admin/v1/me/password` takes the current and a new password (12 characters or more) for a user of any role, ends the user's other sessions, keeps this browser signed in, writes a `user.password_change` audit entry and shares the failed-attempt limit of sign-in. The admin web app offers it as a "Change password" tab to every role, a viewer included.
- Dashboard web app (`app.<domain>`, REQ-WEB-NC60): sign in with an admin-backend account, choose a site and a period (today, 7 days, 30 days or two dates, in UTC), and see the totals, a chart of views and visitors over time, the top pages, entry and exit pages, referrers and countries, and the time of the newest event. A user with the `admin` or `owner` role gets a link to the admin. It is static files inside the `kurzhaar-web` image and talks to `app-api.` and `admin-api.` on the same domain.
- Compare with the previous period (REQ-WEB-4BVA): a switch on the dashboard shows, under each total, the value of the previous period (the same number of days ending the day before) and the change: a percentage, or percentage points for the bounce rate. The choice is kept in the address (`compare=1`). If the previous period cannot be loaded the totals are still shown with a note.
- Phone-sized screens (REQ-WEB-9KX7): both web apps fit a 360-pixel-wide screen without sideways page scroll, with larger touch targets, and wide tables scroll inside their card.
- Web edge (ADR-FW1N, ADR-EPS8): the new image `kurzhaar-web` (Caddy) and the compose service `web` serve six hosts under `KURZHAAR_DOMAIN` on ports 80 and 443: `app.`, `app-api.`, `admin.`, `admin-api.`, `collect.` and `api.`. The default domain is `kurzhaar.localhost`, which needs no DNS. `KURZHAAR_TLS` is `off`, `internal` or `acme`. The admin API is reachable on `admin-api.`, the collector on `collect.`, the public API on `api.`; the two web apps are placeholder pages until they are built.
- Dashboard backend (ADR-FW1N): the new image `kurzhaar-dashboard-api` and the compose service `dashboard-api` serve the sites, their statistics and the freshness of their data to the signed-in users of the dashboard, under `/dashboard/v1` (`app-api.` on the web edge, port 8091 directly). The numbers are those of the public API. It is described in `contracts/openapi/dashboard-api.json`. The admin backend sets the access cookie on every path and, with `KURZHAAR_ADMIN_COOKIE_DOMAIN`, on every host of the domain, and prints the key that verifies it with `kurzhaar-admin session-public-key`.

### Changed

- The admin API's `GET` routes for sites and API keys now need the `admin` role; a `viewer` can no longer list them (REQ-ADMIN-AQKQ). A viewer's session is for the dashboard.

### Operator action

- Compose: ports 80 and 443 on `BIND_ADDRESS` must be free (or set `KURZHAAR_HTTP_PORT` and `KURZHAAR_HTTPS_PORT`). Compose now fixes its network to `172.29.88.0/24` (`KURZHAAR_NETWORK_SUBNET`) so that the collector and the public API trust the web edge's `X-Forwarded-For`; change it if it collides with a network of yours.
- Run the admin image's `migrate`: migration `0003_dashboard_role.sql` adds the role `kurzhaar_dashboard`.
- Compose: set `POSTGRES_DASHBOARD_PASSWORD`, `CLICKHOUSE_DASHBOARD_PASSWORD` and `KURZHAAR_SESSION_PUBLIC_KEY` (the output of `docker compose run --rm admin session-public-key`, again whenever `KURZHAAR_ADMIN_SESSION_KEY` changes) in `.env`; port 8091 must be free (`DASHBOARD_API_PORT`).
- Without compose, to run the dashboard backend: create a Postgres login in `kurzhaar_dashboard` and a ClickHouse user with `SELECT` on the dashboard database only; set `KURZHAAR_ADMIN_COOKIE_DOMAIN` on the admin backend (for example `.example.org`) so that one sign-in serves both apps.
- If anything used a `viewer` account to read sites or API keys through the admin API, give it the `admin` role.

### Compatibility

| Contract | Version |
| --- | --- |
| Wire format accepted by the collector | v1, revisions 1.0 to 1.4 |
| Queue envelope written by the collector | 1 |
| Queue envelope read by the consumer | 1 |
| ClickHouse schema | the SQL templates of this release, applied by the schema image's `migrate` (tables unchanged since 0.1.0; one new read-only query template) |
| Postgres schema | the migrations of this release, applied by the admin image's `migrate` (adds `0003_dashboard_role.sql`) |
| HTTP API | `/v1` (collector), `/admin/v1` (admin backend), `/v1` (public API), `/dashboard/v1` (dashboard backend, new) |

Upgrade order: schema, consumer, admin backend (`migrate`, then `serve`), collector, public API, dashboard backend, then the web edge.

## 0.2.0 - 2026-12-11

The public API: read the statistics of your sites from scripts and integrations with an API key.

### Added

- Public API (ADR-12D0): the `public-api` service checks API keys, lists sites (`GET /v1/key`, `GET /v1/sites`) and serves the statistics of a site under `/v1/sites/{site}/stats`: summary, hourly or daily series, top pages, entry and exit pages, referrers and countries. Dates are UTC. It is described in `contracts/openapi/public-api.json`, published as the image `kurzhaar-public-api` and started by compose on port 8081.

### Operator action

- Run the admin image's `migrate`: migration `0002_service_sites.sql` adds the view `service_sites`.
- Compose: set `POSTGRES_API_PASSWORD` and `CLICKHOUSE_API_PASSWORD` in `.env`; port 8081 must be free (`PUBLIC_API_PORT`).
- Without compose, to run the public API: create a Postgres login in `kurzhaar_service_reader` and a ClickHouse user with `SELECT` on the API database only.

### Compatibility

| Contract | Version |
| --- | --- |
| Wire format accepted by the collector | v1, revisions 1.0 to 1.4 |
| Queue envelope written by the collector | 1 |
| Queue envelope read by the consumer | 1 |
| ClickHouse schema | the SQL templates of this release, applied by the schema image's `migrate` (tables unchanged since 0.1.0) |
| Postgres schema | the migrations of this release, applied by the admin image's `migrate` (adds `0002_service_sites.sql`) |
| HTTP API | `/v1` (collector), `/admin/v1` (admin backend), `/v1` (public API, new) |

Upgrade order: schema, consumer, admin backend (`migrate`, then `serve`), collector, then the public API.

## 0.1.0 - 2026-12-10

The first platform release: the collector, the consumer, the schema migration tool, the deletion command and the admin backend, run with the compose stack in `deploy/`.

### Added

- Collector: accepts tracker batches on `POST /v1/collect` (wire format v1, revisions 1.0 to 1.4) with input limits, the batch age parameter for late batches, device and bot detection, the country from an operator-provided MMDB file, a session hash from daily salts, identify ids hashed with a per-site key from a master key, and a site registry with daily salts read from Postgres.
- Queues: Redis Streams, Kafka or RabbitMQ, chosen by setting, with consumer groups, dead letters and retention.
- Consumer: one binary for every sink; reads the queue, inserts envelopes into ClickHouse under their batch token, assigns visit ids and rebuilds the visit state at start, with back pressure, dead letters and an ops listener.
- Schema: the ClickHouse tables, rollups and visit queries as SQL templates, applied by an idempotent migration tool that records each template with a checksum.
- `kurzhaar-erase`: deletes one person's events by identify id from all three databases and writes an audit record.
- Admin backend: owns the Postgres schema and its migrations, creates the daily salts, and serves the admin API under `/admin/v1` (sign-in, users and roles, sites and site keys, API keys, audit log), described by `contracts/openapi/admin-api.json`.
- Compose: profiles for ClickHouse, Postgres and each queue, running the schema migration, the topology, the Postgres migrations, the admin backend, the collector and the consumers.
- Release workflow: a `platform@X.Y.Z` tag publishes the collector, consumer, `kurzhaar-erase`, schema and admin images to GHCR for amd64 and arm64, with build attestations (ADR-131K).
- `--version` on the collector, the consumer and `kurzhaar-erase`.

Not in this release: the public API, MCP, stream and dashboard services, and the admin web app.

### Operator action

None: this is the first release, there is nothing to upgrade from. A new installation follows `deploy/README.md`; run the schema image's `migrate` before starting the consumer, and the admin image's `migrate` before starting the admin backend and a collector that reads Postgres. Set `KURZHAAR_ADMIN_SESSION_KEY` and the Postgres passwords before exposing anything.

### Compatibility

| Contract | Version |
| --- | --- |
| Wire format accepted by the collector | v1, revisions 1.0 to 1.4 |
| Queue envelope written by the collector | 1 |
| Queue envelope read by the consumer | 1 |
| ClickHouse schema | the SQL templates of this release, applied by the schema image's `migrate` (no numbered migrations yet) |
| Postgres schema | the migrations of this release, applied by the admin image's `migrate` |
| HTTP API | `/v1` (collector), `/admin/v1` (admin backend) |

Upgrade order: schema, consumer, admin backend (`migrate`, then `serve`), collector.
