//! The last accepted configuration is independent of speculative key presses.
use space_core::{
    engine::Modes,
    function_keys::{FunctionKeys, LiveKeys},
};
pub(crate) static FUNCTIONS: LiveKeys = LiveKeys::new();
pub(crate) fn read_functions(directory: &Path) -> Result<FunctionKeys, String> {
    let path = directory.join("functions.json");
    match space_storage::config::read(&path).map_err(|e| e.to_string())? {
        Some(data) => serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
            .ok()
            .and_then(FunctionKeys::from_file)
            .ok_or_else(|| "空格功能键配置无效，请检查个人设置和备份。原设置已保留。".into()),
        None => Ok(FunctionKeys::default()),
    }
}
use crate::{shortcuts, view::panel::launcher};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) struct HotkeySettings {
    directory: PathBuf,
    // Deny replacement of any component for the lifetime of the host.
    _guards: Vec<fs::File>,
    current: Modes,
}

impl HotkeySettings {
    pub(super) fn open(root: &Path) -> Result<Self, String> {
        Ok(Self {
            directory: root.join("Config/SpaceKeys"),
            _guards: guard_directories(root).map_err(|e| e.to_string())?,
            current: Modes::default(),
        })
    }

    pub(super) fn modes(&self) -> Modes {
        self.current
    }

    fn file_bindings(
        &self,
        unified: bool,
    ) -> Result<std::collections::BTreeMap<u8, shortcuts::Shortcut>, String> {
        if unified {
            return launcher::file_bindings(&self.directory.join("launcher.json"));
        }
        let mut keys = shortcuts::legacy(read_functions(&self.directory)?);
        for id in std::iter::once(0).chain(shortcuts::LOCAL) {
            keys.insert(id, shortcuts::default_key(id));
        }
        Ok(keys)
    }
    pub(super) fn publish_without_window(&self) -> Result<(), String> {
        let keys = self.file_bindings(space_storage::daily_mode())?;
        shortcuts::publish_without_window(shortcuts::for_keyboard(keys, self.current.split))
    }
    pub(super) fn reload_all(&mut self) -> Result<(), String> {
        let old = self.current;
        self.reload()?;
        let result = if launcher::hwnd() != 0 {
            launcher::refresh_bindings(self.current.split)
        } else {
            self.publish_without_window()
        };
        if result.is_err() {
            self.current = old;
        }
        result
    }
    pub(super) fn reload(&mut self) -> Result<(), String> {
        let modes = read_modes(&self.directory)?;

        let split = space_storage::keyboard::load(&self.directory)
            .map_err(|e| e.to_string())?
            .is_some();
        self.current = Modes { split, ..modes };
        if !split {
            self.current.third = false;
        }
        Ok(())
    }

    pub(super) fn save(&mut self, modes: Modes) -> Result<(), String> {
        write_modes(&self.directory, modes)?;
        self.current = modes;
        Ok(())
    }
}

fn guard_directories(root: &Path) -> std::io::Result<Vec<fs::File>> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut handles = Vec::new();
    let paths = if space_storage::bundle::active(root)? {
        vec![root.to_owned(), root.join(space_storage::bundle::DIR)]
    } else {
        vec![
            root.to_owned(),
            root.join("Config"),
            root.join("Config/SpaceKeys"),
        ]
    };
    for path in paths {
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let dir = fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let metadata = dir.metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(std::io::Error::other("设置目录不可使用链接。"));
        }
        handles.push(dir);
    }
    Ok(handles)
}
fn read_modes(directory: &Path) -> Result<Modes, String> {
    let path = directory.join("modes.json");
    match space_storage::config::read(&path).map_err(|e| e.to_string())? {
        Some(b) => {
            serde_json::from_slice(&b).map_err(|_| "键控模式配置格式错误，原设置已保留。".into())
        }
        None => Ok(Modes::default()),
    }
}
fn write_modes(directory: &Path, modes: Modes) -> Result<(), String> {
    let path = directory.join("modes.json");
    let raw = space_storage::config::read(&path).map_err(|e| e.to_string())?;
    if let Some(bytes) = &raw {
        serde_json::from_slice::<Modes>(bytes)
            .map_err(|_| "键控模式配置格式错误，原设置已保留。")?;
    }
    space_storage::config::write_checked(
        &path,
        &serde_json::to_vec(&modes).unwrap(),
        raw.as_deref(),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_do_not_require_a_launcher_and_unified_keys_win() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        fs::create_dir(&root).unwrap();
        let settings = HotkeySettings::open(&root).unwrap();
        let directory = &settings.directory;
        let legacy = directory.join("functions.json");
        let file = directory.join("launcher.json");
        fs::write(&legacy, br#"{"50":8}"#).unwrap();
        let expected = shortcuts::key(shortcuts::SPACE, 119);
        assert_eq!(settings.file_bindings(false).unwrap()[&50], expected);
        assert_eq!(settings.file_bindings(true).unwrap()[&50], expected);
        fs::write(&file, br#"{"ModuleKeys":{"50":{"Mods":16,"KeyCode":122}}}"#).unwrap();
        assert_eq!(
            settings.file_bindings(true).unwrap()[&50],
            shortcuts::key(shortcuts::SPACE, 122)
        );
        assert_eq!(settings.file_bindings(false).unwrap()[&50], expected);
        fs::write(&legacy, b"invalid").unwrap();
        assert!(settings.file_bindings(false).is_err());
        assert!(settings.file_bindings(true).is_ok());
        drop(settings);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejected_save_and_reload_preserve_last_accepted_modes() {
        let root = crate::test_output::root()
            .join(format!("settings-{}", space_platform::random_id().unwrap()));
        fs::create_dir_all(&root).unwrap();
        let mut settings = HotkeySettings::open(&root).unwrap();
        settings.reload().unwrap();
        assert_eq!(settings.modes(), Modes::default());

        let enabled = Modes {
            split: false,
            word: true,
            third: false,
        };
        settings.save(enabled).unwrap();
        let path = root.join("Config/SpaceKeys/modes.json");
        assert_eq!(
            serde_json::from_slice::<Modes>(&fs::read(&path).unwrap()).unwrap(),
            enabled
        );

        {
            let legacy = br#"{"word":true,"third":true}"#;
            fs::write(&path, legacy).unwrap();
            settings.reload().unwrap();
            assert_eq!(settings.modes(), enabled);
            assert_eq!(fs::read(&path).unwrap(), legacy);
            let folder = path.parent().unwrap();
            let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/examples/alice.json");
            space_storage::keyboard::select(folder, Some(&sample)).unwrap();
            settings.reload().unwrap();
            assert!(settings.modes().split);
            assert!(settings.modes().third);
            space_storage::keyboard::select(folder, None).unwrap();
            settings.reload().unwrap();
            assert_eq!(settings.modes(), enabled);
            assert_eq!(fs::read(&path).unwrap(), legacy);
            fs::remove_file(folder.join("keyboard.json")).unwrap();
        }
        fs::write(&path, b"invalid").unwrap();
        assert!(settings.reload().is_err());
        assert!(settings.save(Modes::default()).is_err());
        assert_eq!(settings.modes(), enabled);
        assert_eq!(fs::read(&path).unwrap(), b"invalid");
        drop(settings);
        fs::remove_file(path).unwrap();
        fs::remove_dir(root.join("Config/SpaceKeys")).unwrap();
        fs::remove_dir(root.join("Config")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
