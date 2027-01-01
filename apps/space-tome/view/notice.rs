//! One click-through surface. All the visible notices are painted together;
//! the timer only removes expired notices, it never delays a new one.
use super::*;
use space_theme::Finish;
use std::{
    collections::VecDeque,
    mem::size_of,
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::LibraryLoader::GetModuleHandleW,
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
};

pub const CLASS: &str = "SpaceTome.Notice";
const MAX: usize = 3;
const WIDTH: i32 = 304;
const HEIGHT: i32 = 54;
const GAP: i32 = 7;
const EDGE: i32 = 16;
const KEY: u32 = 0x010203;
const EXPIRE: usize = 1;
const REFLOW: u32 = WM_APP + 1;

enum Kind {
    Toggle(&'static str, bool),
    Info,
    Warning,
}

struct Card {
    text: String,
    kind: Kind,
    until: Instant,
    height: i32,
}

#[derive(Default)]
struct Stack {
    cards: VecDeque<Card>,
    scale: f64,
}
impl Stack {
    fn push(&mut self, text: &str, kind: Kind, now: Instant) {
        let millis = match kind {
            Kind::Toggle(..) => 1600,
            Kind::Info => 2200,
            Kind::Warning => 4500,
        };
        self.cards.retain(|item| item.until > now);
        if self.cards.len() == MAX {
            self.cards.pop_front();
        }
        self.cards.push_back(Card {
            text: text.to_owned(),
            kind,
            height: HEIGHT,
            until: now + Duration::from_millis(millis),
        });
    }

