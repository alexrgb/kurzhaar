# Data model

Every entity Kurzhaar keeps in a database. Message and input shapes are in [`messages.md`](messages.md).

The ClickHouse tables below are what the templates in `schema/templates/` create; a test (`schema/migrate/test/docs.test.ts`) fails when a column here and there differ. The Postgres part is split into what exists and what is only decided.

## Where each database holds what

| Database | Server (`minimal` / `full`) | Tables | Raw events kept |
| --- | --- | --- | --- |
| `kurzhaar_raw` | `clickhouse` / `clickhouse-raw` | `events`, `schema_migrations` | forever |
| `kurzhaar_api` | `clickhouse` / `clickhouse-api` | `events`, the roll-ups, `visits`, `schema_migrations` | 30 days (TTL) |
| `kurzhaar_dashboard` | `clickhouse` / `clickhouse-dashboard` | same as `kurzhaar_api` | 30 days (TTL) |
| Postgres `kurzhaar` | `postgres` | metadata (see below) | no events (ADR-M1DT) |

```mermaid
erDiagram
    events ||--o{ traffic_hourly : "materialized view"
    events ||--o{ pages_daily : "materialized view"
    events ||--o{ referrers_daily : "materialized view"
    events ||--o{ countries_daily : "materialized view"
    events ||--o{ visits : "materialized view, by visit_id"
```

ClickHouse has no foreign keys. `site_id` ties every table to a site; `visit_id` ties an event to its visit.

## ClickHouse

### `events`

One row per tracked event, in all three databases. `MergeTree`, partitioned by month of `ts`, ordered by `(site_id, ts, session_hash)`, bloom filter index on `uid_hash`, insert deduplication window 100000.

| Column | Type | Meaning | Source |
| --- | --- | --- | --- |
| `site_id` | `LowCardinality(String)` | Site | envelope `site` |
| `ts` | `DateTime64(3, 'UTC')` | Event time derived by the collector | event `ts` |
| `type` | `UInt8` | 0 pageview, 1 custom, 2 identify, 3 engagement, 4 performance | event `type` |
| `name` | `LowCardinality(String)` | Custom event name | event `name` |
| `path` | `String` | Page path without query and fragment | event `url` |
| `title` | `String` | Page title | event `title` |
| `referrer` | `String` | External host and path, or an internal path | event `referrer` |
| `country` | `LowCardinality(String)` | ISO 3166-1 alpha-2, empty when unknown | envelope `country` |
| `session_hash` | `String` | Rotating salted session hash, 32 hex characters | envelope `session` |
| `uid_hash` | `String` | Keyed hash of the identify id (ADR-S32J): 32 lowercase hex characters, empty when the batch had no id or the collector has no identity key | envelope `uid_hash` |
| `screen` | `LowCardinality(String)` | Viewport `WIDTHxHEIGHT` | envelope `screen` |
| `lang` | `LowCardinality(String)` | Browser language tag | envelope `lang` |
| `props` | `Map(String, String)` | Custom properties | event `props` |
| `visit_id` | `UInt64` | Visit, 0 when not assigned (ADR-RWB4) | consumer |
| `browser` | `LowCardinality(String)` | Browser name | envelope `browser` |
| `browser_major` | `UInt16` | Major version, 0 when unknown | envelope `browser_major` |
| `os` | `LowCardinality(String)` | Operating system name | envelope `os` |
| `os_major` | `UInt16` | Major version, 0 when unknown | envelope `os_major` |
| `device` | `LowCardinality(String)` | `desktop`, `mobile`, `tablet`, `other` | envelope `device` |
| `bot` | `Bool` | Flagged as a bot | envelope `bot` |
| `tags` | `Array(LowCardinality(String))` | At most 10 tags of 32 characters | event `tags` |
| `utm_source` | `LowCardinality(String)` | Campaign source | `url` query |
| `utm_medium` | `LowCardinality(String)` | Campaign medium | `url` query |
| `utm_campaign` | `LowCardinality(String)` | Campaign name | `url` query |
| `utm_term` | `String` | Campaign term | `url` query |
| `utm_content` | `String` | Campaign content | `url` query |
| `gclid` | `String` | Click id | `url` query |
| `fbclid` | `String` | Click id | `url` query |
| `msclkid` | `String` | Click id | `url` query |
| `ttclid` | `String` | Click id | `url` query |
| `li_fat_id` | `String` | Click id | `url` query |
| `twclid` | `String` | Click id | `url` query |
| `gad_source` | `String` | Click id | `url` query |
| `dclid` | `String` | Click id | `url` query |
| `wbraid` | `String` | Click id | `url` query |
| `gbraid` | `String` | Click id | `url` query |
| `mc_cid` | `String` | Mail campaign id | `url` query |
| `igshid` | `String` | Share id | `url` query |
| `engaged_ms` | `Nullable(UInt32)` | Engaged time, type 3 | event `engagedMs` |
| `scroll_pct` | `Nullable(UInt8)` | Maximum scroll depth, type 3 | event `scrollPct` |
| `lcp_ms` | `Nullable(UInt32)` | Largest contentful paint, type 4 | event `lcp` |
| `inp_ms` | `Nullable(UInt32)` | Interaction to next paint | event `inp` |
| `cls` | `Nullable(Float32)` | Cumulative layout shift | event `cls` |
| `fcp_ms` | `Nullable(UInt32)` | First contentful paint | event `fcp` |
| `ttfb_ms` | `Nullable(UInt32)` | Time to first byte | event `ttfb` |

Campaign values are the first occurrence of each parameter, cut to 256 characters. `tracker_version` and `tz_offset` of the envelope are **not stored** yet.

### `traffic_hourly`

