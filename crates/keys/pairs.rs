//! Selection-aware punctuation. All calls run on a dedicated STA, off the input hook.
//! Read a definite range, then revalidate window, focus and selection before mutation.
//! No text leaves this operation other than the requested editor output.
mod accessible;
mod automation;
mod clipboard;
use space_platform::com;
#[cfg(test)]
mod tests;

use crate::output;
use clipboard::Clipboard;
use std::{
    mem::{size_of, zeroed},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentThreadId,
    UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
};

type Result<T> = std::result::Result<T, String>;
trait SelectionResult<T> {
    fn known(self) -> Result<T>;
}
impl<T> SelectionResult<T> for com::Result<T> {
    fn known(self) -> Result<T> {
        self.map_err(|_| UNKNOWN.to_owned())
    }
}

type Check<'a> = dyn Fn() -> Result<()> + 'a;

const UNKNOWN: &str = "无法确认当前选区，已停止包裹。";
const CHANGED: &str = "焦点、选区或输入已改变，已停止包裹。";
const BUSY: &str = "正在处理上一次符号操作。";

fn require(value: bool, why: &str) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(why.into())
    }
}

fn class(window: HWND) -> String {
    let mut name = [0u16; 256];
    let n = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}

fn pid(window: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    pid
}

fn obsidian(target: HWND) -> bool {
    if class(target) != "Chrome_WidgetWin_1" {
        return false;
    }
    space_platform::process::image(pid(target))
        .and_then(|path| {
            path.file_name()?
                .to_str()
                .map(|s| s.eq_ignore_ascii_case("obsidian.exe"))
        })
        .unwrap_or(false)
}

fn focus(target: HWND) -> HWND {
    unsafe {
        let mut info: GUITHREADINFO = zeroed();
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        let thread = GetWindowThreadProcessId(target, std::ptr::null_mut());
        if thread == 0 || GetGUIThreadInfo(thread, &mut info) == 0 {
            return 0;
        }
        info.hwndFocus
    }
}

fn message(hwnd: HWND, msg: u32, w: usize, l: isize) -> Result<usize> {
    let mut value = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            msg,
            w,
            l,
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            400,
            &mut value,
        )
    };
    require(ok != 0, "编辑器没有及时响应，请检查选区。")?;
    Ok(value)
}

fn replace(hwnd: HWND, text: &str) -> Result<()> {
    let buffer: Vec<_> = text.encode_utf16().chain([0]).collect();
    // EM_REPLACESEL(TRUE, ...) retains the editor's native undo rules.
    message(hwnd, 0xc2, 1, buffer.as_ptr() as isize)?;
    Ok(())
}

fn caret(hwnd: HWND, pos: usize) -> Result<()> {
    message(hwnd, 0xb1, pos, pos as isize)?;
    Ok(())
}

// RichEdit EM_GETTEXTEX (GT_SELECTION, UTF-16). Its parameters contain
// process-local pointers. Never send it to a foreign window.
fn own_rich_text(hwnd: HWND, selection: Selection) -> Result<String> {
    require(
        own_window(hwnd) && class(hwnd).eq_ignore_ascii_case("RICHEDIT50W"),
        UNKNOWN,
    )?;
    let capacity = selection.end - selection.start + 1;
    require(capacity <= u32::MAX as usize / 2, UNKNOWN)?;
    let mut buffer = vec![0u16; capacity];
    let n = unsafe { space_platform::com::richedit::selection(hwnd, &mut buffer, 400) }
        .ok_or("编辑器没有及时响应，请检查选区。")?;
    require(n == capacity - 1 && !buffer[..n].contains(&0), UNKNOWN)?;
    String::from_utf16(&buffer[..n]).map_err(|_| UNKNOWN.into())
}

fn own_window(hwnd: HWND) -> bool {
    unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) == GetCurrentThreadId() }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Selection {
    start: usize,
    end: usize,
}

#[derive(Clone, Copy)]
enum Native {
    Edit(HWND),
    Scintilla(HWND),
}

impl Native {
    fn detect(hwnd: HWND) -> Option<Self> {
        let name = class(hwnd).to_ascii_lowercase();
        if name == "scintilla" {
            Some(Self::Scintilla(hwnd))
        } else if name == "edit"
            || name.starts_with("richedit")
            || name.starts_with("windowsforms10.edit.")
            || name.starts_with("windowsforms10.richedit")
        {
            Some(Self::Edit(hwnd))
        } else {
            None
        }
    }

