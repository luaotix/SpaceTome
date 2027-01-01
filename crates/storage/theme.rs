//! Suite appearance is a small, independently replaceable snapshot. Loading or
//! watching it never rewrites the launcher, layout, note, or snippet preferences.
use crate::{checked_dir, config};
use space_theme::{Module, Resolved, Settings};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const CHANGED: u32 = 0x8000 + 619;
pub const FILE: &str = "Config/SpaceTome/theme.json";
pub struct Source {
    root: PathBuf,
    bytes: Option<Vec<u8>>,
    settings: Settings,
    pub failed: bool,
    _notify: Option<space_platform::change::Notify>,
}
fn prepare(root: &Path) -> io::Result<()> {
    checked_dir(root)?;
    if crate::bundle::active(root)? {
        return Ok(());
    }
    for rel in ["Config", "Config/SpaceTome"] {
        let dir = root.join(rel);
        match fs::create_dir(&dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => checked_dir(&dir)?,
        }
    }
    Ok(())
}
// Serialize the host and the layout shortcut's compare-and-replace for
// the same profile. A dropped process releases the name automatically.
fn writer_key(root: &Path) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut key = DefaultHasher::new();
    root.to_string_lossy()
        .replace('/', "\\")
        .trim_start_matches(r"\\?\")
        .trim_end_matches('\\')
        .to_uppercase()
        .hash(&mut key);
    format!(r"Local\SpaceTome.Appearance.{:016x}", key.finish())
}
fn save(root: &Path, bytes: &[u8], previous: Option<&[u8]>) -> io::Result<()> {
    let (_guard, busy) = space_platform::process::instance_lock(&writer_key(root))?;
    if busy {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    let mut delays = [4, 10, 24].into_iter();
    loop {
        let error = match config::write_checked(&root.join(FILE), bytes, previous) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        // A viewer may hold the destination briefly without SHARE_DELETE.
        // Retry only sharing/access errors, re-checking the original each time.
        if !matches!(error.raw_os_error(), Some(5 | 32)) {
            return Err(error);
        }
        let Some(ms) = delays.next() else {
            return Err(error);
        };
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}
fn legacy(root: &Path) -> Settings {
    let old = config::read(&root.join("Config/SpaceKeys/launcher.json"))
        .ok()
        .flatten()
        .and_then(|bytes| {
            serde_json::from_slice::<serde_json::Value>(config::json_bytes(&bytes)).ok()
        });
    let theme = old
        .as_ref()
        .and_then(|s| s.get("Theme"))
        .and_then(|v| v.as_str());
    let layout = config::read(&root.join("Config/SpaceLayout/theme"))
        .ok()
        .flatten()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    Settings::legacy(theme, layout.as_deref().map(str::trim))
}
impl Source {
    pub fn open(root: &Path, window: isize) -> Self {
        let notify = if window != 0 && prepare(root).is_ok() {
            let dir = if crate::bundle::active(root).unwrap_or(false) {
                root.join(crate::bundle::DIR)
            } else {
                root.join("Config/SpaceTome")
            };
            space_platform::change::Notify::start(&dir, window, CHANGED).ok()
        } else {
            None
        };
        let mut s = Self {
            root: root.into(),
            bytes: None,
            settings: Settings::default(),
            failed: false,
            _notify: notify,
        };
        s.failed = s.read(true).is_err();
        s
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn resolve(&self, module: Module) -> Resolved {
        self.settings.resolve(module)
    }
    fn read(&mut self, initial: bool) -> io::Result<bool> {
        let bytes = config::read(&self.root.join(FILE))?;
        if !initial && self.bytes == bytes {
            return Ok(false);
        }
        let next = match &bytes {
            Some(v) => {
                let settings: Settings = serde_json::from_slice(config::json_bytes(v))?;
                if !settings.valid() {
                    return Err(io::Error::other("主题配置无效"));
                }
                settings
            }
            None if initial => legacy(&self.root),
            None => return Err(io::Error::other("主题配置已移除")),
        };
        self.bytes = bytes;
        let changed = next != self.settings;
        self.settings = next;
        Ok(changed)
    }
    pub fn refresh(&mut self) -> bool {
        let result = self.read(false);
        self.failed = result.is_err();
        result.unwrap_or_default()
    }
    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        if self.failed {
            self.refresh();
        }
        if self.failed {
            return Err(io::Error::other("主题配置读取失败，已保留原文件"));
        }
        let mut next = self.settings.clone();
        change(&mut next);
        if !next.valid() {
            return Err(io::Error::other("主题设置无效"));
        }
        prepare(&self.root)?;
        let bytes = serde_json::to_vec_pretty(&next)?;
        save(&self.root, &bytes, self.bytes.as_deref())?;
        self.settings = next;
        self.bytes = Some(bytes);
        Ok(())
    }
}

/// Native utility windows use the same registration and live policy as custom panels.
pub fn form(root: &Path, h: isize, module: Module) -> space_platform::form::Binding {
    let mut source = Source::open(root, h);
    space_platform::form::bind(h, CHANGED, move || {
        source.refresh();
        let p = source.resolve(module).theme.palette;
        use space_theme::Finish;
        space_platform::form::Colors {
            dark: p.dark,
            motion: source.resolve(module).rim().level(),
            wash: p.surface(i32::MAX),
            relief: p.tactile().then(|| {
                [
                    Finish::Ivory,
                    Finish::Amber,
                    Finish::Mint,
                    Finish::Maple,
                    Finish::Brass,
                ]
                .map(|v| (v.mesh(), v.edges()))
            }),
            paper: p.paper,
            field: p.field,
            card: p.card,
            ink: p.ink,
            soft: p.soft,
            line: p.rim,
            strong: p.strong,
            selected: p.selected,
            hover: p.hover,
            danger: p.danger(0x9e4b35),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_preferences_preserve_module_overrides_across_other_changes() -> io::Result<()> {
        let root = crate::test_output::root().join(space_platform::random_id()?);
        fs::create_dir_all(root.join("Config/SpaceKeys"))?;
        fs::write(
            root.join("Config/SpaceKeys/launcher.json"),
            br#"{"Theme":"Mist"}"#,
        )?;
        crate::bundle::consolidate(&root)?;
        fs::rename(root.join("Config"), root.join("before"))?;
        let mut a = Source::open(&root, 0);
        let mut b = Source::open(&root, 0);
        assert_eq!(a.settings.theme, "Mist");
        a.update(|s| s.theme = "Glass".into())?;
        assert!(b.refresh());
        config::write(&root.join("Config/SpaceClip.json"), b"{}")?;
        assert!(!b.refresh());
        b.update(|s| s.follow(Module::Sound, false))?;
        assert!(a.refresh());
        a.update(|s| s.theme = "Nord".into())?;
        assert!(b.refresh());
        assert_eq!(b.resolve(Module::Sound).theme.id, "Glass");
        assert!(!root.join("Config").exists());
        Ok(())
    }
    #[test]
    fn independent_writers_and_damaged_files() -> io::Result<()> {
        let root = crate::test_output::root().join(space_platform::random_id()?);
        fs::create_dir_all(root.join("Config/SpaceKeys"))?;
        let launcher = root.join("Config/SpaceKeys/launcher.json");
        let bytes = br#"{"Theme":"Mist","History":["example"]}"#;
        fs::write(&launcher, bytes)?;
        let mut a = Source::open(&root, 0);
        let mut b = Source::open(&root, 0);
        assert_eq!(a.settings.theme, "Mist");
        let (guard, busy) = space_platform::process::instance_lock(&writer_key(&root))?;
        assert!(!busy);
        assert_eq!(
            a.update(|s| s.theme = "Glass".into()).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(!root.join(FILE).exists());
        drop(guard);
        a.update(|s| s.theme = "Glass".into())?;
        assert!(b.update(|s| s.theme = "Nord".into()).is_err());
        assert!(b.refresh());
        b.update(|s| s.follow(Module::Sound, false))?;
        assert!(a.refresh());
        a.update(|s| s.theme = "Nord".into())?;
        assert!(b.refresh());
        assert_eq!(b.resolve(Module::Sound).theme.id, "Glass");
        let file = root.join(FILE);
        fs::write(&file, b"{")?;
        assert!(!b.refresh() && b.failed);
        assert_eq!(b.settings.theme, "Nord");
        assert!(b.update(|s| s.modules.clear()).is_err());
        assert_eq!(fs::read(&file)?, b"{");
        assert_eq!(fs::read(&launcher)?, bytes);
        fs::remove_dir_all(root)
    }
}
