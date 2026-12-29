-- Modules/Stats/StatsStore.ahk, KeyboardDaysJSON with two aliases, 2026-12-12.
-- Bind both spellings in performance.py NAMES, then the inclusive date range.
-- An absent appStats, a null value and an empty object carry distinct meanings.
SELECT '[' || coalesce(group_concat(projected), '') || ']'
FROM (
    SELECT CASE json_type(record_json, '$.appStats')
        WHEN 'object' THEN json_object('date', day, 'appStats', json((
            SELECT json_group_object(a.key, json(CASE a.type
                WHEN 'text' THEN json_quote(a.value)
                WHEN 'true' THEN 'true'
                WHEN 'false' THEN 'false'
                WHEN 'null' THEN 'null'
                ELSE a.value
            END))
            FROM json_each(record_json, '$.appStats') a
            WHERE a.key IN (?, ?)
        )))
        WHEN 'null' THEN json_object('date', day, 'appStats', NULL)
        ELSE json_object('date', day)
    END AS projected
    FROM source_days
    WHERE source = 'keystats' AND day BETWEEN ? AND ?
    ORDER BY day
);
