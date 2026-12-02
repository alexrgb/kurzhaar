# schema

ClickHouse schema for the three databases (ADR XET8, ADR M898, ADR S22Y). Metrics are defined once in SQL templates; the API and dashboard databases are generated from the same files.

```
schema/
  targets.json     which templates each database gets (raw, api, dashboard) and its parameters
  templates/       SQL templates ({{database}}, {{uniq}}, {{ttl}} placeholders)
    events.sql           raw events table (30 day TTL in api and dashboard, none in raw)
    events_dimensions.sql  columns added for the consumer (ADR-HB8W) and the larger deduplication window
    traffic_hourly.sql   views, custom events, visitors per hour
    pages_daily.sql, referrers_daily.sql, countries_daily.sql
    visits.sql           one row per visit: first and last action, entry and exit path, views, custom events, engaged time (ADR-RWB4)
    queries/             read queries over the rollups, shared by all readers
  migrate/         TypeScript tool that renders and applies the templates, and the golden test
```

## Event columns

`events` starts with the first-release columns (site, time, type, name, path, title, referrer, country, session hash, identity hash, screen, language, props). `events_dimensions` adds what the consumer writes beyond that:

- `visit_id` (UInt64, 0 = not assigned): the visit of ADR-RWB4, a 64-bit hash of the session hash and the first event's time.
- `browser`, `browser_major`, `os`, `os_major`, `device` (desktop, mobile, tablet, other) and `bot` (stored and flagged; rollups leave bots out by default).
- `tags` and the campaign fields: `utm_source`, `utm_medium`, `utm_campaign`, `utm_term`, `utm_content` and the click identifiers of ADR-B0B4 and ADR-6RMH. Empty string means absent.
- Engagement (`engaged_ms`, `scroll_pct`) and Web Vitals (`lcp_ms`, `inp_ms`, `cls`, `fcp_ms`, `ttfb_ms`) are Nullable: an absent value is NULL, so percentiles skip it.

`non_replicated_deduplication_window` is raised from 1000 to 100000 by the same migration. An insert's deduplication token is remembered for that many inserts; the consumer makes one insert per envelope, so 1000 would be a few seconds at high rates. Operators who already run the schema get the change by running `migrate` again; it belongs in the release notes.

## Metric definitions

- views: pageviews (type 0).
- custom_events: events of type 1.
- visitors: distinct session hashes among pageviews. Counted with `uniqCombined64`, so approximate for large sets (ADR S22Y). Visitors from different hours or days are merged as aggregate states, never added.
- referrers: external origins only; direct visits and internal navigation are not referrers.

## Use

Start ClickHouse (for example `deploy/compose`, minimal profile), then:

```bash
cd schema/migrate
CLICKHOUSE_URL=http://127.0.0.1:8123 node src/cli.ts migrate api
```

`render` prints the SQL without applying it. `migrate` is idempotent. It records each template with a checksum in `schema_migrations`. If a template changes after it was applied, `migrate` stops: a changed metric needs a new migration and a rollup rebuild from the RAW database.

## Tests

`pnpm test` runs the render tests. With `CLICKHOUSE_URL` set it also loads the golden dataset (`contracts/golden`) into the api and dashboard databases, compares every case with the expected values, and checks that a batch inserted twice with one deduplication token is counted once.

## Not done yet

Rollup rebuild from RAW, the one-off population of the dashboard database, a deletion job for `uid_hash`, and a published image of the migration tool for compose.

## Visits

`visits` (api and dashboard) is keyed by site and visit id. Queries `visit_totals`, `entry_pages` and `exit_pages` attribute a visit to the time of its first action and count a bounce as one pageview and no custom event. Duration is last action minus first action plus the engaged time of the latest engagement event. The queries read every visit of the site and filter after merging, so they get slower as a site grows; a time-keyed layout is a later change. Visits are not rebuilt for events inserted before `visits` existed (they have no visit id).
