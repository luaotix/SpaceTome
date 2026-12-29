-- Both AHK and Python read this projection inside the caller's snapshot.
-- SQLite JSON1 normally prints only 15 significant digits. Preserve REAL values
-- across a JSON round trip, and retain SQL NULL and integer types.
WITH days AS (
    SELECT json_patch(json_object('date', day, 'words', words, 'durationMinutes', json(CASE typeof(duration_minutes) WHEN 'real' THEN printf('%!.26g', duration_minutes) ELSE duration_minutes END)),
                      json_object('note', note)) AS item FROM writing_days ORDER BY day
), summaries AS (
    SELECT json_patch(json_object('asOf', as_of, 'totalWords', total_words, 'totalMinutes', json(CASE typeof(total_minutes) WHEN 'real' THEN printf('%!.26g', total_minutes) ELSE total_minutes END),
                                  'highestDayWords', highest_day_words, 'highestDayDate', highest_day_date),
                      json_object('note', note)) AS item FROM writing_summaries ORDER BY as_of
), weeks AS (
    SELECT json_patch(json_object(
        'start', start_date, 'end', end_date, 'words', words, 'durationMinutes', json(CASE typeof(duration_minutes) WHEN 'real' THEN printf('%!.26g', duration_minutes) ELSE duration_minutes END),
        'outperformedPercent', json(CASE typeof(outperformed_percent) WHEN 'real' THEN printf('%!.26g', outperformed_percent) ELSE outperformed_percent END),
        'latestWriting', json(CASE WHEN latest_weekday IS NOT NULL THEN
            json_object('weekday', latest_weekday, 'period', latest_period, 'time', latest_time) END),
        'highestDayWords', highest_day_words, 'highestDayWeekday', highest_day_weekday,
        'longestDayMinutes', longest_day_minutes, 'longestDayWeekday', longest_day_weekday,
        'trends', json_patch('{}', json_object('words', trend_words, 'durationMinutes', trend_duration_minutes,
                                               'outperformedPercent', trend_outperformed_percent))),
        json_object('origin', origin, 'evidenceId', evidence_id)) AS item
    FROM writing_weeks ORDER BY start_date
), histories AS (
    SELECT json_object('observedOn', observed_on, 'joinedOn', joined_on, 'writingDays', writing_days,
                       'currentStreakDays', current_streak_days, 'longestStreakDays', longest_streak_days,
                       'totalHours', json(CASE typeof(total_hours) WHEN 'real' THEN printf('%!.26g', total_hours) ELSE total_hours END),
                       'longestDayHours', json(CASE typeof(longest_day_hours) WHEN 'real' THEN printf('%!.26g', longest_day_hours) ELSE longest_day_hours END),
                       'hoursPrecision', json(CASE typeof(hours_precision) WHEN 'real' THEN printf('%!.26g', hours_precision) ELSE hours_precision END), 'evidenceId', evidence_id) AS item
    FROM writing_history_snapshots ORDER BY observed_on
), evidence AS (
    SELECT json_object('id', sha256, 'filename', filename, 'capturedAt', captured_at, 'kind', kind,
                       'description', description, 'sha256', sha256, 'mime', mime) AS item
    FROM writing_evidence ORDER BY sha256
)
SELECT json_object(
    'version', 1, 'provider', '写作软件',
    'status', CASE WHEN EXISTS(SELECT 1 FROM writing_days) OR EXISTS(SELECT 1 FROM writing_summaries)
                     OR EXISTS(SELECT 1 FROM writing_weeks) OR EXISTS(SELECT 1 FROM writing_history_snapshots)
                     OR EXISTS(SELECT 1 FROM writing_evidence) THEN 'ok' ELSE 'empty' END,
    'days', (SELECT json_group_array(json(item)) FROM days),
    'summaries', (SELECT json_group_array(json(item)) FROM summaries),
    'weeklyReports', (SELECT json_group_array(json(item)) FROM weeks),
    'historySnapshots', (SELECT json_group_array(json(item)) FROM histories),
    'evidence', (SELECT json_group_array(json(item)) FROM evidence),
    'lastSuccessAt', (SELECT value FROM app_state WHERE key='writing_last_success_at'),
    'files', json_array()
)