Views, custom events and unique visitors per site and hour. `AggregatingMergeTree` ordered by `(site_id, hour)`; filled from `events` of types 0 and 1. In `api` and `dashboard`.

| Column | Type | Meaning |
| --- | --- | --- |
| `site_id` | `LowCardinality(String)` | Site |
| `hour` | `DateTime('UTC')` | Start of the hour |
| `views` | `SimpleAggregateFunction(sum, UInt64)` | Pageviews |
| `custom_events` | `SimpleAggregateFunction(sum, UInt64)` | Custom events |
| `visitors` | `AggregateFunction(uniqCombined64, String)` | Distinct session hashes among pageviews |

### `pages_daily`

Pageviews and visitors per site, day and path. Ordered by `(site_id, day, path)`.

| Column | Type | Meaning |
| --- | --- | --- |
| `site_id` | `LowCardinality(String)` | Site |
| `day` | `Date` | UTC day |
| `path` | `String` | Page path |
| `views` | `SimpleAggregateFunction(sum, UInt64)` | Pageviews |
| `visitors` | `AggregateFunction(uniqCombined64, String)` | Distinct session hashes |

### `referrers_daily`

The same per external referrer; direct visits and internal navigation are not counted. Ordered by `(site_id, day, referrer)`.

| Column | Type | Meaning |
| --- | --- | --- |
| `site_id` | `LowCardinality(String)` | Site |
| `day` | `Date` | UTC day |
| `referrer` | `String` | External referrer |
| `views` | `SimpleAggregateFunction(sum, UInt64)` | Pageviews |
| `visitors` | `AggregateFunction(uniqCombined64, String)` | Distinct session hashes |

### `countries_daily`

The same per country; unknown countries are not counted. Ordered by `(site_id, day, country)`.

| Column | Type | Meaning |
| --- | --- | --- |
| `site_id` | `LowCardinality(String)` | Site |
| `day` | `Date` | UTC day |
| `country` | `String` | ISO 3166-1 alpha-2 |
| `views` | `SimpleAggregateFunction(sum, UInt64)` | Pageviews |
| `visitors` | `AggregateFunction(uniqCombined64, String)` | Distinct session hashes |

### `visits`

One visit, merged from its events (ADR-RWB4). `AggregatingMergeTree` ordered by `(site_id, visit_id)`; events with `visit_id` 0 are ignored. In `api` and `dashboard`.

| Column | Type | Meaning |
| --- | --- | --- |
| `site_id` | `LowCardinality(String)` | Site |
| `visit_id` | `UInt64` | Visit |
| `first_ts` | `SimpleAggregateFunction(min, DateTime64(3, 'UTC'))` | First action (types 0, 1, 2); 2105-12-31 while a row has no action |
| `last_ts` | `SimpleAggregateFunction(max, DateTime64(3, 'UTC'))` | Last action |
| `views` | `SimpleAggregateFunction(sum, UInt64)` | Pageviews; a bounce is 1 view and no custom event |
| `custom_events` | `SimpleAggregateFunction(sum, UInt64)` | Custom events |
| `entry_path` | `AggregateFunction(argMin, String, DateTime64(3, 'UTC'))` | Path of the earliest pageview |
| `exit_path` | `AggregateFunction(argMax, String, DateTime64(3, 'UTC'))` | Path of the latest pageview |
| `engaged_ms` | `AggregateFunction(argMax, UInt32, DateTime64(3, 'UTC'))` | Engaged time of the latest engagement event |

Read queries over the roll-ups are in `schema/templates/queries/` (see their headers for parameters): `totals`, `traffic_by_hour`, `top_pages`, `top_referrers`, `top_countries`, `visit_totals`, `entry_pages`, `exit_pages`.

### `schema_migrations`

Kept by the migration tool in each database (`schema/migrate/src/migrate.ts`).

| Column | Type | Meaning |
| --- | --- | --- |
| `name` | `String` | Template name |
| `checksum` | `String` | Checksum of the rendered SQL |
| `applied_at` | `DateTime` | When it was applied |

## Postgres

**No Postgres table is created by this repository yet.** The admin backend will own the schema and its migrations (ADR-M1DT, ADR-DW71).

### The contract that is implemented

The collector reads two views and writes nothing.

| View | Column | Type | Meaning |
| --- | --- | --- | --- |
| `collector_site_keys` | `key` | text | Public site key from the tracker snippet |
| `collector_site_keys` | `site_id` | text | Site; one row per key of every enabled, not deleted site |
| `collector_salts` | `day` | date | UTC day |
| `collector_salts` | `salt` | bytea, 32 bytes | Salt of that day; current and next day only |

It also listens on the `kurzhaar_sites` notification channel.

### Entities that are decided but not designed

Only what the records already say is listed. Table names, types and relations are not decided.

| Entity | Known attributes | Decided in |
| --- | --- | --- |
| Site | id, enabled, deleted (the identify key of a site is derived from the collector's master key, not stored) | ADR-DW71, ADR-S32J |
| Site key | public key, site | ADR-DW71 |
| Session salt | day, 32 random bytes; unlogged table; removed within ten minutes after its day | ADR-D3BB, ADR-DW71 |
| API key | hash, short prefix, scopes, allowed sites, `created_at`, `last_used_at`, `expires_at` (optional), `revoked_at` | ADR-0GM5 |
| Admin or dashboard user | sign-in with sessions issued as short-lived JWTs | ADR-0GM5 |
| Audit log entry | action, actor, time | ADR-0GM5, ADR-83V0 |
| Deletion job | requesting administrator, identity, completion per cluster, retries, outcome | ADR-83V0 |
| Background job | webhooks, exports, deletion | ADR-GTN9 |
