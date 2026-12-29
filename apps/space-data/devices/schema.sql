-- Optional v1 extension of SpaceData v4. Never reuse the input ACK table
-- for foreign devices. Raw local records and their evidence remain intact.
CREATE TABLE device_info(
    id TEXT PRIMARY KEY, label TEXT NOT NULL, edition TEXT NOT NULL, origin TEXT NOT NULL,
    UNIQUE(id,origin)
) WITHOUT ROWID;
CREATE TABLE device_workspace(
    single INTEGER PRIMARY KEY CHECK(single=1), format INTEGER NOT NULL,
    family TEXT NOT NULL, local TEXT NOT NULL REFERENCES device_info,
    anchor TEXT NOT NULL REFERENCES device_info, started TEXT NOT NULL,
    metadata TEXT NOT NULL CHECK(json_valid(metadata)), epoch INTEGER NOT NULL,
    last_import TEXT NOT NULL DEFAULT ''
);
CREATE TABLE device_batches(
    id INTEGER PRIMARY KEY, token TEXT NOT NULL, operation TEXT NOT NULL, stamp TEXT NOT NULL,
    description TEXT NOT NULL CHECK(json_valid(description)), undone TEXT,
    UNIQUE(operation,token)
);
CREATE TABLE device_rows(
    id INTEGER PRIMARY KEY, batch INTEGER NOT NULL REFERENCES device_batches, owner TEXT NOT NULL REFERENCES device_info,
    kind TEXT NOT NULL, day TEXT NOT NULL, zone TEXT NOT NULL,
    digest TEXT NOT NULL, ancestors TEXT NOT NULL, base TEXT NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)), summary TEXT NOT NULL CHECK(json_valid(summary)),
    quarantine TEXT NOT NULL DEFAULT '', UNIQUE(batch,owner,kind,day)
);
CREATE INDEX device_by_origin ON device_rows(owner,kind,day,id DESC);
CREATE INDEX device_by_day ON device_rows(kind,day,owner,id DESC);
-- Undo only changes which immutable revisions are visible. Keep the high water
-- mark even when the last revision is no longer part of an aggregate.
CREATE VIEW device_current AS
    SELECT r.* FROM device_rows r JOIN device_batches b ON b.id=r.batch
    WHERE b.undone IS NULL AND r.quarantine=''
      AND NOT EXISTS (SELECT 1 FROM device_rows newer JOIN device_batches n ON n.id=newer.batch
        WHERE newer.owner=r.owner AND newer.kind=r.kind AND newer.day=r.day AND newer.id>r.id
          AND n.undone IS NULL AND newer.quarantine='');
CREATE TABLE device_choices(
    batch INTEGER NOT NULL REFERENCES device_batches, kind TEXT NOT NULL, day TEXT NOT NULL,
    signature TEXT NOT NULL, decision TEXT NOT NULL CHECK(json_valid(decision)),
    PRIMARY KEY(kind,day,signature,batch)
) WITHOUT ROWID;
CREATE TABLE device_sent(
    owner TEXT NOT NULL, kind TEXT NOT NULL, day TEXT NOT NULL, version INTEGER NOT NULL,
    digest TEXT NOT NULL, PRIMARY KEY(owner,kind,day,version)
) WITHOUT ROWID;
CREATE TABLE device_capture(
    day TEXT PRIMARY KEY, zone TEXT NOT NULL, kps INTEGER NOT NULL, cps INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE device_branch_base(
    kind TEXT NOT NULL, day TEXT NOT NULL, body TEXT NOT NULL, summary TEXT NOT NULL,
    PRIMARY KEY(kind,day)
) WITHOUT ROWID;
-- Rebuild when the set of accepted foreign records changes. Ordinary input
-- commits update the existing v4 action_totals table only.
CREATE TABLE device_action_totals(
    owner TEXT NOT NULL REFERENCES device_info, action INTEGER NOT NULL,
    presses_left INTEGER NOT NULL CHECK(presses_left>=0),
    presses_right INTEGER NOT NULL CHECK(presses_right>=0),
    PRIMARY KEY(owner,action)
) WITHOUT ROWID;
-- Some WindInput versions report an all-time peak but no daily peak.
-- A partial export cannot claim a date for this value.
CREATE TABLE device_wind_peaks(
    owner TEXT NOT NULL REFERENCES device_info, batch INTEGER NOT NULL REFERENCES device_batches,
    peak REAL NOT NULL CHECK(peak>=0), PRIMARY KEY(owner,batch)
) WITHOUT ROWID;
