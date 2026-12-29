-- Optional local extension to SpaceData v4. No samples, endpoints or processes.
CREATE TABLE monitor_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
INSERT INTO monitor_meta VALUES ('schema','1'), ('revision','0');

-- A daily historical total must never be turned into invented hourly values.
CREATE TABLE monitor_history (
    day TEXT NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('trafficmonitor','standalone','unplaced')),
    up INTEGER NOT NULL CHECK(up>=0),
    down INTEGER NOT NULL CHECK(down>=0),
    revision INTEGER NOT NULL CHECK(revision>0),
    PRIMARY KEY(day,source)
) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_hours (
    day TEXT NOT NULL,
    hour INTEGER NOT NULL CHECK(hour BETWEEN 0 AND 23),
    up INTEGER NOT NULL CHECK(up>=0),
    down INTEGER NOT NULL CHECK(down>=0),
    ms INTEGER NOT NULL CHECK(ms>0),
    net_ms INTEGER NOT NULL CHECK(net_ms BETWEEN 0 AND ms),
    revision INTEGER NOT NULL CHECK(revision>0),
    PRIMARY KEY(day,hour)
) STRICT, WITHOUT ROWID;
CREATE TABLE monitor_metrics (
    day TEXT NOT NULL,
    hour INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('upload','download','cpu','memory','used','gpu','cpuTemp','gpuTemp','diskTemp')),
    ms INTEGER NOT NULL CHECK(ms>0),
    weighted REAL NOT NULL CHECK(weighted>=0),
    peak REAL NOT NULL CHECK(peak>=0),
    PRIMARY KEY(day,hour,kind),
    FOREIGN KEY(day,hour) REFERENCES monitor_hours(day,hour)
) STRICT, WITHOUT ROWID;
CREATE VIEW monitor_days AS
    SELECT day, sum(up) AS up, sum(down) AS down, sum(ms) AS ms, sum(net_ms) AS net_ms,
           sum(historic) AS historic, max(revision) AS revision
    FROM (
        SELECT day,up,down,0 AS ms,0 AS net_ms,up+down AS historic,revision FROM monitor_history
        UNION ALL
        SELECT day, CASE WHEN net_ms>0 THEN up END, CASE WHEN net_ms>0 THEN down END,ms,net_ms,0,revision
          FROM monitor_hours
    ) GROUP BY day;
