---
id: TP-EZF5
type: test-plan
status: draft
owner: alexrgb
date: 2026-11-15
links:
  covers:
    - REQ-AUTH-ZDDT
    - REQ-AUTH-0D1H
    - REQ-AUTH-BS03
    - REQ-AUTH-3FX4
    - REQ-AUTH-TNJR
    - REQ-AUTH-74ZF
    - REQ-AUTH-B798
    - REQ-AUTH-SBHM
    - REQ-AUTH-M491
    - REQ-COLLECT-C50Y
    - REQ-INGEST-J5R5
    - REQ-INGEST-C5GW
    - REQ-INGEST-XS9C
    - REQ-INGEST-2FH3
    - REQ-INGEST-45RE
    - REQ-INGEST-DX9Z
    - REQ-TRACKER-2P41
    - REQ-TRACKER-7NVW
    - REQ-COLLECT-KSBB
    - REQ-QUEUE-GE19
    - REQ-QUEUE-1PF3
    - REQ-QUEUE-YATM
    - REQ-QUEUE-754R
    - REQ-QUEUE-BMGT
    - REQ-COLLECT-EWYP
    - REQ-COLLECT-THCX
    - REQ-COLLECT-Y61T
    - REQ-COLLECT-8ERQ
    - REQ-RELEASE-KDXJ
    - REQ-RELEASE-2JGH
    - REQ-RELEASE-47NB
    - REQ-RELEASE-TY1R
    - REQ-RELEASE-XDHQ
    - REQ-COLLECT-Y37S
    - REQ-COLLECT-FRDS
    - REQ-COLLECT-4VTR
    - REQ-COLLECT-FWT0
    - REQ-COLLECT-J4S5
    - REQ-METRICS-63R7
    - REQ-METRICS-9N0K
    - REQ-METRICS-FNX4
    - REQ-PRIVACY-0RVD
    - REQ-PRIVACY-YGHB
    - REQ-PRIVACY-HNMK
    - REQ-PRIVACY-4P6B
    - REQ-PROTOCOL-55QJ
    - REQ-PROTOCOL-M4D9
    - REQ-PROTOCOL-9B66
    - REQ-PROTOCOL-SP2Z
    - REQ-PROTOCOL-6NJT
    - REQ-PROTOCOL-16FY
    - REQ-PROTOCOL-GEE0
    - REQ-PROTOCOL-Y7G7
    - REQ-TRACKER-33M7
    - REQ-TRACKER-8PXD
    - REQ-TRACKER-3N0V
    - REQ-TRACKER-2QEW
    - REQ-TRACKER-50ST
    - REQ-TRACKER-KE2V
    - REQ-TRACKER-EZ0J
    - REQ-TRACKER-YDD6
    - RISK-3B2M
    - RISK-6DCB
    - RISK-88FF
    - RISK-AMDJ
    - RISK-F91G
    - RISK-KA8M
    - RISK-QETX
    - RISK-WWXV
    - REQ-COLLECT-QZRJ
    - REQ-COLLECT-H4Q0
    - REQ-PROTOCOL-1XV3
    - REQ-PROTOCOL-87M3
    - REQ-PROTOCOL-J5CJ
    - REQ-PROTOCOL-1EDH
    - REQ-COLLECT-BCES
    - REQ-COLLECT-X6WF
    - REQ-COLLECT-4THR
    - REQ-COLLECT-RA57
    - REQ-TRACKER-N7SJ
    - REQ-TRACKER-DYPM
    - REQ-TRACKER-N9BB
    - REQ-TRACKER-5AE5
    - REQ-TRACKER-4EHV
    - REQ-TRACKER-2D61
    - REQ-PRIVACY-GEZF
    - REQ-METRICS-CHAM
    - REQ-METRICS-JEEQ
    - REQ-METRICS-C3TZ
    - REQ-METRICS-R6AA
    - RISK-RFN7
    - RISK-HZNX
    - RISK-D66S
    - RISK-K28G
    - RISK-SQGK
    - REQ-COLLECT-GZF5
    - REQ-COLLECT-X2K2
    - REQ-COLLECT-82NX
    - REQ-COLLECT-51V3
    - REQ-COLLECT-X0AM
    - REQ-COLLECT-SD26
    - REQ-COLLECT-D9G1
    - REQ-COLLECT-1AYR
    - REQ-COLLECT-8J26
    - REQ-PRIVACY-E4TN
    - RISK-FP70
    - RISK-BZY4
    - REQ-ADMIN-91Y8
    - REQ-ADMIN-7GC4
    - REQ-ADMIN-M6W0
    - REQ-ADMIN-2F2V
    - REQ-ADMIN-A5AQ
    - REQ-ADMIN-X930
    - REQ-ADMIN-NP2N
    - REQ-ADMIN-ZSQR
    - REQ-ADMIN-PFAE
    - REQ-ADMIN-AQKQ
    - REQ-ADMIN-0FJJ
    - REQ-ADMIN-8YFB
    - REQ-ADMIN-KB5M
    - REQ-ADMIN-1D0D
    - REQ-ADMIN-Y9T1
    - REQ-ADMIN-73C6
    - REQ-API-QKF2
    - REQ-API-GWXX
    - REQ-API-G0T1
    - REQ-API-M0SM
    - REQ-API-AG5D
    - REQ-API-RQEX
    - REQ-API-2FME
    - REQ-API-YKTC
    - REQ-API-A46S
    - REQ-API-Q6JR
    - REQ-DASHBOARD-1GGW
    - REQ-DASHBOARD-PMGN
    - REQ-DASHBOARD-962Y
    - REQ-DASHBOARD-XPJ4
    - REQ-DASHBOARD-KMCX
    - REQ-WEB-8PST
    - REQ-WEB-G7M4
    - REQ-RELEASE-3WHM
    - REQ-WEB-BP8X
    - REQ-WEB-NC60
    - REQ-WEB-GM5B
    - REQ-WEB-4A00
    - REQ-WEB-4BVA
    - REQ-WEB-9KX7
