//! All paths are derived from the isolated application directory. Content is
//! never written when a file is merely opened, scrolled or switched.
use super::workspace::{fixed, title, Session};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::SystemTime,
};

pub fn filename(input: &str) -> Result<String, String> {
    let name = input.trim();
    let stem = if name.to_ascii_lowercase().ends_with(".md") {
        title(name)
    } else {
        name
    };
    let base = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if stem.is_empty()
        || stem.ends_with([' ', '.'])
        || stem.encode_utf16().count() > 160
        || stem
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        || matches!(
            base.as_str(),
            "" | "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.chars().count() == 4
            && base.ends_with(|c: char| c.is_numeric()))
    {
        return Err("请使用有效的便笺名称，不含路径或系统保留名称。".into());
    }
    Ok(format!("{stem}.md"))
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "拒绝访问链接、目录或无效路径")
}
fn inspect(p: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_attributes() & 0x400 != 0 => Err(invalid()),
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn directory(p: &Path) -> io::Result<()> {
    match inspect(p)? {
        Some(m) if m.is_dir() => Ok(()),
        Some(_) => Err(invalid()),
        None => fs::create_dir(p),
    }
}
#[derive(Clone)]
pub struct Store {
    pub data: PathBuf,
    pub session: PathBuf,
    pub trash: PathBuf,
}
impl Store {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        let packed = space_storage::bundle::active(&root)?;
        if packed {
            directory(&root.join("Runtime"))?;
        }
        for d in [
            "Data",
            "Data/SpaceNotes",
            "Data/SpaceNotes/Deleted",
            "Data/SpaceNotes/Drafts",
            "Config",
            "Config/SpaceNotes",
        ] {
            if !packed || !d.starts_with("Config") {
                directory(&root.join(d))?;
            }
        }
        Ok(Self {
            data: root.join("Data/SpaceNotes"),
            session: root.join("Config/SpaceNotes/Session.json"),
            trash: root.join("Data/SpaceNotes/Deleted"),
        })
    }
    pub fn list(&self) -> io::Result<Vec<String>> {
        let mut names = vec![];
        for entry in fs::read_dir(&self.data)? {
            let entry = entry?;
            let path = entry.path();
            let Some(file) = path.file_name().and_then(|p| p.to_str()) else {
                continue;
            };
            if fixed(file) || !file.to_ascii_lowercase().ends_with(".md") || filename(file).is_err()
            {
                continue;
            }
            if inspect(&path)?.is_some_and(|m| m.is_file()) {
                names.push(file.to_string());
            }
        }
        names.sort_by_key(|s| s.to_lowercase());
        Ok(names)
    }
    pub fn path(&self, file: &str) -> PathBuf {
        debug_assert!(filename(file).is_ok() && file.to_ascii_lowercase().ends_with(".md"));
        self.data.join(file)
    }
    pub fn draft(&self, file: &str) -> io::Result<Option<String>> {
        let root = self.data.join("Drafts");
        directory(&root)?;
        let raw = bytes(&root.join(file))?;
        if raw.is_none() {
            Ok(None)
        } else {
            decode(&raw).map(Some)
        }
    }
    fn recoverable(&self, file: &str, data: Option<Vec<u8>>) -> io::Result<()> {
        if filename(file).is_err() {
            return Err(invalid());
        }
        let root = self.data.join("Drafts");
        directory(&root)?;
        let path = root.join(file);
        if let Some(data) = data {
            put(&path, &data, true)
        } else if inspect(&path)?.is_some() {
            fs::remove_file(&path)
        } else {
            Ok(())
        }
    }
    pub fn open_session(&self) -> io::Result<(Session, Option<Vec<u8>>)> {
        let expected = bytes(&self.session)?;
        let mut state = if let Some(data) = &expected {
            match serde_json::from_slice::<Session>(data){
                Ok(session) if session.supported_format()=>session,
                _=>return Err(io::Error::other("Session.json 损坏或不属于此版本，原文件已保留。请先检查便笺会话设置及上个版本。")),
            }
        } else {
            Session::default()
        };
        state.prune(&self.list()?);
        Ok((state, expected))
    }
    pub fn move_document(
        &self,
        file: &str,
        expected: &Option<Vec<u8>>,
        rename: Option<&str>,
    ) -> io::Result<()> {
        if fixed(file)
            || filename(file).is_err()
            || rename.is_some_and(|s| filename(s).is_err() || fixed(s))
        {
            return Err(invalid());
        }
        let from = self.path(file);
        if &bytes(&from)? != expected {
            return Err(io::Error::other("外部文件发生变化，原件保留。"));
        }
        let to = if let Some(name) = rename {
            self.path(name)
        } else {
            directory(&self.trash)?;
            let batch = self.trash.join(format!("{}-{}", stamp(), next_id()));
            fs::create_dir(&batch)?;
            batch.join(file)
        };
        if inspect(&to)?.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "名称已经存在。",
            ));
        }
        if expected.is_none() {
            return Ok(());
        }
        if fs::metadata(&from)?.permissions().readonly() {
            return Err(io::Error::other("文件只读。"));
        }
        let old_backup = backup(&from);
        let new_backup = backup(&to);
        let move_backup = inspect(&old_backup)?.is_some_and(|m| m.is_file());
        if move_backup && inspect(&new_backup)?.is_some() {
            return Err(io::Error::other("已有同名备份。"));
        }
        move_new(&from, &to)?;
        if move_backup {
            if let Err(e) = move_new(&old_backup, &new_backup) {
                move_new(&to, &from)?;
                return Err(e);
            }
        }
        Ok(())
    }
}
fn move_new(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileW(src: *const u16, dst: *const u16) -> i32;
    }
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    if unsafe { MoveFileW(wide(src).as_ptr(), wide(dst).as_ptr()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn next_id() -> u64 {
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}
fn backup(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}
pub fn bytes(p: &Path) -> io::Result<Option<Vec<u8>>> {
    if space_storage::bundle::contains_path(p)? {
        return space_storage::config::read(p);
    }
    if inspect(p)?.is_none() {
        return Ok(None);
    }
    let mut file = OpenOptions::new().read(true).share_mode(1 | 4).open(p)?;
    let mut data = vec![];
    file.read_to_end(&mut data)?;
    Ok(Some(data))
}
pub fn decode(raw: &Option<Vec<u8>>) -> io::Result<String> {
    let buf = raw.as_deref().unwrap_or_default();
    let text = std::str::from_utf8(buf.strip_prefix(b"\xef\xbb\xbf").unwrap_or(buf))
        .map_err(|_| io::Error::other("文件编码不是 UTF-8，未进行改写。"))?;
    if text.contains('\0') {
        return Err(io::Error::other("正文包含空字符，未进行改写。"));
    }
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}
pub fn encode(text: &str, old: &Option<Vec<u8>>) -> Vec<u8> {
    let raw = old.as_deref().unwrap_or_default();
    let mut v = if raw.starts_with(b"\xef\xbb\xbf") {
        b"\xef\xbb\xbf".to_vec()
    } else {
        vec![]
    };
    if raw.windows(2).any(|s| s == b"\r\n") {
        v.extend(text.replace('\n', "\r\n").as_bytes());
    } else {
        v.extend(text.as_bytes())
    }
    v
}
fn put(path: &Path, data: &[u8], replace: bool) -> io::Result<()> {
    if inspect(path)?.is_some_and(|m| m.permissions().readonly() || !m.is_file()) {
        return Err(invalid());
    }
    let tmp = path.with_extension(format!(
        "{}-{}-{}.tmp",
        std::process::id(),
        stamp(),
        next_id()
    ));
    let mut out = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        out.write_all(data)?;
        out.sync_all()?;
        drop(out);
        if replace {
            fs::rename(&tmp, path)
        } else {
            move_new(&tmp, path)
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
pub enum Outcome {
    Saved(Vec<u8>),
    Conflict(Option<Vec<u8>>),
    Error(String),
}
pub fn write_checked(
    path: &Path,
    expected: &Option<Vec<u8>>,
    data: Vec<u8>,
) -> io::Result<Outcome> {
    let current = bytes(path)?;
    if &current != expected {
        return Ok(Outcome::Conflict(current));
    }
    if space_storage::bundle::contains_path(path)? {
        if let Err(e) = space_storage::config::write_checked(path, &data, current.as_deref()) {
            let now = bytes(path)?;
            if now != current {
                return Ok(Outcome::Conflict(now));
            }
            return Err(e);
        }
        return Ok(Outcome::Saved(data));
    }
    if let Some(previous) = &current {
        if fs::metadata(path)?.permissions().readonly() {
            return Err(io::Error::other("文件只读。"));
        }
        put(&backup(path), previous, true)?;
        let now = bytes(path)?;
        if now != current {
            return Ok(Outcome::Conflict(now));
        }
    }
    put(path, &data, current.is_some())?;
    Ok(Outcome::Saved(data))
}
pub enum Request {
    Save(String, Option<Vec<u8>>, Vec<u8>),
    Session(Vec<u8>),
    Draft(String, Option<Vec<u8>>),
    Barrier(mpsc::Sender<()>),
    Stop,
}
pub struct Writer {
    pub queue: mpsc::Sender<Request>,
    pub replies: mpsc::Receiver<(String, Outcome)>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Writer {
    pub fn new(store: Store, mut expected: Option<Vec<u8>>) -> Self {
        let (tx, rx) = mpsc::channel();
        let (send, answers) = mpsc::channel();
        let thread = thread::spawn(move || {
            let mut session_paused = false;
            for request in rx {
                let (id, outcome) = match request {
                    Request::Save(name, before, text) => {
                        let state = write_checked(&store.path(&name), &before, text)
                            .unwrap_or_else(|e| Outcome::Error(e.to_string()));
                        (name, state)
                    }
                    Request::Session(data) => {
                        if session_paused || expected.as_ref() == Some(&data) {
                            continue;
                        }
                        match write_checked(&store.session, &expected, data) {
                            Ok(Outcome::Saved(data)) => {
                                expected = Some(data);
                                continue;
                            }
                            Ok(Outcome::Conflict(_)) => {
                                session_paused = true;
                                (String::new(),Outcome::Error("Session.json 已被外部修改。本次运行已暂停保存窗口与标签设置，正文仍可正常保存。".into()))
                            }
                            Err(e) => (String::new(), Outcome::Error(e.to_string())),
                            Ok(Outcome::Error(e)) => (String::new(), Outcome::Error(e)),
                        }
                    }
                    Request::Draft(file, data) => {
                        if let Err(e) = store.recoverable(&file, data) {
                            (String::new(), Outcome::Error(e.to_string()))
                        } else {
                            continue;
                        }
                    }
                    Request::Barrier(ready) => {
                        let _ = ready.send(());
                        continue;
                    }
                    Request::Stop => break,
                };
                if send.send((id, outcome)).is_err() {
                    break;
                }
            }
        });
        Self {
            queue: tx,
            replies: answers,
            thread: Some(thread),
        }
    }
    pub fn finish(&mut self) {
        let _ = self.queue.send(Request::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for name in [
            "../bad", "..", "x:name", "con.foo", "nul", "nUL.md", "COM1.txt", "foo.", "a/b", "",
        ] {
            assert!(filename(name).is_err(), "{name}")
        }
        assert_eq!(filename("正 文").unwrap(), "正 文.md");
        assert!(fixed("mAiN.MD"));
    }
    #[test]
    fn packed_session_and_plain_documents_remain_separate() -> io::Result<()> {
        let root = crate::test_output::root().join(format!("notes-{}", stamp()));
        let path = root.join("Config/SpaceNotes/Session.json");
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, b"{}")?;
        space_storage::bundle::consolidate(&root)?;
        fs::rename(root.join("Config"), root.join("before"))?;
        let db = Store::new(root.clone())?;
        let doc = db.path("note.md");
        let before = bytes(&db.session)?;
        assert_eq!(before.as_deref(), Some(b"{}".as_slice()));
        assert!(matches!(
            write_checked(&doc, &None, b"body".to_vec())?,
            Outcome::Saved(_)
        ));
        assert!(matches!(
            write_checked(&db.session, &before, b"{ }".to_vec())?,
            Outcome::Saved(_)
        ));
        assert!(matches!(
            write_checked(&db.session, &before, b"stale".to_vec())?,
            Outcome::Conflict(_)
        ));
        assert_eq!(bytes(&backup(&db.session))?, before);
        assert_eq!(fs::read(&doc)?, b"body");
        assert!(!root.join("Config").exists());
        Ok(())
    }
    #[test]
    fn roundtrip() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("Paper-test-{}-{}", std::process::id(), stamp()));
        fs::create_dir(&root).unwrap();
        let db = Store::new(root.clone()).unwrap();
        let path = db.path("a.md");
        assert!(matches!(
            write_checked(&path, &None, b"first".to_vec()).unwrap(),
            Outcome::Saved(_)
        ));
        let before = bytes(&path).unwrap();
        assert!(matches!(
            write_checked(&path, &None, vec![]).unwrap(),
            Outcome::Conflict(_)
        ));
        assert!(matches!(
            write_checked(&path, &before, b"last".to_vec()).unwrap(),
            Outcome::Saved(_)
        ));
        assert_eq!(bytes(&backup(&path)).unwrap(), before);
        assert!(db.move_document("a.md", &before, None).is_err());
        let b = bytes(&path).unwrap();
        db.move_document("a.md", &b, Some("b.md")).unwrap();
        db.move_document("b.md", &b, None).unwrap();
        assert!(!path.exists());
        assert!(db.list().unwrap().is_empty());
        assert_eq!(
            fs::read(
                fs::read_dir(db.trash)
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path()
                    .join("b.md")
            )
            .unwrap(),
            b"last"
        );
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn session_refuses_legacy_and_detects_changes() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("Paper-session-{}-{}", std::process::id(), stamp()));
        fs::create_dir(&root).unwrap();
        let store = Store::new(root.clone()).unwrap();
        let legacy = br#"{"workspaces":[],"version":1}"#;
        fs::write(&store.session, legacy).unwrap();
        assert!(store.open_session().is_err());
        assert_eq!(fs::read(&store.session).unwrap(), legacy);
        let original = serde_json::to_vec(&Session::default()).unwrap();
        fs::write(&store.session, &original).unwrap();
        let (mut session, expected) = store.open_session().unwrap();
        let mut writer = Writer::new(store.clone(), expected);
        session.active_tab = 1;
        let changed = serde_json::to_vec(&session).unwrap();
        writer
            .queue
            .send(Request::Session(changed.clone()))
            .unwrap();
        writer.finish();
        assert_eq!(fs::read(backup(&store.session)).unwrap(), original);
        assert_eq!(fs::read(&store.session).unwrap(), changed);
        let mut writer = Writer::new(store.clone(), Some(changed));
        fs::write(&store.session, legacy).unwrap();
        writer.queue.send(Request::Session(original)).unwrap();
        writer.finish();
        assert!(matches!(
            writer.replies.recv().unwrap().1,
            Outcome::Error(_)
        ));
        assert_eq!(fs::read(&store.session).unwrap(), legacy);
        let _ = fs::remove_dir_all(root);
    }
}
