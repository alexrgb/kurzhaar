# admin-api

Backend of the admin panel (ADR-5F8M). It owns the Postgres metadata schema: sites, site keys, session salts, API keys, users and the audit log, and the views the Rust services read. See [`docs/data-model.md`](../../../docs/data-model.md#postgres).

So far the package holds the schema, its migration command and a service that answers health checks and runs the salt jobs. The admin API and sign-in follow.

The package is compiled with `tsc` (NestJS needs decorators): `pnpm build` writes `dist/`, and `kurzhaar-admin` is `node dist/src/cli.js`.

## Migrations

Numbered SQL files in `migrations/`, applied in order, each in one transaction, and recorded with a checksum in `admin_schema_migrations`. An applied file must never change: fix a mistake with a new file. The running service never changes the schema.

```bash
KURZHAAR_ADMIN_MIGRATE_DATABASE_URL=postgres://kurzhaar_migrator:...@host/kurzhaar node dist/src/cli.js migrate
```

The migration role must own the database (or its `public` schema) and either have `CREATEROLE` or find the three group roles below already created. Postgres 17 or later.

## Service

```bash
KURZHAAR_ADMIN_DATABASE_URL=postgres://kurzhaar_admin:...@host/kurzhaar node dist/src/cli.js serve
```

| Variable | Default | Meaning |
| --- | --- | --- |
| `KURZHAAR_ADMIN_DATABASE_URL` | required | A login in `kurzhaar_admin_app` |
| `KURZHAAR_ADMIN_LISTEN` | `0.0.0.0:8090` | `/healthz`, `/readyz` (Postgres answers), later the API |
| `KURZHAAR_ADMIN_METRICS_LISTEN` | `0.0.0.0:9091` | `/metrics`; do not publish it |

**Salt jobs.** At start and then every minute the service makes sure `session_salts` holds random 32-byte salts for the current and the next UTC day, and overwrites, deletes and vacuums salts more than ten minutes past their day (REQ-ADMIN-2F2V, REQ-PRIVACY-E4TN). A run holds an advisory lock, so replicas take turns. If the service is down for more than a day, the collector falls back to an in-memory salt for that day; alert on `kurzhaar_admin_salt_job_runs_total{result="error"}` and on `kurzhaar_admin_salts_created_total` not growing.

## Roles

The migrations create three `NOLOGIN` group roles. Give each component a login role that is a member of exactly one of them:

```sql
CREATE ROLE kurzhaar_admin LOGIN PASSWORD '...' IN ROLE kurzhaar_admin_app;
CREATE ROLE kurzhaar_collector_login LOGIN PASSWORD '...' IN ROLE kurzhaar_collector;
CREATE ROLE kurzhaar_services LOGIN PASSWORD '...' IN ROLE kurzhaar_service_reader;
```

| Role | Can |
| --- | --- |
| `kurzhaar_admin_app` | read and write the admin tables, append to `audit_log`, vacuum `session_salts`; no DDL |
| `kurzhaar_collector` | read `collector_site_keys` and `collector_salts` |
| `kurzhaar_service_reader` | read `service_api_keys` |

## Tests

```bash
KURZHAAR_TEST_POSTGRES_URL=postgres://postgres:pw@127.0.0.1:55432/postgres pnpm --filter @kurzhaar/admin-api test
```

The URL is a superuser on a disposable server; each test creates and drops its own database. Without it the database tests are skipped. The collector's registry tests (`services/collector/tests/registry.rs`) build their database from the same migrations.
