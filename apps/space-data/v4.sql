-- Immutable historical inputs stay in source_days when upgrading from v3.
CREATE TABLE IF NOT EXISTS source_days(
  source TEXT NOT NULL REFERENCES source_state(source), day TEXT NOT NULL, input_json TEXT NOT NULL,
  context TEXT NOT NULL, record_json TEXT NOT NULL, home_json TEXT NOT NULL, PRIMARY KEY(source,day)
) WITHOUT ROWID;
CREATE TABLE activity_days(
  source TEXT NOT NULL, day TEXT NOT NULL, revision INTEGER NOT NULL,
  body TEXT NOT NULL CHECK(json_valid(body) AND json_extract(body,'$.date') IS day),
  summary TEXT NOT NULL CHECK(json_valid(summary)), PRIMARY KEY(source,day)
) WITHOUT ROWID;
CREATE INDEX changed_days ON activity_days(source,revision);
CREATE TABLE application_days(
  app TEXT NOT NULL, day TEXT NOT NULL, metrics TEXT NOT NULL CHECK(json_valid(metrics)),
  PRIMARY KEY(app,day)
) WITHOUT ROWID;
CREATE INDEX applications_on_day ON application_days(day);
CREATE TABLE source_revisions(source TEXT PRIMARY KEY, revision INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE input_batches(session TEXT NOT NULL, sequence INTEGER NOT NULL, day TEXT NOT NULL,
  digest TEXT NOT NULL, PRIMARY KEY(session,sequence)) WITHOUT ROWID;
CREATE TABLE shortcut_bindings(day TEXT NOT NULL REFERENCES space_days(day), action INTEGER NOT NULL,
  side INTEGER NOT NULL CHECK(side IN (1,2)), binding TEXT NOT NULL, presses INTEGER NOT NULL CHECK(presses>0),
  PRIMARY KEY(day,action,side,binding)) WITHOUT ROWID;
CREATE TABLE space_versions(day TEXT PRIMARY KEY REFERENCES space_days(day), revision INTEGER NOT NULL, known INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE writing_revisions(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, day TEXT NOT NULL,
  previous_json TEXT, current_json TEXT NOT NULL, recorded TEXT NOT NULL);
CREATE INDEX writing_version ON writing_revisions(scope,day,id);
INSERT INTO source_revisions VALUES ('keystats',1),('windinput',1),('space',1),('writing',1);
INSERT INTO space_versions SELECT day,1,0 FROM space_days;
PRAGMA user_version=4;