    fn caption(&self) -> String {
        self.cards
            .iter()
            .map(|item| match item.kind {
                Kind::Toggle(_, on) => {
                    format!("{}{}", item.text, if on { "已开启" } else { "已关闭" })
                }
                _ => item.text.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn height(&self) -> i32 {
        self.cards
            .iter()
            .map(|c| c.height + GAP)
            .sum::<i32>()
            .saturating_sub(GAP)
            .max(0)
    }
    fn draw(&self, c: &mut Canvas) {
        let skin = crate::view::appearance::colors(space_theme::Module::Host);
        c.block(Box2(0, 0, WIDTH, self.height()), KEY, 0);
        let mut y = 0;
        for (index, item) in self.cards.iter().enumerate() {
            let latest = index + 1 == self.cards.len();
            let h = item.height;
            let ink = if latest { skin.ink } else { skin.soft };
            let surface = if latest { skin.card } else { skin.even };
            let border = if latest { skin.rim } else { skin.line };
            if skin.tactile() {
                // The outside edge touches the window's transparency key.
                // Keep that edge opaque and bevel only the parts on the paper.
                c.block(Box2(0, y + 3, WIDTH, h - 3), 0x94633d, 9);
                c.block(Box2(0, y, WIDTH, h - 3), 0xe2b678, 9);
                c.block(Box2(1, y + 1, WIDTH - 2, h - 5), surface, 8);
                c.block(Box2(66, y + 2, 1, h - 7), 0xe7bca1, 0);
                for x in [8, WIDTH - 8] {
                    c.finish(Box2(x - 2, y + 5, 5, 5), Finish::Brass, 2);
                }
            } else {
                c.block(Box2(0, y, WIDTH, h), border, 10);
                c.block(Box2(1, y + 1, WIDTH - 2, h - 2), surface, 9);
                c.glaze(Box2(1, y + 1, WIDTH - 2, h - 2), skin, 9);
            }
            let (badge, bg, fg) = match item.kind {
                Kind::Toggle(key, _) => (
                    key,
                    if latest { skin.strong } else { skin.line },
                    if latest { skin.on_accent() } else { skin.soft },
                ),
                Kind::Info => ("提示", skin.selected, skin.strong),
                Kind::Warning => ("注意", skin.warning_fill(), skin.warning(0x8c402a)),
            };
            let key = Box2(13, y + (h - 28) / 2, 47, 28);
            if skin.tactile() {
                let cap = match item.kind {
                    Kind::Toggle(..) if latest => Finish::Teal,
                    Kind::Toggle(..) => Finish::Ivory,
                    Kind::Info => Finish::Mint,
                    Kind::Warning => Finish::Amber,
                };
                c.keycap(Box2(key.0, key.1 - 2, key.2, key.3 + 1), cap, 6);
            } else {
                c.block(key, bg, 6);
                if latest {
                    c.tab_edge(skin, key);
                }
            }
            c.text(key, badge, 14, fg, true, true);
            if let Kind::Toggle(_, on) = item.kind {
                c.text(Box2(73, y, 145, h), &item.text, 17, ink, latest, false);
                let tag = Box2(WIDTH - 83, y + (h - 28) / 2, 69, 28);
                let (color, text) = if !latest {
                    (skin.line, skin.soft)
                } else if on {
                    (skin.selected, skin.active())
                } else {
                    (skin.even, skin.soft)
                };
                if skin.tactile() {
                    c.finish(
                        tag,
                        if on && latest {
                            Finish::Mint
                        } else {
                            Finish::Inset
                        },
                        10,
                    );
                    c.finish(
                        Box2(tag.0 + 6, tag.1 + 10, 7, 7),
                        if on { Finish::Teal } else { Finish::Coral },
                        3,
                    );
                } else {
                    c.block(tag, color, 14);
                }
                c.text(
                    if skin.tactile() {
                        Box2(tag.0 + 9, tag.1, tag.2 - 9, tag.3)
                    } else {
                        tag
                    },
                    if on { "已开启" } else { "已关闭" },
                    15,
                    text,
                    latest,
                    true,
                );
            } else {
                unsafe {
                    body(c.dc, c.s, &item.text, ink, Some((y, h)));
                }
            }
            y += h + GAP;
        }
    }
}

// Measure and paint with the same font, wrap width and flags.
unsafe fn body(dc: HDC, s: f64, message: &str, color: u32, slot: Option<(i32, i32)>) -> i32 {
    let f = font(s, 16, false);
    let _selected = space_platform::gdi::Selection::select(dc, f.raw());
    let text = wide(message);
    let flags = DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL;
    let mut r = Box2(72, 0, WIDTH - 87, 0).rect(s);
    DrawTextW(dc, text.as_ptr(), -1, &mut r, flags | DT_CALCRECT);
    let lines = ((r.bottom - r.top) as f64 / s).ceil() as i32;
    if let Some((y, h)) = slot {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, rgb(color));
        let pad = ((h - lines) / 2).max(8);
        r = Box2(72, y + pad, WIDTH - 87, h - pad - 5).rect(s);
        DrawTextW(dc, text.as_ptr(), -1, &mut r, flags | DT_END_ELLIPSIS);
    }
    (lines + 22).clamp(HEIGHT, 180)
}

thread_local! { static STACK:RefCell<Stack>=RefCell::new(Stack::default()); }

pub struct Popup {
    hwnd: HWND,
    _class: Option<space_platform::window::WindowClass>,
}

impl Popup {
    pub unsafe fn new() -> Self {
        let name = wide(CLASS);
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            lpfnWndProc: Some(window),
            ..zeroed()
        };
        let Ok(class) = space_platform::window::WindowClass::shared(&wc) else {
            return Self {
                hwnd: 0,
                _class: None,
            };
        };
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            name.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            0,
            0,
            instance,
            null(),
        );
        if hwnd != 0 && SetLayeredWindowAttributes(hwnd, rgb(KEY), 255, LWA_COLORKEY) == 0 {
            DestroyWindow(hwnd);
            return Self {
                hwnd: 0,
                _class: None,
            };
        }
        Self {
            hwnd,
            _class: class,
        }
    }
    pub fn message(&self, text: &str, warning: bool) {
        self.push(text, if warning { Kind::Warning } else { Kind::Info });
    }
    pub fn toggle(&self, key: &'static str, name: &str, on: bool) {
        self.push(name, Kind::Toggle(key, on));
    }
    fn push(&self, text: &str, kind: Kind) {
        if self.hwnd == 0 {
            return;
        }
        STACK.with(|s| s.borrow_mut().push(text, kind, Instant::now()));
        unsafe {
            layout(self.hwnd, true);
        }
    }
    pub fn clear(&self) {
        if self.hwnd != 0 {
            unsafe {
                hide(self.hwnd);
            }
        }
    }
}
impl Drop for Popup {
    fn drop(&mut self) {
        self.clear();
        if self.hwnd != 0 {
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe fn hide(hwnd: HWND) {
    STACK.with(|s| s.borrow_mut().cards.clear());
    KillTimer(hwnd, EXPIRE);
    ShowWindow(hwnd, SW_HIDE);
    SetWindowTextW(hwnd, wide("").as_ptr());
}

unsafe fn layout(hwnd: HWND, fresh: bool) {
    let skin = crate::view::appearance::colors(space_theme::Module::Host);
    let now = Instant::now();
    let next = STACK.with(|s| {
        let mut s = s.borrow_mut();
        s.cards.retain(|item| item.until > now);
        s.cards.iter().map(|item| item.until).min()
    });
    let Some(next) = next else {
        hide(hwnd);
        return;
    };
    let target = if fresh { GetForegroundWindow() } else { hwnd };
    let monitor = MonitorFromWindow(target, MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..zeroed()
    };
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        hide(hwnd);
        return;
    }
    let work = info.rcWork;
    let mut x = 96;
    let mut y = 96;
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    let s = (x.max(96) as f64 / 96.0)
        .min((work.right - work.left).max(1) as f64 / (WIDTH + EDGE * 2) as f64);
    let px = |dip: i32| (dip as f64 * s).round() as i32;
    let window_dc = space_platform::gdi::WindowDc::get(hwnd);
    let dc = window_dc.raw();
    let (height, caption) = STACK.with(|sref| {
        let mut stack = sref.borrow_mut();
        stack.scale = s;
        for card in &mut stack.cards {
            if dc != 0 && !matches!(card.kind, Kind::Toggle(..)) {
                card.height = body(dc, s, &card.text, skin.ink, None);
            }
        }
        while stack.cards.len() > 1 && px(stack.height() + 2 * EDGE) > work.bottom - work.top {
            stack.cards.pop_front();
        }
        (px(stack.height()), stack.caption())
    });
    drop(window_dc);
    SetWindowTextW(hwnd, wide(&caption).as_ptr());
    let width = px(WIDTH);
    let left = work.right - px(EDGE) - width;
    let top = (work.bottom - px(EDGE) - height).max(work.top);
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        left,
        top,
        width,
        height,
        SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
    );
    InvalidateRect(hwnd, null(), 0);
    UpdateWindow(hwnd);
    let delay = next
        .saturating_duration_since(Instant::now())
        .as_millis()
        .max(1) as u32;
    if SetTimer(hwnd, EXPIRE, delay, None) == 0 {
        hide(hwnd);
    }
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => return HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => return 1,
        WM_CLOSE => hide(hwnd),
        WM_TIMER if wp == EXPIRE => layout(hwnd, false),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED if IsWindowVisible(hwnd) != 0 => {
            PostMessageW(hwnd, REFLOW, 0, 0);
        }
        REFLOW => layout(hwnd, false),
        WM_PAINT | WM_PRINTCLIENT => {
            let out = if msg == WM_PAINT { 0 } else { wp as HDC };
            STACK.with(|s| {
                let stack = s.borrow();
                buffered(
                    hwnd,
                    false,
                    out,
                    stack.scale,
                    space_theme::Module::Host,
                    |c| stack.draw(c),
                );
            });
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
