---
id: ADR-5F8M
type: adr
status: accepted
links:
  refines:
    - ADR-4GM5
    - ADR-M1DT
    - ADR-DW71
    - ADR-0GM5
    - ADR-HKV7
    - ADR-KHRB
---
# ADR-5F8M: Build the admin backend as a NestJS service that owns the Postgres schema and hands erasure to a separate worker

## Context

Several accepted records wait for the admin backend. ADR-M1DT and ADR-DW71 make it the owner of the Postgres schema, and the collector already reads two views, `collector_site_keys` and `collector_salts`, that nothing creates outside a test fixture. ADR-D3BB and REQ-PRIVACY-E4TN give it two salt jobs. ADR-0GM5 has it issue and revoke API keys. ADR-HKV7 has it host the erasure request form and the Postgres audit log later, without holding the right to delete events. Until the schema exists, the collector cannot run with `postgres_url` in docker compose, and several replicas split sessions.

`apps/admin/api` holds only a README. ADR-4GM5 fixes the language (TypeScript) and the framework (NestJS) and gives the admin its own Postgres connection. What is open is the scope of a first slice, how the schema is migrated and protected, how operators sign in, and how erasure reaches the Rust tool later.

## Decision

### The first slice

The first slice is what the collector and the future public API need, and nothing more:

- the Postgres schema and its migrations for sites, site keys, session salts, API keys, users and the audit log;
- the views and read-only roles the Rust services read;
- the two salt jobs;
- an HTTP API to manage sites, site keys and API keys;
- sign-in, three roles and an audit entry for every change;
- the admin service and the collector in docker compose.

Not in the first slice: the admin web app, webhooks, per-site permissions, single sign-on, `last_used_at` of API keys, and erasure (described below as a later step so the first slice does not block it).

### Service and code

- **NestJS on Node 24** in `apps/admin/api`, as ADR-4GM5 says. NestJS needs decorators, so the package is compiled with `tsc`; tests run with `node --test` like the other TypeScript packages.
- **SQL without an ORM.** The driver is `pg` (node-postgres). The schema uses unlogged tables, views, roles, grants and `NOTIFY`, which ORMs model badly or hide. Queries are plain parameterized SQL in one repository module per table.
- **REST API under `/admin/v1`**, described by OpenAPI generated from NestJS into `contracts/openapi/admin-api.json` (ADR-KHRB). A test fails when the generated document and the committed one differ.
- **Configuration from the environment only** for secrets: `KURZHAAR_ADMIN_DATABASE_URL`, `KURZHAAR_ADMIN_MIGRATE_DATABASE_URL`, `KURZHAAR_ADMIN_SESSION_KEY`. They are never logged; the configuration object hides them in its string form.

### Schema and migrations

- **Versioned SQL files** in `apps/admin/api/migrations/`, numbered, applied in order by a small runner in the package and recorded with a checksum in `admin_schema_migrations`, like the ClickHouse tool in `schema/migrate`. An applied file that changes stops the runner. There are no down migrations; a mistake is fixed by a new file.
- **Migrations are a separate command** (`kurzhaar-admin migrate`), run as a one-shot container before the service starts, never by the running service. It connects with `KURZHAAR_ADMIN_MIGRATE_DATABASE_URL`, a role that owns the schema and can create roles.
- **Three kinds of role**, created by the migrations as `NOLOGIN` group roles; the operator gives login roles membership:
  - `kurzhaar_admin_app`: what the running admin service uses. It reads and writes the admin tables, may only insert into and read the audit log, holds `MAINTAIN` on the salt table for `VACUUM`, and cannot create or change any object.
  - `kurzhaar_collector`: `SELECT` on `collector_site_keys` and `collector_salts`, nothing else (ADR-DW71, REQ-COLLECT-Y61T).
  - `kurzhaar_service_reader`: `SELECT` on `service_api_keys`, nothing else, for the public API, the MCP server and the stream (ADR-0GM5).
- **Postgres 17 or later**, because `MAINTAIN` lets the service vacuum the salt table without owning it. Compose already runs 17.
- **Tables** (exact columns go to `docs/data-model.md` with the requirements):
  - `sites`: `id` (text, generated once, never changes, because ADR-S32J derives the identify key from it), `name`, `timezone`, `enabled`, `created_at`, `deleted_at`. Deleting a site sets `deleted_at`; its events stay until a later purge feature.
  - `site_keys`: `key` (text, public, unique), `site_id`, `created_at`, `revoked_at`. A site can have several keys, so a key can be replaced without a gap.
  - `session_salts`: `day` (date, primary key), `salt` (bytea, 32 bytes). **Unlogged**.
  - `api_keys`: `id`, `prefix`, `hash`, `name`, `scopes`, `site_ids` (empty means all sites), `created_by`, `created_at`, `expires_at`, `revoked_at`.
  - `users`: `id`, `email`, `password_hash`, `role`, `created_at`, `disabled_at`.
  - `refresh_sessions`: `id`, `user_id`, `token_hash`, `created_at`, `expires_at`, `revoked_at`.
  - `audit_log`: `id`, `at`, `actor` (user id or `system`), `action`, `target`, `details` (JSON without secrets). Append-only for the service role.
- **Views are the contract** with the Rust side. `collector_site_keys` and `collector_salts` keep the columns ADR-DW71 fixed, with the filters it describes (enabled, not deleted, key not revoked; current and next UTC day). `service_api_keys` exposes `prefix`, `hash`, `scopes`, `site_ids`, `expires_at` and `revoked_at` of every key, so a service can tell a revoked key from an unknown one.
- **Notifications.** Every transaction that changes a site or a site key sends `NOTIFY kurzhaar_sites`; one that changes an API key sends `NOTIFY kurzhaar_api_keys`. `NOTIFY` inside the transaction is delivered only on commit, so a listener never sees a change that was rolled back.
- **The collector's tests use these migrations.** The fixture tables in `services/collector/tests/registry.rs` are replaced by running the admin migrations, so a change that breaks the contract fails the Rust tests.

