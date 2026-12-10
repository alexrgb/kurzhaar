---
id: ADR-12D0
type: adr
status: accepted
links:
  refines:
    - ADR-0GM5
    - ADR-S22Y
    - ADR-XET8
    - ADR-KHRB
---
# ADR-12D0: Serve statistics from a Rust public API that reads the API database with cached, fail-closed API keys

## Context

Platform 0.1.0 collects and stores events, but nothing can read them. ADR-4GM5 puts the public API on the Rust side, ADR-XET8 gives it its own ClickHouse database, ADR-S22Y says it only reads rollups through shared SQL templates, ADR-0GM5 describes the API keys, and ADR-KHRB asks for its own OpenAPI document. The admin backend already issues keys and exposes them through the view `service_api_keys` to the role `kurzhaar_service_reader`.

What is open: which endpoints come first, how time ranges work with rollups that are stored by UTC hour and day, how keys are checked without asking Postgres on every request, and what happens when Postgres is down.

## Decision

### The service

`public-api` is an axum service in `services/public-api`, stateless, shipped as the image `kurzhaar-public-api` and started by compose. It has two read-only connections and writes nothing:

- ClickHouse: the `kurzhaar_api` database only, with an account that can only `SELECT` from it.
- Postgres: a login in `kurzhaar_service_reader`.

Connection strings come from the environment only.

### First slice

| Request | Answer |
| --- | --- |
| `GET /v1/key` | Status, scopes, sites and expiry of the key used (ADR-0GM5) |
| `GET /v1/sites` | The sites the key may read: id, name, time zone |
| `GET /v1/sites/{site}/stats/summary` | Visitors, views, custom events, visits, bounce rate, average visit duration |
| `GET /v1/sites/{site}/stats/timeseries` | Views, visitors and custom events per hour or per day |
| `GET /v1/sites/{site}/stats/pages` | Top pages |
| `GET /v1/sites/{site}/stats/entry-pages` | Top entry pages |
| `GET /v1/sites/{site}/stats/exit-pages` | Top exit pages |
| `GET /v1/sites/{site}/stats/referrers` | Top referrers |
| `GET /v1/sites/{site}/stats/countries` | Top countries |

All statistics need the scope `read:stats`. `GET /v1/sites` needs a new view `service_sites` (id, name, time zone of every site that is not deleted), added by an admin migration and granted to `kurzhaar_service_reader`. A deleted or unknown site answers 404.

Not in this slice: devices, browsers, operating systems and campaigns (they need new rollup templates first), filters, export of raw events (`read:events`), writing anything, and CORS. API keys must not be put into browser code, so the API sends no CORS headers; the dashboard will have its own backend.

### Time

`from` and `to` are dates (`YYYY-MM-DD`), both included, **in UTC**. The rollups are stored by UTC hour and day, and the daily ones cannot be shifted to another time zone afterwards. The site's time zone is reported but not applied yet. An hourly series covers at most 31 days, every other request at most 400 days.

Visitors are counted from session hashes whose salt changes every day, so over several days a returning person counts once per day. The API documentation says so.

### Numbers

The service runs the query templates of `schema/templates/queries`, built into the binary, with values passed as ClickHouse query parameters, never pasted into SQL. It does not define a metric of its own. The golden dataset is also checked through the HTTP API.

### Keys

- The key is sent as `Authorization: Bearer kz_live_...`, never in the URL.
- The service holds the whole `service_api_keys` view in memory, reloads it on the notification `kurzhaar_api_keys` and at least every 30 seconds, and compares hashes in constant time (`crates/auth`).
- **Fail closed.** If the copy in memory could not be refreshed for 60 seconds, the service answers 503 until Postgres is back. A revoked key must stop working within 60 seconds (REQ-AUTH-TNJR), and a service that cannot read Postgres cannot know what was revoked. The collector does the opposite and keeps accepting events, because losing events cannot be undone, while a reader can simply ask again.
- A missing, unknown, revoked or expired key gets the same 401. A valid key without the scope or the site gets 403.
- Failed attempts are limited per source address and per key prefix, in memory.

### Limits

Per key and per instance: 600 requests a minute and 10 at a time, then 429 with `Retry-After`. Every ClickHouse query has a time limit of 10 seconds and a memory limit. Top lists return 10 rows by default and at most 1000.

### Contract

The OpenAPI document is generated from the Rust code into `contracts/openapi/public-api.json`, and a test fails when the file is stale (ADR-KHRB). Errors have one shape: a machine-readable `code` and a `message`.

## Alternatives rejected

- **Asking Postgres on every request.** Simple and instantly consistent, but ties the API's load and availability to Postgres, which ADR-0GM5 rules out.
- **Serving from an old key copy while Postgres is down.** The API would stay up, but a revoked key could keep reading for as long as the outage lasts.
- **Time zones from the start.** It needs hourly rollups for every dimension, and still would not cover zones with half-hour offsets. It can be added later without changing the endpoints.
- **One endpoint with a free query language.** Hard to limit, hard to keep numbers identical with the dashboard, and not needed for the first reports.
- **Reading the RAW database.** It would let API traffic slow down the history that rebuilds depend on (ADR-XET8).

## Consequences

- With one key a script, a spreadsheet or a monitoring tool can read a site's main numbers.
- REQ-AUTH-B798.S1 (a revoked key gets 401) can be tested for the first time.
- The MCP server (ADR-PA3H) can reuse the query and key code.
- A Postgres outage longer than a minute stops the API, although the numbers are in ClickHouse.
- Reports are in UTC until time zones are added.
- Rate limits are per instance, so several replicas allow proportionally more.
- `last_used_at` of keys stays open, because the service does not write to Postgres.
