//! All prompts have the paper as owner. During a modal loop, the main window
//! routes remote toggles to its enabled popup instead of opening a second one.
use super::*;
pub unsafe fn foreground(owner: HWND) {
    let dialog = GetWindow(owner, GW_ENABLEDPOPUP);
    let target = if dialog != 0 && dialog != owner {
        dialog
    } else {
        GetLastActivePopup(owner)
    };
    if target != 0 {
        BringWindowToTop(target);
        SetForegroundWindow(target);
    }
}

use chrome::{area, Font};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Question {
    Close,
    Conflict,
    Recover,
    Share,
    Recycle,
    UpdatePreset,
    DeletePreset,
    Error,
    SnippetError,
}

struct Dialog<'a> {
    title: &'a str,
    message: &'a str,
    initial: Option<&'a str>,
    // Buttons are listed right to left, in the original order.
    buttons: Vec<(i32, &'a str)>,
    primary: i32,
    danger: bool,
    escape: i32,
    dpi: i32,
    font: Font,
    result: RefCell<Option<String>>,
}

// Empty standard dialog template followed by the menu, class and title WORDs.
// DialogBox handles owner disabling, z order, tab navigation and IME routing.
#[repr(C, align(4))]
struct Template {
    dialog: DLGTEMPLATE,
    strings: [u16; 3],
}

