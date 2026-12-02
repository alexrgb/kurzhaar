-- Visits that start in [from, to) for a site: how many, how many bounced, and the summed duration in milliseconds.
-- Duration of a visit = last action - first action + engaged time of the last engagement event.
-- Params: site String, from DateTime('UTC'), to DateTime('UTC')
SELECT
    count()                                      AS visits,
    countIf(views = 1 AND custom_events = 0)     AS bounces,
    sum(duration_ms)                             AS duration_ms
FROM
(
    SELECT
        min(first_ts)                                                         AS started,
        sum(views)                                                            AS views,
        sum(custom_events)                                                    AS custom_events,
        dateDiff('millisecond', min(first_ts), max(last_ts)) + argMaxMerge(engaged_ms) AS duration_ms
    FROM {{database}}.visits
    WHERE site_id = {site:String}
    GROUP BY visit_id
    HAVING started >= {from:DateTime('UTC')} AND started < {to:DateTime('UTC')}
)
