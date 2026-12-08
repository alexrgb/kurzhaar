# admin-api

Backend of the admin panel (ADR-5F8M). It owns the Postgres metadata schema: sites, site keys, session salts, API keys, users and the audit log, and the views the Rust services read. See [`docs/data-model.md`](../../../docs/data-model.md#postgres).

So far this package holds the schema and its migration command. The HTTP API, sign-in and the salt jobs follow.

## Migrations

Numbered SQL files in `migrations/`, applied in order, each in one transaction, and recorded with a checksum in `admin_schema_migrations`. An applied file must never change: fix a mistake with a new file. The running service never changes the schema.

```bash
KURZHAAR_ADMIN_MIGRATE_DATABASE_URL=postgres://kurzhaar_migrator:...@host/kurzhaar node src/cli.ts migrate
```

The migration role must own the database (or its `public` schema) and either have `CREATEROLE` or find the three group roles below already created. Postgres 17 or later.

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
