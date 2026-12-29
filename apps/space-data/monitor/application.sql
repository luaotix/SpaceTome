-- An optional extension for local process counters. Neither table contributes
-- bytes to monitor_days, the limit reminder or a device transfer.
CREATE TABLE IF NOT EXISTS monitor_app_coverage (
    day TEXT NOT NULL,
    hour INTEGER NOT NULL,
    ms INTEGER NOT NULL CHECK(ms>0),
    PRIMARY KEY(day,hour),
    FOREIGN KEY(day,hour) REFERENCES monitor_hours(day,hour)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS monitor_apps (
    day TEXT NOT NULL,
    hour INTEGER NOT NULL,
    app TEXT NOT NULL CHECK(length(app)=16 AND app NOT GLOB '*[^0-9A-F]*'),
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120 AND instr(name,'/')=0 AND instr(name,'\')=0 AND instr(name,':')=0),
    relay INTEGER NOT NULL CHECK(relay IN (0,1)),
    up INTEGER NOT NULL CHECK(up>=0),
    down INTEGER NOT NULL CHECK(down>=0),
    PRIMARY KEY(day,hour,app),
    FOREIGN KEY(day,hour) REFERENCES monitor_app_coverage(day,hour)
) STRICT, WITHOUT ROWID;