### Salt jobs

- The service runs a job once a minute that makes sure the salts of the current and the next UTC day exist (32 bytes from `crypto.randomBytes`, inserted with `ON CONFLICT DO NOTHING`), and a job that overwrites the bytes of salts more than ten minutes past their day, deletes those rows and vacuums the table (REQ-PRIVACY-E4TN).
- Each run holds a Postgres advisory lock, so several replicas of the service do not run the jobs at the same time; running twice is harmless anyway.
- If the admin service is down for more than a day, tomorrow's salt is missing and the collector falls back to an in-memory salt for that day, as ADR-DW71 already accepts. The service logs and counts every run so an operator can alert on it.

### API keys

- Format `kz_live_` followed by 32 random base62 characters (about 190 bits). The **prefix** stored and shown is the first 12 characters. The **hash** is SHA-256 of the whole key, as 64 lowercase hex characters. ADR-0GM5 allows a keyed hash for high-entropy tokens; a plain SHA-256 suffices for a random key of this length and needs no shared secret between the admin and the Rust services. A service looks a key up by its hash, then compares in constant time.
- Shared test vectors in `contracts/api-keys` fix the format, the prefix and the hash; `crates/auth` and the admin both run them.
- The full key is returned once, in the response that creates it (REQ-AUTH-SBHM). Revocation sets `revoked_at` and is permanent (REQ-AUTH-B798). Creation and revocation write audit entries (REQ-AUTH-ZDDT).
- `last_used_at` is left out of the first slice. ADR-M1DT forbids Rust services to write to Postgres, and ADR-0GM5 asks for the field; the two are reconciled in a later record.
- Scopes are a fixed list that starts with `read:stats`, `read:events` and `stream:read`; an unknown scope is rejected.

### Sign-in and permissions

- **Users** sign in with e-mail and password. Passwords are hashed with argon2id. Failed sign-ins are rate limited per address and per account.
- **Sessions** follow ADR-0GM5: an access token is a JWT signed with Ed25519, valid for 15 minutes. A refresh token, random and stored only as a hash in `refresh_sessions`, is valid for 7 days, replaced at each use, and revoked on sign-out or when the user is disabled. Both travel in `HttpOnly`, `Secure`, `SameSite=Strict` cookies; requests that change state also need a CSRF header. The signing key comes from `KURZHAAR_ADMIN_SESSION_KEY`, so the dashboard backend can later verify tokens with the public key alone.
- **Three roles for the whole installation**: `viewer` reads sites and keys; `admin` also manages sites, site keys and API keys; `owner` also manages users and, later, erasure. Per-site permissions come later.
- **The first owner** is created with `kurzhaar-admin create-owner --email ...`, which reads the password from standard input. The HTTP API has no sign-up and no default account.

### Erasure, later

The admin backend will not hold ClickHouse delete rights or the identity master keys. When erasure moves into it:

- `kurzhaar-erase` gains a `serve` mode: a small HTTP service on the internal network, with its own ClickHouse accounts and `KURZHAAR_ERASE_IDENTITY_KEYS`, authenticated by a token the admin holds. It is the only component that can delete events.
- The admin form (owner only) sends the site and the id to that service and never stores the id. The worker hashes it at once, runs the job of ADR-HKV7 and writes the request status and the per-cluster outcome to Postgres tables, through a role that can only read and update erasure requests and insert their outcomes.
- The audit log in Postgres replaces the audit file; the file's existing lines can be imported.
- This step gets its own record before it is built.

### Compose

- New services: `admin-migrate` (one shot), `admin`, and `collector`, built from the repository's Dockerfiles. A one-shot init step creates the login roles for the admin service and the collector with passwords from `.env`. The collector gets `KURZHAAR_COLLECTOR_POSTGRES_URL` with its read-only login.
- Publishing images is not part of this record.

## Alternatives rejected

- **Prisma, TypeORM or another ORM.** They model views, unlogged tables, grants and `NOTIFY` badly, and the schema is the contract with Rust services, so it should be readable SQL.
- **Running migrations at service start.** The service would need the right to create objects and roles, which the running service should not have.
- **Migrations owned by the Rust side or the ClickHouse tool.** ADR-M1DT and ADR-DW71 give the metadata schema to the admin backend; one owner keeps changes in one place.
- **Argon2id for API keys.** It is needed for passwords chosen by people, not for 190-bit random keys, and it would make the lookup by key expensive on every cache miss in the Rust services.
- **Calling `kurzhaar-erase` as a child process of the admin.** The admin container would then hold the ClickHouse delete accounts and the identity keys, which ADR-HKV7 rules out.
- **Server-side sessions only, no JWT.** ADR-0GM5 asks for short-lived JWTs so that the dashboard can verify sessions without a call to the admin.
- **Starting with the admin web app.** The API and the schema unblock the collector; a user interface can follow on top of the API.

## Consequences

- The collector can run with Postgres in compose, and several collectors share sessions.
- The Postgres schema becomes a contract with three readers (collector, services, erasure worker later), checked by the Rust tests against the real migrations.
- Operators need Postgres 17 or later and a role that can create roles to run the migrations.
- Until the admin web app exists, sites and keys are managed through the HTTP API (with `curl` or the generated client).
- If the admin service is down for more than a day, sessions are split across collector replicas for that day.
- `last_used_at` of API keys and per-site permissions remain open.
- Erasure keeps working through the command-line tool and its audit file until the later step lands.
