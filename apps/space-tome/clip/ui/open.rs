//! A card describes an explicit destination. No shell calls, filesystem probes
//! or network access while collecting, drawing or hovering over a card.
use super::*;
use crate::clip::{media, original};
use std::{path::Path, sync::mpsc};
use windows_sys::Win32::{
    Storage::FileSystem::GetDriveTypeW,
    UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW},
};

const UNAVAILABLE: &str = "路径已失效或无法访问，请检查文件或文件夹";
const LOCAL_ONLY: &str = "仅支持本地文件夹，无法打开此位置";

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Destination {
    Web(String),
    Local(String),
}

// Decode file URL bytes once. A + is part of the filename, not a space.
// Ordinary Windows paths never go through URL decoding.
fn file_url(value: &str) -> Option<String> {
    let path = value.get(8..)?;
    if path.contains(['?', '#', '\\']) {
        return None;
    }
    let mut parts = path.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at_checked(2)?;
        if !code.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let byte = u8::from_str_radix(code, 16).ok()?;
        if matches!(byte, b'\\' | b'/') {
            return None;
        }
        bytes.push(byte);
        bytes.extend_from_slice(rest.as_bytes());
    }
    String::from_utf8(bytes).ok()
}

fn disk_path(value: &str) -> Option<String> {
    let value = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(value);
    let decoded;
    let path = if value
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:///"))
    {
        decoded = file_url(value)?;
        decoded.as_str()
    } else {
        value
    };
    if !matches!(
        path.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\' | b'/', ..]
    ) {
        return None;
    }
    let parts = &path[3..];
    // Only a drive root or a series of complete Windows names. In particular
    // never hand a device, UNC path, relative location or alternate stream to Shell.
    if !parts.is_empty()
        && !parts
            .split_terminator(['\\', '/'])
            .all(original::valid_name)
    {
        return None;
    }
    Some(path.replace('/', "\\"))
}

impl Destination {
    pub(super) fn for_item(entry: &Entry) -> Option<Self> {
        if entry.kind == Kind::Image || entry.kind == Kind::Files && entry.paths != 1 {
            return None;
        }
        let text = if entry.kind == Kind::Link && !entry.link.is_empty() {
            // Browser titles and card excerpts are not necessarily the URL.
            &entry.link
        } else {
            if entry.characters > entry.body.chars().count() {
                return None; // Never open a path from a truncated search excerpt.
            }
            &entry.body
        };
        if entry.kind != Kind::Files {
            if let Some(url) = media::address(text) {
                if url.contains('\\') {
                    return None;
                }
                let address = if url.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("www.")) {
                    format!("https://{url}")
                } else {
                    url.to_owned()
                };
                let (_, rest) = address.split_once("://")?;
                let authority = rest.split(['/', '?', '#']).next()?;
                if authority.starts_with(':') || authority.contains('@') {
                    return None;
                }
                return Some(Self::Web(address));
            }
        }
        disk_path(if entry.kind == Kind::Files {
            text
        } else {
            text.trim()
        })
        .map(Self::Local)
    }

    pub(super) fn icon(&self) -> &'static str {
        match self {
            Self::Web(_) => "\u{e8a7}",
            Self::Local(_) => "\u{e838}",
        }
    }
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Web(_) => "打开链接",
            Self::Local(_) => "打开文件夹",
        }
    }
    pub(super) fn hint(&self) -> space_platform::hint::Content {
        use space_platform::hint::Content;
        match self {
            Self::Web(url) => {
                let (scheme, rest) = url.split_once("://").unwrap_or_default();
                let label = if scheme.eq_ignore_ascii_case("ftp") {
                    "用默认应用打开 FTP 链接"
                } else {
                    "用默认浏览器打开"
                };
                Content::new(label).detail(rest.split(['/', '?', '#']).next().unwrap_or_default())
            }
            Self::Local(_) => Content::new(self.label()).detail("若为文件，打开它所在的文件夹"),
        }
    }
}

