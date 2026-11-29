-- Columns the consumer fills beyond the first release (ADR-HB8W, ADR-B0B4, ADR-6RMH, ADR-RWB4).
-- A separate migration, so databases that already applied `events` get the columns too.
-- Every column has a default or is Nullable, so rows written before this migration stay valid.
-- Absent engagement and performance values are NULL, not 0, so percentiles skip them.
ALTER TABLE {{database}}.events
    ADD COLUMN IF NOT EXISTS visit_id        UInt64 DEFAULT 0,                    -- ADR-RWB4, 0 = not assigned
    ADD COLUMN IF NOT EXISTS browser         LowCardinality(String) DEFAULT '',
    ADD COLUMN IF NOT EXISTS browser_major   UInt16 DEFAULT 0,
    ADD COLUMN IF NOT EXISTS os              LowCardinality(String) DEFAULT '',
    ADD COLUMN IF NOT EXISTS os_major        UInt16 DEFAULT 0,
    ADD COLUMN IF NOT EXISTS device          LowCardinality(String) DEFAULT '',   -- desktop, mobile, tablet, other
    ADD COLUMN IF NOT EXISTS bot             Bool DEFAULT false,                  -- stored and flagged (REQ-COLLECT-X6WF)
    ADD COLUMN IF NOT EXISTS tags            Array(LowCardinality(String)),
    ADD COLUMN IF NOT EXISTS utm_source      LowCardinality(String) DEFAULT '',
    ADD COLUMN IF NOT EXISTS utm_medium      LowCardinality(String) DEFAULT '',
    ADD COLUMN IF NOT EXISTS utm_campaign    LowCardinality(String) DEFAULT '',
    ADD COLUMN IF NOT EXISTS utm_term        String DEFAULT '',
    ADD COLUMN IF NOT EXISTS utm_content     String DEFAULT '',
    ADD COLUMN IF NOT EXISTS gclid           String DEFAULT '',
    ADD COLUMN IF NOT EXISTS fbclid          String DEFAULT '',
    ADD COLUMN IF NOT EXISTS msclkid         String DEFAULT '',
    ADD COLUMN IF NOT EXISTS ttclid          String DEFAULT '',
    ADD COLUMN IF NOT EXISTS li_fat_id       String DEFAULT '',
    ADD COLUMN IF NOT EXISTS twclid          String DEFAULT '',
    ADD COLUMN IF NOT EXISTS gad_source      String DEFAULT '',
    ADD COLUMN IF NOT EXISTS dclid           String DEFAULT '',
    ADD COLUMN IF NOT EXISTS wbraid          String DEFAULT '',
    ADD COLUMN IF NOT EXISTS gbraid          String DEFAULT '',
    ADD COLUMN IF NOT EXISTS mc_cid          String DEFAULT '',
    ADD COLUMN IF NOT EXISTS igshid          String DEFAULT '',
    ADD COLUMN IF NOT EXISTS engaged_ms      Nullable(UInt32),                    -- type 3
    ADD COLUMN IF NOT EXISTS scroll_pct      Nullable(UInt8),                     -- type 3
    ADD COLUMN IF NOT EXISTS lcp_ms          Nullable(UInt32),                    -- type 4
    ADD COLUMN IF NOT EXISTS inp_ms          Nullable(UInt32),
    ADD COLUMN IF NOT EXISTS cls             Nullable(Float32),
    ADD COLUMN IF NOT EXISTS fcp_ms          Nullable(UInt32),
    ADD COLUMN IF NOT EXISTS ttfb_ms         Nullable(UInt32);

-- The deduplication token covers one insert, and the consumer inserts one envelope at a time, so
-- 1000 inserts is a few seconds at high rates. 100000 keeps a redelivery recognisable for
-- minutes (REQ-INGEST-C5GW S4).
ALTER TABLE {{database}}.events MODIFY SETTING non_replicated_deduplication_window = 100000;
