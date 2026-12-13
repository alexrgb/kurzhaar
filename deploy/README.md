# deploy

Docker Compose stack for local development and self-hosting. It contains the infrastructure (ClickHouse, Postgres, queue), the one-shot schema migrations, the **admin backend**, the **collector**, the **public API** and the **consumers** (one per sink). The mcp and stream are not implemented as services yet; placeholders are commented out at the bottom of `compose/docker-compose.yml`.

Layout: `compose/` (compose file, `.env.example`, ClickHouse config, Postgres logins, smoke test), `docker/` (Dockerfiles for the Rust services, the admin backend and the schema tool), `proxy/` (reverse proxy, later).

## Quick start

```bash
cd deploy/compose
cp .env.example .env     # then change the passwords
docker compose up -d --wait
```

`COMPOSE_PROFILES` in `.env` selects what runs (default `minimal`). You can also pass `--profile` flags instead. Requires Docker Compose v2.20 or newer.

## Admin backend and collector

With `minimal` and with `full` plus a queue profile, compose also starts:

1. `admin-migrate`: applies the Postgres migrations as the database owner and exits.
2. `postgres-logins`: creates or updates the logins `kurzhaar_admin` (member of `kurzhaar_admin_app`), `kurzhaar_collector_login` (member of `kurzhaar_collector` only) and `kurzhaar_api_login` (member of `kurzhaar_service_reader` only) with `POSTGRES_ADMIN_PASSWORD`, `POSTGRES_COLLECTOR_PASSWORD` and `POSTGRES_API_PASSWORD`, and exits.
3. `admin`: the admin API on `ADMIN_PORT` (default 8090); it creates today's and tomorrow's salts.
4. `collector` (`collector-kafka`, `collector-rabbitmq` with those queue profiles) on `COLLECTOR_PORT` (default 8080). It reads sites, keys and salts from Postgres and hears changes within seconds.

Set `KURZHAAR_ADMIN_SESSION_KEY` (`openssl rand -hex 32`), the three login passwords and `CLICKHOUSE_API_PASSWORD` before exposing anything. Create the first owner; the password is read from standard input:

```bash
docker compose run --rm -T --no-deps admin create-owner --email you@example.com
```

Then sign in with `POST /admin/v1/auth/sign-in` and create sites under `/admin/v1/sites` (see `apps/admin/api/README.md` and `contracts/openapi/admin-api.json`).

`smoke.test.mts` checks a running `minimal` stack end to end: schema, salts, logins, and a site created through the admin API being collected and read back through the public API:

```bash
docker compose up -d --wait
node --test smoke.test.mts
```

## Dashboard backend

`dashboard-api` (`dashboard-api-full`) serves the statistics to the dashboard's signed-in users on `DASHBOARD_API_PORT` (default 8091), and on `app.` → `app-api.<domain>` through the web edge (ADR-FW1N). It writes nothing. Its two logins are made by compose: Postgres `kurzhaar_dashboard_login`, which reads only the list of sites, and ClickHouse `kurzhaar_dashboard_reader`, which can only select from `kurzhaar_dashboard`. It accepts the sign-in session of the admin backend, which it checks with the public key only:

```bash
docker compose run --rm admin session-public-key
```

Put the output in `KURZHAAR_SESSION_PUBLIC_KEY` in `.env` whenever you set a new `KURZHAAR_ADMIN_SESSION_KEY`. The default fits the all-zero development key. A wrong key never lets anyone in: every request is refused with 401. The admin backend gives the access cookie to every host of `KURZHAAR_DOMAIN` (`KURZHAAR_ADMIN_COOKIE_DOMAIN`, set by compose), so one sign-in serves the dashboard and the admin.

## Public API

With `minimal` or `full`, compose also starts:

1. `clickhouse-reader` (`clickhouse-reader-full`): after the schema migration, creates or updates the ClickHouse user `kurzhaar_api_reader`, which can only select from `kurzhaar_api`, with `CLICKHOUSE_API_PASSWORD`, and exits.
2. `public-api` (`public-api-full`): the API on `PUBLIC_API_PORT` (default 8081). It writes nothing.

Create an API key with the scope `read:stats` in the admin API (`POST /admin/v1/api-keys`); the key is shown once. Then:

```bash
curl -H "Authorization: Bearer $KEY" http://127.0.0.1:8081/v1/sites
curl -H "Authorization: Bearer $KEY" "http://127.0.0.1:8081/v1/sites/$SITE/stats/summary?from=2026-12-01&to=2026-12-10"
```

Under `/v1/sites/{site}/stats/`: `summary`, `timeseries` (`interval=day` or `hour`), `pages`, `entry-pages`, `exit-pages`, `referrers`, `countries`. `from` and `to` are UTC dates and both are included. The full description is `contracts/openapi/public-api.json`.

Keys are for servers and scripts: never put one into browser code. The API speaks plain HTTP, so put a TLS reverse proxy in front of it before exposing it.

| Setting | Meaning |
| --- | --- |
| `KURZHAAR_PUBLIC_API_POSTGRES_URL` | required; a login that is a member of `kurzhaar_service_reader`. A login that can write is refused |
| `KURZHAAR_PUBLIC_API_POSTGRES_TLS` | TLS for the Postgres connection |
| `KURZHAAR_PUBLIC_API_CLICKHOUSE_URL` | required; the server that holds the API database |
| `KURZHAAR_PUBLIC_API_CLICKHOUSE_USER`, `_PASSWORD` | an account with `SELECT` on that database and nothing else |
| `KURZHAAR_PUBLIC_API_CLICKHOUSE_DATABASE` | default `kurzhaar_api` |
| `KURZHAAR_PUBLIC_API_LISTEN` | default `0.0.0.0:8081` |
| `KURZHAAR_PUBLIC_API_TRUSTED_PROXIES` | networks of your reverse proxies, so that failed sign-ins are limited per real client |

