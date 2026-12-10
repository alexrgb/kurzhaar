-- Daily series for a site over [from, to). Days are UTC; visitors of a day's hours are merged, not added.
-- Params: site String, from DateTime('UTC'), to DateTime('UTC')
SELECT
    toDate(hour, 'UTC')       AS day,
    sum(views)                AS views,
    sum(custom_events)        AS custom_events,
    {{uniq}}Merge(visitors)   AS visitors
FROM {{database}}.traffic_hourly
WHERE site_id = {site:String} AND hour >= {from:DateTime('UTC')} AND hour < {to:DateTime('UTC')}
GROUP BY day
ORDER BY day