---
# TP-EZF5: Kurzhaar master test plan

## Scope

In scope for the first documented version: the wire protocol, the tracker (including engagement, automatic events, Web Vitals, tags, tracker version and timezone offset), the collector (including device classes and campaign fields), visit metrics, API key authentication, privacy guarantees and metric consistency between the API and dashboard clusters. Not yet covered: the WebSocket service, the MCP server, mobile SDKs and export of events older than 30 days (see the technical debt entry). Plans for those areas are added when their requirements are written.

## Approach

Every requirement scenario must be verified by at least one automated test that carries a `verifies:` comment pointing at the scenario. Cross-language behavior is verified with shared data (test vectors and golden datasets), not by duplicating logic. Risks are covered by tests of the requirements that mitigate them.

## Levels

- Unit: encoding and decoding, escaping, delta timestamps, scope checks, key hashing. Runs in each language's own test runner.
- Conformance: the vectors in `contracts/protocol` run by the TypeScript, Rust, Swift and Kotlin implementations.
- Registry: `contracts/protocol/fields.json` is checked against what each encoder and tracker writes and what each decoder handles, and `docs/protocol.md` is regenerated and compared (REQ-PROTOCOL-87M3, REQ-PROTOCOL-J5CJ, REQ-PROTOCOL-1EDH).
- Device detection: a vector set of real User-Agents and client signals (Windows 10 and 11, iPad in desktop mode, Android phone and tablet, Safari and Firefox without hints, bots) is run against the default detector and against any other implementation (REQ-COLLECT-X6WF), plus a check that queued events hold no raw signals (REQ-COLLECT-RA57).
- Golden: the dataset in `contracts/golden` is loaded into the API and dashboard clusters and every shared metric must match expected values.
- Collector: black-box tests of `POST /v1/collect` against a running collector with an in-memory queue: answers and limits, trusted proxy handling, CORS, the envelope contents (no address, User-Agent or Client Hints), the batch token, event dating with a skewed client clock, country lookup with a test MMDB file, rate limiting, readiness when the queue is down, and a scan of logs for addresses (REQ-COLLECT-GZF5).
- Release: a dry run of the release workflow checks that every image carries the platform tag, that the notes hold the compatibility table and the "Operator action" heading, and that an older tracker's batches are still accepted (REQ-RELEASE-KDXJ, REQ-RELEASE-2JGH, REQ-RELEASE-47NB).
- Release workflow: the tag and changelog checks are a script with unit tests over fixture changelogs and tags (a stable tag, a release candidate, a malformed tag, a version that differs from `Cargo.toml`, a missing section, a section without "Operator action" or the compatibility table). The workflow itself is tested on a fork or a scratch owner with a release candidate tag: both architectures of every image appear in GHCR under the candidate tag, `latest` does not move, `gh attestation verify` passes, `docker run IMAGE --version` prints the version on amd64 and arm64, and the GitHub Release lists every digest and is marked as a pre-release; then a tag on a commit outside `main` and a deliberately broken image show that nothing is tagged or released. A rerun of the same tag updates the existing Release. A unit test checks that every Kurzhaar image named by the compose file is in `deploy/images.json`; the admin image has no `--version`, and its smoke command `openapi` loads the whole service without a database (REQ-RELEASE-TY1R). Planned with ADR-131K.
- Images: the CI job builds every image of `deploy/images.json` for amd64 and runs its smoke command on every change; it is tested once with a pull request that breaks the Rust Dockerfile and one whose smoke command fails, and its token has no `packages: write` (REQ-RELEASE-XDHQ). Planned with ADR-131K.
- Registry and salts: the collector against a real Postgres in CI with the two views, a read-only role and a write-capable one; outage, restart without Postgres, notification and polling reloads, two collectors sharing salts, and a statement log that shows only reads (REQ-COLLECT-EWYP, REQ-COLLECT-THCX, REQ-COLLECT-Y61T, REQ-COLLECT-8ERQ).
- Queue (Redis): the Redis backend against a real Redis 7 with ACL users in CI: publishing, shard choice, outage and memory-full answers, the two-second timeout, the minimal ACL account and TLS where the service offers it; the retention job against groups with pending and unread entries once the consumer exists (REQ-QUEUE-GE19, REQ-QUEUE-1PF3, REQ-QUEUE-YATM, REQ-QUEUE-754R, REQ-QUEUE-BMGT).
- Consumer: the consumer against a real Redis 7 and a real ClickHouse in CI: groups, pending and takeover, redelivery with and without other inserts in between, dead letters, back pressure, shutdown and the visit state across a restart, with the golden dataset for visits (REQ-INGEST-J5R5, REQ-INGEST-C5GW, REQ-INGEST-XS9C, REQ-INGEST-2FH3, REQ-INGEST-45RE, REQ-INGEST-DX9Z).
- Tracker retry: the tracker in a browser-like test environment against a fake collector that answers 503, 429, 400 and drops connections, with a controlled clock and random source: backoff, `Retry-After`, limits, order, same bytes, no storage and the unload flush; and the collector's dating by the `a` parameter, including the salt of the day before (REQ-TRACKER-2P41, REQ-TRACKER-7NVW, REQ-COLLECT-KSBB).
- Kafka: the queue and consumer contracts against a real single-node Kafka (the `queue-kafka` profile) in CI, beside Redis: key to partition order, `acks=all` publish, offset commit up to the first gap, redelivery after a crash, a dead-letter topic, back pressure by pausing, lag and oldest age, a hidden password (REQ-QUEUE-JKGV, REQ-QUEUE-6YA5, REQ-QUEUE-TNA9, REQ-QUEUE-5CF4, REQ-QUEUE-12SP). Planned with ADR-AYWJ.
- RabbitMQ: the queue and consumer contracts against a real RabbitMQ 4 in CI: confirms and the 503 cases, missing sink queues, acknowledge after insert, redelivery beyond twenty attempts, dead letters, one active consumer with takeover, backlog statistics, permissions and a hidden password (REQ-QUEUE-A66Y, REQ-QUEUE-FT7W, REQ-QUEUE-W0XV, REQ-QUEUE-QV8G, REQ-QUEUE-85RB, REQ-QUEUE-H0KY). Planned with ADR-P57F.
- Shard ownership: two instances of one sink on a real Redis with one and with four shards: one reader per shard, one visit id for one session, takeover with pending entries first, clean and lost leases, and a visit that stays whole across a Redis takeover, a Kafka rebalance and a RabbitMQ standby takeover (REQ-INGEST-93JB, REQ-INGEST-THQ5). Planned with ADR-EEQX.
- Identify hashing: shared vectors in `contracts/identity`; the collector with and without a key, with an unusable key and with two sites; the queue message and the stored event hold the hash and never the id; a consumer given an old message with a raw id stores nothing (REQ-PRIVACY-4P6B). Planned with ADR-S32J.
- Erasure: the `kurzhaar-erase` binary against a real ClickHouse with three databases: events with and without the hash in one session, a neighbour session, another site, a retired key, a dry run, one cluster down then back, the audit file and the output free of the id, and the shared hash vectors (REQ-PRIVACY-0RVD, RISK-QETX). Planned with ADR-HKV7.
- Admin schema: the migrations against a real Postgres 17 at `KURZHAAR_TEST_POSTGRES_URL`, each test in its own database: fresh and repeated runs, a changed file, a failing migration, the three group roles and what each can and cannot do, the unlogged salt table, the views and their filters, notifications on commit and none after a rollback, and the collector's registry tests running on the same migrations (REQ-ADMIN-91Y8, REQ-ADMIN-7GC4, REQ-ADMIN-M6W0). Planned with ADR-5F8M.
- Admin jobs: the salt jobs with a controlled clock against a real Postgres: an empty table, an existing salt, two runners at once, the cleanup ten minutes after a day, and a run while Postgres is down (REQ-ADMIN-2F2V, REQ-PRIVACY-E4TN).
- Admin API: the NestJS service over HTTP against a real Postgres: sites and site keys, API keys with the shared vectors in `contracts/api-keys` (also run by `crates/auth`), sign-in, refresh rotation and reuse, CSRF, rate limits, every role against every endpoint, the last owner, changing one's own password (the current one is proved, other sessions end, failures are throttled, the audit entry holds no password), the bootstrap command, audit entries in the same transaction and refused updates of the audit log, a scan of logs and responses for secrets, and the generated OpenAPI document against the committed one (REQ-ADMIN-A5AQ, REQ-ADMIN-X930, REQ-ADMIN-NP2N, REQ-ADMIN-ZSQR, REQ-ADMIN-PFAE, REQ-ADMIN-AQKQ, REQ-ADMIN-0FJJ, REQ-ADMIN-8YFB, REQ-ADMIN-73C6, REQ-ADMIN-KB5M, REQ-ADMIN-1D0D, REQ-AUTH-SBHM, REQ-AUTH-B798, REQ-AUTH-ZDDT).
- Admin in compose: the `minimal` profile from an empty volume up to a site created through the API and a batch accepted by the collector (REQ-ADMIN-Y9T1).
- Public API: the `public-api` service over HTTP against a real ClickHouse and a real Postgres 17: the golden datasets (basic and visits) read through every statistics endpoint; date ranges, limits and injection attempts; the sites list and deleted sites; keys that are missing, unknown, revoked, expired, without the scope or for another site, and the shared vectors in `contracts/api-keys`; revocation by notification and by polling; a Postgres outage shorter and longer than 60 seconds with a controlled clock; rate and concurrency limits; read-only accounts; a scan of logs and answers for secrets; and the generated OpenAPI document against the committed one (REQ-API-QKF2, REQ-API-GWXX, REQ-API-G0T1, REQ-API-M0SM, REQ-API-AG5D, REQ-API-RQEX, REQ-API-2FME, REQ-API-YKTC, REQ-API-A46S, REQ-AUTH-B798, REQ-AUTH-TNJR, REQ-AUTH-BS03, REQ-AUTH-3FX4, REQ-AUTH-74ZF, REQ-AUTH-M491). The compose smoke test ends by reading the collected view back, and the release checks include the new image (REQ-API-Q6JR). Planned with ADR-12D0.
- Dashboard API: the dashboard backend over HTTP against a real ClickHouse and a real Postgres 17: the golden datasets read through every report; date ranges, limits and unknown sites; the newest event of a site with and without events; tokens that are valid, missing, expired, changed, signed by another key or naming another algorithm, including one issued by the real admin backend; accounts that can only read; a scan of logs and answers for secrets; and the generated OpenAPI document against the committed one (REQ-DASHBOARD-1GGW, REQ-DASHBOARD-PMGN, REQ-DASHBOARD-962Y, REQ-DASHBOARD-XPJ4, REQ-DASHBOARD-KMCX). Planned with ADR-FW1N.
- Web apps: browser tests against the compose stack through their own hosts: routing and reloads, sign-in, renewal and sign-out, the statistics screen with data, without data and with a failing backend, the comparison with the previous period (its dates, the change, a failing previous period, the address), managing sites, keys and users in each role, changing one's own password in each role, a phone-sized screen of 360 pixels (no sideways page scroll on any screen, controls at least 40 pixels, wide tables scrolling inside their card), and a check that no request leaves the host. The compose smoke test reads the collected view through the web address, and the release checks include the two new images (REQ-WEB-8PST, REQ-WEB-BP8X, REQ-WEB-NC60, REQ-WEB-GM5B, REQ-WEB-4A00, REQ-WEB-4BVA, REQ-WEB-9KX7). Planned with ADR-FW1N.
- Domain and hosts: compose started with no domain and with a test domain; requests with each of the six `Host` values reach the two web apps, the two backends, the collector and the public API; the collector and the public API receive no `Cookie`; the web apps sign in once and a viewer is refused by the admin part; the collector records the client address from `X-Forwarded-For` only when it comes from the compose network; the TLS mode serves a certificate for each host (REQ-WEB-G7M4). Planned with ADR-EPS8.
- Terraform: `terraform fmt -check` and `terraform validate` in the pinned image in CI, a plan against a mock provider that lists exactly the expected records, and a scan of the module and its documentation for tokens and state files (REQ-RELEASE-3WHM). Planned with ADR-EPS8.
- Integration: collector, queue, consumers and ClickHouse in Docker, including redelivery and queue outage cases, for each supported queue.
- Language: `pnpm typecheck` runs strict TypeScript checks in every package, and a CI step fails when a `.js`, `.mjs`, `.cjs` or `.jsx` source file is tracked (REQ-TRACKER-2D61).
- Contract: each service is checked against its OpenAPI document.
- Security: key revocation propagation (within 60 seconds), closing of streams for revoked keys, rate limiting of failed attempts, scope and site enforcement.
- Privacy: inspection of events, queues and logs for IP addresses and raw identify ids; deletion across all three clusters.
- Visits: the golden dataset gets sessions with gaps of 29 and 31 minutes, a salt rotation, a bounce and a three page visit; the same expectations run for every consumer.
- Visit rollup: a second golden dataset, `contracts/golden/visits`, with visit ids set: a three page visit, a bounce, a custom event, engaged time, a 29 minute gap, a visit across midnight and a second site; the same numbers in the api and dashboard databases, from batches inserted in any order, and unchanged by a redelivery (REQ-METRICS-C3TZ, REQ-METRICS-R6AA, REQ-METRICS-63R7).
- Performance: throughput and latency targets (for example 20,000 events per second at the collector) are goals that must be measured on defined hardware before they are claimed.

## Environments

Local Docker compose (minimal and full profiles) for integration, golden and privacy tests. CI runs unit, conformance and contract tests on every change and integration tests on changes to services, schema or the protocol. Performance tests run on a dedicated machine on demand.

## Exit criteria

All scenarios of the covered requirements have a passing test (`oxispec coverage` shows no unverified scenarios), `oxispec check` is clean, golden and conformance suites pass in every language, and no open risk of high impact lacks a verifying test. Known gaps are limited to the areas listed as out of scope above.