/// Walk from the drive down. A single file is used only to find its parent.
/// The shell never receives the filename or any argument derived from it.
fn folder(path: &str) -> Output<&str> {
    let drive = path.as_bytes()[0] as u16;
    if !matches!(
        unsafe { GetDriveTypeW([drive, 58, 92, 0].as_ptr()) },
        2 | 3 | 6
    ) {
        return Err(LOCAL_ONLY);
    }
    let p = Path::new(path);
    for dir in p.ancestors().skip(1).collect::<Vec<_>>().into_iter().rev() {
        space_platform::checked_dir(dir).map_err(|_| UNAVAILABLE)?;
    }
    let meta = p.symlink_metadata().map_err(|_| UNAVAILABLE)?;
    if meta.is_dir() {
        space_platform::checked_dir(p).map_err(|_| UNAVAILABLE)?;
        Ok(path)
    } else if meta.is_file() && !path.ends_with('\\') {
        p.parent().and_then(Path::to_str).ok_or(UNAVAILABLE)
    } else {
        Err(UNAVAILABLE)
    }
}

impl Destination {
    fn open(self, dispatch: impl FnOnce(&str) -> bool) -> Output<()> {
        let (target, error) = match self {
            Self::Web(url) => (url, "无法打开链接，请检查地址和默认应用"),
            Self::Local(path) => {
                let dir = folder(&path)?;
                (
                    format!("{}\\", dir.trim_end_matches('\\')),
                    "无法打开文件夹，请检查路径和默认应用",
                )
            }
        };
        dispatch(&target).then_some(()).ok_or(error)
    }
}

// On the private test station the whole request is resolved, but no desktop
// application is contacted. Use the system association (including the default
// folder verb), not an executable, command interpreter or configured browser.
fn shell(target: &str) -> bool {
    if cfg!(test) || space_storage::isolated_station() {
        return true;
    }
    let Ok(_sta) = space_platform::com::Apartment::new() else {
        return false;
    };
    let file = wide(target);
    unsafe {
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        info.lpFile = file.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        ShellExecuteExW(&mut info) != 0
    }
}

pub(super) struct Pending {
    pub(super) item: i64,
    result: mpsc::Receiver<bool>,
}

impl State {
    pub(super) fn open_item(&mut self, id: i64) {
        if self.multiple() || self.batch.pending.is_some() || self.settings || self.picker.is_some()
        {
            return;
        }
        if self.opening.is_some() {
            self.note("正在打开，请稍候");
            return;
        }
        let Some(target) = self.cards.destinations.get(&id).cloned() else {
            return;
        };
        self.select_key(id, false, false);
        self.close_preview();
        self.hint.cancel(self.hwnd(), HINT);
        let owner = self.hwnd();
        let (tx, result) = mpsc::channel();
        if std::thread::Builder::new()
            .name("Clip-open".into())
            .spawn(move || {
                let opened = target.open(shell);
                if let Err(message) = opened {
                    crate::clip::delivery_failed(message);
                }
                if tx.send(opened.is_ok()).is_ok() {
                    unsafe {
                        PostMessageW(owner, window::OPENED, 0, 0);
                    }
                }
            })
            .is_err()
        {
            crate::clip::delivery_failed("暂时无法打开，请稍后再试");
            return;
        }
        self.opening = Some(Pending { item: id, result });
    }

