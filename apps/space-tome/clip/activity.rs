//! Only the clipboard worker reduces events. No clipboard read on the input
//! thread, no sampling, and no correlation of individual copies with pastes.
use super::{
    native,
    worker::{Job, Queue},
};
use chrono::{Local, TimeZone, Timelike};
use space_core::{
    clip::Shelf,
    clipboard_stats::{Content, Day},
    stats::Batch,
};
use space_storage::delivery;
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::HWND;

const INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Via {
    History,
    Favorites,
    Slot,
    Shortcut,
    Inferred,
    Plain,
}
impl Via {
    pub fn shelf(s: &Shelf) -> Self {
        if s.collection() {
            Self::Favorites
        } else if *s == Shelf::Slots {
            Self::Slot
        } else {
            Self::History
        }
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Volume {
    pub characters: i64,
    pub images: i64,
    pub files: i64,
}

impl Volume {
    pub fn item(e: &space_core::clip::Entry) -> Self {
        use space_core::clip::Kind;
        let mut v = Self::default();
        match e.kind {
            Kind::Files => v.files = e.body.lines().count() as i64,
            Kind::Image => v.images = 1,
            Kind::Rich | Kind::Text => v.characters = e.body.chars().count() as i64,
            Kind::Link => {}
        }
        v
    }
}
pub(super) fn enabled() -> bool {
    super::active().is_some_and(|s| s.statistics)
}
pub(super) fn self_enabled(module: &str) -> bool {
    super::active().is_some_and(|s| s.statistics && !native::source::excluded(&s, module))
}
pub(super) fn app(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 1024
        || trimmed.encode_utf16().count() > 256
        || trimmed.contains(['/', '\\', ':'])
        || trimmed.chars().any(char::is_control)
    {
        "未知来源".into()
    } else {
        let key = space_core::clip::source_key(trimmed).to_lowercase();
        let app = match trimmed.split_once('|') {
            Some((_, label)) => format!("{key}|{label}"),
            None => key,
        };
        if app.encode_utf16().count() > 256 {
            "未知来源".into()
        } else {
            app
        }
    }
}

/// Called after the hook has returned. Read the sequence number only, never
/// open the clipboard. The worker accepts only a matching, permitted snapshot.
pub(crate) fn system_paste(target: HWND, inferred: bool) {
    let Ok(route) = super::ROUTE.try_read() else {
        return;
    };
    let Some(route) = route
        .as_ref()
        .filter(|r| r.settings.recording && r.settings.statistics)
    else {
        return;
    };
    crate::focus::with_app(target, |name| {
        if matches!(name, "" | "unknown" | "spacetome") || route.settings.excludes(name) {
            return;
        }
        let _ = route.queue.jobs.try_send(Job::SystemPaste {
            sequence: native::sequence(),
            target: native::Target::new(target),
            app: name.to_owned(),
            inferred,
            stamp: Local::now().timestamp_millis(),
        });
    });
}

#[derive(Default)]
pub(super) struct Book {
    session: String,
    number: i64,
    pending: BTreeMap<String, Day>,
    unstaged: Vec<Batch>,
    pub deadline: Option<Instant>,
    retry: bool,
    sending: Option<tokio::task::JoinHandle<()>>,
    pub current: Option<(u32, Content)>,
    // Statistics for a quick Ctrl+V can arrive before the 300 ms restoration
    // filter decides what to save. Keep only aggregate corrections until the
    // next checkpoint. Never extend the filter or read the clipboard again.
    resolving: BTreeMap<(u32, String, String), i64>,
    pub footer: Option<(String, [i64; 2])>,
    provisional: bool,
}

impl Book {
    fn event(&mut self, stamp: i64) -> (&mut Day, usize) {
        let t = Local
            .timestamp_millis_opt(stamp)
            .single()
            .unwrap_or_else(Local::now);
        let date = t.format("%Y-%m-%d").to_string();
        self.deadline
            .get_or_insert_with(|| Instant::now() + INTERVAL);
        (
            self.pending
                .entry(date.clone())
                .or_insert_with(|| Day::empty(date)),
            t.hour() as usize,
        )
    }
    // Snapshot this before reading Today. A commit can complete after the
    // database read but before its reply reaches the clipboard worker.
    pub fn checkpoint_pending(&self) -> bool {
        self.retry
            || !self.unstaged.is_empty()
            || self.sending.as_ref().is_some_and(|j| !j.is_finished())
    }
    pub fn seed(&mut self, date: String, mut counts: [i64; 2], provisional: bool) {
        if let Some(day) = self.pending.get(&date) {
            counts[0] += day.copy_hours.iter().sum::<i64>();
            counts[1] += day.paste_hours.iter().sum::<i64>();
        }
        self.provisional = provisional;
        self.footer = Some((date, counts));
    }
    pub fn reconcile(&mut self) -> bool {
        if !std::mem::take(&mut self.provisional) {
            return false;
        }
        self.footer = None;
        true
    }
    pub fn copy(&mut self, stamp: i64, source: &str, content: Content, v: Volume) {
        let (d, h) = self.event(stamp);
        d.copy_hours[h] += 1;
        d.apps.entry(app(source)).or_default().copies[content as usize] += 1;
        d.characters += v.characters;
        d.images += v.images;
        d.files += v.files;
        let date = d.date.clone();
        if let Some((_, n)) = self.footer.as_mut().filter(|f| f.0 == date) {
            n[0] += 1
        }
    }
    pub fn paste(
        &mut self,
        stamp: i64,
        target: &str,
        content: Content,
        via: Via,
        n: usize,
        plain: bool,
    ) {
        let (d, h) = self.event(stamp);
        d.paste_hours[h] += 1;
        d.apps.entry(app(target)).or_default().pastes[content as usize] += 1;
        d.plain += i64::from(plain);
        d.batches += i64::from(n > 1);
        d.taken += n as i64;
        match via {
            Via::History => d.history += 1,
            Via::Favorites => d.favorites += 1,
            Via::Slot => d.slots += 1,
            Via::Inferred => d.inferred += 1,
            Via::Shortcut | Via::Plain => {}
        }
        let date = d.date.clone();
        if let Some((_, counts)) = self.footer.as_mut().filter(|f| f.0 == date) {
            counts[1] += 1
        }
    }
    pub fn dropped(&mut self, stamp: i64, n: usize) {
        let (d, _) = self.event(stamp);
        d.drops += 1;
        d.taken += n as i64;
    }
    pub fn classify(&mut self, token: u32, content: Content) {
        if self.current.is_some_and(|(id, _)| id == token) {
            self.current = Some((token, content));
        }
        self.resolving.retain(|(seq, date, name), count| {
            if token != *seq {
                return true;
            }
            if let Some(a) = self
                .pending
                .get_mut(date)
                .and_then(|day| day.apps.get_mut(name))
            {
                a.pastes[Content::Unknown as usize] -= *count;
                a.pastes[content as usize] += *count;
            }
            false
        });
    }
    pub fn by_key(&mut self, seq: u32, target: &str, stamp: i64, inferred: bool) {
        if let Some((_, kind)) = self.current.filter(|(id, _)| *id == seq && seq != 0) {
            if kind == Content::Unknown && self.resolving.len() < 32 {
                let date = Local
                    .timestamp_millis_opt(stamp)
                    .single()
                    .unwrap_or_else(Local::now)
                    .format("%Y-%m-%d")
                    .to_string();
                *self.resolving.entry((seq, date, app(target))).or_default() += 1;
            }
            self.paste(
                stamp,
                target,
                kind,
                if inferred {
                    Via::Inferred
                } else {
                    Via::Shortcut
                },
                0,
                false,
            );
        }
    }
    pub fn published(&mut self, content: Content, volume: Volume) {
        if !self_enabled(native::source::CLIP) {
            return;
        }
        let Some(seq) = Self::published_sequence() else {
            return;
        };
        self.current = Some((seq, content));
        self.copy(
            Local::now().timestamp_millis(),
            native::source::CLIP,
            content,
            volume,
        );
    }
    fn published_sequence() -> Option<u32> {
        // Read the sequence first. A competing owner may take over between
        // calls. Do not attribute its later sequence to SpaceTome.
        let seq = native::sequence();
        (seq != 0 && native::published_here()).then_some(seq)
    }

    pub fn restored(&mut self, expected: u32) {
        // A private paste or "store selection" restores the same contents,
        // but Windows gives the clipboard a new sequence number. Never
        // attach a known kind to a newer copy made by another application.
        if let Some((id, _)) = self.current.as_mut().filter(|(id, _)| *id == expected) {
            if let Some(restored) = Self::published_sequence() {
                *id = restored;
            }
        }
    }
    pub fn delivered(
        &mut self,
        target: native::Target,
        content: Content,
        via: Via,
        n: usize,
        plain: bool,
    ) {
        let Some(prefs) = super::active().filter(|p| p.statistics) else {
            return;
        };
        let Some(name) = target.application(&prefs, None) else {
            return;
        };
        self.paste(
            Local::now().timestamp_millis(),
            &name,
            content,
            via,
            n,
            plain,
        );
    }
    fn stage(&mut self, profile: &Path) -> anyhow::Result<()> {
        if !self.unstaged.is_empty() {
            delivery::stage(profile, &self.unstaged)?;
            self.unstaged.clear();
        }
        if self.pending.is_empty() {
            return Ok(());
        }
        if self.session.is_empty() {
            self.session = space_platform::random_id()?;
        }
        self.resolving.clear();
        for (day, activity) in std::mem::take(&mut self.pending) {
            self.number += 1;
            self.unstaged.push(Batch {
                session: self.session.clone(),
                sequence: self.number,
                day,
                zone: space_keys::local_offset(),
                clipboard: Some(Box::new(activity)),
                ..Default::default()
            });
        }
        delivery::stage(profile, &self.unstaged)?;
        self.unstaged.clear();
        Ok(())
    }
    pub fn failed(&mut self) {
        self.retry = true;
        self.provisional |= self.footer.is_some();
        self.deadline
            .get_or_insert_with(|| Instant::now() + INTERVAL);
    }
    pub fn checkpoint(&mut self, root: &Path, queue: &Queue, wait: bool) {
        if self.deadline.take().is_none() && !wait {
            return;
        }
        if self.pending.is_empty() && self.unstaged.is_empty() && !self.retry && !wait {
            return;
        }
        if self.stage(root).is_err() {
            if !self.retry {
                queue
                    .post
                    .notify(super::worker::Notice::Error("剪贴板统计暂存失败，将重试"));
            }
            self.failed();
            return;
        }
        self.retry = false;
        let Some(rt) = crate::service::module_runtime() else {
            self.failed();
            return;
        };
        if !wait && self.sending.as_ref().is_some_and(|job| !job.is_finished()) {
            self.failed();
            return;
        }
        let root = root.to_owned();
        let queue = queue.clone();
        let deliver = move || async move {
            // Malformed retained files stay on disk for diagnosis, but must
            // not start an endless timer when no new operations are arriving.
            let sent = space_transport::drain_pending(&root).await;
            queue.settled(sent.is_ok());
        };
        if wait {
            if rt
                .block_on(async {
                    tokio::time::timeout(Duration::from_millis(550), deliver()).await
                })
                .is_err()
            {
                self.failed();
            }
        } else {
            self.sending = Some(rt.spawn(deliver()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_while_a_checkpoint_is_pending_reconciles_only_once() {
        let mut book = Book::default();
        let date = Local::now().format("%Y-%m-%d").to_string();
        book.failed();
        let reading = book.checkpoint_pending();
        assert!(reading);
        // Delivery finished between taking a snapshot and receiving it.
        book.retry = false;
        book.seed(date.clone(), [7, 2], reading);
        assert!(book.reconcile());
        assert!(!book.reconcile());
        book.copy(
            Local::now().timestamp_millis(),
            "demo",
            Content::Text,
            Volume::default(),
        );
        book.seed(date, [8, 2], book.checkpoint_pending());
        assert_eq!(book.footer.as_ref().unwrap().1, [9, 2]);
        assert!(!book.reconcile());
        book.failed();
        assert!(book.reconcile());
    }
    #[test]
    fn bursts_share_one_checkpoint_and_have_bounded_state() {
        let mut book = Book::default();
        let t = Local::now().timestamp_millis();
        book.current = Some((17, Content::Text));
        let start = Instant::now();
        for _ in 0..10000 {
            book.copy(
                t,
                "Editor",
                Content::Text,
                Volume {
                    characters: 36,
                    ..Default::default()
                },
            );
            book.by_key(17, "Browser", t, true);
        }
        let elapsed = start.elapsed();
        assert!(book.deadline.is_some() && book.sending.is_none() && book.unstaged.is_empty());
        assert_eq!(book.pending.len(), 1);
        let d = book.pending.values().next().unwrap();
        d.validate().unwrap();
        assert_eq!(d.apps.len(), 2);
        assert_eq!((d.characters, d.inferred), (360000, 10000));
        println!("clipboard accounting (memory only): 20000 events in {:?}, {} ns/event, {} bytes of day JSON",elapsed,elapsed.as_nanos()/20000,serde_json::to_vec(d).unwrap().len());
    }
    #[test]
    fn a_fast_paste_is_reclassified_once_even_if_the_next_copy_arrived() {
        let t = Local::now().timestamp_millis();
        let mut b = Book::default();
        b.current = Some((11, Content::Unknown));
        b.by_key(11, "Editor", t, true);
        b.by_key(11, "editor", t, true);
        b.current = Some((13, Content::Unknown));
        b.by_key(13, "Editor", t, true);
        b.classify(11, Content::Image);
        b.classify(11, Content::Image);
        assert_eq!(b.current, Some((13, Content::Unknown)));
        let d = b.pending.values().next().unwrap();
        assert_eq!(d.apps["editor"].pastes, [0, 2, 0, 0, 0, 1]);
        assert_eq!(d.inferred, 3);
        d.validate().unwrap();
    }
    #[test]
    fn drag_keeps_the_completion_date_without_adding_a_paste() {
        let mut b = Book::default();
        let t = Local
            .with_ymd_and_hms(2025, 5, 6, 23, 59, 59)
            .single()
            .unwrap()
            .timestamp_millis();
        b.dropped(t, 3);
        b.by_key(0, "editor", t, true);
        let d = &b.pending["2025-05-06"];
        d.validate().unwrap();
        assert_eq!((d.drops, d.taken), (1, 3));
        assert!(d.apps.is_empty());
        assert_eq!(d.paste_hours, [0; 24]);
    }
    #[test]
    fn operation_and_volume_have_separate_denominators() {
        let t = Local::now().timestamp_millis();
        let mut b = Book::default();
        assert!(b.deadline.is_none());
        b.copy(
            t,
            "Explorer",
            Content::Files,
            Volume {
                files: 20,
                ..Default::default()
            },
        );
        let first = b.deadline;
        b.current = Some((41, Content::Files));
        b.by_key(42, "editor", t, true);
        b.by_key(41, "editor", t, true);
        b.paste(t, "Editor", Content::Mixed, Via::Favorites, 7, false);
        assert_eq!(b.deadline, first);
        let d = b.pending.values().next().unwrap();
        d.validate().unwrap();
        assert_eq!(d.copy_hours.iter().sum::<i64>(), 1);
        assert_eq!(d.apps["explorer"].copies[2], 1);
        assert_eq!(d.apps["editor"].pastes, [0, 0, 1, 0, 1, 0]);
        assert_eq!(
            (d.files, d.inferred, d.favorites, d.taken, d.batches),
            (20, 1, 1, 7, 1)
        );
    }
}
