-- Modules/Stats/StatsStore.ahk, KeyboardDaysJSON, 2026-12-12.
-- Read in the same transaction as v3-keyboard-app.sql.
SELECT json_quote(json_extract(snapshot_json, '$.lastSuccessAt'))
FROM source_state
WHERE source = 'keystats';
