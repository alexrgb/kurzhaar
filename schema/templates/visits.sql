-- One row per visit (ADR-RWB4), merged from the events of the visit by site and visit id.
-- Only api and dashboard have it. Events with visit_id 0 (not assigned) are ignored.
-- first_ts, last_ts: earliest and latest action (types 0, 1, 2). Engagement reports do not move them: a batch with no action
-- gives first_ts the far future value 2105-12-31, so that it never wins the minimum and a visit without actions is never counted.
-- entry_path, exit_path: path of the earliest and the latest pageview. engaged_ms: value of the latest engagement event.
-- views, custom_events: counts of types 0 and 1. A bounce is views = 1 and custom_events = 0.
CREATE TABLE IF NOT EXISTS {{database}}.visits
(
    site_id       LowCardinality(String),
    visit_id      UInt64,
    first_ts      SimpleAggregateFunction(min, DateTime64(3, 'UTC')),
    last_ts       SimpleAggregateFunction(max, DateTime64(3, 'UTC')),
    views         SimpleAggregateFunction(sum, UInt64),
    custom_events SimpleAggregateFunction(sum, UInt64),
    entry_path    AggregateFunction(argMin, String, DateTime64(3, 'UTC')),
    exit_path     AggregateFunction(argMax, String, DateTime64(3, 'UTC')),
    engaged_ms    AggregateFunction(argMax, UInt32, DateTime64(3, 'UTC'))
)
ENGINE = AggregatingMergeTree
ORDER BY (site_id, visit_id)
SETTINGS non_replicated_deduplication_window = 100000;

CREATE MATERIALIZED VIEW IF NOT EXISTS {{database}}.visits_mv
TO {{database}}.visits AS
SELECT
    site_id,
    visit_id,
    min(if(type IN (0, 1, 2), ts, toDateTime64('2105-12-31 00:00:00', 3, 'UTC'))) AS first_ts,
    maxIf(ts, type IN (0, 1, 2)) AS last_ts,
    countIf(type = 0) AS views,
    countIf(type = 1) AS custom_events,
    argMinStateIf(path, ts, type = 0) AS entry_path,
    argMaxStateIf(path, ts, type = 0) AS exit_path,
    argMaxStateIf(assumeNotNull(engaged_ms), ts, type = 3 AND engaged_ms IS NOT NULL) AS engaged_ms
FROM {{database}}.events
WHERE visit_id != 0 AND type IN (0, 1, 2, 3)
GROUP BY site_id, visit_id;
