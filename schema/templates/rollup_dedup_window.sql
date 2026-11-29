-- With deduplicate_blocks_in_dependent_materialized_views a redelivered insert is dropped by the
-- rollup table too, but only while the rollup table still remembers its block. Each rollup
-- remembers as many blocks as its own window says, so it needs the same size as `events` has
-- (events_dimensions, REQ-INGEST-C5GW S4).
ALTER TABLE {{database}}.traffic_hourly MODIFY SETTING non_replicated_deduplication_window = 100000;
ALTER TABLE {{database}}.pages_daily MODIFY SETTING non_replicated_deduplication_window = 100000;
ALTER TABLE {{database}}.referrers_daily MODIFY SETTING non_replicated_deduplication_window = 100000;
ALTER TABLE {{database}}.countries_daily MODIFY SETTING non_replicated_deduplication_window = 100000;
