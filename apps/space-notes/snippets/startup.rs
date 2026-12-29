//! Forward requests to the owner of this profile before opening the library.
use super::*;
use space_core::snippets::{FAVORITES, NEW, SETTINGS};
use std::path::Path;

pub(super) struct Request {
    arg: Option<String>,
    id: Option<u32>,
    pub(super) intent: isize,
    pub(super) index_only: bool,
}
impl Request {
    pub(super) fn parse(arg: Option<std::ffi::OsString>) -> Result<Self, String> {
        let arg = arg
            .map(|s| s.into_string().map_err(|_| "文匣启动参数无效。"))
            .transpose()?;
        let id = arg
            .as_deref()
            .and_then(|v| v.strip_prefix(TAG_PREFIX))
            .map(|v| {
                v.parse::<u32>()
                    .ok()
                    .filter(|v| *v != 0)
                    .ok_or("文匣标签编号无效。")
            })
            .transpose()?;
        let intent = match arg.as_deref() {
            Some(NEW) => OPEN_NEW,
            Some(SETTINGS) => OPEN_SETTINGS,
            _ => isize::from(id.is_some()),
        };
        let index_only = !space_storage::daily_mode() && arg.as_deref() == Some("--trial-index");
        Ok(Self {
            arg,
            id,
            intent,
            index_only,
        })
    }
    pub(super) fn tab(&self, lib: &Library) -> Option<usize> {
        if let Some(id) = self.id {
            lib.tab_for(id)
        } else if self.arg.as_deref() == Some(FAVORITES) {
            Some(1)
        } else {
            self.arg.as_deref().and_then(|name| lib.resolve(name))
        }
    }
    fn message(&self, root: &Path) -> (usize, isize) {
        if let Some(id) = self.id {
            return (id as usize, 1);
        }
        match self.arg.as_deref() {
            None | Some(NEW | SETTINGS) => (0, self.intent),
            Some(FAVORITES) => (1, 0),
            Some(name) => {
                if let Some(tab) = SYSTEM.iter().position(|s| *s == name) {
                    return (tab, 0);
                }
                // Older command lines may supply a tag name rather than its id.
                space_storage::config::read(&root.join(INDEX))
                    .ok()
                    .flatten()
                    .and_then(|data| serde_json::from_slice::<Vec<Tag>>(json_data(&data)).ok())
                    .and_then(|tags| tags.into_iter().find(|t| t.id != 0 && t.name == name))
                    .map_or((0, 0), |tag| (tag.id as usize, 1))
            }
        }
    }
    pub(super) unsafe fn forward(
        &self,
        root: &Path,
        exe: &Path,
        class: &[u16],
        prop: &[u16],
    ) -> Result<(), String> {
        let (target, intent) = self.message(root);
        let path = exe.to_string_lossy().to_lowercase();
        for _ in 0..40 {
            let mut h = 0;
            loop {
                h = FindWindowExW(0, h, class.as_ptr(), null());
                if h == 0 {
                    break;
                }
                if GetPropW(h, prop.as_ptr()) == 0 {
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                let Some(_owner) = space_platform::process::Process::running_at(pid, &path) else {
                    continue;
                };
                AllowSetForegroundWindow(pid);
                if PostMessageW(h, OPEN, target, intent) == 0 {
                    return Err("无法唤回文匣。".into());
                }
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        Err("文匣正在启动或退出，请稍后再试。".into())
    }
}
#[test]
fn forward_without_reading_snippet_text() {
    use std::os::windows::ffi::OsStringExt;
    let parse = |t: &str| Request::parse(Some(t.into()));
    assert!(parse("--tag-id=0").is_err());
    assert!(parse("--tag-id=-1").is_err());
    assert!(Request::parse(Some(std::ffi::OsString::from_wide(&[0xd800]))).is_err());
    for (arg, expected) in [
        ("--tag-id=8", (8, 1)),
        (FAVORITES, (1, 0)),
        (SETTINGS, (0, OPEN_SETTINGS)),
        (NEW, (0, OPEN_NEW)),
        ("未分类", (2, 0)),
    ] {
        assert_eq!(parse(arg).unwrap().message(Path::new("")), expected);
    }
}
