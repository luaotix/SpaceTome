-- Local, content-addressed snapshots. Only this store owns its retention.
-- Existing transfer receipts and timestamped Jilu backups stay untouched.
PRAGMA auto_vacuum=FULL;
BEGIN IMMEDIATE;
PRAGMA application_id=1398036017;
PRAGMA user_version=1;
CREATE TABLE versions(
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 scope TEXT NOT NULL CHECK(scope IN('wenxia','history','slots','settings','notes')),
 created TEXT NOT NULL, digest BLOB NOT NULL, bytes INTEGER NOT NULL DEFAULT 0,
 source_mark BLOB
);
CREATE INDEX recent_versions ON versions(scope,id DESC);
CREATE TABLE files(
 version INTEGER NOT NULL REFERENCES versions ON DELETE CASCADE,
 name TEXT NOT NULL, bytes INTEGER NOT NULL CHECK(bytes>=0), digest BLOB NOT NULL,
 PRIMARY KEY(version,name)
) WITHOUT ROWID;
CREATE TABLE objects(
 digest BLOB PRIMARY KEY CHECK(length(digest)=32), body BLOB NOT NULL
) WITHOUT ROWID;
CREATE TABLE blocks(
 version INTEGER NOT NULL, name TEXT NOT NULL, position INTEGER NOT NULL,
 digest BLOB NOT NULL REFERENCES objects,
 PRIMARY KEY(version,name,position),
 FOREIGN KEY(version,name) REFERENCES files ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX by_object ON blocks(digest);
COMMIT;
