use super::*;

// Exercise the local control without the clipboard, UIA, or SendInput.
fn apply_in_fixture(edit: HWND, pair: &str) -> Result<()> {
    let check = || {
        let name = class(edit);
        require(
            own_window(edit)
                && (name.eq_ignore_ascii_case("RICHEDIT50W")
                    || (name.eq_ignore_ascii_case("EDIT")
                        && unsafe { GetWindowLongW(edit, GWL_STYLE) } & 4 != 0)),
            UNKNOWN,
        )
    };
    Native::Edit(edit).edit(&Pair::parse(pair)?, &check, &|_| Err(UNKNOWN.into()), true)
}

#[test]
fn punctuation_preserves_text_and_line_breaks() {
    for text in ["", "甲", "😀\r\n乙", " \n**加粗** \n"] {
        for pair in PAIRS {
            let symbols = Pair::parse(pair).unwrap();
            assert_eq!(
                symbols.around(text),
                format!("{}{}{}", symbols.open, text, symbols.close)
            );
        }
    }
}

#[test]
fn invalid_pair_is_rejected() {
    for invalid in ["", "?", "‘\0", "\0）", "abc"] {
        assert!(Pair::parse(invalid).is_err());
    }
}

#[test]
fn ambiguous_or_stale_selection_sends_nothing() {
    let pair = Pair::parse("“”").unwrap();
    let never = |_: Output<'_>| panic!("unexpected output");
    let snapshot = Snapshot {
        clipboard: None,
        selected: None,
        verify: Box::new(|| Err(CHANGED.into())),
    };
    assert!(snapshot.apply(&pair, &|| Ok(()), &never).is_err());
    let snapshot = Snapshot {
        clipboard: None,
        selected: Some("secret".into()),
        verify: Box::new(|| Ok(())),
    };
    assert!(snapshot
        .apply(&pair, &|| Err(CHANGED.into()), &never)
        .is_err());
    let snapshot = Snapshot {
        clipboard: None,
        selected: Some(String::new()),
        verify: Box::new(|| Ok(())),
    };
    assert!(snapshot.apply(&pair, &|| Ok(()), &never).is_err());
}

use std::ptr::{null, null_mut};
use windows_sys::{
    w,
    Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
};

