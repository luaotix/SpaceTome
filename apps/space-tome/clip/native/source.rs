//! Resolve a clipboard publisher on the worker, before taking the clipboard lock.
//! An active application alone is never evidence of who made a copy.
use super::{pid, Settings, HWND};
use crate::shortcuts::routing::Window;
use space_core::clip::{source_key, source_label, SOURCE_NAMES};
use space_platform::process;
use std::{cell::RefCell, collections::VecDeque, os::windows::fs::MetadataExt, path::Path};
use windows_sys::Win32::{
    Storage::FileSystem::*,
    UI::WindowsAndMessaging::{EnumChildWindows, EnumWindows, GetAncestor, GA_ROOT},
};

const WEBVIEW: &str = "msedgewebview2";

fn clean(text: &str) -> Option<&str> {
    let s = text.trim();
    (!s.is_empty()
        && s.encode_utf16().count() <= 96
        && !s.contains(['|', '/', '\\', ':', '<', '>'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
    .then_some(s)
}

// Check the pointer against the original buffer before reading any data from
// the version resource. Translation lengths are bytes, string lengths UTF-16.
fn query<'a>(data: &'a [u8], key: &str, unit: usize) -> Option<&'a [u8]> {
    let mut addr = std::ptr::null_mut();
    let mut count = 0;
    let key = crate::native::wide(key);
    if unsafe { VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut addr, &mut count) } == 0 {
        return None;
    }
    let at = (addr as usize).checked_sub(data.as_ptr() as usize)?;
    data.get(at..at.checked_add((count as usize).checked_mul(unit)?)?)
}

fn description(path: &Path) -> Option<String> {
    let name = path.to_str()?;
    let [drive @ (b'a'..=b'z' | b'A'..=b'Z'), b':', b'\\', ..] = name.as_bytes() else {
        return None;
    };
    if !matches!(
        unsafe { GetDriveTypeW([*drive as u16, 58, 92, 0].as_ptr()) },
        2 | 3 | 6
    ) {
        return None;
    }
    for dir in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        space_platform::checked_dir(dir).ok()?;
    }
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | 0x40000 | 0x400000)
            != 0
    {
        return None;
    }
    let file = crate::native::wide(name);
    let size = unsafe {
        GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL, file.as_ptr(), std::ptr::null_mut())
    };
    if !(1..=1024 * 1024).contains(&size) {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    if unsafe {
        GetFileVersionInfoExW(
            FILE_VER_GET_NEUTRAL,
            file.as_ptr(),
            0,
            size,
            data.as_mut_ptr().cast(),
        )
    } == 0
    {
        return None;
    }
    let translations = query(&data, r"\VarFileInfo\Translation", 1)?;
    for field in ["FileDescription", "ProductName"] {
        for pair in translations.chunks_exact(4).take(16) {
            let lang = u16::from_le_bytes([pair[0], pair[1]]);
            let cp = u16::from_le_bytes([pair[2], pair[3]]);
            let key = format!(r"\StringFileInfo\{lang:04x}{cp:04x}\{field}");
            let Some(raw) = query(&data, &key, 2).filter(|v| v.len() <= 256) else {
                continue;
            };
            let words: Vec<_> = raw
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            if let Ok(s) = String::from_utf16(words.strip_suffix(&[0]).unwrap_or(&words)) {
                if let Some(label) = clean(&s) {
                    return Some(label.to_owned());
                }
            }
        }
    }
    None
}

fn named(key: &str, label: Option<&str>) -> String {
    match label.and_then(clean) {
        Some(s)
            if !s.eq_ignore_ascii_case(key)
                && key.encode_utf16().count() + s.encode_utf16().count() < 256 =>
        {
            format!("{key}|{s}")
        }
        _ => key.to_owned(),
    }
}

