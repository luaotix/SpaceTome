//! The installed host lives at the root, its peers under Modules/<name>. Standalone development binaries share one directory.
//! Resolve paths from the caller's executable, independent of the working directory.
use std::{
    io,
    path::{Path, PathBuf},
};

// Both new installs and upgrades consume the same ticket outside Profile.
// FirstRun exists only while SpaceData is staging a new profile.
pub const SETUP: &str = "SpaceTome.setup";
pub const SETUP_STAMP: &[u8] = b"SpaceTome / desktop package v1\n";
pub const INSTALLED: &str = ".spacetome-installed";
pub const FIRST_RUN: &str = "FirstRun";
pub const DAILY_MARKER: &str = ".space-rust-daily-v1";
pub const DAILY_STAMP: &[u8] = b"SpaceTome / installed Rust workspace v1\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    SpaceTome,
    SpaceNotes,
    SpaceLayout,
    SpaceData,
    SpaceMonitor,
}

impl Module {
    pub const ALL: [Self; 5] = [
        Self::SpaceTome,
        Self::SpaceNotes,
        Self::SpaceLayout,
        Self::SpaceData,
        Self::SpaceMonitor,
    ];

    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::SpaceTome => ("SpaceTome", "SpaceTome.exe"),
            Self::SpaceNotes => ("SpaceNotes", "SpaceNotes.exe"),
            Self::SpaceLayout => ("SpaceLayout", "SpaceLayout.exe"),
            Self::SpaceData => ("SpaceData", "SpaceData.exe"),
            Self::SpaceMonitor => ("SpaceMonitor", "SpaceMonitor.exe"),
        }
    }

    pub fn at(self, root: &Path) -> PathBuf {
        let (folder, file) = self.names();
        if self == Self::SpaceTome {
            root.join(file)
        } else {
            root.join("Modules").join(folder).join(file)
        }
    }

    pub fn checked(self, root: &Path) -> io::Result<PathBuf> {
        let path = self.at(root);
        if self != Self::SpaceTome {
            crate::checked_dir(&root.join("Modules"))?;
        }
        crate::checked_dir(path.parent().unwrap())?;
        crate::check_file(&path)?;
        Ok(path)
    }

    pub fn companion(self, caller: &Path) -> PathBuf {
        match root_for(caller) {
            Some(root) => self.at(root),
            None => caller.with_file_name(self.names().1),
        }
    }
}

/// Daily input uses case-insensitive process stems as keys. Keep the same
/// casing in new summaries as in the UI and the installed file names.
pub fn product_name(stem: &str) -> Option<&'static str> {
    if !stem.get(..5)?.eq_ignore_ascii_case("space") {
        return None;
    }
    Module::ALL
        .into_iter()
        .map(|item| item.names().0)
        .chain(["SpaceWindLink", "SpaceTransfer"])
        .find(|name| name.eq_ignore_ascii_case(stem))
}

fn named(p: &Path, name: &str) -> bool {
    p.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(name))
}

pub fn root_for(exe: &Path) -> Option<&Path> {
    let dir = exe.parent()?;
    if named(exe, "SpaceTome.exe") {
        // Recognize incomplete installs so the host can report the missing files.
        return ["Modules", crate::PROFILE_DIR, FIRST_RUN, SETUP, INSTALLED]
            .iter()
            .any(|name| !matches!(dir.join(name).try_exists(), Ok(false)))
            .then_some(dir);
    }
    let modules = dir.parent()?;
    if named(modules, "Modules")
        && Module::ALL.iter().any(|m| {
            let (folder, file) = m.names();
            named(dir, folder) && named(exe, file)
        })
    {
        modules.parent()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_and_standalone_modules_only_resolve_their_own_peers() {
        assert_eq!(product_name("spacemonitor"), Some("SpaceMonitor"));
        assert_eq!(product_name("spacewindlink"), Some("SpaceWindLink"));
        assert!(product_name("spaces").is_none());
        assert!(product_name("应用").is_none());
        let temp = std::env::temp_dir().join(format!("SpaceTome-paths-{}", std::process::id()));
        std::fs::create_dir(&temp).unwrap();
        let root = temp.as_path();
        let standalone = root.join("Development Binaries");
        assert_eq!(Module::SpaceTome.at(root), root.join("SpaceTome.exe"));
        assert!(root_for(&root.join("SpaceTome.exe")).is_none());
        std::fs::create_dir(root.join(FIRST_RUN)).unwrap();
        assert_eq!(root_for(&root.join("SpaceTome.exe")), Some(root));
        std::fs::remove_dir(root.join(FIRST_RUN)).unwrap();
        std::fs::create_dir(root.join("Modules")).unwrap();
        assert_eq!(root_for(&root.join("SPACETOME.EXE")), Some(root));
        for caller in Module::ALL {
            for target in Module::ALL {
                assert_eq!(target.companion(&caller.at(root)), target.at(root));
                assert_eq!(
                    target.companion(&standalone.join(caller.names().1)),
                    standalone.join(target.names().1)
                );
            }
        }
        assert_eq!(
            root_for(&root.join("MODULES/spacedata/sPACEdata.exe")),
            Some(root)
        );
        assert!(root_for(&root.join("Modules/SpaceNotes/SpaceData.exe")).is_none());
        assert!(root_for(&root.join("app/SpaceTome.exe")).is_none());
        std::fs::remove_dir(root.join("Modules")).unwrap();
        std::fs::create_dir(root.join("Profile")).unwrap();
        assert_eq!(root_for(&root.join("SpaceTome.exe")), Some(root));
        std::fs::remove_dir(root.join("Profile")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