pub(super) fn assert_private() {
    unsafe {
        let station = GetProcessWindowStation();
        let mut flags = [0u32; 3];
        assert_ne!(
            GetUserObjectInformationW(
                station,
                UOI_FLAGS,
                flags.as_mut_ptr().cast(),
                12,
                null_mut()
            ),
            0
        );
        assert_eq!(flags[2] & 1, 0, "interactive window station rejected");
        for handle in [station, GetThreadDesktop(GetCurrentThreadId())] {
            let mut name = [0u16; 256];
            assert_ne!(
                GetUserObjectInformationW(
                    handle,
                    UOI_NAME,
                    name.as_mut_ptr().cast(),
                    512,
                    null_mut()
                ),
                0
            );
            let name = String::from_utf16_lossy(&name);
            if handle == station {
                assert!(!name.trim_end_matches('\0').is_empty());
                assert!(!name.to_lowercase().starts_with("winsta0"));
            } else {
                assert!(name.starts_with("SpacePairs-"));
            }
        }
    }
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl Window {
    fn new(name: *const u16, parent: HWND, style: u32) -> Self {
        let hwnd = unsafe {
            CreateWindowExW(0, name, null(), style, 0, 0, 460, 250, parent, 0, 0, null())
        };
        assert_ne!(hwnd, 0);
        Self(hwnd)
    }
    fn content(&self) -> String {
        let n = unsafe { GetWindowTextLengthW(self.0) };
        let mut text = vec![0u16; n as usize + 1];
        let count = unsafe { GetWindowTextW(self.0, text.as_mut_ptr(), n + 1) };
        String::from_utf16(&text[..count as usize]).unwrap()
    }
    fn populate(&self, text: &str, a: usize, b: isize) {
        let buffer: Vec<_> = text.encode_utf16().chain([0]).collect();
        assert_ne!(
            message(self.0, WM_SETTEXT, 0, buffer.as_ptr() as isize).unwrap(),
            0
        );
        message(self.0, 0xcd, 0, 0).unwrap();
        message(self.0, 0xb1, a, b).unwrap();
    }
}

const SENTINEL: &str = "Private clipboard 甲🧪";
const PAIRS: [&str; 7] = ["“”", "（）", "【】", "『』", "「」", "‘’", "``"];

#[test]
#[ignore = "only via tests/pairs_station.py on a noninteractive station"]
fn private() {
    assert_private();
    let _sta = com::Apartment::new().unwrap();
    let mut fixture = Clipboard::save().unwrap();
    fixture.set(SENTINEL).unwrap();
    let never = |_: Output<'_>| panic!("no SendInput");
    let ok = || Ok(());
    let _richedit = unsafe { com::richedit::RichEditLibrary::load().unwrap() };
    let parent = Window::new(w!("STATIC"), 0, WS_OVERLAPPEDWINDOW | WS_VISIBLE);
    for (name, style) in [
        (w!("EDIT"), 0x80),
        (w!("EDIT"), 4 | 0x40),
        (w!("RICHEDIT50W"), 4),
    ] {
        let win = Window::new(name, parent.0, WS_CHILD | WS_VISIBLE | style);
        message(win.0, 0xc5, 1_000_000, 0).unwrap();
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(win.0);
        }
        let native = Native::detect(win.0).unwrap();
        for chars in PAIRS {
            let pair = Pair::parse(chars).unwrap();
            win.populate("x甲乙y", 1, 3);
            native.apply(&pair, &ok, &never).unwrap();
            assert_eq!(win.content(), format!("x{}y", pair.around("甲乙")));
            assert_eq!(fixture.read().unwrap(), SENTINEL);
            message(win.0, WM_UNDO, 0, 0).unwrap();
            if class(win.0) == "Edit" && style & 4 != 0 {
                assert_eq!(win.content(), format!("x甲乙{}y", pair.close));
            } else {
                assert_eq!(win.content(), "x甲乙y");
            }
            win.populate("x甲乙y", 2, 2);
            native.apply(&pair, &ok, &never).unwrap();
            assert_eq!(win.content(), format!("x甲{chars}乙y"));
            assert_eq!(native.query().unwrap(), Selection { start: 3, end: 3 });
        }
        let pair = Pair::parse("“”").unwrap();
        let long = "甲".repeat(70_000);
        for (start, end) in [
            (65_534, 65_535),
            (65_535, 65_536),
            (65_536, 65_536),
            (65_537, 69_999),
        ] {
            win.populate(&long, start, end);
            assert_eq!(
                native.query().unwrap(),
                Selection {
                    start,
                    end: end as usize
                }
            );
        }
        win.populate(&long, 67_890, 68_901);
        assert_eq!(
            native.query().unwrap(),
            Selection {
                start: 67_890,
                end: 68_901
            }
        );
        native.apply(&pair, &ok, &never).unwrap();
        assert_eq!(
            win.content(),
            format!(
                "{}“{}”{}",
                "甲".repeat(67_890),
                "甲".repeat(1_011),
                "甲".repeat(1_099)
            )
        );
        assert_eq!(fixture.read().unwrap(), SENTINEL);
        win.populate("x甲乙y", 1, 3);
        message(win.0, 0xc5, 5, 0).unwrap();
        assert!(native.apply(&pair, &ok, &never).is_err());
        assert_eq!(win.content(), "x甲乙y");
        message(win.0, 0xc5, 1_000_000, 0).unwrap();
        win.populate("x甲乙y", 1, 3);
        let count = std::cell::Cell::new(0);
        assert!(native
            .apply(
                &pair,
                &|| {
                    count.set(count.get() + 1);
                    require(count.get() < 4, CHANGED)
                },
                &never
            )
            .is_err());
        assert_eq!(win.content(), "x甲乙y");
        assert_eq!(fixture.read().unwrap(), SENTINEL);
        println!(
            "PASS {} style {style} selected, empty, undo, 70k, capacity and cancellation",
            class(win.0)
        );
        if style & 4 != 0 {
            let sequence =
                unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
            win.populate("x甲乙y", 1, 3);
            apply_in_fixture(win.0, "“”").unwrap();
            assert_eq!(win.content(), "x“甲乙”y");
            if class(win.0) != "Edit" {
                message(win.0, WM_UNDO, 0, 0).unwrap();
                assert_eq!(win.content(), "x甲乙y");
                win.populate("甲😀\r\n第二行", 1, 6);
                apply_in_fixture(win.0, "【】").unwrap();
                assert_eq!(win.content(), "甲【😀\r\n第二】行");
            }
            win.populate(&long, 68_000, 68_000);
            apply_in_fixture(win.0, "『』").unwrap();
            assert_eq!(
                native.query().unwrap(),
                Selection {
                    start: 68_001,
                    end: 68_001
                }
            );
            assert_eq!(sequence, unsafe {
                windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber()
            });
            println!(
                "PASS {} local preview, 70k caret and zero clipboard writes",
                class(win.0)
            );
            win.populate("x甲乙y", 1, 3);
        }
        if class(win.0) == "Edit" {
            continue;
        }
        let selected = automation::read_test_window(win.0, &ok).unwrap();
        assert_eq!(selected.selected.as_deref(), Some("甲乙"));
        (selected.verify)().unwrap();
        message(win.0, 0xb1, 1, 1).unwrap();
        assert!((selected.verify)().is_err());
        let empty = automation::read_test_window(win.0, &ok).unwrap();
        assert_eq!(empty.selected, None);
        (empty.verify)().unwrap();
        for (chars, expected) in [("“”", "x“甲乙”y"), ("``", "x`甲乙`y")] {
            win.populate("x甲乙y", 1, 3);
            let pair = Pair::parse(chars).unwrap();
            let snapshot = automation::read_test_window(win.0, &ok).unwrap();
            snapshot
                .apply(&pair, &ok, &|output| {
                    assert!(matches!(output, Output::Paste));
                    message(win.0, WM_PASTE, 0, 0).map(|_| ())
                })
                .unwrap();
            assert_eq!(win.content(), expected);
            assert_eq!(fixture.read().unwrap(), SENTINEL);
        }
        println!("PASS {} UIA", class(win.0));
    }
    for style in [0x20, 0x800] {
        let win = Window::new(w!("EDIT"), parent.0, WS_CHILD | WS_VISIBLE | style);
        win.populate("private", 0, 7);
        assert!(Native::detect(win.0).unwrap().query().is_err());
    }
    protocol(parent.0, &fixture);
    let sender = Window::new(w!("EDIT"), parent.0, WS_CHILD | WS_VISIBLE);
    sender.populate("alpha beta", 6, 10);
    let mut saved = Clipboard::save().unwrap();
    assert!(saved.copy(sender.0, &ok, || Ok(())).is_err());
    assert_eq!(fixture.read().unwrap(), SENTINEL);
    let mut thread = None;
    let hwnd = sender.0;
    let copy = saved
        .copy(hwnd, &ok, || {
            thread = Some(std::thread::spawn(move || message(hwnd, WM_COPY, 0, 0)));
            Ok(())
        })
        .unwrap();
    thread.unwrap().join().unwrap().unwrap();
    assert_eq!(copy, "beta");
    saved.finish().unwrap();
    assert_eq!(fixture.read().unwrap(), SENTINEL);
    println!("PASS stale clipboard ignored and async copy on STA");
    let mut older = Clipboard::save().unwrap();
    older.set("temporary").unwrap();
    let mut newer = Clipboard::save().unwrap();
    newer.set("unrelated").unwrap();
    assert!(older.finish().is_err());
    assert_eq!(newer.read().unwrap(), "unrelated");
    println!("PASS password, read-only and competing clipboard write");
    clipboard::exercise_formats();
}

