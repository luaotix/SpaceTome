//! Executable icons belong to one window. The worker never receives a HWND.
//! A closed window drops its channels and cannot post to a later instance.
use space_platform::window::FileIcon;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
};

pub(super) type Ready = HashMap<String, Option<FileIcon>>;
const IN_FLIGHT: usize = 16;
const CACHE: usize = 192;

struct Loader {
    jobs: SyncSender<String>,
    replies: Receiver<(String, Option<FileIcon>)>,
}

impl Loader {
    fn start() -> Option<Self> {
        let (jobs, input) = mpsc::sync_channel::<String>(IN_FLIGHT);
        let (output, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("SpaceLayout icons".into())
            .spawn(move || {
                while let Ok(path) = input.recv() {
                    let icon = FileIcon::load(Path::new(&path));
                    if output.send((path, icon)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { jobs, replies })
    }
}

#[derive(Default)]
pub(super) struct Icons {
    pub ready: Ready,
    loader: Option<Loader>,
    pending: HashSet<String>,
    unavailable: bool,
}

// The same private HICON can be drawn at different sizes. A failed lookup
// uses the original glyph fallback for the rest of this cache entry's life.
impl Icons {
    pub fn schedule(&mut self, visible: &[String]) -> bool {
        if self.unavailable {
            return false;
        }
        for path in visible {
            if self.pending.len() == IN_FLIGHT {
                break;
            }
            if self.ready.contains_key(path) || self.pending.contains(path) {
                continue;
            }
            if self.loader.is_none() {
                self.loader = Loader::start();
            }
            let Some(loader) = &self.loader else {
                self.unavailable = true;
                return false;
            };
            match loader.jobs.try_send(path.clone()) {
                Ok(()) => {
                    self.pending.insert(path.clone());
                }
                Err(TrySendError::Full(_)) => break,
                Err(TrySendError::Disconnected(_)) => {
                    self.unavailable = true;
                    self.pending.clear();
                    return false;
                }
            }
        }
        !self.pending.is_empty()
    }

    pub fn collect(&mut self, visible: &[String]) -> bool {
        let Some(loader) = &self.loader else {
            return false;
        };
        let mut changed = false;
        loop {
            let (path, icon) = match loader.replies.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.unavailable = true;
                    self.pending.clear();
                    break;
                }
            };
            if self.pending.remove(&path) && visible.contains(&path) {
                changed |= icon.is_some();
                self.ready.insert(path, icon);
            }
        }
        if self.ready.len() > CACHE {
            self.ready.retain(|path, _| visible.contains(path));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requests_are_bounded_and_stale_replies_stay_with_their_owner() {
        let (jobs, input) = mpsc::sync_channel(IN_FLIGHT);
        let (output, replies) = mpsc::channel();
        let mut cache = Icons {
            loader: Some(Loader { jobs, replies }),
            ..Default::default()
        };
        let paths: Vec<_> = (0..50).map(|i| format!(r"C:\Fixture\{i}.exe")).collect();
        assert!(cache.schedule(&paths));
        assert!(cache.schedule(&paths));
        assert_eq!(input.try_iter().count(), IN_FLIGHT);
        for p in &paths[..IN_FLIGHT] {
            output.send((p.clone(), None)).ok().unwrap();
        }
        assert!(!cache.collect(&paths[1..]));
        assert!(!cache.ready.contains_key(&paths[0]));
        assert_eq!(cache.ready.len(), IN_FLIGHT - 1);
        assert!(!cache.schedule(&paths[1..IN_FLIGHT]));
        assert!(cache.schedule(&paths));
        assert_eq!(input.try_iter().count(), IN_FLIGHT);
        drop(cache);
        assert!(output.send((paths[0].clone(), None)).is_err());
        let mut other = Icons::default();
        assert!(!other.collect(&paths));
        assert!(other.ready.is_empty());
    }
}