impl Dialog<'_> {
    unsafe fn run(&self, owner: HWND) -> i32 {
        let top = GetWindowLongW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST;
        let template = Template {
            dialog: DLGTEMPLATE {
                style: WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32,
                dwExtendedStyle: top | WS_EX_DLGMODALFRAME,
                cx: 180,
                cy: 75,
                ..zeroed()
            },
            strings: [0; 3],
        };
        let choice = DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            &template.dialog,
            owner,
            Some(dialog_proc),
            self as *const _ as isize,
        );
        if IsWindow(owner) != 0 {
            PostMessageW(owner, WM_SETFOCUS, 0, 0);
        }
        choice as i32
    }
    unsafe fn layout(&self, h: HWND) -> bool {
        let owner = GetWindow(h, GW_OWNER);
        let parent = rect(owner);
        let s = |n: i32| n * self.dpi / 96;
        let named = self.initial.is_some();
        let pad = s(if named { 12 } else { 16 });
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut info,
        ) == 0
        {
            return false;
        }
        let work = info.rcWork;
        let w = s(if named {
            360
        } else if self.danger {
            560
        } else {
            480
        })
        .min(work.right - work.left - s(24));
        let mut text_area = area(0, 0, (w - 2 * pad).max(1), 0);
        let window_dc = space_platform::gdi::WindowDc::get(h);
        let dc = window_dc.raw();
        if dc == 0 {
            return false;
        }
        let old = SelectObject(dc, self.font.raw());
        let measured = DrawTextW(
            dc,
            wide(self.message).as_mut_ptr(),
            -1,
            &mut text_area,
            DT_NOPREFIX | DT_WORDBREAK | DT_CALCRECT,
        );
        let widths = self
            .buttons
            .iter()
            .map(|(_, label)| {
                if self.buttons.len() == 1 {
                    w - 2 * pad
                } else {
                    (chrome::measure(dc, self.font.raw(), label).cx + s(20)).max(s(62))
                }
            })
            .collect::<Vec<_>>();
        SelectObject(dc, old);
        let footer = s(if named { 40 } else { 42 });
        let height = if named {
            s(115)
        } else {
            (measured + 2 * pad + footer + s(16))
                .max(s(210))
                .min(work.bottom - work.top - s(78))
        };
        if w <= 2 * pad || height <= 2 * pad + footer {
            return false;
        }
        let mut outer = area(0, 0, w, height);
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        AdjustWindowRectExForDpi(&mut outer, style, 0, ex, self.dpi as u32);
        let ww = outer.right - outer.left;
        let hh = outer.bottom - outer.top;
        let x = ((parent.left + parent.right - ww) / 2)
            .max(work.left)
            .min(work.right - ww);
        let y = ((parent.top + parent.bottom - hh) / 2)
            .max(work.top)
            .min(work.bottom - hh);
        SetWindowTextW(h, wide(self.title).as_ptr());
        SetWindowPos(
            h,
            if GetWindowLongW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 {
                HWND_TOPMOST
            } else {
                HWND_TOP
            },
            x,
            y,
            ww,
            hh,
            SWP_NOACTIVATE,
        );
        let add = |class: &str, text: &str, id: i32, extra: u32, r: RECT| {
            let z = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | extra,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                h,
                id as isize,
                GetModuleHandleW(null()),
                null(),
            );
            if z != 0 {
                SendMessageW(z, WM_SETFONT, self.font.raw() as usize, 1);
            }
            z
        };
        let body_height = height - 2 * pad - footer;
        let input = if let Some(value) = self.initial {
            let field = add(
                "EDIT",
                value,
                3,
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                area(pad, pad, w - pad, pad + s(25)),
            );
            if field == 0 {
                return false;
            }
            SendMessageW(field, EM_SETSEL, 0, -1);
            field
        } else {
            let body = area(pad, pad + s(2), w - pad, pad + body_height);
            let long = measured > body_height - s(4);
            let label = if long {
                add(
                    "EDIT",
                    &self.message.replace('\n', "\r\n"),
                    4,
                    (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32 | WS_VSCROLL,
                    body,
                )
            } else {
                add("STATIC", self.message, 4, 0x80, body)
            }; // SS_NOPREFIX
            if label == 0 {
                return false;
            }
            0
        };
        let gap = s(6);
        let available = w - 2 * pad - gap * (self.buttons.len() as i32 - 1);
        let total = widths.iter().sum::<i32>().max(1);
        let mut right = w - pad;
        for (&(id, text), width) in self.buttons.iter().zip(widths) {
            let width = if total > available {
                width * available / total
            } else {
                width
            };
            let r = area(
                right - width,
                height - pad - footer + s(3),
                right,
                height - pad - s(3),
            );
            if add("BUTTON", text, id, WS_TABSTOP | BS_OWNERDRAW as u32, r) == 0 {
                return false;
            }
            right -= width + gap;
        }
        let default = if named { IDOK } else { self.escape };
        SendMessageW(h, DM_SETDEFID, default as usize, 0);
        SetFocus(if named { input } else { GetDlgItem(h, default) });
        true
    }

    unsafe fn button(&self, item: &DRAWITEMSTRUCT) {
        let dc = item.hDC;
        let id = item.CtlID as i32;
        let dark = self.danger && id == self.primary;
        let bg = if dark {
            skin::ui().danger
        } else if self.primary == id {
            skin::ui().tile
        } else {
            skin::controls().map_or(PAPERS[2].1, |p| p.even)
        };
        let state = SaveDC(dc);
        let mut r = item.rcItem;
        chrome::fill(
            dc,
            r,
            if item.itemState & ODS_SELECTED != 0 {
                canvas::blend(bg, skin::ui().ink, 0.15)
            } else {
                bg
            },
        );
        SetBkMode(dc, TRANSPARENT as i32);
        chrome::center(
            dc,
            self.font.raw(),
            r,
            &caption(item.hwndItem),
            if dark { skin::ui().on } else { skin::ui().text },
        );
        if item.itemState & ODS_FOCUS != 0 {
            InflateRect(&mut r, -3, -3);
            DrawFocusRect(dc, &r);
        }
        RestoreDC(dc, state);
    }
}

unsafe extern "system" fn dialog_proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l);
        if !(&*(l as *const Dialog)).layout(h) {
            EndDialog(h, -1);
        }
        return 0;
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog;
    if ptr.is_null() {
        return 0;
    }
    let d = &*ptr;
    match m {
        WM_ERASEBKGND => {
            if let Some(stops) = skin::controls()
                .and_then(|p| p.surface(client(h).bottom * 96 / GetDpiForWindow(h).max(1) as i32))
            {
                space_platform::gdi::motion::dialog(h, w as HDC, client(h), stops, skin::motion());
                return 1;
            }
            space_platform::gdi::motion::stop(h);
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let bg = if m == WM_CTLCOLOREDIT {
                skin::ui().sheet
            } else {
                skin::ui().card
            };
            SetTextColor(w as HDC, rgb(skin::ui().text));
            if m == WM_CTLCOLORSTATIC {
                if let Some(stops) = skin::controls().and_then(|p| {
                    p.surface(client(h).bottom * 96 / GetDpiForWindow(h).max(1) as i32)
                }) {
                    let mut area = client(h);
                    MapWindowPoints(h, l, std::ptr::addr_of_mut!(area).cast(), 2);
                    space_platform::gdi::gradient(w as HDC, area, stops, 0);
                    SetBkMode(w as HDC, TRANSPARENT as i32);
                    return GetStockObject(NULL_BRUSH);
                }
            }
            SetBkColor(w as HDC, rgb(bg));
            SetDCBrushColor(w as HDC, rgb(bg));
            return GetStockObject(DC_BRUSH);
        }
        WM_DRAWITEM if l != 0 => d.button(&*(l as *const DRAWITEMSTRUCT)),
        WM_COMMAND if w >> 16 == 0 => {
            let mut id = (w & 0xffff) as i32;
            if id == IDCANCEL {
                id = d.escape;
            }
            if !d.buttons.iter().any(|&(button, _)| button == id) {
                return 0;
            }
            if id == IDOK && d.initial.is_some() {
                *d.result.borrow_mut() = Some(caption(GetDlgItem(h, 3)).trim().to_owned());
            }
            EndDialog(h, id as isize);
        }
        WM_CLOSE => {
            EndDialog(h, d.escape as isize);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            return 0;
        }
        _ => return 0,
    }
    1
}