    fn query(self) -> Result<Selection> {
        match self {
            Self::Scintilla(hwnd) => {
                // SCI_GETSELECTIONS, SCI_SELECTIONISRECTANGLE, SCI_GETREADONLY
                require(
                    unsafe { IsWindowEnabled(hwnd) } != 0
                        && message(hwnd, 2570, 0, 0)? == 1
                        && message(hwnd, 2372, 0, 0)? == 0
                        && message(hwnd, 2140, 0, 0)? == 0,
                    UNKNOWN,
                )?;
                let start = message(hwnd, 2143, 0, 0)?;
                let end = message(hwnd, 2145, 0, 0)?;
                require(end >= start && end <= isize::MAX as usize, UNKNOWN)?;
                Ok(Selection { start, end })
            }
            Self::Edit(hwnd) => {
                // ES_PASSWORD and ES_READONLY. Never send copy to a protected field.
                let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
                require(
                    style & (0x20 | 0x800) == 0
                        && unsafe { IsWindowEnabled(hwnd) } != 0
                        && message(hwnd, 0xd2, 0, 0)? == 0,
                    UNKNOWN,
                )?;
                let (mut a, mut b) = (u32::MAX, u32::MAX);
                let result = message(
                    hwnd,
                    0xb0,
                    &mut a as *mut _ as usize,
                    &mut b as *mut _ as isize,
                )? as u32;
                require(a <= b && b <= i32::MAX as u32, UNKNOWN)?;
                // EM_GETSEL's packed return cannot represent long selections.
                // The two validated 32-bit output parameters remain authoritative.
                if b <= u16::MAX as u32 {
                    require(result == (a | (b << 16)), UNKNOWN)?;
                }
                require(result != 0 || message(hwnd, 0xba, 0, 0)? > 0, UNKNOWN)?;
                Ok(Selection {
                    start: a as usize,
                    end: b as usize,
                })
            }
        }
    }

    fn apply(self, pair: &Pair, check: &Check<'_>, send: &Send<'_>) -> Result<()> {
        self.edit(pair, check, send, false)
    }

    fn edit(self, pair: &Pair, check: &Check<'_>, send: &Send<'_>, local: bool) -> Result<()> {
        check()?;
        let selection = self.query()?;
        let verify = || {
            check()?;
            require(self.query()? == selection, CHANGED)?;
            check()
        };
        let empty = selection.start == selection.end;
        if let Self::Edit(hwnd) = self {
            let added = pair.open.len_utf16() + pair.close.len_utf16();
            let length = message(hwnd, WM_GETTEXTLENGTH, 0, 0)?;
            let max = message(hwnd, 0xd5, 0, 0)?; // EM_GETLIMITTEXT
            require(length.saturating_add(added) <= max, "编辑框长度已达上限。")?;
            let name = class(hwnd).to_ascii_lowercase();
            if !empty
                && (name == "edit" || name.starts_with("windowsforms10.edit."))
                && unsafe { GetWindowLongW(hwnd, GWL_STYLE) } & 4 != 0
            {
                // In classic multiline EDIT, undo of a replacement removes
                // BOTH inserted and original text. Insert only at the edges;
                // neither the edit nor Ctrl+Z can erase selected content.
                verify()?;
                for (at, symbol) in [(selection.end, pair.close), (selection.start, pair.open)] {
                    check()?;
                    caret(hwnd, at)?;
                    require(self.query()? == Selection { start: at, end: at }, CHANGED)?;
                    check()?;
                    replace(hwnd, &symbol.to_string())?;
                    let pos = at + symbol.len_utf16();
                    require(
                        self.query()?
                            == Selection {
                                start: pos,
                                end: pos,
                            },
                        CHANGED,
                    )?;
                }
                check()?;
                return caret(hwnd, selection.end + added);
            }
        }
        if empty && matches!(self, Self::Scintilla(_)) {
            verify()?;
            return send(Output::Empty(&pair.around("")));
        }
        let mut saved = if empty || local {
            None
        } else {
            Some(Clipboard::save()?)
        };
        let selected = match &mut saved {
            Some(clipboard) => {
                let (hwnd, copy) = match self {
                    Self::Edit(h) => (h, WM_COPY),
                    Self::Scintilla(h) => (h, 2178),
                };
                clipboard.copy(hwnd, &verify, || message(hwnd, copy, 0, 0).map(|_| ()))?
            }
            None if !empty => match self {
                Self::Edit(hwnd) => own_rich_text(hwnd, selection)?,
                _ => return Err(UNKNOWN.into()),
            },
            None => String::new(),
        };
        verify()?;
        let replacement = pair.around(&selected);
        match self {
            Self::Edit(hwnd) => {
                replace(hwnd, &replacement)?;
                if empty {
                    let pos = selection.start + pair.open.len_utf16();
                    check()?;
                    caret(hwnd, pos)?;
                }
            }
            Self::Scintilla(hwnd) => {
                let clipboard = saved.as_mut().ok_or(UNKNOWN)?;
                clipboard.set(&replacement)?;
                verify()?;
                clipboard.check()?;
                message(hwnd, 2179, 0, 0)?;
            }
        }
        if let Some(clipboard) = saved {
            clipboard.finish()?;
        }
        Ok(())
    }
}