#[derive(Clone)]
struct App {
    pid: u32,
    born: u64,
    name: String,
}
fn identify(id: u32) -> Option<App> {
    thread_local! {static CACHE:RefCell<VecDeque<App>>=const{RefCell::new(VecDeque::new())};}
    let (path, born) = process::image_instance(id)?;
    CACHE.with(|cache| {
        let mut apps = cache.borrow_mut();
        if let Some(hit) = apps.iter().find(|a| a.pid == id && a.born == born) {
            return Some(hit.clone());
        }
        let key = path.file_stem()?.to_str()?;
        let name = if key.eq_ignore_ascii_case(WEBVIEW)
            || SOURCE_NAMES
                .iter()
                .any(|(k, _)| key.eq_ignore_ascii_case(k))
        {
            key.to_owned()
        } else {
            named(key, description(&path).as_deref())
        };
        let app = App {
            pid: id,
            born,
            name,
        };
        if apps.len() >= 64 {
            apps.pop_front();
        }
        apps.push_back(app.clone());
        Some(app)
    })
}

// A shared browser can have child windows under more than one executable.
// Reject ambiguous groups even if one of them happens to be in front.
struct Windows {
    browser: u32,
    root: u32,
    host: Option<u32>,
    ambiguous: bool,
}
unsafe extern "system" fn child(w: HWND, arg: isize) -> i32 {
    let check = unsafe { &mut *(arg as *mut Windows) };
    if pid(w) != check.browser {
        return 1;
    }
    if check
        .host
        .replace(check.root)
        .is_some_and(|old| old != check.root)
    {
        check.ambiguous = true;
    }
    0
}
unsafe extern "system" fn top(w: HWND, arg: isize) -> i32 {
    let owner = pid(w);
    let ptr = arg as *mut Windows;
    unsafe {
        if owner != 0 && owner != (*ptr).browser {
            (*ptr).root = owner;
            EnumChildWindows(w, Some(child), arg);
        }
        i32::from(!(*ptr).ambiguous)
    }
}
fn embedded_by(browser: u32) -> Option<u32> {
    let mut check = Windows {
        browser,
        root: 0,
        host: None,
        ambiguous: false,
    };
    let ok = unsafe { EnumWindows(Some(top), (&mut check as *mut Windows) as isize) };
    if ok == 0 || check.ambiguous {
        None
    } else {
        check.host
    }
}

fn chain(
    mut browser: App,
    parents: impl IntoIterator<Item = Option<App>>,
    embedded: impl FnOnce(u32) -> Option<u32>,
) -> Option<App> {
    for candidate in parents {
        let parent = candidate?;
        if parent.born > browser.born {
            return None;
        }
        if !parent.name.eq_ignore_ascii_case(WEBVIEW) {
            return (embedded(browser.pid) == Some(parent.pid)).then_some(parent);
        }
        browser = parent;
    }
    None
}

// A logical module is not an executable. Keep the host in the key so
// searches for SpaceTome still match, but group each module separately.
// The two color tools already have stable on-disk names.
pub(in crate::clip) const CLIP: &str = "SpaceTome.Clip|剪藏";
pub(in crate::clip) fn module(kind: Window) -> Option<&'static str> {
    Some(match kind {
        Window::Clip => CLIP,
        Window::Panel => "SpaceTome.Panel|主面板",
        Window::Color => super::ColorSource::Studio.label(),
        Window::Mixer => "SpaceTome.Mixer|混音",
        Window::Network => "SpaceTome.Network|机况",
        Window::Guide => "SpaceTome.Help|操作表",
        Window::Practice => "SpaceTome.Practice|键控",
        Window::External | Window::Exclusive => return None,
    })
}

pub(in crate::clip) fn internal(name: &str) -> bool {
    matches!(name, "取色" | "调色") || name.starts_with("SpaceTome.") && name.contains('|')
}

pub(in crate::clip) fn excluded(prefs: &Settings, name: &str) -> bool {
    prefs.excludes(source_key(name))
        || prefs.excludes(source_label(name))
        || internal(name) && prefs.excludes("SpaceTome")
        || matches!(name, "取色" | "调色") && prefs.excludes("SpaceColor")
}

pub(super) fn window(hwnd: HWND, raw: &str) -> String {
    let id = pid(hwnd);
    // EDIT owns its own clipboard writes. Never cache a module by PID or
    // infer one from the foreground window after focus has moved.
    if id == std::process::id() && raw.eq_ignore_ascii_case("SpaceTome") {
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        if let Some(source) = module(Window::at(root)) {
            return source.to_owned();
        }
    }
    resolve(id, raw)
}

