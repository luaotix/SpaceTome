-- Frozen v3 benchmark database from Modules/Stats/activity-schema.sql
-- and Modules/Stats/Collector/daily_store.py (SCHEMA), 2026-12-12.
-- Keep the original table layout and pragmas for the v3 to v4 import.
-- Unified SQLite Schema v2: normalized relational tables, zero JSON-stitching views.
-- DELETE journals are transient; FULL auto-vacuum reclaims pruned blob pages.
PRAGMA auto_vacuum=FULL;
PRAGMA journal_mode=DELETE;
PRAGMA synchronous=FULL;
PRAGMA foreign_keys=ON;
BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS app_state(
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS source_state(
  source TEXT PRIMARY KEY CHECK(source IN ('keystats','windinput')),
  snapshot_json TEXT NOT NULL CHECK(json_valid(snapshot_json))
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS app_icons(
  app_id TEXT PRIMARY KEY,
  status TEXT NOT NULL CHECK(status IN ('ready','missing')),
  data_uri TEXT CHECK((status='ready' AND data_uri IS NOT NULL) OR (status='missing' AND data_uri IS NULL)),
  captured_at TEXT,
  attempted_at TEXT,
  source_path TEXT NOT NULL DEFAULT ''
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS space_days(
  day TEXT PRIMARY KEY CHECK(length(day)=10 AND day IS date(day)),
  left_presses INTEGER NOT NULL DEFAULT 0 CHECK(typeof(left_presses)='integer' AND left_presses>=0),
  right_presses INTEGER NOT NULL DEFAULT 0 CHECK(typeof(right_presses)='integer' AND right_presses>=0)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS space_action_counts(
  day TEXT NOT NULL REFERENCES space_days(day) ON DELETE CASCADE,
  action_id INTEGER NOT NULL CHECK(typeof(action_id)='integer' AND action_id>0 AND action_id<100000),
  left_count INTEGER NOT NULL DEFAULT 0 CHECK(typeof(left_count)='integer' AND left_count>=0),
  right_count INTEGER NOT NULL DEFAULT 0 CHECK(typeof(right_count)='integer' AND right_count>=0),
  PRIMARY KEY(day,action_id)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS writing_days(
  day TEXT PRIMARY KEY CHECK(length(day)=10 AND day IS date(day)),
  words INTEGER NOT NULL CHECK(typeof(words)='integer' AND words>=0),
  duration_minutes NUMERIC CHECK(duration_minutes IS NULL OR (typeof(duration_minutes) IN ('integer','real') AND duration_minutes>=0)),
  note TEXT CHECK(note IS NULL OR (length(note)>0 AND length(note)<=1000))
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS writing_summaries(
  as_of TEXT PRIMARY KEY CHECK(length(as_of)=10 AND as_of IS date(as_of)),
  total_words INTEGER CHECK(total_words IS NULL OR (typeof(total_words)='integer' AND total_words>=0)),
  total_minutes NUMERIC CHECK(total_minutes IS NULL OR (typeof(total_minutes) IN ('integer','real') AND total_minutes>=0)),
  highest_day_words INTEGER CHECK(highest_day_words IS NULL OR (typeof(highest_day_words)='integer' AND highest_day_words>=0)),
  highest_day_date TEXT CHECK(highest_day_date IS NULL OR (length(highest_day_date)=10 AND highest_day_date IS date(highest_day_date) AND highest_day_date<=as_of)),
  note TEXT CHECK(note IS NULL OR (length(note)>0 AND length(note)<=1000)),
  CHECK(total_words IS NOT NULL OR total_minutes IS NOT NULL OR highest_day_words IS NOT NULL),
  CHECK(highest_day_date IS NULL OR highest_day_words IS NOT NULL),
  CHECK(total_words IS NULL OR highest_day_words IS NULL OR highest_day_words<=total_words)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS writing_evidence(
  sha256 TEXT PRIMARY KEY CHECK(length(sha256)=64),
  filename TEXT NOT NULL CHECK(length(filename)>0 AND length(filename)<=200),
  captured_at TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('weekly-report','calendar','history-summary')),
  description TEXT NOT NULL CHECK(length(description)>0 AND length(description)<=1000),
  mime TEXT NOT NULL CHECK(mime='image/png'),
  content BLOB NOT NULL,
  byte_count INTEGER NOT NULL CHECK(byte_count>=0 AND byte_count=length(content))
);
CREATE TABLE IF NOT EXISTS writing_weeks(
  start_date TEXT PRIMARY KEY CHECK(length(start_date)=10 AND start_date IS date(start_date)),
  end_date TEXT NOT NULL CHECK(length(end_date)=10 AND end_date IS date(end_date) AND end_date=date(start_date,'+6 days')),
  words INTEGER NOT NULL CHECK(typeof(words)='integer' AND words>=0),
  duration_minutes NUMERIC NOT NULL CHECK(typeof(duration_minutes) IN ('integer','real') AND duration_minutes>=0),
  outperformed_percent NUMERIC CHECK(outperformed_percent IS NULL OR (typeof(outperformed_percent) IN ('integer','real') AND outperformed_percent>=0 AND outperformed_percent<=100)),
  latest_weekday INTEGER CHECK(latest_weekday IS NULL OR (typeof(latest_weekday)='integer' AND latest_weekday BETWEEN 0 AND 6)),
  latest_period TEXT CHECK(latest_period IS NULL OR length(latest_period)<=20),
  latest_time TEXT CHECK(latest_time IS NULL OR length(latest_time)=5),
  highest_day_words INTEGER CHECK(highest_day_words IS NULL OR (typeof(highest_day_words)='integer' AND highest_day_words>=0 AND highest_day_words<=words)),
  highest_day_weekday INTEGER CHECK(highest_day_weekday IS NULL OR (typeof(highest_day_weekday)='integer' AND highest_day_weekday BETWEEN 0 AND 6)),
  longest_day_minutes INTEGER CHECK(longest_day_minutes IS NULL OR (typeof(longest_day_minutes)='integer' AND longest_day_minutes>=0 AND longest_day_minutes<=duration_minutes)),
  longest_day_weekday INTEGER CHECK(longest_day_weekday IS NULL OR (typeof(longest_day_weekday)='integer' AND longest_day_weekday BETWEEN 0 AND 6)),
  trend_words TEXT CHECK(trend_words IS NULL OR trend_words IN ('up','down')),
  trend_duration_minutes TEXT CHECK(trend_duration_minutes IS NULL OR trend_duration_minutes IN ('up','down')),
  trend_outperformed_percent TEXT CHECK(trend_outperformed_percent IS NULL OR trend_outperformed_percent IN ('up','down')),
  origin TEXT CHECK(origin IS NULL OR origin='manual'),
  evidence_id TEXT REFERENCES writing_evidence(sha256),
  CHECK((origin='manual' AND evidence_id IS NULL) OR (origin IS NULL AND evidence_id IS NOT NULL)),
  CHECK((latest_weekday IS NULL AND latest_period IS NULL AND latest_time IS NULL) OR (latest_weekday IS NOT NULL AND latest_period IS NOT NULL AND latest_time IS NOT NULL)),
  CHECK(highest_day_weekday IS NULL OR highest_day_words IS NOT NULL),
  CHECK(longest_day_weekday IS NULL OR longest_day_minutes IS NOT NULL)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS writing_history_snapshots(
  observed_on TEXT PRIMARY KEY CHECK(length(observed_on)=10 AND observed_on IS date(observed_on)),
  joined_on TEXT NOT NULL CHECK(length(joined_on)=10 AND joined_on IS date(joined_on) AND joined_on<=observed_on),
  writing_days INTEGER NOT NULL CHECK(typeof(writing_days)='integer' AND writing_days>=0),
  current_streak_days INTEGER NOT NULL CHECK(typeof(current_streak_days)='integer' AND current_streak_days>=0),
  longest_streak_days INTEGER NOT NULL CHECK(typeof(longest_streak_days)='integer' AND longest_streak_days>=0),
  total_hours NUMERIC NOT NULL CHECK(typeof(total_hours) IN ('integer','real') AND total_hours>=0),
  longest_day_hours NUMERIC NOT NULL CHECK(typeof(longest_day_hours) IN ('integer','real') AND longest_day_hours>=0),
  hours_precision NUMERIC NOT NULL CHECK(typeof(hours_precision) IN ('integer','real') AND hours_precision>0),
  evidence_id TEXT NOT NULL REFERENCES writing_evidence(sha256),
  CHECK(current_streak_days<=longest_streak_days AND longest_streak_days<=writing_days),
  CHECK(longest_day_hours<=total_hours)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS writing_imports(
  id INTEGER PRIMARY KEY,
  payload_version INTEGER NOT NULL CHECK(payload_version IN (1,2)),
  sha256 TEXT NOT NULL CHECK(length(sha256)=64),
  content BLOB NOT NULL,
  byte_count INTEGER NOT NULL CHECK(byte_count>=0 AND byte_count=length(content)),
  imported_at TEXT NOT NULL,
  replace_existing INTEGER NOT NULL CHECK(replace_existing IN (0,1)),
  changes_json TEXT NOT NULL CHECK(json_valid(changes_json))
);
CREATE TABLE IF NOT EXISTS raw_objects(
  sha256 TEXT PRIMARY KEY CHECK(length(sha256)=64),
  content BLOB NOT NULL,
  byte_count INTEGER NOT NULL CHECK(byte_count>=0 AND byte_count=length(content))
);
CREATE TABLE IF NOT EXISTS raw_current(
  source TEXT NOT NULL,
  name TEXT NOT NULL,
  sha256 TEXT NOT NULL REFERENCES raw_objects(sha256),
  captured_at TEXT NOT NULL,
  modified_at TEXT NOT NULL,
  PRIMARY KEY(source,name)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS raw_versions(
  source TEXT NOT NULL,
  name TEXT NOT NULL,
  day TEXT NOT NULL CHECK(length(day)=10 AND day IS date(day)),
  sha256 TEXT NOT NULL REFERENCES raw_objects(sha256),
  captured_at TEXT NOT NULL,
  modified_at TEXT NOT NULL,
  PRIMARY KEY(source,name,day)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS backspace_observed(
  day TEXT PRIMARY KEY CHECK(length(day)=10 AND day IS date(day)),
  first_at TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS backspace_presses(
  day TEXT NOT NULL REFERENCES backspace_observed(day),
  app TEXT NOT NULL,
  label TEXT NOT NULL,
  presses INTEGER NOT NULL CHECK(presses>0),
  PRIMARY KEY(day,app,label)
) WITHOUT ROWID;
PRAGMA application_id=1095518531;
PRAGMA user_version=2;
COMMIT;

CREATE TABLE source_days (
    source TEXT NOT NULL REFERENCES source_state(source) ON DELETE CASCADE,
    day TEXT NOT NULL,
    input_json TEXT NOT NULL CHECK(json_valid(input_json)),
    context TEXT NOT NULL,
    record_json TEXT NOT NULL CHECK(json_valid(record_json) AND json_extract(record_json,'$.date') IS day),
    home_json TEXT NOT NULL CHECK(json_valid(home_json)),
    PRIMARY KEY(source,day)
) WITHOUT ROWID;
PRAGMA user_version=3;
