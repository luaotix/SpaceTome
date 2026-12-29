//! The input thread reduces observations into day totals immediately. Only
//! one-second timestamps (without keys) remain in RAM for the peak counters.
use crate::{
    engine::{Engine, Gesture},
    stats::{AppCounts, Batch, Counts, Hit},
};
use std::collections::{BTreeMap, VecDeque};
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub date: u32,
    pub hour: usize,
    pub ms: u64,
}
#[derive(Default)]
struct Bucket {
    batch: Batch,
    hits: BTreeMap<(u8, u8, &'static str), i64>,
}
pub struct Totals {
    session: String,
    local_offset: fn() -> String,
    sequence: i64,
    days: BTreeMap<u32, Bucket>,
    latest: u32,
    keys: VecDeque<u64>,
    clicks: VecDeque<u64>,
    held: [bool; 512],
    last_position: Option<(i32, i32)>,
    distance: f64,
    text: (String, String),
}
fn increment(values: &mut Counts, k: &str) {
    match values.get_mut(k) {
        Some(n) => *n += 1,
        None => {
            values.insert(k.to_owned(), 1);
        }
    }
}
fn app<'a>(b: &'a mut Batch, name: &str) -> &'a mut AppCounts {
    if !b.apps.contains_key(name) {
        b.apps.insert(
            name.to_owned(),
            AppCounts {
                display_name: name.to_owned(),
                ..Default::default()
            },
        );
    }
    b.apps.get_mut(name).unwrap()
}
fn peak(q: &mut VecDeque<u64>, ms: u64) -> i64 {
    if q.back().is_some_and(|&prev| prev > ms) {
        q.clear();
    }
    while q.front().is_some_and(|&t| ms - t >= 1000) {
        q.pop_front();
    }
    q.push_back(ms);
    q.len() as i64
}
impl Totals {
    /// Sample the local offset when the first event opens a new day bucket,
    /// not on every keystroke or when an old batch is delivered.
    pub fn new(session: String, local_offset: fn() -> String) -> Self {
        Self {
            local_offset,
            session,
            sequence: 0,
            days: BTreeMap::new(),
            latest: 0,
            keys: VecDeque::with_capacity(64),
            clicks: VecDeque::with_capacity(32),
            held: [false; 512],
            last_position: None,
            distance: 0.0,
            text: (String::with_capacity(16), String::with_capacity(40)),
        }
    }
    fn select(&mut self, t: Moment) -> &mut Bucket {
        let day = t.date;
        if day != self.latest {
            self.commit_motion();
            self.keys.clear();
            self.clicks.clear();
            self.latest = day;
        }
        self.days.entry(day).or_insert_with(|| {
            self.sequence += 1;
            Bucket {
                batch: Batch {
                    session: self.session.clone(),
                    sequence: self.sequence,
                    zone: (self.local_offset)(),
                    day: format!("{:04}-{:02}-{:02}", day / 10000, day / 100 % 100, day % 100),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
    }
    pub fn action(&mut self, t: Moment, h: Gesture) {
        *self
            .select(t)
            .hits
            .entry((h.id, h.side, h.binding))
            .or_default() += 1;
    }
    pub fn injected(&mut self, t: Moment, n: i64) {
        if n > 0 {
            self.select(t).batch.injected += n;
        }
    }
    pub fn key(&mut self, t: Moment, name: &str, key: &str, label: &str, repeat: bool) {
        let b = &mut self.select(t).batch;
        if repeat {
            b.repeats += 1;
            return;
        }
        increment(&mut b.physical, key);
        increment(&mut b.keys, label);
        b.hour_keys[t.hour] += 1;
        let a = app(b, name);
        increment(&mut a.physical, key);
        increment(&mut a.keys, label);
        let pk = peak(&mut self.keys, t.ms);
        let b = &mut self.days.get_mut(&t.date).unwrap().batch;
        b.peak_kps = b.peak_kps.max(pk);
    }
    pub fn edge(&mut self, t: Moment, app: &str, engine: &Engine, key: Physical, down: bool) {
        let idx = key.slot();
        if idx >= self.held.len() {
            return;
        }
        // The shortcut engine can clear a missed modifier release on a
        // witnessed key-up. Do not classify the next press as auto-repeat.
        let repeated = std::mem::replace(&mut self.held[idx], down)
            && (!matches!(idx, 91 | 92 | 160..=165) || engine.down(key.vk));
        if down && repeated {
            self.select(t).batch.repeats += 1;
        } else if down {
            // The input thread owns these buffers. Only the first occurrence of
            // a new string in a counter needs to acquire its own copy.
            let (mut name, mut chord) = std::mem::take(&mut self.text);
            let physical = key.name_in(&mut name, engine.modes.split);
            let label = engine.label_in(physical, key.vk, &mut chord);
            self.key(t, app, physical, label, false);
            self.text = (name, chord);
        }
    }
    pub fn click(&mut self, t: Moment, name: &str, button: usize) {
        if button >= 5 {
            return;
        }
        let b = &mut self.select(t).batch;
        b.clicks[button] += 1;
        b.hour_clicks[t.hour] += 1;
        app(b, name).clicks[button] += 1;
        let pk = peak(&mut self.clicks, t.ms);
        let b = &mut self.days.get_mut(&t.date).unwrap().batch;
        b.peak_cps = b.peak_cps.max(pk);
    }
    pub fn wheel(&mut self, t: Moment, name: &str, steps: f64) {
        if steps != 0.0 && steps.is_finite() {
            let b = &mut self.select(t).batch;
            b.scroll += steps.abs();
            app(b, name).scroll += steps.abs();
        }
    }
    pub fn travel(&mut self, t: Moment, d: f64) {
        if d > 0.0 && d <= 250.0 {
            if self.distance == 0.0 || t.date != self.latest {
                self.select(t);
            }
            self.distance += d;
        }
    }
    pub fn motion(&mut self, t: Moment, x: i32, y: i32) {
        if let Some((ox, oy)) = self.last_position.replace((x, y)) {
            let dx = x as f64 - ox as f64;
            let dy = y as f64 - oy as f64;
            self.travel(t, (dx * dx + dy * dy).sqrt());
        }
    }
    pub fn reset(&mut self) {
        self.keys.clear();
        self.clicks.clear();
        self.forget_keyboard();
        self.forget_position();
    }
    // Keep accumulated counts, sliding peaks and batches when a hook restarts.
    pub fn forget_keyboard(&mut self) {
        self.held.fill(false);
    }
    pub fn forget_position(&mut self) {
        self.last_position = None;
    }
    fn commit_motion(&mut self) {
        if self.distance > 0.0 {
            // travel opens the bucket on the first valid movement after each
            // checkpoint. No position or event stream is retained.
            if let Some(day) = self.days.get_mut(&self.latest) {
                day.batch.distance += std::mem::take(&mut self.distance);
            }
        }
    }
    pub fn drain(&mut self) -> Vec<Batch> {
        self.commit_motion();
        std::mem::take(&mut self.days)
            .into_values()
            .map(|bucket| {
                let mut batch = bucket.batch;
                batch.actions = bucket
                    .hits
                    .into_iter()
                    .map(|((id, side, binding), count)| Hit {
                        id,
                        side,
                        binding: binding.to_owned(),
                        count,
                    })
                    .collect();
                batch
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Physical {
    pub vk: u16,
    pub scan: u32,
    pub extended: bool,
}
impl Physical {
    fn normalized(self) -> u16 {
        if self.vk == 13 && self.extended {
            return 256;
        }
        if self.vk == 16 {
            return if self.scan == 0x36 { 161 } else { 160 };
        }
        if self.vk == 17 {
            return 162 + u16::from(self.extended);
        }
        if self.vk == 18 {
            return 164 + u16::from(self.extended);
        }
        if !self.extended && matches!(self.vk, 12 | 33..=40 | 45 | 46) {
            return match self.scan {
                0x47 => 103,
                0x48 => 104,
                0x49 => 105,
                0x4b => 100,
                0x4c => 101,
                0x4d => 102,
                0x4f => 97,
                0x50 => 98,
                0x51 => 99,
                0x52 => 96,
                0x53 => 110,
                _ => self.vk,
            };
        }
        self.vk
    }
    fn slot(self) -> usize {
        self.normalized() as usize
    }
    pub fn name(self) -> String {
        self.name_in(&mut String::new(), false).to_owned()
    }
    fn name_in(self, buf: &mut String, split: bool) -> &str {
        use std::fmt::Write as _;
        let vk = self.normalized();
        buf.clear();
        match vk {
            8 if !split => "Backspace",
            8 => "BackspaceRightB",
            9 => "Tab",
            13 => "Enter",
            19 => "Pause",
            20 => "CapsLock",
            27 => "Esc",
            32 => "Space",
            33 => "PageUp",
            34 => "PageDown",
            35 => "End",
            36 => "Home",
            37 => "Left",
            38 => "Up",
            39 => "Right",
            40 => "Down",
            44 => "PrintScreen",
            45 => "Insert",
            46 => "Delete",
            48..=57 | 65..=90 => {
                buf.push(vk as u8 as char);
                buf
            }
            91 => "LWin",
            92 => "RWin",
            93 => "Apps",
            96..=105 => {
                let _ = write!(buf, "Num{}", vk - 96);
                buf
            }
            106 => "Num*",
            107 => "Num+",
            109 => "Num-",
            110 => "Num.",
            111 => "Num/",
            125 if split => "BackspaceUpper",
            126 if split => "BackspaceLeft",
            112..=135 => {
                let _ = write!(buf, "F{}", vk - 111);
                buf
            }
            144 => "NumLock",
            145 => "ScrollLock",
            160 => "LShift",
            161 => "RShift",
            162 => "LCtrl",
            163 => "RCtrl",
            164 => "LAlt",
            165 => "RAlt",
            173 => "VolumeMute",
            174 => "VolumeDown",
            175 => "VolumeUp",
            176 => "NextTrack",
            177 => "PreviousTrack",
            178 => "Stop",
            179 => "PlayPause",
            186 => ";",
            187 => "=",
            188 => ",",
            189 => "-",
            190 => ".",
            191 => "/",
            192 => "\x60",
            219 => "[",
            220 => "\\",
            221 => "]",
            222 => "'",
            256 => "NumEnter",
            _ => {
                let _ = write!(buf, "Key{vk}");
                buf
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_offset_is_sampled_only_when_a_bucket_opens() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let mut totals = Totals::new("test".into(), || {
            match CALLS.fetch_add(1, Ordering::Relaxed) {
                0 => "+08:00".into(),
                1 => "+09:00".into(),
                _ => panic!("clock read on a repeated event"),
            }
        });
        for date in [20261214, 20261214, 20261215] {
            totals.injected(
                Moment {
                    date,
                    hour: 0,
                    ms: 0,
                },
                1,
            );
        }
        let batches = totals.drain();
        assert_eq!(batches.len(), 2);
        assert_eq!(
            (batches[0].zone.as_str(), batches[0].injected),
            ("+08:00", 2)
        );
        assert_eq!(
            (batches[1].zone.as_str(), batches[1].injected),
            ("+09:00", 1)
        );
    }

    #[test]
    fn hook_gap_preserves_counts_and_the_other_device() {
        let mut totals = Totals::new("session".into(), String::new);
        let engine = Engine::for_split(Default::default());
        let t = Moment {
            date: 20261214,
            hour: 6,
            ms: 4,
        };
        let a = Physical {
            vk: 65,
            scan: 30,
            extended: false,
        };
        totals.edge(t, "fixture", &engine, a, true);
        totals.motion(t, 30, 40);
        totals.forget_keyboard();
        totals.motion(t, 33, 44);
        totals.edge(t, "fixture", &engine, a, true);
        totals.forget_position();
        totals.edge(t, "fixture", &engine, a, true);
        totals.motion(t, 63, 84);
        let b = totals.drain().pop().unwrap();
        assert_eq!((b.physical["A"], b.repeats, b.hour_keys[6]), (2, 1, 2));
        assert_eq!(b.distance, 5.);
        assert_eq!(b.peak_kps, 2);
    }
    #[test]
    fn recovered_modifier_is_counted_again() {
        let now = Moment {
            date: 20000229,
            hour: 10,
            ms: 300,
        };
        for vk in [91, 92, 160, 161, 162, 163, 164, 165] {
            let mut e = Engine::for_split(Default::default());
            let mut t = Totals::new("test".into(), String::new);
            let k = Physical {
                vk,
                scan: 0,
                extended: false,
            };
            for _ in 0..2 {
                t.edge(now, "test", &e, k, true);
                e.edge(vk, true);
            }
            e.recover_modifiers(72, |k| k == 72);
            assert!(!e.down(vk));
            t.edge(now, "test", &e, k, true);
            let day = t.drain().pop().unwrap();
            assert_eq!((day.repeats, day.hour_keys[10]), (1, 2));
        }
    }
    #[test]
    fn midnight_repeats_and_peaks() {
        let a = Moment {
            date: 20261210,
            hour: 23,
            ms: 1000,
        };
        let b = Moment {
            date: 20261211,
            hour: 0,
            ms: 1050,
        };
        let mut t = Totals::new("test".into(), String::new);
        let mut e = Engine::for_split(Default::default());
        for k in [162, 67, 67] {
            t.edge(
                a,
                "a",
                &e,
                Physical {
                    vk: k,
                    scan: 0,
                    extended: false,
                },
                true,
            );
            e.edge(k, true);
        }
        t.click(a, "b", 3);
        t.click(a, "a", 4);
        t.wheel(a, "a", -0.25);
        t.wheel(a, "b", 1.0);
        t.motion(a, 0, 0);
        t.motion(a, 3, 4);
        t.motion(a, 1000, 1000);
        t.injected(a, 3);
        t.key(b, "a", "X", "X", false);
        let days = t.drain();
        assert_eq!(days.len(), 2);
        let d = &days[0];
        assert_eq!(
            (
                d.keys["Ctrl+C"],
                d.physical["C"],
                d.hour_keys[23],
                d.repeats,
                d.injected
            ),
            (1, 1, 2, 1, 3)
        );
        assert_eq!(
            (d.clicks, d.peak_cps, d.peak_kps, d.hour_clicks[23]),
            ([0, 0, 0, 1, 1], 2, 2, 2)
        );
        assert_eq!((d.distance, d.scroll), (5., 1.25));
        assert_eq!(days[1].peak_kps, 1);
        t.key(b, "a", "X", "X", false);
        let next = t.drain();
        assert_eq!((next[0].sequence, next[0].peak_kps), (3, 2));
        t.reset();
        t.key(b, "a", "X", "X", false);
        assert_eq!(t.drain()[0].peak_kps, 1);
    }
    #[test]
    fn distance_is_folded_once_per_day_and_checkpoint() {
        let mut totals = Totals::new("session".into(), String::new);
        let a = Moment {
            date: 20261231,
            hour: 23,
            ms: 100,
        };
        let b = Moment {
            date: 20270101,
            hour: 0,
            ms: 101,
        };
        for x in 0..=1000 {
            totals.motion(a, x, 0);
        }
        totals.motion(b, 1003, 4);
        totals.forget_position();
        assert_eq!(
            totals
                .drain()
                .iter()
                .map(|b| b.distance)
                .collect::<Vec<_>>(),
            [1000., 5.]
        );
        totals.motion(b, 0, 0);
        assert!(totals.drain().is_empty());
        totals.motion(b, 0, 10);
        assert_eq!(totals.drain()[0].distance, 10.);
        assert!(totals.drain().is_empty());
    }

    #[test]
    fn keypad_and_custom_firmware() {
        for (vk, expected) in [
            (8, "BackspaceRightB"),
            (125, "BackspaceUpper"),
            (126, "BackspaceLeft"),
        ] {
            let physical = Physical {
                vk,
                scan: 0,
                extended: false,
            };
            assert_eq!(physical.name_in(&mut String::new(), true), expected);
        }
        for (vk, scan, extended, name) in [
            (13, 28, true, "NumEnter"),
            (35, 0x4f, false, "Num1"),
            (35, 0x4f, true, "End"),
            (8, 0, false, "Backspace"),
            (125, 0, false, "F14"),
            (126, 0, false, "F15"),
            (124, 0, false, "F13"),
            (16, 0x36, false, "RShift"),
        ] {
            assert_eq!(Physical { vk, scan, extended }.name(), name);
        }
    }
}