    pub(super) fn opened(&mut self) {
        let Some(request) = self.opening.as_ref() else {
            return;
        };
        let ok = match request.result.try_recv() {
            Ok(ok) => ok,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => false,
        };
        let item = request.item;
        self.opening = None;
        // Shell may have already activated another application. Never restore
        // the paste target, or close a view reopened during dispatch.
        if ok
            && item > 0
            && self.history.selected == item
            && !self.pinned
            && !self.protected()
            && !self.multiple()
            && !self.settings
            && self.picker.is_none()
        {
            self.hide(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(s: &str) -> Entry {
        Entry {
            id: 42,
            body: s.to_owned(),
            characters: s.chars().count(),
            ..Entry::default()
        }
    }
    fn target(e: &Entry) -> Option<Destination> {
        Destination::for_item(e)
    }
    #[test]
    fn explicit_urls_keep_encoded_query_fragment_and_browser_target() {
        let url = "https://example.org/书签?q=a%2Bb&n=2#小节";
        for (input, expected) in [
            (url, url),
            (" www.example.org/中文 ", "https://www.example.org/中文"),
            ("HTTP://localhost:8080", "HTTP://localhost:8080"),
            ("ftp://example.org/archive", "ftp://example.org/archive"),
        ] {
            let e = text(input);
            target(&e).unwrap().open(|v| v == expected).unwrap();
            assert_eq!(e.body, input);
        }
        let browser = Entry {
            kind: Kind::Link,
            link: url.to_owned(),
            ..text("浏览器标签")
        };
        target(&browser).unwrap().open(|v| v == url).unwrap();
        let image = Entry {
            kind: Kind::Image,
            ..browser.clone()
        };
        assert!(target(&image).is_none());
        let failure = target(&browser).unwrap().open(|_| false).unwrap_err();
        assert!(failure.contains("无法打开链接") && !failure.contains("example.org"));
    }

    #[test]
    fn ignores_partial_records_network_locations_commands_and_mixed_selections() {
        for v in [
            "文字 https://example.org",
            "[网页](https://example.org)",
            "http://",
            "shell:AppsFolder",
            "javascript:alert(1)",
            "ms-settings:privacy",
            "https://example.org\\folder",
            "https://user@example.org",
            "https://a.org\nhttps://b.org",
            "D:folder",
            r"\folder",
            r"\\server\share",
            r"\\?\C:\folder",
            r"\\.\pipe\work",
            r"Z:\one\..\two",
            r"Z:\aux.csv",
            r"Z:\path:stream",
            r"C:\a\.\b",
            r"C:\a\\b",
            r"C:\a\*.txt",
            "C:\\abc\0def",
            "C:\\abc\r\nD:\\def",
            r#"C:\folder" --argument"#,
            "file://host/share",
            "file:///C:/test%00",
            "file:///C:/f%2Ftest",
            "file:///C:/%2e%2e/test",
            "file:///C:/x%+3",
            "file:///D:/%ff",
        ] {
            assert_eq!(target(&text(v)), None, "{v:?}");
        }
        let e = text(r"C:\first");
        assert!(target(&Entry {
            kind: Kind::Files,
            paths: 2,
            ..e.clone()
        })
        .is_none());
        assert!(target(&Entry {
            characters: 2401,
            ..e
        })
        .is_none());
    }

    #[test]
    fn paths_are_literal_except_for_file_uris_and_outer_quotes() {
        for (input, expected) in [
            (r#"  "C:\资料 和 图片" "#, r"C:\资料 和 图片"),
            (r"D:\", r"D:\"),
            ("d:/folder with spaces/", r"d:\folder with spaces\"),
            (
                "file:///C:/%E7%9B%AE%E5%BD%95%20A+B/%2520%23",
                r"C:\目录 A+B\%20#",
            ),
            (r"C:\folder\%20", r"C:\folder\%20"),
        ] {
            assert_eq!(
                target(&text(input)),
                Some(Destination::Local(expected.to_owned()))
            );
        }
    }

    #[test]
    fn only_dispatches_directories_even_for_executable_filenames() {
        let root = crate::test_output::root().join(space_platform::random_id().unwrap());
        for name in ["目录 A.1", "目录 B & 100%"] {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("工具.exe");
            std::fs::write(&file, b"synthetic, never execute").unwrap();
            let expected = format!("{}\\", dir.display());
            for path in [&dir, &file] {
                for kind in [Kind::Files, Kind::Text, Kind::Rich] {
                    let e = Entry {
                        kind,
                        paths: 1,
                        ..text(path.to_str().unwrap())
                    };
                    target(&e).unwrap().open(|p| p == expected).unwrap();
                }
            }
            let missing = target(&text(file.to_str().unwrap())).unwrap();
            std::fs::remove_file(file).unwrap();
            assert_eq!(missing.open(|_| panic!("missing path")), Err(UNAVAILABLE));
            std::fs::remove_dir(dir).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn a_new_page_or_phrase_edit_cannot_keep_the_previous_target() {
        let mut deck = cards::Deck::default();
        let mut e = text("www.example.org");
        e.manual = true;
        deck.reset(std::slice::from_ref(&e));
        assert!(matches!(
            deck.destinations.get(&42),
            Some(Destination::Web(_))
        ));
        deck.begin_query();
        assert!(deck.destinations.is_empty());
        deck.reset(&[text(r"D:\资料")]);
        assert!(matches!(
            deck.destinations.get(&42),
            Some(Destination::Local(_))
        ));
        deck.reset(&[text("已改为普通文字")]);
        assert!(deck.destinations.is_empty());
    }
}