pub(super) unsafe fn ask(h: HWND, text: &str, kind: Question) -> i32 {
    use Question::*;
    let (title, buttons, primary, escape) = match kind {
        Close => (
            "便笺尚未保存",
            vec![(IDCANCEL, "取消"), (IDYES, "保存并关闭"), (IDNO, "不保存")],
            IDYES,
            IDCANCEL,
        ),
        Conflict => (
            "文件已在外部改变",
            vec![(IDNO, "取消"), (IDYES, "覆盖磁盘文件")],
            0,
            IDNO,
        ),
        Recover => (
            "恢复便笺草稿",
            vec![(IDYES, "恢复到编辑器"), (IDNO, "放弃草稿")],
            IDYES,
            IDYES,
        ),
        Share => (
            "文件已在其他标签打开",
            vec![
                (IDCANCEL, "取消"),
                (IDNO, "转到原标签"),
                (IDYES, "继续同时打开"),
            ],
            IDYES,
            IDCANCEL,
        ),
        Recycle => (
            "删除便笺文件",
            vec![(IDNO, "取消"), (IDYES, "移入便笺回收站")],
            IDYES,
            IDNO,
        ),
        UpdatePreset => (
            "更新窗口位置",
            vec![(IDNO, "取消"), (IDYES, "更新")],
            IDYES,
            IDNO,
        ),
        DeletePreset => (
            "删除窗口位置",
            vec![(IDNO, "取消"), (IDYES, "删除")],
            IDYES,
            IDNO,
        ),
        SnippetError => ("剪藏提示", vec![(IDOK, "知道了")], 0, IDOK),
        Error => ("便笺提示", vec![(IDOK, "返回编辑")], 0, IDOK),
    };
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let model = Dialog {
        title,
        message: text,
        initial: None,
        buttons,
        primary,
        danger: matches!(kind, Recycle | DeletePreset),
        escape,
        dpi,
        font: Font::ui(dpi, 10., false),
        result: RefCell::new(None),
    };
    let reply = if h == 0 { -1 } else { model.run(h) };
    if reply < 0 {
        if matches!(kind, Error | SnippetError) {
            MessageBoxW(
                h,
                wide(text).as_ptr(),
                wide(if kind == SnippetError {
                    "剪藏提示"
                } else {
                    name()
                })
                .as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        }
        // Never interpret a dialog creation failure as permission to discard
        // the recovery draft, overwrite an external file or close dirty tabs.
        return escape;
    }
    reply
}
pub(super) unsafe fn warn(h: HWND, text: &str) {
    ask(h, text, Question::Error);
}
pub(super) unsafe fn prompt(h: HWND, title: &str, initial: &str) -> Option<String> {
    let verb = if title.starts_with("重命名") {
        "重命名"
    } else if title.starts_with("保存") {
        "保存"
    } else {
        "新建"
    };
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let model = Dialog {
        title,
        message: "",
        initial: Some(initial),
        buttons: vec![(IDOK, verb), (IDCANCEL, "取消")],
        primary: IDOK,
        danger: false,
        escape: IDCANCEL,
        dpi,
        font: Font::ui(dpi, 10., false),
        result: RefCell::new(None),
    };
    model.run(h);
    model.result.into_inner()
}
