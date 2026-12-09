# admin-api

Backend of the admin panel (ADR-5F8M). It owns the Postgres metadata schema: sites, site keys, session salts, API keys, users and the audit log, and the views the Rust services read. See [`docs/data-model.md`](../../../docs/data-model.md#postgres).

So far the package holds the schema, its migration command, and a service with health checks, the salt jobs, sign-in, users, sites with their keys, and API keys.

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
| `KURZHAAR_ADMIN_SESSION_KEY` | required | 64 hex characters, the Ed25519 seed that signs access tokens (`openssl rand -hex 32`); same on every replica |
| `KURZHAAR_ADMIN_LISTEN` | `0.0.0.0:8090` | `/healthz`, `/readyz` (Postgres answers), later the API |
| `KURZHAAR_ADMIN_METRICS_LISTEN` | `0.0.0.0:9091` | `/metrics`; do not publish it |

**Salt jobs.** At start and then every minute the service makes sure `session_salts` holds random 32-byte salts for the current and the next UTC day, and overwrites, deletes and vacuums salts more than ten minutes past their day (REQ-ADMIN-2F2V, REQ-PRIVACY-E4TN). A run holds an advisory lock, so replicas take turns. If the service is down for more than a day, the collector falls back to an in-memory salt for that day; alert on `kurzhaar_admin_salt_job_runs_total{result="error"}` and on `kurzhaar_admin_salts_created_total` not growing.

## Users and sign-in

Create the first owner from the command line; the HTTP API has no sign-up and no default account. The password (at least 12 characters) is read from standard input:

```bash
printf '%s' "$PASSWORD" | KURZHAAR_ADMIN_DATABASE_URL=... node dist/src/cli.js create-owner --email you@example.com
```

| Call | Who | What |
| --- | --- | --- |
| `POST /admin/v1/auth/sign-in` `{email, password}` | anyone | Sets the `kz_access` (15 minutes) and `kz_refresh` (7 days) cookies |
| `POST /admin/v1/auth/refresh` | anyone with `kz_refresh` | Replaces both; a refresh token used twice ends every session of its user |
| `POST /admin/v1/auth/sign-out` | anyone | Ends the session, clears the cookies |
| `GET /admin/v1/me` | viewer | The signed-in user |
| `GET /admin/v1/users`, `POST /admin/v1/users` `{email, role, password}`, `PATCH /admin/v1/users/:id` `{role?, disabled?}` | owner | Manage users; the last active owner cannot be demoted or disabled |

## Sites

| Call | Who | What |
| --- | --- | --- |
| `GET /admin/v1/sites`, `GET /admin/v1/sites/:id` | viewer | Sites that are not deleted; one site with its keys |
| `POST /admin/v1/sites` `{name, timezone?}` | admin | A new site with a generated 12-character id and one key; the time zone is an IANA name, `UTC` by default |
| `PATCH /admin/v1/sites/:id` `{name?, timezone?, enabled?}` | admin | The id never changes |
| `DELETE /admin/v1/sites/:id` | admin | Hides the site and its keys for good; its events stay |
| `POST /admin/v1/sites/:id/keys` | admin | Another public key, so a key can be replaced without a gap |
| `DELETE /admin/v1/sites/:id/keys/:key` | admin | Revokes the key for good |

## API keys

| Call | Who | What |
| --- | --- | --- |
| `GET /admin/v1/api-keys` | viewer | Every key with its prefix, scopes, sites, expiry and revocation; never the key |
| `POST /admin/v1/api-keys` `{name, scopes, siteIds?, expiresAt?}` | admin | A new key, returned once in this response; scopes from `read:stats`, `read:events`, `stream:read`; no `siteIds` means every site |
| `DELETE /admin/v1/api-keys/:id` | admin | Revokes the key for good |

Keys are `kz_live_` and 32 base62 characters; Postgres keeps the first 12 characters and the SHA-256 of the key. The format is fixed by [`contracts/api-keys`](../../../contracts/api-keys), which `crates/auth` runs too. The Rust services read `service_api_keys` and hear changes on `kurzhaar_api_keys`.

## OpenAPI contract

[`contracts/openapi/admin-api.json`](../../../contracts/openapi/admin-api.json) is generated from the controllers. After changing an endpoint, regenerate it and commit it with the change:

```sh
pnpm --filter @kurzhaar/admin-api openapi
```

`test/openapi.test.ts` fails and names the calls that differ when the committed document is stale.

The collector sees a change within seconds through `collector_site_keys` and the `kurzhaar_sites` notification, and within a minute at the latest.

Every request that changes state must carry the header `X-Kurzhaar-CSRF: 1`. Cookies are `HttpOnly`, `Secure` and `SameSite=Strict`, so serve the admin over HTTPS (browsers also accept them on `http://localhost`). Passwords are hashed with argon2id (Node's built-in `crypto.argon2`, so Node 24.7 or later). Failed sign-ins are limited per client address (20 in 15 minutes) and per account (5 in 15 minutes), in the memory of each replica. Sign-ins, user changes and reused refresh tokens are written to `audit_log`.

## Postgres roles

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
