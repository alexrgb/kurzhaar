-- The time of the newest stored raw event of a site, and how many raw events it has. The raw events
-- are kept for 30 days only, so a site that sent nothing since then has none.
-- Params: site String
SELECT
    max(ts)     AS last_event,
    count()     AS events
FROM {{database}}.events
WHERE site_id = {site:String}
