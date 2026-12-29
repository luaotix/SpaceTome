use super::*;
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};

// Local-day half-open seconds. The empty app is the observation interval.
// An update to a playing app only extends the end of its existing row.
pub type Spans = BTreeMap<(String, String, u32), u32>;
#[derive(Clone, Serialize)]
pub struct Event {
    day: String,
    app: String,
    start: u32,
    end: u32,
    live: bool,
}
impl Event {
    fn confirmed(&self) -> bool {
        self.end - self.start >= SAMPLE_SECONDS
    }
}
#[derive(Default)]
pub struct Tracker {
    pub pending: Spans,
    current: BTreeMap<String, Event>,
    recent: VecDeque<Event>,
    coverage: Option<(String, u32, u32)>,
}
impl Tracker {
    pub fn gap(&mut self) {
        for (_, e) in std::mem::take(&mut self.current) {
            self.finish(e);
        }
        self.coverage = None;
    }
    fn finish(&mut self, mut e: Event) {
        if !e.confirmed() {
            return;
        }
        e.live = false;
        self.recent.push_front(e);
        self.recent.truncate(32);
    }
    pub fn reset(&mut self) {
        self.current.clear();
        self.recent.clear();
        self.coverage = None;
    }
    pub fn recent(&self) -> Vec<Event> {
        let mut rows: Vec<_> = self
            .current
            .values()
            .filter(|e| e.confirmed())
            .chain(&self.recent)
            .cloned()
            .collect();
        rows.sort_by(|a, b| (&b.day, b.end).cmp(&(&a.day, a.end)));
        rows.truncate(24);
        rows
    }
    pub fn tick(&mut self, day: &str, sec: u32, apps: &BTreeSet<String>) {
        // Chrono already uses 0..=86399. Bound synthetic and future sources too.
        let sec = sec.min(86_399);
        if let Some((ref d, _, last)) = self.coverage {
            if d == day && last == sec {
                return;
            }
            // No interpolation over missed polls, lock, clock changes or midnight.
            if d != day || sec < last || sec - last > SAMPLE_SECONDS + 2 {
                self.gap();
            }
        }
        let (_, begin, last) = self.coverage.get_or_insert_with(|| (day.into(), sec, sec));
        *last = sec;
        // Retain the first observation timestamp even before the second poll.
        self.pending
            .insert((day.into(), String::new(), *begin), sec.max(*begin + 1));
        // Single hits are provisional. Never show or persist a short alert.
        // Confirmed rows can bridge silence only when the same app is heard again.
        let stale: Vec<_> = self
            .current
            .iter()
            .filter(|(app, e)| {
                sec - e.end > MERGE_SECONDS || (!e.confirmed() && !apps.contains(*app))
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in stale {
            if let Some(e) = self.current.remove(&key) {
                self.finish(e);
            }
        }
        for e in self.current.values_mut() {
            e.live = false;
        }
        for app in apps {
            let e = self.current.entry(app.clone()).or_insert_with(|| Event {
                day: day.into(),
                app: app.clone(),
                start: sec,
                end: sec,
                live: true,
            });
            e.end = sec;
            e.live = true;
            if e.confirmed() && app != "系统声音" {
                self.pending
                    .insert((day.into(), app.clone(), e.start), e.end);
            }
        }
    }
}
pub fn save(c: &Connection, spans: &Spans) -> Result<()> {
    let mut q = c.prepare_cached(
        "INSERT INTO sound_spans(day,app,start,end) VALUES(?1,?2,?3,?4)
        ON CONFLICT(day,app,start) DO UPDATE SET end=max(end,excluded.end)",
    )?;
    for ((d, a, start), end) in spans {
        q.execute(params![d, a, start, end])?;
    }
    Ok(())
}

pub fn tracks(
    c: &Connection,
    day: &str,
    pending: &Spans,
) -> Result<BTreeMap<String, Vec<[u32; 2]>>> {
    let mut spans = Spans::new();
    let mut q = c.prepare_cached("SELECT app,start,end FROM sound_spans WHERE day=?1")?;
    let mut rows = q.query([day])?;
    while let Some(r) = rows.next()? {
        spans.insert((day.to_owned(), r.get(0)?, r.get(1)?), r.get(2)?);
    }
    for (k, &end) in pending.iter().filter(|(k, _)| k.0 == day) {
        let x = spans.entry(k.clone()).or_default();
        *x = (*x).max(end);
    }
    let mut tracks: BTreeMap<String, Vec<[u32; 2]>> = BTreeMap::new();
    for ((_, a, start), end) in spans {
        let line = tracks.entry(a).or_default();
        if let Some(last) = line.last_mut().filter(|v| v[1] >= start) {
            last[1] = last[1].max(end);
        } else {
            line.push([start, end]);
        }
    }
    Ok(tracks)
}

// Aggregate closed days in SQLite. The current day can still include
// uncommitted seconds, and is merged separately in the UI.
pub fn archive(c: &Connection, today: &str) -> Result<Vec<Value>> {
    let mut q = c.prepare_cached(
        "SELECT app,min(day),max(day),count(DISTINCT day),sum(end-start),max(end-start)
        FROM sound_spans WHERE app<>'' AND day<?1 GROUP BY app",
    )?;
    let mut out = vec![];
    let mut rows = q.query([today])?;
    while let Some(r) = rows.next()? {
        out.push(json!({"app":r.get::<_,String>(0)?,"first":r.get::<_,String>(1)?,"last":r.get::<_,String>(2)?,
            "days":r.get::<_,i64>(3)?,"total":r.get::<_,i64>(4)?,"longest":r.get::<_,i64>(5)?}));
    }
    Ok(out)
}
