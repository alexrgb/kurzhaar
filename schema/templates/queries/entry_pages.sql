-- Top entry pages for visits that start in [from, to): visits and bounces, most visits first, ties by path.
-- Visits without a pageview have no entry page and are left out.
-- Params: site String, from DateTime('UTC'), to DateTime('UTC'), limit UInt32
SELECT
    path,
    count()                                      AS visits,
    countIf(views = 1 AND custom_events = 0)     AS bounces
FROM
(
    SELECT
        min(first_ts)         AS started,
        sum(views)            AS views,
        sum(custom_events)    AS custom_events,
        argMinMerge(entry_path)   AS path
    FROM {{database}}.visits
    WHERE site_id = {site:String}
    GROUP BY visit_id
    HAVING started >= {from:DateTime('UTC')} AND started < {to:DateTime('UTC')} AND path != ''
)
GROUP BY path
ORDER BY visits DESC, path ASC
LIMIT {limit:UInt32}
