# Messages and input shapes

Every shape that crosses a process boundary today. Database entities are in [`data-model.md`](data-model.md). The admin, public and dashboard APIs do not exist yet; their OpenAPI documents will live in `contracts/openapi/` (ADR-KHRB).

```mermaid
flowchart LR
    T[Tracker] -- "wire batch (text)" --> C[Collector]
    C -- "envelope (JSON)" --> Q[(Queue)]
    Q --> K[Consumer]
    K -- "rows" --> H[(ClickHouse)]
    K -- "unusable message" --> D[(Dead letters)]
```

## 1. Collect request (input)

`POST /v1/collect` on the collector's public listener. `OPTIONS` answers the CORS preflight with 204; every answer carries `Access-Control-Allow-Origin: *`.

| Part | Name | Use |
| --- | --- | --- |
| query | `a` | Batch age in milliseconds, 0 to 3600000; anything else counts as 0 |
| body | text, wire format v1 | At most 32 KiB and 50 events (configurable) |
| header | `X-Forwarded-For` | Client address, only from trusted proxies; used and dropped |
| header | `User-Agent` | Device detection and session hash; never stored |
| header | `Sec-CH-UA`, `Sec-CH-UA-Mobile`, `Sec-CH-UA-Platform` | Fill device signals the body does not carry; never stored |

| Answer | When |
| --- | --- |
| 202 | The batch is in the queue; also for an unknown or disabled site key |
| 400 | Not a valid batch, no event, or too many events |
| 413 | Body too large |
| 429 + `Retry-After` | Rate limit |
| 503 + `Retry-After` | The queue did not accept it, or no site registry is loaded yet |

Other public routes: `GET /healthz`, `GET /readyz`. `GET /metrics` is on a separate listener, for the collector and for each consumer.

## 2. Wire format (tracker to collector)

The keys, their types and meaning are generated into [`protocol.md`](protocol.md) from `contracts/protocol/fields.json`. Decoded, a batch has this shape (`crates/protocol`, `packages/protocol`):

```ts
interface Batch {
  key?: string;                   // k
  screen?: string;                // s
  lang?: string;                  // l
  identity?: string;              // i
  trackerVersion?: string;        // tv
  tzOffset?: number;              // tz
  clientBrands?: string[];        // cb, signal, discarded
  clientMobile?: number;          // cm, signal, discarded
  clientPlatform?: string;        // cp, signal, discarded
  clientPlatformVersion?: string; // cv, signal, discarded
  touchPoints?: number;           // tp, signal, discarded
  coarsePointer?: number;         // pc, signal, discarded
  events: Event[];
}

interface Event {
  ts: number;                     // ts, or previous ts + d
  type: number;                   // y, default 0
  name?: string;                  // n
  url?: string;                   // u
  title?: string;                 // t
  referrer?: string;              // r
  props: Record<string, string>;  // p.<name>
  tags?: string[];                // g
  engagedMs?: number;             // et
  scrollPct?: number;             // sc
  lcp?: number;
  inp?: number;
  cls?: number;
  fcp?: number;
  ttfb?: number;
}
```

## 3. Queue envelope (collector to consumer)

JSON, one per accepted batch (ADR-K8N9, ADR-D3BB), the same bytes on every queue. A change a consumer cannot ignore raises `v`; consumers ignore fields they do not know. A test (`services/collector/tests/docs.rs`) fails when these fields and the collector's differ.

```ts
interface Envelope {
  v: 1;
  token: string;                  // BLAKE3 of site key and body, 32 hex; deduplication token
  site: string;                   // site id
  received_at: number;            // ms since the epoch
  tracker_version: string | null;
  tz_offset: number | null;
  screen: string | null;
  lang: string | null;
  uid_hash: string | null;        // keyed hash of the identify id, 32 hex characters; null without an identity key (ADR-S32J)
  session: string;                // session hash, also the partition key
  country: string | null;
  browser: string;
  browser_major: number | null;
  os: string;
  os_major: number | null;
  device: "desktop" | "mobile" | "tablet" | "other";
  bot: boolean;
  events: Event[];                // section 2, with ts replaced by the server-derived time
}
```

It never carries an address, a `User-Agent`, Client Hints or the raw device signals.

## 4. Transport per queue

| | Redis Streams (ADR-9FWC) | Kafka (ADR-AYWJ) | RabbitMQ (ADR-P57F) |
| --- | --- | --- | --- |
| Destination | stream `kurzhaar:events:<shard>` | topic `kurzhaar.events` | fanout exchange `kurzhaar.events`, queue `kz.<sink>` |
| Body | field `payload` | record value | message body, persistent |
| Partition key | field `key` | record key | header `kz-key` |
| Publish time | entry id | record timestamp | header `kz-ts-ms` |
| Reader | group `kz-<sink>` | group `kz-<sink>` | single active consumer of `kz.<sink>` |

### Dead letters

A message the consumer cannot use keeps its original bytes.

| | Destination | Carried with it |
| --- | --- | --- |
| Redis | stream `kurzhaar:dead:<sink>`, capped at 10000 | fields `payload`, `key`, `reason`, `stream`, `id` |
| Kafka | topic `kurzhaar.dead.<sink>` | record key; headers `reason`, `source` (`topic/partition:offset`) |
| RabbitMQ | queue `kz.dead.<sink>` | headers `kz-key`, `reason`, `source` (queue name) |

`<sink>` is `raw`, `api` or `dash`.

## 5. Inside the services

| Shape | Between | Defined in |
| --- | --- | --- |
| `Signals` (`user_agent`, `brands`, `mobile`, `platform`, `platform_major`, `touch_points`, `coarse_pointer`) | collector and detector; never stored | `crates/core/src/detect.rs` |
| `Detection` (`browser`, `browser_major`, `os`, `os_major`, `device`, `bot`) | detector to envelope | `crates/core/src/detect.rs` |
| `Delivery` (`stream`, `id`, `partition_key`, `payload`, `attempt`) | queue to consumer | `crates/queue/src/lib.rs` |
| `Stats` (`pending`, `lag`, `oldest_pending_age_ms`) | queue to consumer metrics | `crates/queue/src/lib.rs` |
| `EventRow` | consumer to ClickHouse; the columns of `events` | `crates/clickhouse/src/lib.rs` |
| `VisitRow` (`site_id`, `session_hash`, `last_ts`, `visit_id`) | ClickHouse to consumer at start | `crates/clickhouse/src/lib.rs` |

Configuration is not listed here; see `deploy/README.md`.
