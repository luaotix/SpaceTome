//! SpaceSound history belongs to the resident local service, not the popup.
mod probe;
#[cfg(test)]
mod tests;
mod tracker;
use crate::{db, devices, monitor};
use anyhow::Result;
use chrono::{Local, Timelike};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use tracker::Tracker;

const SAMPLE_SECONDS: u32 = 10;
const MERGE_SECONDS: u32 = 30;

pub fn schema(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS sound_spans(
            day TEXT NOT NULL, app TEXT NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL,
            CHECK(start>=0 AND start<end AND end<=86400), PRIMARY KEY(day,app,start)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS sound_options(id INTEGER PRIMARY KEY CHECK(id=1),value TEXT NOT NULL);")?;
    Ok(())
}
fn name(raw: &str) -> Option<String> {
    let raw = raw.trim().to_lowercase();
    let s = raw.strip_suffix(".exe").unwrap_or(&raw);
    (!s.is_empty()
        && s.len() <= 128
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control))
    .then(|| s.to_string())
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    enabled: bool,
    exclude: BTreeSet<String>,
}
impl Default for Settings {
    fn default() -> Self {
        let exclude = [
            "qq",
            "qqnt",
            "tim",
            "wechat",
            "wechatapp",
            "weixin",
            "wechatappex",
            "wechatplayer",
            "weixinappex",
            "telegram",
            "telegramdesktop",
            "telegramportable",
        ];
        Self {
            enabled: true,
            exclude: exclude.into_iter().map(String::from).collect(),
        }
    }
}
impl Settings {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let mut cfg: Self = serde_json::from_slice(bytes).ok()?;
        if cfg.exclude.len() > 128 {
            return None;
        }
        cfg.exclude = cfg.exclude.iter().map(|s| name(s)).collect::<Option<_>>()?;
        Some(cfg)
    }
    fn load(c: &Connection) -> Result<Self> {
        let raw: Option<String> = c
            .query_row("SELECT value FROM sound_options WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()?;
        match raw {
            None => Ok(Self::default()),
            // A malformed option must neither enable recording nor break the other modules.
            Some(s) => Ok(Self::parse(s.as_bytes()).unwrap_or_else(|| Self {
                enabled: false,
                ..Self::default()
            })),
        }
    }
}
struct State {
    cfg: Settings,
    generation: u64,
    tracker: Tracker,
    status: &'static str,
    write_error: bool,
}
#[derive(Clone)]
pub struct Control(Arc<Mutex<State>>, Arc<tokio::sync::Mutex<()>>);
impl Control {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub async fn configure(&self, store: &db::Store, cfg: Settings) -> Result<Value> {
        let json = serde_json::to_string(&cfg)?;
        // Serialize configuration commits and only publish confirmed settings.
        let _guard = self.1.lock().await;
        store
            .write(move |c| {
                c.execute("INSERT OR REPLACE INTO sound_options VALUES(1,?1)", [json])?;
                mark(c)?;
                Ok(())
            })
            .await?;
        let mut s = self.lock();
        if s.cfg != cfg {
            s.generation += 1;
            s.tracker.reset();
            if s.status != "off" {
                s.status = if cfg.enabled { "starting" } else { "paused" };
            }
            s.cfg = cfg;
        }
        Ok(json!({"ok":true}))
    }
    pub fn report(&self, c: &Connection, scope: &str, selected: &str, full: bool) -> Result<Value> {
        if !devices::includes_monitor(c, scope)? {
            return Ok(json!({"local":false}));
        }
        let today = db::today();
        let day = if selected.is_empty() {
            &today
        } else {
            selected
        };
        let (pending, info) = {
            let s = self.lock();
            (
                s.tracker.pending.clone(),
                json!({"settings":s.cfg,"status":s.status,"writeError":s.write_error,"recent":s.tracker.recent()}),
            )
        };
        let tracks = tracker::tracks(c, day, &pending)?;
        let mut data = json!({"local":true,"today":today,"day":day,"tracks":tracks,"info":info,
            "sampleSeconds":SAMPLE_SECONDS,"mergeSeconds":MERGE_SECONDS,
            "keys":monitor::input(c,day,"keystats","hourlyKeyPresses","keyPresses")?,
            "chars":monitor::input(c,day,"windinput","hours","totalChars")?});
        if full {
            data["archive"] = json!(tracker::archive(c, &today)?);
            // Empty app marks valid observation, including silence before the first sound.
            // Also include the first minute before the writer has committed it.
            let saved = c
                .query_row(
                    "SELECT day,start FROM sound_spans WHERE app='' ORDER BY day,app,start LIMIT 1",
                    [],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)),
                )
                .optional()?;
            let live = pending
                .keys()
                .find(|(_, app, _)| app.is_empty())
                .map(|(day, _, sec)| (day.clone(), *sec));
            let first = saved.into_iter().chain(live).min();
            data["first"] = json!(first.as_ref().map(|(d, _)| d));
            data["firstSecond"] = json!(first.map(|(_, sec)| sec));
        }
        if day != today {
            data["current"] = json!(tracker::tracks(c, &today, &pending)?);
        }
        Ok(data)
    }
    async fn flush(&self, store: &db::Store) {
        let batch = self.lock().tracker.pending.clone();
        if batch.is_empty() {
            return;
        }
        let result = store
            .write(move |c| {
                tracker::save(c, &batch)?;
                mark(c)?;
                Ok(batch)
            })
            .await;
        let mut s = self.lock();
        s.write_error = result.is_err();
        if let Ok(batch) = result {
            s.tracker.pending.retain(|k, end| batch.get(k) != Some(end));
        }
    }
}
fn mark(c: &Connection) -> Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO app_state(key,value) VALUES('sound_update',?1)",
        [db::stamp()],
    )?;
    Ok(())
}
pub struct Service {
    pub control: Control,
    stop: mpsc::Sender<()>,
    done: tokio::sync::oneshot::Receiver<()>,
}
impl Service {
    pub async fn start(store: &db::Store, host: bool) -> Result<Self> {
        let recovery = space_storage::isolated_station()
            && std::env::var("SPACE_TEST_MONITOR").as_deref() == Ok("synthetic")
            && std::env::var("SPACE_TEST_HTTP").as_deref() == Ok("recovery");
        let enabled =
            host && space_storage::daily_mode() && (space_platform::interactive() || recovery);
        let cfg = store.read(Settings::load).await?;
        let control = Control(
            Arc::new(Mutex::new(State {
                cfg,
                generation: 0,
                tracker: Tracker::default(),
                status: if enabled { "starting" } else { "off" },
                write_error: false,
            })),
            Default::default(),
        );
        let (stop, rx) = mpsc::channel();
        let (tx, done) = tokio::sync::oneshot::channel();
        if enabled {
            let state = control.clone();
            let store = store.clone();
            let runtime = tokio::runtime::Handle::current();
            std::thread::Builder::new()
                .name("SpaceSound history".into())
                .spawn(move || {
                    run(&state, &store, runtime, rx, recovery);
                    state.lock().status = "off";
                    let _ = tx.send(());
                })?;
        }
        Ok(Self {
            control,
            stop,
            done,
        })
    }
    pub async fn stop(self, store: &db::Store) {
        let _ = self.stop.send(());
        let _ = tokio::time::timeout(Duration::from_secs(2), self.done).await;
        self.control.flush(store).await;
    }
}
fn run(
    control: &Control,
    store: &db::Store,
    rt: tokio::runtime::Handle,
    rx: mpsc::Receiver<()>,
    recovery: bool,
) {
    let Ok(_com) = space_platform::com::Apartment::multithreaded() else {
        return;
    };
    let mut probe = None;
    let mut cfg = Settings::default();
    let mut generation = u64::MAX;
    let mut saved = Instant::now();
    let mut day = db::today();
    loop {
        let start = Instant::now();
        {
            let state = control.lock();
            if generation != state.generation {
                generation = state.generation;
                cfg = state.cfg.clone();
                probe = None;
            }
        }
        // Stop sampling during a prolonged disk outage. Resume after a successful retry.
        let backpressure = control.lock().tracker.pending.len() >= 4096;
        let unlocked = cfg.enabled && (recovery || space_platform::session_unlocked());
        // Use the start of the sample, so audio RPC latency does not shorten intervals.
        let now = Local::now();
        // The private recovery station must never enumerate real audio sessions.
        let playing = if recovery {
            (cfg.enabled && !backpressure).then(|| BTreeSet::from(["http-fixture".to_owned()]))
        } else if cfg.enabled && unlocked && !backpressure {
            probe::sample(&mut probe, &cfg)
        } else {
            None
        };
        let new_day = now.format("%Y-%m-%d").to_string();
        let boundary = day != new_day;
        day = new_day;
        {
            let mut state = control.lock();
            if state.generation != generation {
                continue;
            }
            if let Some(apps) = playing {
                state.status = "running";
                state
                    .tracker
                    .tick(&day, now.num_seconds_from_midnight(), &apps);
            } else {
                probe = None;
                state.status = if !cfg.enabled {
                    "paused"
                } else if !unlocked {
                    "locked"
                } else {
                    "unavailable"
                };
                state.tracker.gap();
            }
        }
        if boundary || saved.elapsed() >= Duration::from_secs(60) {
            rt.block_on(control.flush(store));
            saved = Instant::now();
        }
        if !matches!(
            rx.recv_timeout(
                Duration::from_secs(SAMPLE_SECONDS.into()).saturating_sub(start.elapsed())
            ),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
}