struct Pair {
    open: char,
    close: char,
}

impl Pair {
    fn parse(s: &str) -> Result<Self> {
        let mut chars = s.chars();
        match (chars.next(), chars.next(), chars.next()) {
            (Some(open), Some(close), None) if open != '\0' && close != '\0' => {
                Ok(Self { open, close })
            }
            _ => Err("需要两个成对的标点符号。".to_owned()),
        }
    }
    fn around(&self, text: &str) -> String {
        format!("{}{}{}", self.open, text, self.close)
    }
}

enum Output<'a> {
    Copy,
    Paste,
    Empty(&'a str),
}
type Send<'a> = dyn Fn(Output<'_>) -> Result<()> + 'a;

struct Snapshot {
    selected: Option<String>,
    clipboard: Option<Clipboard>,
    verify: Box<dyn Fn() -> Result<()>>,
}

impl Snapshot {
    fn apply(self, pair: &Pair, check: &Check<'_>, send: &Send<'_>) -> Result<()> {
        let verify = || {
            check()?;
            (self.verify)()?;
            check()
        };
        verify()?;
        let Some(original) = self.selected else {
            return send(Output::Empty(&pair.around("")));
        };
        require(!original.is_empty() && !original.contains('\0'), UNKNOWN)?;
        // A formatted selection may already have required an explicit copy.
        // Retain the same sequence guard and original formats through paste.
        let mut clipboard = match self.clipboard {
            Some(saved) => saved,
            None => Clipboard::save()?,
        };
        verify()?;
        clipboard.set(&pair.around(&original))?;
        verify()?;
        clipboard.check()?;
        send(Output::Paste)?;
        clipboard::wait(Duration::from_millis(300));
        clipboard.finish()
    }
}

fn apply(
    target: HWND,
    focused: HWND,
    pair: &Pair,
    check: &Check<'_>,
    send: &Send<'_>,
) -> Result<()> {
    check()?;
    let snapshot = if obsidian(target) {
        accessible::read(target, check, send)?
    } else if let Some(native) = Native::detect(focused) {
        return native.apply(pair, check, send);
    } else {
        automation::read(check)?
    };
    snapshot.apply(pair, check, send)
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
struct Busy;
impl Drop for Busy {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
    }
}

/// Practice window only. Accept only the creating thread's RichEdit50W or
/// multiline EDIT. This path never uses the clipboard, UIA, or SendInput.
pub fn preview(edit: HWND, pair: &str) -> Result<()> {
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

/// Wrap one selection on the initiating foreground window. Valid must become
/// false as soon as a subsequent key, mouse click, suspension or shutdown occurs.
pub fn wrap(target: HWND, pair: &str, valid: impl Fn() -> bool) -> Result<()> {
    if ACTIVE.swap(true, Ordering::AcqRel) {
        return Err(BUSY.into());
    }
    let _busy = Busy;
    let pair = Pair::parse(pair)?;
    let start = Instant::now();
    let _sta = com::Apartment::new().map_err(|_| "无法初始化选区读取线程。")?;
    let focused = focus(target);
    let process = pid(target);
    let check = || {
        require(
            valid()
                && target != 0
                && focused != 0
                && process != 0
                && pid(target) == process
                && unsafe { GetForegroundWindow() == target }
                && focus(target) == focused
                && start.elapsed() < Duration::from_millis(1500),
            CHANGED,
        )
    };
    apply(target, focused, &pair, &check, &|event| match event {
        Output::Copy => output::chord("Ctrl+C"),
        Output::Paste => output::chord("Ctrl+V"),
        Output::Empty(text) => output::text(text, true),
    })
}