## Hosts and the web edge

One container, `web` (image `kurzhaar-web`, Caddy), listens on ports 80 and 443 and sends each request to a service by its host name (ADR-EPS8). Six names are made from `KURZHAAR_DOMAIN`:

| Host | Goes to |
| --- | --- |
| `app.<domain>` | the dashboard web app (static files built into the `kurzhaar-web` image) |
| `app-api.<domain>` | the dashboard backend |
| `admin.<domain>` | the admin web app (static files built into the `kurzhaar-web` image) |
| `admin-api.<domain>` | the admin backend |
| `collect.<domain>` | the collector; point the tracker's endpoint here |
| `api.<domain>` | the public API |

**In production** the six names need DNS records that point to your server. `deploy/terraform/dns` creates them in Cloudflare (unproxied, with a CAA record for Let's Encrypt), from Docker, with the token only in the environment; see `deploy/terraform/README.md`. Set `KURZHAAR_TLS=acme` and make ports 80 and 443 reachable.

**Locally.** The default domain is `kurzhaar.localhost`: open `http://app.kurzhaar.localhost`, `http://collect.kurzhaar.localhost` and so on, with no port number. Browsers and current `curl` resolve every `.localhost` name to this machine, so nothing is installed or edited. If another program holds port 80 or 443, set `KURZHAAR_HTTP_PORT` or `KURZHAAR_HTTPS_PORT`; addresses then carry that port. A tool that does not resolve `.localhost` can use `curl --resolve` or send the `Host` header itself.

`KURZHAAR_TLS` chooses the scheme:

- `off` (default): plain HTTP. Chrome and Firefox accept the session cookie on `.localhost` over HTTP; Safari does not.
- `internal`: HTTPS with certificates from Caddy's own authority, for Safari or to try the real path. Trust the authority once: `docker compose cp web:/data/caddy/pki/authorities/local/root.crt ./kurzhaar-local-root.crt`, then add that file to your keychain.
- `acme`: HTTPS with Let's Encrypt certificates for the six names. It needs a real domain whose six DNS records point at this host, `BIND_ADDRESS=0.0.0.0`, and ports 80 and 443 reachable from the internet. The edge refuses it for a `.localhost` domain or with other ports.

**Cookies and CORS.** The sign-in cookie is meant to be valid for the whole domain, so the edge removes the `Cookie` header from every request it forwards to `collect.` and `api.`. The two API hosts answer cross-origin requests only from the exact addresses of the two web apps, with credentials.

**Client addresses.** The edge sends `X-Forwarded-For`. The collector and the public API believe it only from the compose network, `KURZHAAR_NETWORK_SUBNET` (default `172.29.88.0/24`).

The edge needs the services to be running to answer for them: a host whose service is not started (for example `collect.` with no collector profile) answers 502.

## Profiles

| Profile | Starts | Use it for |
| --- | --- | --- |
| `minimal` | 1 ClickHouse (databases `kurzhaar_raw`, `kurzhaar_api`, `kurzhaar_dashboard`), Postgres, Redis, the schema migrations, the admin backend, the collector, the public API and 3 consumers | development, small installs |
| `full` | 3 ClickHouse servers (RAW, API, dashboard; ADR XET8), Postgres, the schema migrations, the admin backend and the public API. **Add one queue profile**, which brings the collector and the consumers. | production-like setups |
| `queue-redis` | Redis (Redis Streams) and, with `full`, the three consumers | queue for `full` |
| `queue-kafka` | Kafka, single-node KRaft, and, with `full`, topic creation and the three consumers | queue for `full` |
| `queue-rabbitmq` | RabbitMQ with management UI and, with `full`, topology import and the three consumers | queue for `full` |

```bash
COMPOSE_PROFILES=minimal docker compose up -d --wait
COMPOSE_PROFILES=full,queue-redis docker compose up -d --wait
COMPOSE_PROFILES=full,queue-kafka docker compose up -d --wait
COMPOSE_PROFILES=full,queue-rabbitmq docker compose up -d --wait
```

Use one queue profile at a time (ADR GTN9). All three queues have consumers in compose. Stop with `docker compose down`; add `-v` to also delete all data.

### ClickHouse on small hosts

ClickHouse is heavy for small installs. The `minimal` profile therefore caps the server at 50% of host RAM (`max_server_memory_usage_to_ram_ratio`), shrinks caches and background pools, limits each query to 2 GB and 2 threads (spilling to disk beyond 500 MB for GROUP BY and sort), and drops the noisy system log tables (`query_log` and `part_log` keep 7 days). In `full`, each of the three servers is capped at 30% of RAM, so the three together stay under the host limit. Edit `compose/clickhouse/*/config.xml` and `users.xml` to tune. Expect roughly 100 MB idle for the single server; real usage depends on data volume. This was not load-tested.

## Country database

The collector derives the visitor's country from an MMDB file that you provide; Kurzhaar ships none. Without one, events carry no country and the collector warns at start. Set `country_db` in the collector's TOML file or `KURZHAAR_COLLECTOR_COUNTRY_DB` to the file's path. Only the ISO country code is read, so a city database works but does not add detail.

- **DB-IP Lite Country** (recommended): free, no account, updated monthly, licence CC BY 4.0. If you publish anything derived from it you must credit "IP Geolocation by DB-IP" with a link to https://db-ip.com. Download the `.mmdb` from https://db-ip.com/db/download/ip-to-country-lite.
- **MaxMind GeoLite2 Country**: needs a free account and licence key, and its licence does not allow you to pass the file on.

The collector checks the file once a minute and starts using a replaced file without a restart. If the replacement cannot be opened, the previous database stays in use and `kurzhaar_collector_country_db_reload_failures_total` rises. A path that cannot be opened at start stops the collector. Replace the file by writing it under another name and renaming it over the old one.

## Queue: Redis Streams

Set `KURZHAAR_COLLECTOR_QUEUE=redis` and `KURZHAAR_COLLECTOR_QUEUE_URL` (for example `redis://collector:PASSWORD@redis:6379`; `rediss://` turns on TLS with the server certificate verified; the URL is read from the environment only). Messages go to `kurzhaar:events:<shard>`; `KURZHAAR_COLLECTOR_QUEUE_SHARDS` (default 1, at most 64) spreads sessions over several streams and `KURZHAAR_COLLECTOR_QUEUE_STREAM_PREFIX` renames them. Change the shard count only after the consumers have drained the streams. Redis Cluster is not supported.

The collector answers a batch only after Redis has stored it. If Redis is unreachable, slower than two seconds or full, the answer is `503` with `Retry-After` and the tracker retries. Redis is started with AOF `appendfsync everysec`, so a crash can lose about the last second of acknowledged messages; set `always` if that is not acceptable, at the cost of speed.

The collector never trims a stream, and the `noeviction` policy makes a full Redis refuse writes instead of dropping messages. **The consumers' retention job is not implemented yet**, so until the consumer exists, streams only grow, and a Redis that is only fed by the collector fills up to `maxmemory` and then refuses batches. Watch its memory.

An account for the collector needs only two commands on the event streams:

```
ACL SETUSER collector on >PASSWORD ~kurzhaar:events:* -@all +xadd +ping
```

### Several instances of a Redis sink

Each shard is read by **one instance of a sink at a time**, which holds the lease `kurzhaar:lease:kz-<sink>:<stream>` (15 seconds, renewed every 5). Instances of a sink divide the shards between them, so the number of shards (`KURZHAAR_CONSUMER_QUEUE_SHARDS`, the same as the collector's) is the limit of a sink's parallelism: with the default of one shard a second instance is only a standby. A clean stop (including `docker stop`) frees the leases at once; after a crash the shard waits up to 15 seconds, then the new holder processes the pending entries first. Taking a shard over costs one query to ClickHouse, which rebuilds the open visits (ADR-EEQX).

**Upgrading from a build without leases:** stop every instance of a sink before starting the new one; old instances ignore the leases.

A consumer's Redis account, shown for the `api` sink:

```
ACL SETUSER consumer-api on >PASSWORD ~kurzhaar:events:* ~kurzhaar:dead:api ~kurzhaar:lease:kz-api:* ~kurzhaar:members:kz-api:* -@all +xreadgroup +xack +xautoclaim +xgroup|create +xpending +xinfo|groups +xtrim +xadd +ping +eval +get +set +del +pexpire +time +zadd +zrem +zcard +zremrangebyscore
```

### Sizing Redis for the queue

Every number in this section is an **estimate** derived from the message layout in the code and the ADRs. Nothing was measured under load; measure with your own traffic and replace the assumptions. The consumer service is not shipped yet, so the retention and lag behaviour described here is the accepted design (ADR-9FWC, ADR-HB8W) and the logic in `crates/queue`, not something you can observe in a running stack today.

**What is stored.** The collector writes one stream entry per accepted batch (not per event) with two fields: `payload`, the JSON envelope, and `key`, the session hash. ADR-HB8W uses about 3 KB per envelope as its working estimate. The real size depends on events per batch (the tracker sends at most 20) and on tags and campaign fields.

**Memory per queued batch (estimate).**

```
bytes_per_batch ≈ envelope + key + entry_overhead + groups_pending × pel_overhead
               ≈ 3000     + 32  + ~100            + groups_pending × ~100
```

- `entry_overhead` and `pel_overhead` are rough figures for Redis 7 stream and pending-list bookkeeping. Check them with `MEMORY USAGE <stream>` and `XINFO STREAM`.
- A pending-list entry exists for each group that has read the entry and not acknowledged it, so a stuck sink adds a little per batch on top of the payload.
- Plan with about 3.5 KB per batch in use, and a 1.3 factor for allocator fragmentation: **about 4.5 KB per batch for `maxmemory` planning**.

**Memory needed.**

```
maxmemory ≥ batches_per_second × window_seconds × 4.5 KB × 1.2 (headroom)
window_seconds = max(retention_hours × 3600, longest outage to survive)
```

The window is the larger of the two, not their sum: retention counts from the entry's age, and an outage only stops trimming, so the stream holds the newest `max(...)` seconds of traffic. Batches per second is lower than events per second; divide by your average events per batch (measure it).

| Batches per second | 1 hour | 24 hours (default retention) |
| --- | --- | --- |
| 1 | ~20 MB | ~470 MB |
| 10 | ~190 MB | ~4.7 GB |
| 100 | ~1.9 GB | ~47 GB |

These come from the formula and are estimates. The compose default `REDIS_MAXMEMORY=512mb` holds the default 24-hour retention only up to about 1 batch per second. Above that, lower `retention_hours` (ADR-HB8W) and size for the outage you want to survive instead. Redis is a buffer between the collector and ClickHouse, not the store of record; rebuilds beyond the retention period use the RAW cluster (ADR-GTN9).

Keep `maxmemory` well below the host RAM: the operating system needs room, and a fork for an AOF rewrite can use extra memory through copy-on-write under heavy writes (leave free memory up to the data set size as a cautious rule of thumb, not measured here). `maxmemory` does not count replication or AOF buffers.

**Retention and trimming (ADR-9FWC, ADR-HB8W).** The consumers' retention job runs `XTRIM <stream> MINID <id>` once a minute per shard. The id is the smallest of: the cutoff `now - retention_hours`, the oldest pending entry of any group, and the entry after the last one each group has been given. Consequences:

- An entry is removed only when every group has read and acknowledged it and it is older than the retention period.
- **One pending entry holds back everything after it** in that stream, because `MINID` removes by id, not by state. A message that is never acknowledged stops trimming of its shard until it is acknowledged, claimed or dead-lettered.
- **A group that has not read an entry keeps it.** A sink that is down or slow leaves its group's position in place, and the stream grows at the speed of the traffic.
- **A group of a sink you retired holds the stream forever.** If you stop using a sink (`raw`, `api`, `dash`, `stream`), delete its group on every shard: `XGROUP DESTROY kurzhaar:events:<shard> kz-<sink>`. A sink that never started has no group and holds nothing; its group is created when its consumer first starts, at the oldest retained entry.
- Instances of one sink share the group `kz-<sink>` and divide the shards between them (see Several instances). A message that cannot be processed (invalid, unknown major version, or rejected by ClickHouse as bad data after five deliveries) goes to the dead-letter stream and is acknowledged, so it does not hold the stream.
- The dead-letter stream `kurzhaar:dead:<sink>` is capped at **10,000 entries**, so its memory is bounded: about 10,000 × the envelope size, roughly 30 MB per sink at 3 KB (estimate). Retention does not trim it, so look at it and clear it deliberately.

**Slow or absent sinks, in numbers.** The consumer stops reading at 5,000 unacknowledged messages by default, so a slow ClickHouse makes the backlog grow in Redis. Time until Redis is full is about `free_memory / (batches_per_second × 4.5 KB)` (estimate): with 4 GB free that is about 26 hours at 10 batches per second and under 3 hours at 100. When Redis is full the collector answers `503` with `Retry-After`. The browser tracker then retries (one batch in flight, at most 10 waiting per page, dropped after 1 hour; ADR-RH0Y) and drops what it cannot deliver, and a visitor who leaves the page loses the batches still waiting. The mobile SDKs are not written yet. An outage longer than your Redis headroom therefore loses events.

**Shard count.** Start with `KURZHAAR_COLLECTOR_QUEUE_SHARDS=1`. A stream is one Redis key served by one thread, so shards on a single Redis do not add throughput by themselves (Redis Cluster is not supported). They help in other ways: a smaller stream and pending list to trim and scan, a smaller blast radius for a stuck entry (it holds back only its shard), and more streams to read in parallel. Raise the count when one stream gets very large (tens of millions of entries) or a stuck entry would hold back too much; 4 to 16 is a sensible range (guideline, not a benchmark; the limit is 64). Pick a value you can keep: changing it needs all streams drained first, because it moves sessions between streams.

**Persistence.**

- Keep AOF on (`appendonly yes`), as the compose file does. With `appendfsync everysec` a crash loses about the last second of acknowledged batches; `always` closes that window at a large cost in write speed. Write down which one you chose.
- AOF and RDB are not backups of analytics data. The queue holds about the retention window, and ClickHouse is the store.
- Keep disk space for rewrites: plan for at least twice the data set while an AOF rewrite runs. Rewrites start automatically (`auto-aof-rewrite-percentage`).
- RDB snapshots fork the process just like an AOF rewrite; on a tight memory budget do not run both often.
- Restart replays the AOF, which takes time in proportion to its size. A queue of tens of GB restarts slowly, which is one reason to consider Kafka (below).

**`maxmemory-policy noeviction`, and why.** Any eviction policy (`allkeys-*`, `volatile-*`) lets Redis delete keys under memory pressure, which here means entries or streams that no sink has read yet: silent data loss. `noeviction` makes Redis refuse `XADD` when full. The collector turns that into `503` and the tracker retries, so back pressure goes to the clients and data is not dropped inside the queue. Do not run other applications or caches in this Redis, and do not change the policy.

**What to watch.**

| Signal | Source | Suggested alert |
| --- | --- | --- |
| Redis memory | `INFO memory`: `used_memory` against `maxmemory` | above 70% (ADR-HB8W) |
| Stream length | `XLEN kurzhaar:events:<shard>` | growing for hours at flat traffic |
| Group lag and pending | `XINFO GROUPS kurzhaar:events:<shard>` (`lag`, `pending`, `last-delivered-id`) | lag growing for more than 10 minutes |
| Oldest pending entry | `XPENDING <stream> kz-<sink>` (summary form) | older than a few minutes |
| Stale groups | `XINFO GROUPS` shows a group of a retired sink | any |
| Dead letters | `XLEN kurzhaar:dead:<sink>` | any growth |
| Collector `503` | collector metrics and access log | any sustained rate |
| Consumer readiness | `/readyz` of each consumer (REQ-INGEST-45RE) | red |
| AOF health | `INFO persistence`: `aof_last_write_status`, rewrite state | not `ok` |
| Evictions | `INFO stats`: `evicted_keys` | above 0 (should never happen with `noeviction`) |

The consumer's own lag and oldest-pending metrics are specified in REQ-INGEST-45RE and are not available until the consumer ships; use the `XINFO` and `XPENDING` commands until then.

### When to move to Kafka

**Kafka support is new.** The collector, the consumers and compose all work with Kafka (below), but it has been tested only against a single plaintext broker. ADR-AYWJ describes the design. Moving between queues will need the old queue drained first, as for a shard-count change.

Consider Kafka when one or more of these holds (thresholds are judgement, not measured limits):

| Condition | Why Redis gets in the way |
| --- | --- |
| The memory the formula asks for is above about 25% of the RAM of your largest host, or above roughly 16 to 32 GB | Everything lives in RAM on one instance and Redis Cluster is not supported; Kafka keeps the backlog on disk |
| You need to survive consumer or ClickHouse outages of many hours at more than about 50 batches per second | The buffer would be tens of GB of RAM; disk is cheaper |
| Sustained writes above roughly 5,000 batches per second to one Redis, or `XADD` latency often near the collector's 2 s timeout | A single Redis main thread is the ceiling; Kafka scales with partitions and brokers |
| Several sinks must replay days of history | Retention in days costs RAM on Redis and disk on Kafka |
| Restart (AOF replay) takes longer than your recovery target | Replay time grows with the data set |
| You need the queue itself replicated and partitioned | Redis here is a single instance (Sentinel at most) |

Stay on Redis when the formula gives a few GB or less at your retention and outage target. That covers most installs, and Redis is simpler to run (ADR-GTN9). If you are near a threshold, shorten `retention_hours` first and watch the signals above.

## Queue: Kafka

Set `KURZHAAR_COLLECTOR_QUEUE=kafka` and `KURZHAAR_COLLECTOR_QUEUE_URL`, read from the environment only: `kafka://[user:password@]host:port[,host:port]`, or `kafkas://` for TLS with the server certificate verified. A user selects SASL; `KURZHAAR_COLLECTOR_QUEUE_SASL_MECHANISM` is `SCRAM-SHA-512` (default), `SCRAM-SHA-256` or `PLAIN`. Percent-encode `@`, `:`, `/` and `%` in the user name and password. `KURZHAAR_COLLECTOR_QUEUE_TOPIC` defaults to `kurzhaar.events`; `queue_shards` is ignored.

**In compose** (`COMPOSE_PROFILES=full,queue-kafka`) the one-shot `kafka-topics` container creates `kurzhaar.events` (`KAFKA_TOPIC_PARTITIONS`, default 3; `KAFKA_TOPIC_RETENTION_HOURS`, default 168) and the three dead-letter topics (kept forever), then `consumer-kafka-raw`, `consumer-kafka-api` and `consumer-kafka-dashboard` start. An existing topic is never changed: alter it with `kafka-configs.sh` or `kafka-topics.sh`. The broker has automatic topic creation off, is a single node with one replica and no authentication, and is meant for development and small installs. A collector on the host reaches it at `kafka://localhost:9094`.

**Create the topic yourself** on your own cluster; Kurzhaar never creates or alters topics, and the collector is not ready while the topic is missing. For a production cluster:

```bash
kafka-topics.sh --bootstrap-server BROKER:9092 --create --topic kurzhaar.events --partitions 6 --replication-factor 3 --config min.insync.replicas=2 --config retention.ms=604800000
```

The collector writes with `acks=all` and an idempotent producer and answers 202 only after the cluster has acknowledged the record, within two seconds. How durable that is depends on the replication factor and `min.insync.replicas`. Kafka removes records by `retention.ms` whether or not they were read, so set it well above the longest consumer outage you accept. Adding partitions moves sessions between partitions, so drain the topic first.

ACLs (ADR-AYWJ):

| Component | Resource | Operations |
| --- | --- | --- |
| Collector | topic `kurzhaar.events` | `Write`, `Describe` |
| Consumer | topic `kurzhaar.events` | `Read`, `Describe` |
| Consumer | group `kz-<sink>` | `Read` |
| Consumer | topic `kurzhaar.dead.<sink>` | `Write`, `Describe` |

**Consumers.** Set `KURZHAAR_CONSUMER_QUEUE=kafka` and `KURZHAAR_CONSUMER_QUEUE_URL` (same form as the collector's), with `KURZHAAR_CONSUMER_QUEUE_TOPIC` and `KURZHAAR_CONSUMER_QUEUE_SASL_MECHANISM` as above. Create one dead-letter topic per sink before starting: `kurzhaar.dead.raw`, `kurzhaar.dead.api`, `kurzhaar.dead.dash`; each record keeps the original bytes and carries `reason` and `source` headers. Each sink is a consumer group (`kz-raw`, `kz-api`, `kz-dash`); more instances of a sink share the partitions, so instances beyond the partition count are idle. Offsets are committed only after the insert, up to the first unfinished record. A failed record is tried again after a few seconds. `KURZHAAR_CONSUMER_RETENTION_HOURS` and `queue_shards` have no effect: set `retention.ms` on the topic.

Watch the consumer's `lag`, `pending` and `oldest_pending_age_ms` metrics; a lag older than the topic retention means lost events.

The idempotent producer needs no extra ACL on Kafka 3.0 and later brokers when the collector has `Write` on the topic. TLS and SASL against a real broker are not covered by the tests.

## Queue: RabbitMQ

**RabbitMQ support is new.** The collector, the consumers and compose all work with RabbitMQ, but it has been tested only against a single broker without TLS. ADR-P57F describes the design.

**In compose** (`COMPOSE_PROFILES=full,queue-rabbitmq`) the one-shot `rabbitmq-topology` container imports `compose/rabbitmq/definitions.json` through the management API, then `consumer-rabbitmq-raw`, `consumer-rabbitmq-api` and `consumer-rabbitmq-dashboard` start. The import runs on every `up`; it cannot change the arguments of an existing queue. Compose uses the one administrator account (`RABBITMQ_USER`) for everything, which is meant for development and small installs; give each component its own account, as below, on a shared broker. A collector on the host reaches the broker at `amqp://USER:PASSWORD@localhost:5672/%2f`.

Set `KURZHAAR_COLLECTOR_QUEUE=rabbitmq` and `KURZHAAR_COLLECTOR_QUEUE_URL`, read from the environment only: `amqp://user:password@host:5672/%2f`, or `amqps://` for TLS with the server certificate verified (`%2f` is the default virtual host; percent-encode special characters in the password). `KURZHAAR_COLLECTOR_QUEUE_EXCHANGE` defaults to `kurzhaar.events`; `KURZHAAR_COLLECTOR_QUEUE_REQUIRED_QUEUES` defaults to `kz.raw,kz.api,kz.dash`.

**Declare the topology yourself**; Kurzhaar never declares exchanges, queues or policies. [`compose/rabbitmq/definitions.json`](compose/rabbitmq/definitions.json) holds the fanout exchange, a quorum queue with a single active consumer per sink, the bindings, the dead-letter queues and a policy that removes the delivery limit (without it RabbitMQ 4 can drop a message that is redelivered many times). It is for the default virtual host; import it with `rabbitmqctl import_definitions definitions.json` or in the management UI.

The collector answers 202 only after the broker has confirmed the publish, within two seconds. It is not ready, and answers 503, while a required queue is missing. **It cannot see a missing binding**: a queue that exists but is not bound to the exchange silently receives nothing while the others do.

Permissions for the collector's account:

```bash
rabbitmqctl set_permissions -p / kurzhaar_collector '^$' '^(kurzhaar\.events|kz\.(raw|api|dash))$' '^$'
```

It may configure nothing and read nothing. Write on the exchange lets it publish; write on the three queue names is only there so that it may check that they exist.

**Consumers.** Set `KURZHAAR_CONSUMER_QUEUE=rabbitmq` and `KURZHAAR_CONSUMER_QUEUE_URL`. A sink reads `kz.<sink>` and sets messages it cannot use aside into `kz.dead.<sink>` (headers `reason` and `source`). A sink has one active consumer; a second instance is an idle standby that rebuilds the open visits when it takes over. A message is acknowledged only after its insert; `max_unacked` is the prefetch. `KURZHAAR_CONSUMER_RETENTION_HOURS` has no effect, and there is no replay. Permissions for a consumer's account, shown for the `api` sink:

```bash
rabbitmqctl set_permissions -p / kurzhaar_api '^$' '^amq\.default$' '^kz\.api$'
```

Reading its queue includes the passive declare for the `lag` metric; write on the default exchange is for the dead-letter queue. That permission lets the account publish into any queue of the virtual host, so give Kurzhaar a virtual host of its own on a shared broker.

TLS against a real broker and a RabbitMQ cluster are not covered by the tests.

## Schema and consumers

The first `up` builds the Kurzhaar images from this repository (`docker/rust.Dockerfile` for the collector and the consumer, `docker/admin.Dockerfile` for the admin backend, `docker/schema.Dockerfile` for the schema tool); the Rust build takes a few minutes the first time and is cached after that. Set `KURZHAAR_VERSION` to a release to use the published images instead (see Releases and images).

- **`schema-minimal`** (profile `minimal`) and **`schema-full`** (profile `full`) apply the migrations of `schema/` to the three databases and exit. They are idempotent, so they run on every `up`. A migration whose SQL changed after it was applied stops the container with an error (ADR S22Y).
- **Several instances of one sink** are safe on every queue: Redis shards and Kafka partitions have one reader each, and a RabbitMQ sink has one active consumer (ADR-EEQX).
- **Consumers** run once per sink: `consumer-raw`, `consumer-api`, `consumer-dashboard` (with `full,queue-redis`: `consumer-full-*`; with `full,queue-kafka`: `consumer-kafka-*`; with `full,queue-rabbitmq`: `consumer-rabbitmq-*`). Each reads the whole queue through its own consumer group (`kz-raw`, `kz-api`, `kz-dash`) and inserts into its own ClickHouse (ADR HB8W). They start after the schema is applied and the queue is ready.
- The consumer's own listener (`/healthz`, `/readyz`, `/metrics`, port 9091) is **not published to the host**; read it from inside the network, for example `docker compose exec consumer-raw /usr/local/bin/service --healthcheck` for liveness, or scrape `consumer-raw:9091/metrics` from a monitoring container. `QUEUE_RETENTION_HOURS` (default 24) sets how long acknowledged messages stay in Redis.
- Passwords are placed inside URLs (`redis://:PASSWORD@redis:6379`, `http://USER:PASSWORD@clickhouse:8123`), so use URL-safe passwords (letters, digits, `-`, `_`).

To try the chain without the collector, add a message to the stream by hand (any envelope of version 1; the same token twice is stored once):

```bash
docker compose exec redis sh -c 'redis-cli -a "$REDIS_PASSWORD" --no-auth-warning XADD kurzhaar:events:0 "*" payload "{\"v\":1,\"token\":\"t1\",\"site\":\"acme\",\"received_at\":1,\"session\":\"abc\",\"events\":[{\"ts\":1,\"type\":0,\"url\":\"/\",\"props\":{}}]}" key abc'
```

(`ts` older than 30 days is removed from the API and dashboard raw tables by their TTL at once; the rollups keep the numbers.)

## Collector and Postgres

With `KURZHAAR_COLLECTOR_POSTGRES_URL` set, the collector reads its sites and daily salts from Postgres instead of the fixed `sites` list and in-memory salts. Several collectors then share sessions. The admin backend owns the tables; the collector reads two views and writes nothing:

- `collector_site_keys (key text, site_id text)`: one row per key of every enabled site.
- `collector_salts (day date, salt bytea)`: the salts of the current and the next UTC day, 32 bytes each.

Create a role that can only read them, and nothing else (the collector refuses to start with a role that can write, create objects or is a superuser):

```sql
CREATE ROLE kurzhaar_collector LOGIN PASSWORD '...';
GRANT CONNECT ON DATABASE kurzhaar TO kurzhaar_collector;
GRANT USAGE ON SCHEMA public TO kurzhaar_collector;
GRANT SELECT ON collector_site_keys, collector_salts TO kurzhaar_collector;
```

The connection string is read from the environment only. Settings: `KURZHAAR_COLLECTOR_POSTGRES_TLS` (`true` verifies the server against the system's certificate roots), `KURZHAAR_COLLECTOR_REGISTRY_REFRESH_SECONDS` (default 60, at most 60) and `KURZHAAR_COLLECTOR_REGISTRY_GRACE_SECONDS` (default 3600). The admin backend sends `NOTIFY kurzhaar_sites` after a site or key changes, so a change takes effect within seconds; without it, within the refresh interval.

If Postgres is unreachable, the collector keeps accepting batches from the last registry it loaded. `/readyz` turns red once that registry is older than the grace period, and the collector still answers from it. A collector that has never reached Postgres answers `503` with `Retry-After`, so trackers retry instead of losing events. If today's salt is missing, the collector uses a random one in memory and counts `kurzhaar_collector_salt_fallback_total`; sessions then differ between replicas for that day.

Salts are session secrets for one day. Keep the salt table out of database dumps (for example `pg_dump --exclude-table-data=session_salts`) and do not copy the data directory of a running server to long-term storage; the software cannot remove salts from backups you keep.

## Identify ids

A site can call `identify` with an id of its own, which may be an e-mail address. The collector never stores or queues the id: it stores `uid_hash`, a keyed hash of it, so the same user has the same hash on every replica and day (ADR-S32J).

Set one master key for every collector replica:

```bash
openssl rand -hex 32   # 64 hex characters; put it in KURZHAAR_COLLECTOR_IDENTITY_KEY
```

- The key is read from the environment only; the collector refuses to start with a value that is not 64 hex characters, and never prints it.
- Each site gets its own key derived from it, so one id hashes differently on two sites.
- **Keep the key out of database dumps, and keep a copy.** With the key and the database, someone can test whether a guessed id appears. Without the key, events cannot be found by identity any more, so a deletion by identity (ADR-83V0) needs it.
- Change the key only if it leaked, and keep every earlier key for as long as events hashed with it are stored.
- Without a key the id is dropped and `kurzhaar_collector_identity_dropped_total` counts the batches; the collector logs this once at start.
- Events before the identify call in a visit, and everything collected while no key was set, carry no hash.
- Traits sent with identify are custom properties and are stored as sent.

An earlier build kept the id as sent in queue messages, dead letters and `uid_hash`. This version ignores the old field, but does not remove what is already stored: delete those queue entries, dead letters and values yourself.

## Deleting one person's events

`kurzhaar-erase` removes a person's events from the raw, API and dashboard databases (ADR-HKV7). It is published as `ghcr.io/alexrgb/kurzhaar-erase`; to build it yourself, use `--build-arg PACKAGE=kurzhaar-erasure --build-arg BIN=kurzhaar-erase`. In a container, pass the id on standard input with `docker run -i` and mount a volume for the audit file. It is a command for an operator, not a service, and it is separate from the admin backend on purpose: the account it uses can delete events.

```bash
export KURZHAAR_ERASE_AUDIT_FILE=/secure/place/erasures.jsonl
export KURZHAAR_ERASE_IDENTITY_KEYS=CURRENT_KEY,EARLIER_KEY      # 64 hex characters each
export CLICKHOUSE_URL=http://clickhouse:8123 CLICKHOUSE_USER=eraser CLICKHOUSE_PASSWORD=...
printf '%s\n' 'anna@example.com' | kurzhaar-erase --site acme --actor "your name" --dry-run
printf '%s\n' 'anna@example.com' | kurzhaar-erase --site acme --actor "your name"
```

- **The id** is read from standard input as the site sent it, upper and lower case and spaces included; only the final line break is dropped. No option takes the id, so it stays out of process lists. `--hash` takes the 32 character `uid_hash` instead, for when the id is not known.
- **The keys** are the master keys of the collector (ADR-S32J), the current one first. List every earlier key whose events are still stored: the person is looked for under each.
- **What goes:** in the given site, every event with the person's hash and every event of a session that had one, so the events before the identify call go too. A visitor who shares that session hash (same address and browser, same day) loses that day's events as well. Rollups are not rewritten.
- **How:** one `ALTER TABLE events DELETE` per database, which rewrites the affected parts and removes the rows from disk. On a large raw database this can take long; set `KURZHAAR_ERASE_TIMEOUT_SECONDS` (default 3600). If the wait ends first, the mutation keeps running and the request can be repeated.
- **Databases** are separate: `KURZHAAR_ERASE_RAW_URL`, `_API_URL` and `_DASHBOARD_URL`, each with `_USER`, `_PASSWORD` and `_DATABASE`. Unset values fall back to `CLICKHOUSE_URL`, `CLICKHOUSE_USER`, `CLICKHOUSE_PASSWORD` and the database names `kurzhaar_raw`, `kurzhaar_api`, `kurzhaar_dashboard`. A database that fails does not stop the others; the command then exits with 1, and running it again is safe and finishes the job.
- **The record:** one line of JSON per request is appended to `KURZHAAR_ERASE_AUDIT_FILE` (required): request id, time, actor, site, the first eight characters of the hash, and per database the status and counts. The id and the full hash are never written. Keep the file somewhere only appended to and backed up.
- **The account** needs `SELECT` and `ALTER DELETE` on `events` in its database and `SELECT` on `system.mutations`, and nothing else:

```sql
CREATE USER eraser IDENTIFIED BY '...';
GRANT SELECT, ALTER DELETE ON kurzhaar_raw.events TO eraser;
GRANT SELECT, ALTER DELETE ON kurzhaar_api.events TO eraser;
GRANT SELECT, ALTER DELETE ON kurzhaar_dashboard.events TO eraser;
GRANT SELECT ON system.mutations TO eraser;
```

- **Queues are not read.** Messages still in the queue or in dead letters can bring the events back when they are inserted. Run the request again once the queues have drained.
- **Not covered:** custom event properties and traits that hold the person's data under other names, and backups of ClickHouse.

## Releases and images

Each platform release (`platform@X.Y.Z`, ADR-WJV8 and ADR-131K) publishes these images to GHCR, for `linux/amd64` and `linux/arm64`:

| Image | What it is |
| --- | --- |
| `ghcr.io/alexrgb/kurzhaar-collector` | the collector |
| `ghcr.io/alexrgb/kurzhaar-consumer` | the consumer, one binary for every sink |
| `ghcr.io/alexrgb/kurzhaar-erase` | the deletion command (see Deleting one person's events) |
| `ghcr.io/alexrgb/kurzhaar-schema` | the schema migration tool |
| `ghcr.io/alexrgb/kurzhaar-admin` | the admin backend: `migrate`, `serve` (default) and `create-owner`; published from `0.1.0-rc.2` on |
| `ghcr.io/alexrgb/kurzhaar-public-api` | the public API; published from the first release after `0.1.0` |
| `ghcr.io/alexrgb/kurzhaar-dashboard-api` | the dashboard backend: read-only statistics for the signed-in users of the dashboard |
| `ghcr.io/alexrgb/kurzhaar-web` | the web edge (Caddy): hosts, TLS and routing for people, trackers and API clients |

- **Tags:** every release has its full version (`0.1.0`); a stable release also moves `0.1` and `latest`, a release candidate (`0.2.0-rc.1`) moves nothing else. Pin the full version or the digest; the release notes list each digest.
- **Notes:** the GitHub Release of each tag holds the changelog section, with "Operator action", the compatibility table and the upgrade order (schema, consumer, admin backend, then the collector), followed by the images and their digests.
- **Where it came from:** `gh attestation verify oci://ghcr.io/alexrgb/kurzhaar-collector:0.1.0 --repo alexrgb/kurzhaar` checks that an image was built by this repository's release workflow. Each image also carries an SBOM and BuildKit provenance.
- **In compose:** `KURZHAAR_VERSION` (default `dev`) names the collector, consumer, schema, admin, public API, dashboard backend and web images. With `dev`, which is never published, compose builds them from source; with a release version, run `docker compose pull` once, then `up`. `0.1.0` and older have no public API image: with those versions, name the services you want instead of starting everything, or use `dev`.
- Every Rust binary answers `--version`.
- **The first release candidate is `platform@0.1.0-rc.1`.** After the first push of each image, a maintainer makes its GHCR package public and links it to the repository, once; for `kurzhaar-admin` and `kurzhaar-public-api` that is after the first release that contains them.

How to cut a release is described in `CHANGELOG.md`. Every pull request builds every image for amd64 and runs it once (the CI job "Images"); the image list is `deploy/images.json`.

## Ports

All ports bind to `127.0.0.1` by default. Set `BIND_ADDRESS=0.0.0.0` only behind a firewall.

| Service | Port(s) | Variables |
| --- | --- | --- |
| Admin backend | 8090 | `ADMIN_PORT` |
| Collector | 8080 | `COLLECTOR_PORT` |
| Public API | 8081 | `PUBLIC_API_PORT` |
| Dashboard backend | 8091 | `DASHBOARD_API_PORT` |
| Web edge | 80 and 443 | `KURZHAAR_HTTP_PORT`, `KURZHAAR_HTTPS_PORT` |
| Postgres | 5432 | `POSTGRES_PORT` |
| ClickHouse (minimal) | 8123 HTTP, 9000 native | `CH_HTTP_PORT`, `CH_NATIVE_PORT` |
| ClickHouse RAW (full) | 8123, 9000 | `CH_RAW_HTTP_PORT`, `CH_RAW_NATIVE_PORT` |
| ClickHouse API (full) | 8124, 9001 | `CH_API_HTTP_PORT`, `CH_API_NATIVE_PORT` |
| ClickHouse dashboard (full) | 8125, 9002 | `CH_DASHBOARD_HTTP_PORT`, `CH_DASHBOARD_NATIVE_PORT` |
| Redis | 6379 | `REDIS_PORT` |
| Kafka (host listener) | 9094 | `KAFKA_PORT` |
| RabbitMQ | 5672 AMQP, 15672 management | `RABBITMQ_PORT`, `RABBITMQ_MANAGEMENT_PORT` |

Containers on the compose network reach each other by service name (`postgres`, `clickhouse`, `clickhouse-raw`, `clickhouse-api`, `clickhouse-dashboard`, `redis`, `kafka:9092`, `rabbitmq`).

## Volumes

Named volumes, kept across restarts: `postgres-data`, `clickhouse-data` (minimal), `clickhouse-raw-data`, `clickhouse-api-data`, `clickhouse-dashboard-data` (full), `redis-data`, `kafka-data`, `rabbitmq-data`. Compose prefixes them with the project name `kurzhaar`. The minimal and full profiles use different ClickHouse volumes, so switching profiles does not reuse data.

## Environment variables

Copy `compose/.env.example` to `compose/.env` (git-ignored). Every variable has a development default in the compose file, so the stack starts without a `.env`, but those defaults are public: **set your own passwords** before exposing any port. The example file documents each variable: image versions, credentials for Postgres, ClickHouse, Redis and RabbitMQ, ports, `REDIS_MAXMEMORY`, `KAFKA_HEAP_OPTS`, `KAFKA_TOPIC_PARTITIONS` and `KAFKA_TOPIC_RETENTION_HOURS`.

The minimal profile creates the three empty databases and each `full` server creates its own (`kurzhaar_raw`, `kurzhaar_api`, `kurzhaar_dashboard`); the schema is applied by the migration container (see Schema and consumers). Schema lives in a dedicated package (ADR M898). Also read by compose: `QUEUE_RETENTION_HOURS` (the consumers) and `KURZHAAR_VERSION` (the Kurzhaar images).

## Health checks

Every long-running service defines one (the consumer through `service --healthcheck`), and the one-shot migration containers must exit successfully, so `docker compose up --wait` returns only when all are healthy, and `docker compose ps` shows the state. Manual checks:

```bash
curl http://127.0.0.1:8123/ping                       # ClickHouse -> Ok.
docker compose exec postgres pg_isready               # Postgres
docker compose exec redis sh -c 'redis-cli -a "$REDIS_PASSWORD" ping'
```
