# dashboard-api

NestJS backend of the dashboard (ADR-FW1N). It is read-only: it writes nothing, has no users and no sign-in.

- **Session.** It answers a request that carries an unexpired `kz_access` cookie signed by the admin backend, checked with the public key only (`KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY`, printed by `kurzhaar-admin session-public-key`). Every role is answered. A user disabled in the admin keeps access until the token expires, at most 15 minutes.
- **Data.** ClickHouse database `kurzhaar_dashboard` through an account that can only `SELECT`; sites from the Postgres view `service_sites` through a login in the role `kurzhaar_dashboard`, which can read nothing else.
- **API** (`/dashboard/v1`, contract `contracts/openapi/dashboard-api.json`): `GET /sites`, `GET /sites/{site}/freshness` (time of the newest stored event, or `null`) and the reports of the public API under `/sites/{site}/stats/`: `summary`, `timeseries`, `pages`, `entry-pages`, `exit-pages`, `referrers`, `countries`, with the same parameters (`from`, `to`, `interval`, `limit`), limits and numbers. Dates are UTC.
- **Queries** are the shared files of `schema/templates/queries`, run with ClickHouse query parameters; no metric is defined here.

Settings (environment only): `KURZHAAR_DASHBOARD_POSTGRES_URL`, `KURZHAAR_DASHBOARD_CLICKHOUSE_URL`, `KURZHAAR_DASHBOARD_CLICKHOUSE_USER`, `KURZHAAR_DASHBOARD_CLICKHOUSE_PASSWORD`, `KURZHAAR_DASHBOARD_CLICKHOUSE_DATABASE` (default `kurzhaar_dashboard`), `KURZHAAR_DASHBOARD_SESSION_PUBLIC_KEY`, `KURZHAAR_DASHBOARD_LISTEN` (default `0.0.0.0:8091`).

```
pnpm --filter @kurzhaar/dashboard-api test      # KURZHAAR_TEST_CLICKHOUSE_URL and KURZHAAR_TEST_POSTGRES_URL run the database tests
pnpm --filter @kurzhaar/dashboard-api openapi   # rewrites contracts/openapi/dashboard-api.json
```