pub(super) fn resolve(id: u32, raw: &str) -> String {
    let Some(app) = identify(id).filter(|a| source_key(&a.name).eq_ignore_ascii_case(raw)) else {
        return raw.to_owned();
    };
    if !raw.eq_ignore_ascii_case(WEBVIEW) {
        return app.name;
    }
    // A process's parent chain is fixed. Recheck window ownership and the
    // lifetimes every time, since another host may start sharing the runtime.
    thread_local! {static LAST:RefCell<(u32,u64,Vec<u32>)>=const{RefCell::new((0,0,Vec::new()))};}
    let parents = LAST.with(|slot| {
        let mut entry = slot.borrow_mut();
        if entry.0 != id || entry.1 != app.born || entry.2.is_empty() {
            *entry = (id, app.born, process::ancestors(id, 6));
        }
        entry.2.clone()
    });
    chain(app, parents.into_iter().map(identify), embedded_by)
        .filter(|host| process::image_instance(host.pid).is_some_and(|(_, born)| born == host.born))
        .map_or_else(|| raw.to_owned(), |a| a.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(pid: u32, born: u64, name: &str) -> App {
        App {
            pid,
            born,
            name: name.into(),
        }
    }
    #[test]
    fn modules_have_separate_sources_and_share_the_host_exclusion() {
        let mut prefs = Settings::default();
        let panel = module(Window::Panel).unwrap();
        assert_eq!(module(Window::Clip), Some(CLIP));
        assert_eq!(source_label(CLIP), "剪藏");
        assert_eq!(module(Window::Color), Some("调色"));
        assert!(module(Window::External).is_none() && module(Window::Exclusive).is_none());
        prefs.excluded = "剪藏".into();
        assert!(excluded(&prefs, CLIP) && !excluded(&prefs, panel));
        prefs.excluded = "SpaceTome.exe".into();
        for key in [CLIP, panel, "调色", "取色"] {
            assert!(excluded(&prefs, key));
        }
        assert!(!excluded(&prefs, "SpaceNotes"));
    }

    #[test]
    fn resolves_only_a_matching_live_runtime_owner() {
        let child = app(4, 30, WEBVIEW);
        let browser = app(3, 20, "MsEdgeWebView2");
        for key in ["draft-preview", "library"] {
            let name = named(key, Some("排版助手"));
            let host = app(2, 10, &name);
            let tree = [Some(browser.clone()), Some(host.clone())];
            let result = chain(child.clone(), tree.clone(), |p| {
                assert_eq!(p, 3);
                Some(2)
            })
            .unwrap();
            assert_eq!(source_key(&result.name), key);
            assert_eq!(source_label(&result.name), "排版助手");
            assert!(chain(browser.clone(), [Some(host)], |_| Some(2)).is_some());
            for window in [None, Some(1)] {
                assert!(chain(child.clone(), tree.clone(), |_| window).is_none());
            }
            assert!(chain(child.clone(), [Some(app(2, 31, key))], |_| Some(2)).is_none());
            assert!(chain(child.clone(), [None], |_| Some(2)).is_none());
        }
    }
    #[test]
    fn description_is_bounded_and_not_a_path_or_a_second_key() {
        for value in [
            r"C:\private",
            "URI:demo",
            "x|y",
            "a\nb",
            "\u{202e}hidden",
            "",
            &"长".repeat(97),
        ] {
            assert_eq!(named("writer", Some(value)), "writer");
        }
        let name = named("Writer Preview", Some(" 文稿管理器 "));
        assert_eq!(name, "Writer Preview|文稿管理器");
        for exclude in ["writer preview.EXE", "文稿管理器", "msedgewebview2"] {
            let mut prefs = Settings::default();
            prefs.excluded = exclude.to_owned();
            assert!(excluded(&prefs, WEBVIEW) || excluded(&prefs, &name));
            assert!(!excluded(&prefs, "another|其他程序"));
        }
        assert_eq!(resolve(0, WEBVIEW), WEBVIEW);
        assert_eq!(source_label(WEBVIEW), WEBVIEW);
    }
}
