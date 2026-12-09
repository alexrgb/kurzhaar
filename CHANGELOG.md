# Changelog

Platform releases of Kurzhaar (ADR-WJV8). The tracker and the SDKs have their own versions and notes.

A pull request that changes behaviour adds its line under **Unreleased**. The release pull request renames that heading to the version (`## 0.1.0 - 2026-12-31`) and sets the same version in the root `Cargo.toml`. Pushing the tag `platform@0.1.0` on the merged commit then publishes the images and a GitHub Release whose notes are that section (ADR-131K). The release workflow refuses a section without these two parts:

- `### Operator action`: every migration, new or renamed required setting, removed endpoint or changed default, or "None."
- `### Compatibility`: a table of the wire revisions accepted, the envelope version written and read, the schema version and the API versions, followed by the upgrade order.

A release candidate (`platform@0.2.0-rc.1`, with `0.2.0-rc.1` in `Cargo.toml`) uses the section of its final version. While candidates are out the heading is `## 0.1.0 (release candidate)` and fixes add their lines there; the final release replaces it with the date.

## Unreleased

## 0.1.0 (release candidate)

The first platform release: the collector, the consumer, the schema migration tool and the deletion command, run with the compose stack in `deploy/`.

### Added

- Collector: accepts tracker batches on `POST /v1/collect` (wire format v1, revisions 1.0 to 1.4) with input limits, the batch age parameter for late batches, device and bot detection, the country from an operator-provided MMDB file, a session hash from daily salts, identify ids hashed with a per-site key from a master key, and a site registry with daily salts read from Postgres.
- Queues: Redis Streams, Kafka or RabbitMQ, chosen by setting, with consumer groups, dead letters and retention.
- Consumer: one binary for every sink; reads the queue, inserts envelopes into ClickHouse under their batch token, assigns visit ids and rebuilds the visit state at start, with back pressure, dead letters and an ops listener.
- Schema: the ClickHouse tables, rollups and visit queries as SQL templates, applied by an idempotent migration tool that records each template with a checksum.
- `kurzhaar-erase`: deletes one person's events by identify id from all three databases and writes an audit record.
- Compose: profiles for ClickHouse, Postgres and each queue, running the schema migration, the topology and the consumers.
- Release workflow: a `platform@X.Y.Z` tag publishes the collector, consumer, `kurzhaar-erase` and schema images to GHCR for amd64 and arm64, with build attestations (ADR-131K).
- `--version` on the collector, the consumer and `kurzhaar-erase`.

Not in this release: the public API, MCP, stream, admin and dashboard services.

### Operator action

None: this is the first release, there is nothing to upgrade from. A new installation follows `deploy/README.md`; run the schema image's `migrate` before starting the consumer.

### Compatibility

| Contract | Version |
| --- | --- |
| Wire format accepted by the collector | v1, revisions 1.0 to 1.4 |
| Queue envelope written by the collector | 1 |
| Queue envelope read by the consumer | 1 |
| Schema | the SQL templates of this release, applied by `migrate` (no numbered migrations yet) |
| HTTP API | `/v1` (collector only) |

Upgrade order: schema, consumer, collector.