#[test]
#[ignore = "only via tests/pairs_obsidian.py in a private synthetic vault"]
fn obsidian() {
    use std::{
        io::{self, BufRead, Write},
        sync::mpsc,
    };
    assert_private();
    let _sta = com::Apartment::new().unwrap();
    let target: HWND = std::env::var("PAIR_HWND").unwrap().parse().unwrap();
    let process: u32 = std::env::var("PAIR_PID").unwrap().parse().unwrap();
    assert!(target != 0 && process != 0 && super::obsidian(target) && pid(target) == process);
    let mut fixture = Clipboard::save().unwrap();
    fixture.set(SENTINEL).unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let receive = || {
        let started = Instant::now();
        loop {
            assert!(started.elapsed() < Duration::from_secs(12));
            match rx.try_recv() {
                Ok(line) => return Some(line),
                Err(mpsc::TryRecvError::Empty) => clipboard::wait(Duration::from_millis(4)),
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
    };
    let emit = |command: &str| {
        println!("\nPAIR {command}");
        io::stdout().flush().unwrap();
    };
    let command = |cmd: &str| {
        emit(cmd);
        assert_eq!(receive().as_deref(), Some("ok"));
    };
    while let Some(chars) = receive() {
        let started = Instant::now();
        let focused = focus(target);
        let check = || {
            require(
                pid(target) == process
                    && focused != 0
                    && focus(target) == focused
                    && started.elapsed() < Duration::from_millis(1500),
                CHANGED,
            )
        };
        let send = |event: Output<'_>| {
            match event {
                Output::Copy => command("copy"),
                Output::Paste => command("paste"),
                Output::Empty(value) => {
                    assert_eq!(chars, value);
                    command("empty");
                }
            }
            Ok(())
        };
        let pair = Pair::parse(&chars).unwrap();
        if chars == "!!" {
            let before = accessible::read(target, &check, &send).unwrap();
            command("move");
            assert!(before
                .apply(&pair, &check, &|_| panic!("stale output"))
                .is_err());
        } else {
            assert!(PAIRS.contains(&chars.as_str()));
            apply(target, focused, &pair, &check, &send).unwrap();
        }
        assert_eq!(fixture.read().unwrap(), SENTINEL);
        emit("done");
    }
}

// Isolated protocol double. A Win32 window receives actual SCI_* messages and
// forwards its copy and paste to an EDIT with ASCII offsets. This exercises the
// adapter, not Scintilla's own rendering, code pages or version-specific behavior.
fn protocol(parent: HWND, fixture: &Clipboard) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
        let backing = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if backing != 0 {
            let flags = GetWindowLongPtrW(hwnd, GWLP_ID);
            match msg {
                2570 => return 1 + (flags & 1),
                2372 => return (flags >> 1) & 1,
                2140 => return (flags >> 2) & 1,
                2143 => return SendMessageW(backing, 0xb0, 0, 0) & 0xffff,
                2145 => return (SendMessageW(backing, 0xb0, 0, 0) >> 16) & 0xffff,
                2178 => return SendMessageW(backing, WM_COPY, 0, 0),
                2179 => return SendMessageW(backing, WM_PASTE, 0, 0),
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
    let _class = unsafe {
        let mut wc: WNDCLASSW = zeroed();
        wc.hInstance = GetModuleHandleW(null());
        wc.lpszClassName = w!("Scintilla");
        wc.lpfnWndProc = Some(proc);
        space_platform::window::WindowClass::register(&wc).unwrap()
    };
    let backing = Window::new(w!("EDIT"), parent, WS_CHILD | WS_VISIBLE);
    let widget = Window::new(w!("Scintilla"), parent, WS_CHILD | WS_VISIBLE);
    unsafe {
        SetWindowLongPtrW(widget.0, GWLP_USERDATA, backing.0);
    }
    let native = Native::detect(widget.0).unwrap();
    let pair = Pair::parse("“”").unwrap();
    backing.populate("alpha beta", 6, 10);
    native
        .apply(&pair, &|| Ok(()), &|_| panic!("not empty"))
        .unwrap();
    assert_eq!(backing.content(), "alpha “beta”");
    assert_eq!(fixture.read().unwrap(), SENTINEL);
    backing.populate("alpha beta", 6, 6);
    let empty = std::cell::Cell::new(false);
    native
        .apply(&pair, &|| Ok(()), &|event| {
            empty.set(matches!(event, Output::Empty("“”")));
            Ok(())
        })
        .unwrap();
    assert!(empty.get());
    for flag in [1, 2, 4] {
        unsafe {
            SetWindowLongPtrW(widget.0, GWLP_ID, flag);
        }
        assert!(native.query().is_err());
    }
    println!("PASS Scintilla message adapter, protocol double only");
}
