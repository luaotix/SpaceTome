//! Resolve application resources off both the window and Core Audio threads.
use super::*;
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
    UI::Shell::{PathIsNetworkPathW, SHLoadIndirectString},
};

#[derive(Hash, Eq, PartialEq, Clone)]
enum Key {
    Icon(PathBuf),
    Process(String, u32),
    Name(String),
}
enum Value {
    Icon(Arc<FileIcon>),
    Name(String),
}
type Reply = (Key, Option<Value>);

pub(in crate::view::panel) struct Cache {
    requests: mpsc::SyncSender<Key>,
    results: mpsc::Receiver<Reply>,
    // Pending and failed lookups both suppress further I/O for this popup.
    entries: HashMap<Key, Option<Value>>,
}

impl Cache {
    pub fn new() -> Self {
        Self::with_wake(None)
    }
    pub fn with_wake(wake: Option<(windows_sys::Win32::Foundation::HWND, u32)>) -> Self {
        let (requests, work) = mpsc::sync_channel(32);
        let (results, replies) = mpsc::channel();
        // A slow filesystem must never hold up closing SpaceSound. No audio
        // interfaces here. Stop at the first abandoned reply.
        let _ = std::thread::Builder::new()
            .name("SpaceTome app icons".into())
            .spawn(move || {
                unsafe {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                for key in work {
                    let value = resolve(&key);
                    if results.send((key, value)).is_err() {
                        break;
                    }
                    if let Some((h, msg)) = wake {
                        unsafe {
                            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h, msg, 0, 0);
                        }
                    }
                }
            });
        Self {
            requests,
            results: replies,
            entries: HashMap::new(),
        }
    }
    #[cfg(test)]
    pub(in crate::view::panel) fn with_queued_result() -> Self {
        let (requests, _) = mpsc::sync_channel(1);
        let (tx, results) = mpsc::channel();
        tx.send((
            Key::Name("fixture".into()),
            Some(Value::Name("ready".into())),
        ))
        .ok()
        .unwrap();
        Self {
            requests,
            results,
            entries: HashMap::new(),
        }
    }
    pub fn collect(&mut self) {
        for (key, value) in self.results.try_iter() {
            self.entries.insert(key, value);
        }
    }
    fn get(&mut self, key: Key) -> Option<&Value> {
        use std::collections::hash_map::Entry;
        match self.entries.entry(key) {
            Entry::Occupied(entry) => entry.into_mut().as_ref(),
            Entry::Vacant(entry) => {
                if self.requests.try_send(entry.key().clone()).is_ok() {
                    entry.insert(None);
                }
                None
            }
        }
    }
    pub fn icon(&mut self, session: &str, image: Option<&Path>) -> Option<Arc<FileIcon>> {
        let custom = (!session.is_empty()).then(|| Path::new(session));
        custom.into_iter().chain(image).find_map(|path| {
            match self.get(Key::Icon(path.to_owned())) {
                Some(Value::Icon(icon)) => Some(icon.clone()),
                _ => None,
            }
        })
    }
    pub fn process(&mut self, id: &str, pid: u32) -> Option<Arc<FileIcon>> {
        match self.get(Key::Process(id.into(), pid)) {
            Some(Value::Icon(icon)) => Some(icon.clone()),
            _ => None,
        }
    }
    pub fn name(&mut self, indirect: &str) -> Option<String> {
        match self.get(Key::Name(indirect.to_owned())) {
            Some(Value::Name(name)) => Some(name.clone()),
            _ => None,
        }
    }
}

// Never ask the shell to fetch arbitrary remote resources from session metadata.
fn local(resource: &str) -> Option<String> {
    let mut path = resource.trim_matches('"').to_owned();
    if path
        .get(..12)
        .is_some_and(|s| s.eq_ignore_ascii_case("%systemroot%"))
    {
        path.replace_range(..12, &std::env::var("SystemRoot").ok()?);
    }
    let bytes = path.as_bytes();
    if !matches!(bytes, [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..])
        || path.contains(['%', '\0', '"'])
        || !matches!(
            Path::new(&path)
                .extension()?
                .to_str()?
                .to_ascii_lowercase()
                .as_str(),
            "exe" | "dll" | "ico" | "mui"
        )
    {
        return None;
    }
    let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
    (unsafe { PathIsNetworkPathW(wide.as_ptr()) } == 0).then_some(path)
}
fn resolve(key: &Key) -> Option<Value> {
    match key {
        Key::Process(id, pid) => {
            let path = space_platform::process::image(*pid)?;
            if space_protocol::id(&path) != *id {
                return None;
            }
            resolve(&Key::Icon(path))
        }
        Key::Icon(path) => {
            FileIcon::load(Path::new(&local(path.to_str()?)?)).map(|i| Value::Icon(Arc::new(i)))
        }
        Key::Name(resource) => {
            let (path, index) = resource.strip_prefix('@')?.rsplit_once(',')?;
            let path = local(path)?;
            let id = index.trim().parse::<i32>().ok()?;
            let input: Vec<_> = format!("@{path},{id}").encode_utf16().chain([0]).collect();
            let mut out = [0u16; 512];
            if unsafe {
                SHLoadIndirectString(
                    input.as_ptr(),
                    out.as_mut_ptr(),
                    out.len() as u32,
                    std::ptr::null(),
                )
            } < 0
            {
                return None;
            }
            let name = String::from_utf16_lossy(&out[..out.iter().position(|c| *c == 0)?]);
            (!name.trim().is_empty() && !name.starts_with('@')).then_some(Value::Name(name))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_and_failed_requests_are_not_queued_again() {
        let (requests, work) = mpsc::sync_channel(1);
        let (reply, results) = mpsc::channel();
        let mut cache = Cache {
            requests,
            results,
            entries: HashMap::new(),
        };
        let exe = Path::new(r"C:\sample.exe");
        assert!(cache.icon("", Some(exe)).is_none());
        let first = work.try_recv().unwrap();
        assert!(cache.icon("", Some(exe)).is_none());
        assert!(work.try_recv().is_err());
        reply.send((first, None)).unwrap();
        cache.collect();
        assert!(cache.icon("", Some(exe)).is_none());
        assert!(work.try_recv().is_err());
    }

    #[test]
    fn full_queue_never_blocks_and_retries_later() {
        let (requests, work) = mpsc::sync_channel(1);
        let (_reply, results) = mpsc::channel();
        let mut cache = Cache {
            requests,
            results,
            entries: HashMap::new(),
        };
        cache.name("@first");
        cache.name("@second");
        assert_eq!(cache.entries.len(), 1);
        work.try_recv().unwrap();
        cache.name("@second");
        assert_eq!(cache.entries.len(), 2);
    }
    #[test]
    fn only_local_resource_paths_are_accepted() {
        assert!(local(r"\\server\share\app.exe").is_none());
        assert!(local(r"app.exe").is_none());
        assert!(local(r"%SystemRoot%\System32\shell32.dll").is_some());
    }
}
