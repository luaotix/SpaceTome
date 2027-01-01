#![windows_subsystem = "windows"]
//! Standalone local notes editor. Each document owns its RichEdit until the
//! last tab referencing it closes. No hooks or activity collection.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    mem::{size_of, zeroed},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::*,
    UI::{
        Controls::{
            EM_GETFIRSTVISIBLELINE, EM_LINEINDEX, EM_LINESCROLL, EM_SCROLLCARET, EM_SETSEL,
            WM_MOUSELEAVE,
        },
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};
mod actions;
#[cfg(test)]
#[path = "../../tests/SpaceNotes/render.rs"]
mod appearance;
mod canvas;
mod chrome;
mod dialog;
mod documents;
mod draw;
mod edit;
mod frame;
mod grid;
mod guide;
mod menus;
mod navigation;
mod pointer;
mod scroll;
mod skin;
// Retain the original data-format and editor regression tests only.
#[cfg(test)]
#[allow(dead_code)]
mod snippets;
mod store;
mod toolbar;
mod workspace;
use dialog::{ask, warn, Question};
use documents::{FileOperation, OpenTarget};
use draw::*;
use edit::{Projection, ATTEND, COMPOSITION, GRID_CELL, REDRAW, WHEEL};
use menus::MenuKind;
use store::*;
use workspace::*;

use space_platform::activation::{self, Focus};
use space_protocol::window::{OPACITY, PAGE, REVEAL_ONLY, SPACE_NOTES as CLASS, TOGGLE};
fn name() -> &'static str {
    if space_storage::daily_mode() {
        "便笺"
    } else {
        "便笺 · SpaceTome 隔离调试"
    }
}
const FIND_ID: isize = 101;
const TIMER_STYLE: usize = 1;
const TIMER_WRITE: usize = 2;
const TIMER_SESSION: usize = 3;
const TIMER_DRAFT: usize = 4;
const TIMER_CONTINUE: usize = 6;
const TIMER_RESIZE: usize = 7;
const RELAYOUT: u32 = WM_APP + 57;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
unsafe fn shown(h: HWND) -> bool {
    GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0
}
fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
fn checked_profile(exe: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let dir = exe.parent().ok_or("无法取得程序目录。")?;
    space_storage::workspace(dir).map_err(|e| e.to_string())
}
unsafe fn caption(h: HWND) -> String {
    let mut buf = vec![0; GetWindowTextLengthW(h).max(0) as usize + 1];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n as usize])
}
unsafe fn rect(h: HWND) -> RECT {
    let mut r = zeroed();
    GetWindowRect(h, &mut r);
    r
}
unsafe fn client(h: HWND) -> RECT {
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    r
}
unsafe fn bounds(saved: [i32; 4]) -> [i32; 4] {
    bounds_with_default(saved, 800, 540)
}
unsafe fn bounds_with_default(saved: [i32; 4], default_w: i32, default_h: i32) -> [i32; 4] {
    let [x, y, w, h] = saved;
    let valid = (380..=16000).contains(&w) && (210..=10000).contains(&h);
    let mut pt = POINT {
        x: x.saturating_add(w / 2),
        y: y.saturating_add(h / 2),
    };
    if !valid {
        GetCursorPos(&mut pt);
    }
    let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..zeroed()
    };
    let mut work = if GetMonitorInfoW(monitor, &mut info) != 0 {
        info.rcWork
    } else {
        zeroed()
    };
    if work.right <= work.left || work.bottom <= work.top {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as _, 0);
    }
    let mut dpi = GetDpiForSystem().max(96);
    let mut dy = dpi;
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy) < 0 {
        dpi = GetDpiForSystem().max(96);
    }
    let s = |n: i32| n * dpi as i32 / 96;
    let width = (work.right - work.left).max(1);
    let height = (work.bottom - work.top).max(1);
    let w = (if valid { w } else { s(default_w) })
        .max(s(480))
        .min(width);
    let h = (if valid { h } else { s(default_h) })
        .max(s(260))
        .min(height);
    let x = if valid { x } else { work.right - w - s(20) };
    let y = if valid {
        y
    } else {
        work.top + (height - h) / 2
    };
    [
        x.clamp(work.left, work.left + width - w),
        y.clamp(work.top, work.top + height - h),
        w,
        h,
    ]
}

struct Doc {
    h: HWND,
    expected: Option<Vec<u8>>,
    disk: String,
    source: String,
    view: Projection,
    prefs: Prefs,
    dirty: bool,
    pending: bool,
    stale: bool,
    draft_due: bool,
    line: (usize, usize),
    restore: bool,
    blur: Option<(i32, i32)>,
    modified_line: Option<(usize, usize)>,
    reset: bool,
    continuation: Option<usize>,
}
impl Doc {
    unsafe fn change(&mut self) {
        self.view.preview = false;
        self.stale = true;
        self.dirty = true;
        self.draft_due = true;
    }
    unsafe fn sync(&mut self) {
        if !self.stale {
            return;
        }
        let now = edit::raw(self.h);
        self.dirty = now != self.disk;
        if now != self.source {
            edit::map_marks(&self.source, &now, &mut self.prefs.marks);
            let before = self.view.lines.len();
            if let Some((lo, hi)) = self.view.update(&self.source, &now) {
                let delta = self.view.lines.len() as isize - before as isize;
                let old_end = hi.saturating_add_signed(-delta);
                let map = |pos: usize| {
                    if pos > old_end {
                        pos.saturating_add_signed(delta)
                    } else {
                        pos.min(hi)
                    }
                };
                self.line = (map(self.line.0), map(self.line.1));
                self.continuation = self.continuation.map(map);
                self.modified_line = Some(
                    self.modified_line
                        .map_or((lo, hi), |(a, b)| (lo.min(map(a)), hi.max(map(b)))),
                );
            } else {
                self.view = Projection::new(&now);
                self.modified_line = None;
                self.reset = true;
            }
            self.source = now;
        }
    }
    // Both a click in a grid and a find result must reveal the Markdown
    // source before RichEdit places its caret. Limit styling to the old and
    // new runs even for a search in a document with hundreds of tables.
    unsafe fn reveal(&mut self, a: i32, b: i32) {
        self.view.preview = false;
        if self.stale {
            self.format(false);
        }
        edit::select(self.h, a, b);
        let next = (self.view.line(a), self.view.line(b));
        let old = self.view.expand(self.line.0, self.line.1);
        let target = self.view.expand(next.0, next.1);
        for (lo, hi) in [old, target] {
            if let Some(&start) = self.view.lines.get(lo) {
                let end = self.view.lines.get(hi + 1).copied().unwrap_or(-1);
                self.view.apply_at(self.h, &self.prefs, start, end, (a, b));
            }
            if old == target {
                break;
            }
        }
        self.line = next;
        SendMessageW(self.h, EM_SCROLLCARET, 0, 0);
    }
    unsafe fn format_lines(&self, left: usize, right: usize) {
        let (lo, hi) = self.view.expand(left, right);
        let Some(&start) = self.view.lines.get(lo) else {
            return;
        };
        let end = self.view.lines.get(hi + 1).copied().unwrap_or(-1);
        self.view.apply(self.h, &self.prefs, start, end);
    }
    unsafe fn continue_style(&mut self) {
        if let Some(start) = self.continuation {
            let next = start + 200;
            self.format_lines(start, next - 1);
            self.continuation = (next < self.view.lines.len()).then_some(next);
            if self.continuation.is_some() {
                SetTimer(GetParent(self.h), TIMER_CONTINUE, 24, None);
            }
        }
    }
    unsafe fn format(&mut self, full: bool) {
        let (a, b) = edit::range(self.h);
        let stale = self.stale;
        self.sync();
        let new = (self.view.line(a), self.view.line(b));
        if full || self.reset {
            self.continuation = None;
            if self.view.lines.len() > 400 {
                // RichEdit must be styled on the GUI thread. Bound the work
                // in each turn and include the cursor region immediately.
                self.continuation = Some(0);
                self.continue_style();
                if new.1 >= 200 {
                    self.format_lines(new.0.saturating_sub(25), new.1 + 25)
                }
            } else {
                self.view.apply(self.h, &self.prefs, 0, -1);
            }
        } else if stale || new != self.line || self.modified_line.is_some() {
            for (left, right) in [self.line, new] {
                self.format_lines(left.saturating_sub(1), right + 1);
                if new == self.line {
                    break;
                }
            }
            if let Some((a, b)) = self.modified_line {
                if a < new.0.saturating_sub(1) || b > new.1 + 1 {
                    self.format_lines(a, b);
                }
            }
        }
        self.line = new;
        self.stale = false;
        self.reset = false;
        self.modified_line = None;
    }
    unsafe fn reflow(&mut self) {
        let at = edit::ReadingPosition::capture(self.h, 0);
        self.format(true);
        if let Some(at) = at {
            edit::jump(self.h, at.target(self.h));
        }
    }
    unsafe fn remember(&mut self) {
        (self.prefs.start, self.prefs.end) = edit::range(self.h);
        self.prefs.scroll = edit::scroll(self.h);
        if let Some((from, to)) = self.blur {
            if (to - self.prefs.scroll).abs() <= 2 {
                self.prefs.scroll = from
            }
        }
        let delta = self.prefs.scroll - edit::scroll(self.h);
        if let Some(at) = edit::ReadingPosition::capture(self.h, delta) {
            self.prefs.top_character = Some(at.character);
            self.prefs.top_offset = (at.offset as f64 * 96.
                / GetDpiForWindow(self.h).max(96) as f64)
                .clamp(-512., 512.);
        } else {
            self.prefs.top_character = None;
        }
        self.prefs.fingerprint = edit::fingerprint(&self.source);
    }
    unsafe fn remember_into(&mut self, prefs: &mut Prefs) {
        if !self.dirty {
            self.remember();
            *prefs = self.prefs.clone();
        } else {
            // Appearance can safely persist independently. A dirty selection,
            // scroll position and paragraph marks belong only to the draft.
            prefs.size = self.prefs.size;
            prefs.gap = self.prefs.gap;
            prefs.paper = self.prefs.paper;
            prefs.numbers = self.prefs.numbers;
        }
    }
}
enum SaveBase {
    Loaded,
    // A missing file is a distinct, explicitly confirmed conflict.
    Confirmed(Option<Vec<u8>>),
}

struct App {
    return_to: activation::ReturnTo,
    visits: space_platform::navigation::History<navigation::Location>,
    h: HWND,
    find: HWND,
    guide: guide::Guide,
    fonts: chrome::Fonts,
    query_empty: bool,
    scroll: scroll::Bars,
    menu_open: bool,
    pressed: Option<Action>,
    tip: pointer::Tip,
    dpi: i32,
    store: Store,
    worker: Writer,
    session: Session,
    docs: BTreeMap<String, Doc>,
    window_active: bool,
    hidden: bool,
    pinned: bool,
    helping: bool,
    searching: bool,
    ime: bool,
    opacity: i32,
    opacity_remainder: i32,
    matches: Vec<(usize, i32, i32)>,
    hit: Option<usize>,
    hits: frame::Hits,
    hits_dirty: bool,
    moving: Option<usize>,
    toolbar: i32,
    hover: Option<Action>,
}
impl App {
    // USER32 may dispatch shutdown inside a menu/dialog while the App borrow
    // is held. Snapshot before handing over control. Only the writer channel
    // (never a document reference) is needed by the nested message loop.
    unsafe fn modal<T>(&mut self, show: impl FnOnce(HWND) -> T) -> T {
        self.draft();
        self.remember();
        let previous = MODAL_WRITER.with(|w| w.replace(Some(self.worker.queue.clone())));
        let answer = show(self.h);
        MODAL_WRITER.with(|w| w.replace(previous));
        self.repaint();
        answer
    }
    unsafe fn question(&mut self, text: &str, kind: Question) -> i32 {
        self.modal(|h| dialog::ask(h, text, kind))
    }
    unsafe fn prompt(&mut self, title: &str, initial: &str) -> Option<String> {
        self.modal(|h| dialog::prompt(h, title, initial))
    }
    unsafe fn alert(&mut self, text: &str) {
        self.modal(|h| dialog::warn(h, text))
    }
    fn focus_target(&self) -> Focus {
        Focus::Control(if self.helping {
            self.h
        } else if self.searching {
            self.find
        } else {
            self.docs[&self.current_file()].h
        })
    }
    unsafe fn focus(&self) {
        self.focus_target()
            .apply(self.h, cfg!(test) || space_storage::isolated_station());
    }
    unsafe fn remember(&mut self) {
        if IsIconic(self.h) == 0 && IsZoomed(self.h) == 0 {
            let r = rect(self.h);
            self.session.bounds = [r.left, r.top, r.right - r.left, r.bottom - r.top];
        }
        for (file, d) in &mut self.docs {
            if !d.restore {
                d.remember_into(self.session.docs.entry(file.clone()).or_default());
            }
        }
        if let Ok(data) = serde_json::to_vec_pretty(&self.session) {
            let _ = self.worker.queue.send(Request::Session(data));
        }
    }
    unsafe fn draft(&mut self) {
        for (file, d) in &mut self.docs {
            if d.draft_due {
                d.sync();
                let data = d.dirty.then(|| d.source.as_bytes().to_vec());
                d.draft_due = false;
                let _ = self.worker.queue.send(Request::Draft(file.clone(), data));
            }
        }
    }
    unsafe fn queue_save(&mut self, file: &str, base: SaveBase) {
        let Some(d) = self.docs.get_mut(file) else {
            return;
        };
        d.sync();
        if !d.dirty || d.pending {
            return;
        }
        let current = match base {
            SaveBase::Loaded => d.expected.clone(),
            SaveBase::Confirmed(external) => external,
        };
        let data = encode(&d.source, &current);
        if self
            .worker
            .queue
            .send(Request::Save(file.into(), current, data))
            .is_ok()
        {
            d.pending = true;
            self.later(TIMER_WRITE, 70)
        } else {
            self.alert("保存线程异常。正文仍在编辑器中，请先复制内容。")
        }
    }
    unsafe fn process_write_replies(&mut self, wait: bool) {
        loop {
            let pending = self.docs.values().any(|d| d.pending);
            if !pending {
                KillTimer(self.h, TIMER_WRITE);
            }
            let reply = if wait && pending {
                self.worker.replies.recv().ok()
            } else {
                self.worker.replies.try_recv().ok()
            };
            let Some((file, outcome)) = reply else { break };
            if let Some(d) = self.docs.get_mut(&file) {
                d.pending = false;
            }
            match outcome {
                Outcome::Saved(bytes) => {
                    if let Some(d) = self.docs.get_mut(&file) {
                        d.sync();
                        d.expected = Some(bytes);
                        if let Ok(text) = decode(&d.expected) {
                            d.disk = text;
                        }
                        d.dirty = d.source != d.disk;
                        d.draft_due = true;
                        self.draft();
                    }
                }
                Outcome::Conflict(external) => {
                    let question = format!(
                        "「{}」已被其他程序修改或删除。\n\n取消会保留窗口和磁盘两边的内容。选择覆盖会先备份现有文件，再写入当前栏的文字。",
                        label(&file)
                    );
                    if self.question(&question, Question::Conflict) == IDYES {
                        self.queue_save(&file, SaveBase::Confirmed(external));
                    }
                }
                Outcome::Error(e) => self.alert(&format!("{} 写入失败。\n{e}", label(&file))),
            }
        }
        self.repaint();
    }
    unsafe fn later(&self, id: usize, delay: u32) {
        SetTimer(self.h, id, delay, None);
    }
    unsafe fn repaint(&mut self) {
        self.hits_dirty = true;
        InvalidateRect(self.h, null(), 0);
    }
    unsafe fn changed(&mut self, h: HWND) {
        if let Some(d) = self.docs.values_mut().find(|d| d.h == h) {
            d.change();
            self.later(TIMER_STYLE, 120);
            self.later(TIMER_DRAFT, 900);
            self.later(TIMER_SESSION, 1200);
            self.repaint();
        }
    }
}

fn xy(l: isize) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
unsafe fn resize_target(h: HWND, l: isize) -> Option<isize> {
    if IsZoomed(h) != 0 {
        return None;
    }
    let r = rect(h);
    let (x, y) = xy(l);
    let b = (GetDpiForWindow(h) as i32 / 24).max(4);
    let edge = match (
        x < r.left + b,
        x >= r.right - b,
        y < r.top + b,
        y >= r.bottom - b,
    ) {
        (true, _, true, _) => HTTOPLEFT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        _ => return None,
    };
    Some(edge as isize)
}
impl App {
    unsafe fn message(&mut self, m: u32, w: usize, l: isize) -> Option<isize> {
        if space_platform::navigation::handle(m, w, l, |direction| self.travel(direction)) {
            return Some(1);
        }
        let h = self.h;
        let (x, y) = xy(l);
        if !self.ime && skin::take_change() {
            for d in self.docs.values_mut() {
                canvas::paper(d.h, skin::paper(d.prefs.paper));
                if shown(d.h) {
                    d.reflow()
                } else {
                    d.reset = true
                }
            }
        }
        match m {
            space_storage::theme::CHANGED => {
                self.tip.recolor(pointer::hint_style(self.dpi));
                self.repaint();
            }
            WM_PAINT => self.paint(),
            WM_COMMAND if l == self.find && matches!(w >> 16, 0x100 | 0x200) => {
                if w >> 16 == 0x200 && self.ime {
                    self.ime = false;
                    self.search(true);
                }
                self.repaint();
            }
            WM_COMMAND if w >> 16 == 0x300 => {
                if l == self.find && self.ime {
                    return Some(0);
                } else if l == self.find {
                    self.search(true)
                } else {
                    self.changed(l)
                }
            }
            WM_COMMAND if w >> 16 == 0x602 => {
                if let Some(i) = self
                    .session
                    .tab()
                    .files
                    .iter()
                    .position(|file| self.docs[file].h == l)
                {
                    self.pulse(i);
                }
                self.repaint();
                self.later(TIMER_SESSION, 900)
            }
            WM_TIMER => {
                if w != TIMER_WRITE {
                    KillTimer(h, w);
                }
                match w {
                    TIMER_STYLE if !self.ime => {
                        let mut changed = false;
                        let mut margin_changed = false;
                        for name in &self.session.tab().files {
                            let margin = self.margin(&self.docs[name]);
                            let d = self.docs.get_mut(name).unwrap();
                            changed |= d.stale;
                            d.format(false);
                            margin_changed |= margin != self.margin(&self.docs[name]);
                        }
                        if margin_changed {
                            self.layout();
                        }
                        if changed {
                            self.search(false)
                        }
                        self.repaint();
                    }
                    TIMER_WRITE => self.process_write_replies(false),
                    TIMER_RESIZE if !self.ime && !self.helping => {
                        for name in &self.session.tab().files {
                            let d = self.docs.get_mut(name).unwrap();
                            if !d.view.tables.is_empty() {
                                d.reflow();
                            }
                        }
                    }
                    TIMER_CONTINUE if !self.ime => {
                        for name in &self.session.tab().files {
                            let d = self.docs.get_mut(name).unwrap();
                            if d.stale {
                                self.later(TIMER_CONTINUE, 140);
                                break;
                            }
                            d.continue_style();
                        }
                    }
                    TIMER_SESSION if !self.ime => {
                        self.remember();
                        self.process_write_replies(false);
                    }
                    TIMER_DRAFT if !self.ime => self.draft(),
                    pointer::SHOW_TIP => self.show_tip(),
                    pointer::HIDE_TIP => self.tip.hide(),
                    n if (scroll::IDLE..scroll::IDLE + 3).contains(&n) => {
                        let i = n - scroll::IDLE;
                        if self.hover != Some(Action::Scroll(i))
                            && self.scroll.drag.is_none_or(|v| v.0 != i)
                        {
                            self.scroll.visible[i] = false;
                            self.repaint();
                        }
                    }
                    _ => {}
                }
            }
            COMPOSITION => {
                self.ime = w != 0;
                self.hits_dirty = true;
                self.hide_tip();
                if !self.ime && l == self.find {
                    self.search(true)
                } else if !self.ime {
                    self.changed(l);
                    self.later(TIMER_CONTINUE, 180)
                }
            }
            edit::BEGIN_EDIT => {
                if let Some(d) = self.docs.values_mut().find(|d| d.h == l && d.view.preview) {
                    d.view.preview = false;
                    d.modified_line = Some(d.line);
                    self.later(TIMER_STYLE, 85);
                }
            }
            ATTEND => {
                if let Some(i) = self
                    .session
                    .tab()
                    .files
                    .iter()
                    .position(|file| self.docs[file].h == l)
                {
                    self.session.tab_mut().active_pane = i;
                    self.repaint();
                }
            }
            REDRAW => {
                self.repaint();
                self.later(TIMER_STYLE, 85);
                self.later(TIMER_SESSION, 900);
            }
            GRID_CELL => {
                if let Some(d) = self.docs.values_mut().find(|d| d.h == l) {
                    let pos = w as i32;
                    d.reveal(pos, pos);
                    self.repaint();
                }
            }
            WHEEL | WM_MOUSEWHEEL => {
                self.hide_tip();
                self.wheel_at(w, l)
            }
            scroll::NEAR => {
                if let Some(i) = self
                    .session
                    .tab()
                    .files
                    .iter()
                    .position(|file| self.docs[file].h == l)
                {
                    self.pulse(i);
                }
            }
            WM_SETFOCUS => self.focus(),
            WM_CLOSE => self.close(None),
            WM_QUERYENDSESSION => {
                self.draft();
                self.remember();
                return Some(1);
            }
            WM_ENDSESSION if w != 0 => {
                self.draft();
                self.remember();
                self.worker.finish();
            }
            WM_ACTIVATE => {
                self.window_active = w & 0xffff != 0;
                self.set_hover(None);
                if !self.window_active {
                    self.hidden = false;
                    self.draft();
                }
                self.layout();
                return None;
            }
            WM_DPICHANGED => {
                self.hide_tip();
                self.dpi = ((w & 0xffff) as i32).max(96);
                self.font();
                if l != 0 {
                    let r = &*(l as *const RECT);
                    MoveWindow(h, r.left, r.top, r.right - r.left, r.bottom - r.top, 1);
                }
                self.layout();
            }
            RELAYOUT | WM_SIZE => {
                self.hide_tip();
                if IsIconic(h) == 0 {
                    self.layout();
                    self.later(TIMER_SESSION, 800);
                } else {
                    self.clear_hits();
                }
            }
            WM_MOVE => {
                self.hide_tip();
                self.later(TIMER_SESSION, 800)
            }
            WM_RBUTTONDOWN => {
                self.hide_tip();
                return None;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => self.pointer_down(x, y, m == WM_LBUTTONDBLCLK),
            WM_MOUSEMOVE => self.pointer_move(x, y),
            WM_MOUSELEAVE => self.set_hover(None),
            WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE => {
                self.pointer_up(x, y, m == WM_LBUTTONUP)
            }
            WM_SETCURSOR if l as u16 == HTCLIENT as u16 => {
                let mut p = zeroed();
                GetCursorPos(&mut p);
                ScreenToClient(h, &mut p);
                let cursor = match self.zone(p.x, p.y) {
                    Some(Action::Divider(_)) => IDC_SIZEWE,
                    Some(Action::Counter | Action::Meter | Action::Scroll(_)) | None => IDC_ARROW,
                    Some(_) => IDC_HAND,
                };
                SetCursor(LoadCursorW(0, cursor));
                return Some(1);
            }
            WM_MBUTTONUP => self.middle_click(x, y),
            WM_CONTEXTMENU => {
                if w as HWND == self.find {
                    return None;
                }
                let mut pt = POINT { x, y };
                ScreenToClient(h, &mut pt);
                self.show_context_menu(w as HWND, pt.x, pt.y);
            }
            TOGGLE | REVEAL_ONLY => {
                use activation::{Intent, Transition};
                let intent = if m == TOGGLE {
                    Intent::Toggle
                } else {
                    Intent::Open
                };
                let isolated = cfg!(test) || space_storage::isolated_station();
                let busy = self.ime
                    || self.menu_open
                    || self.moving.is_some()
                    || self.pressed.is_some()
                    || self.scroll.drag.is_some()
                    || GetCapture() != 0;
                match intent.resolve(h, true, busy, isolated) {
                    Transition::Busy => report(h, w, activation::Outcome::Busy),
                    Transition::Dismiss => self.close(Some(w)),
                    Transition::Open | Transition::Recall => {
                        if activation::foreground() != h {
                            self.return_to = activation::ReturnTo::capture(h);
                        }
                        let outcome =
                            activation::present_companion(h, self.focus_target(), isolated);
                        self.window_active =
                            activation::foreground() == h || isolated && GetActiveWindow() == h;
                        self.layout();
                        report(h, w, outcome);
                    }
                }
            }
            PAGE if matches!(w as i32, -1 | 1) => self.page(w as i32),
            edit::PAGE_KEY => self.follow_page(l, w != 0),
            OPACITY if w == 0 => self.opacity_remainder = 0,
            OPACITY => {
                self.opacity_remainder = self.opacity_remainder.saturating_add(w as i32);
                let steps = self.opacity_remainder / 120;
                self.opacity_remainder %= 120;
                if steps == 0 {
                    return Some(0);
                }
                self.opacity = (self.opacity + 5 * steps).clamp(30, 100);
                SetLayeredWindowAttributes(
                    h,
                    0,
                    ((255 * self.opacity + 50) / 100) as u8,
                    LWA_ALPHA,
                );
                self.repaint();
            }
            _ => return None,
        }
        Some(0)
    }
}
thread_local! {
    static APP:RefCell<Option<App>>=const{RefCell::new(None)};
    static MODAL_WRITER:RefCell<Option<std::sync::mpsc::Sender<Request>>>=const{RefCell::new(None)};
}
fn modal_checkpoint(end: bool) -> Option<bool> {
    let queue = MODAL_WRITER.with(|slot| slot.borrow().clone())?;
    let (tx, rx) = std::sync::mpsc::channel();
    let done = queue.send(Request::Barrier(tx)).is_ok()
        && rx.recv_timeout(std::time::Duration::from_secs(3)).is_ok();
    if end {
        let _ = queue.send(Request::Stop);
    }
    Some(done)
}
unsafe extern "system" fn window(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if let Some(result) = space_platform::window::client_frame(h, m, w) {
        return result;
    }
    if matches!(m, TOGGLE | REVEAL_ONLY) && !activation::current_toggle(l) {
        report(h, w, activation::Outcome::Superseded);
        return 0;
    }
    if m == space_storage::theme::CHANGED || m == WM_SHOWWINDOW && w != 0 {
        if !skin::refresh(h) && m == space_storage::theme::CHANGED {
            return 0;
        }
    }
    if m == WM_QUERYENDSESSION || m == WM_ENDSESSION && w != 0 {
        if let Some(done) = modal_checkpoint(m == WM_ENDSESSION) {
            return isize::from(m == WM_QUERYENDSESSION && done);
        }
    }
    match m {
        // USER32 may ask for the edit colors inside MoveWindow, while the
        // layout code already has a mutable borrow of the application.
        WM_CTLCOLOREDIT if l != 0 && GetDlgCtrlID(l) == FIND_ID as i32 => {
            let dc = w as HDC;
            SetTextColor(dc, rgb(skin::ui().text));
            SetBkColor(dc, rgb(skin::ui().frost));
            SetDCBrushColor(dc, rgb(skin::ui().frost));
            return GetStockObject(DC_BRUSH);
        }
        WM_MEASUREITEM | WM_DRAWITEM if w == 0 => {
            if let Some(answer) = menus::owner_draw(h, m, l) {
                return answer;
            }
        }
        WM_DESTROY => {
            begin_clipboard_exit(h);
            PostQuitMessage(0);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_GETMINMAXINFO => {
            let info = &mut *(l as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(h).max(96) as i32;
            info.ptMinTrackSize = POINT {
                x: dpi * 480 / 96,
                y: dpi * 260 / 96,
            };
            return 0;
        }
        WM_NCHITTEST => {
            if let Some(hit) = resize_target(h, l) {
                return hit;
            }
        }
        TOGGLE | REVEAL_ONLY | WM_CLOSE if IsWindowEnabled(h) == 0 => {
            dialog::foreground(h);
            if m != WM_CLOSE {
                report(h, w, activation::Outcome::Busy);
            }
            return 0;
        }
        _ => {}
    }
    let response = APP.with(|slot| {
        let Ok(mut borrow) = slot.try_borrow_mut() else {
            return match m {
                WM_SIZE => {
                    PostMessageW(h, RELAYOUT, 0, 0);
                    Some(0)
                }
                TOGGLE | REVEAL_ONLY => {
                    report(h, w, activation::Outcome::Busy);
                    Some(0)
                }
                WM_CLOSE | PAGE | OPACITY => Some(0),
                _ => None,
            };
        };
        let app = borrow.as_mut()?;
        app.message(m, w, l)
    });
    response.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}
// Only an in-flight reveal reports the responding HWND and outcome. The
// separate invalidation message carries no handle or document information.
unsafe fn report(h: HWND, ticket: usize, outcome: activation::Outcome) {
    if ticket != 0 {
        post_host(
            space_protocol::window::REVEAL_RESULT,
            outcome.reply(ticket),
            h,
        );
    }
}
unsafe fn notify_host() {
    let _ = post_host(space_protocol::window::NOTES_CHANGED, 0, 0);
}

// Old shortcuts must never open a second writable copy of the library.
unsafe fn open_collection() -> Result<(), String> {
    use space_core::snippets::{FAVORITES, NEW, SETTINGS, TAG_PREFIX};
    if !space_storage::daily_mode() || !space_storage::installed() {
        return Err("请从日用版剪藏打开「文匣」。".into());
    }
    let arg = std::env::args().skip(2).find(|s| s != "--daily");
    let (action, id) = match arg.as_deref() {
        None => (0, 0u32),
        Some(NEW) => (1, 0),
        Some(FAVORITES) => (2, 0),
        Some(SETTINGS) => (3, 0),
        Some(s) => (
            4,
            s.strip_prefix(TAG_PREFIX)
                .and_then(|n| n.parse().ok())
                .filter(|n| *n != 0)
                .ok_or("收藏标签编号无效。")?,
        ),
    };
    if !post_host(space_protocol::window::OPEN_COLLECTION, action, id as isize) {
        return Err("请先启动 SpaceTome，再打开剪藏中的文匣。".into());
    }
    Ok(())
}
// RichEdit may render the same copy again when the child or OLE apartment
// disappears. Bound that interval without changing how the editor copies,
// cuts or supplies delayed formats. There is no background listener here.
thread_local! { static CLIPBOARD_EXIT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }

unsafe fn begin_clipboard_exit(h: HWND) {
    use windows_sys::Win32::System::DataExchange::{
        GetClipboardOwner, GetClipboardSequenceNumber, RegisterClipboardFormatW,
    };
    let sequence = GetClipboardSequenceNumber();
    let owner = GetClipboardOwner();
    let mut pid = 0;
    if sequence == 0 || GetWindowThreadProcessId(owner, &mut pid) == 0 || pid != std::process::id()
    {
        return;
    }
    if post_host(
        space_protocol::window::NOTES_CLIPBOARD_EXIT,
        sequence as usize,
        h,
    ) {
        CLIPBOARD_EXIT.set(sequence);
    }
    // A fast exit can precede the first reader. Ask RichEdit for its existing
    // RTF before the child is destroyed. Never clear or rewrite the clipboard,
    // and never request data from a third party that may have just copied.
    if let Some(open) = space_platform::clipboard::Opened::new(h) {
        if GetClipboardOwner() == owner && GetClipboardSequenceNumber() == sequence {
            let rich = RegisterClipboardFormatW(windows_sys::w!("Rich Text Format"));
            if rich != 0 {
                open.available_data(rich as u16);
            }
            open.available_data(13);
        }
    }
}

unsafe fn post_host(msg: u32, w: usize, l: isize) -> bool {
    use space_protocol::window::{DESKTOP_MARK, HOST};
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let expected = space_storage::install::Module::SpaceTome.companion(&exe);
    let class = wide(HOST);
    let mark = wide(DESKTOP_MARK);
    let mut h = 0;
    loop {
        h = FindWindowExW(0, h, class.as_ptr(), null());
        if h == 0 {
            return false;
        }
        let mut pid = 0;
        if GetPropW(h, mark.as_ptr()) != 0
            && GetWindowThreadProcessId(h, &mut pid) != 0
            && space_platform::process::image(pid).as_deref() == Some(&expected)
        {
            if msg == space_protocol::window::NOTES_CLIPBOARD_EXIT {
                // A posted message may arrive after the window has gone.
                // Never wait for the host to open or read the clipboard.
                let mut reply = 0;
                return SendMessageTimeoutW(h, msg, w, l, SMTO_ABORTIFHUNG, 60, &mut reply) != 0
                    && reply != 0;
            }
            if msg == space_protocol::window::OPEN_COLLECTION {
                return activation::post_reveal(h, pid, msg, w, l).is_ok();
            }
            return PostMessageW(h, msg, w, l) != 0;
        }
    }
}

unsafe fn run(ready: impl FnOnce(HWND)) -> Result<(), String> {
    let _graphics = chrome::Startup::new()?;
    let class = wide(CLASS);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = checked_profile(&exe)?;
    let store = Store::new(root.clone()).map_err(|e| e.to_string())?;
    // The OS releases this exclusive handle on every exit path, including a
    // crash. Detect another instance only in this exact portable profile.
    let endpoint = wide(&format!(
        "SpaceNotes.Window.{:016x}",
        edit::fingerprint(&root.to_string_lossy().to_lowercase())
    ));
    let _lock = match space_storage::notes_lock(&root) {
        Ok(file) => file,
        Err(e) if e.raw_os_error() == Some(32) => {
            let mut active = 0;
            loop {
                active = FindWindowExW(0, active, class.as_ptr(), null());
                if active == 0 {
                    return Ok(());
                }
                let mut pid = 0;
                if GetPropW(active, endpoint.as_ptr()) != 0
                    && GetWindowThreadProcessId(active, &mut pid) != 0
                    && space_platform::process::image(pid).as_deref() == Some(&exe)
                {
                    activation::post_toggle(active, pid, TOGGLE, 0)
                        .map_err(|e| format!("便笺切换请求未送达。{e}"))?;
                    return Ok(());
                }
            }
        }
        Err(e) => return Err(e.to_string()),
    };
    let (session, expected) = store.open_session().map_err(|e| e.to_string())?;
    let worker = Writer::new(store.clone(), expected);
    let instance = GetModuleHandleW(null());
    let _richedit = space_platform::com::richedit::RichEditLibrary::load()
        .ok_or("无法加载 Windows RichEdit 组件。")?;
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(window),
        hInstance: instance,
        hCursor: LoadCursorW(0, IDC_ARROW),
        hIcon: LoadIconW(instance, 1 as *const u16),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    let _class = space_platform::window::WindowClass::register(&wc).map_err(|e| e.to_string())?;
    let [x, y, w, t] = bounds(session.bounds);
    let h = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_APPWINDOW | WS_EX_LAYERED,
        class.as_ptr(),
        wide(name()).as_ptr(),
        WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
        x,
        y,
        w,
        t,
        0,
        0,
        instance,
        null(),
    );
    if h == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let window = space_platform::window::Window::from_raw(h);
    let _theme = skin::Session::open(&root, h, space_theme::Module::Notes);
    SetPropW(h, endpoint.as_ptr(), 1);
    windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, 2, &1i32 as *const _ as _, 4);
    SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
    let find = CreateWindowExW(
        0,
        wide("EDIT").as_ptr(),
        null(),
        WS_CHILD | ES_AUTOHSCROLL as u32,
        0,
        0,
        0,
        0,
        h,
        FIND_ID,
        instance,
        null(),
    );
    if find == 0 || !edit::track_find(find) {
        return Err("无法建立查找控件。".into());
    }
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let mut a = App {
        return_to: activation::ReturnTo::capture(h),
        visits: Default::default(),
        h,
        find,
        guide: Default::default(),
        fonts: chrome::Fonts::new(dpi),
        query_empty: true,
        scroll: Default::default(),
        menu_open: false,
        pressed: None,
        tip: Default::default(),
        dpi,
        store,
        worker,
        session,
        docs: BTreeMap::new(),
        window_active: false,
        hidden: false,
        pinned: true,
        helping: false,
        searching: false,
        ime: false,
        opacity: 100,
        opacity_remainder: 0,
        matches: vec![],
        hit: None,
        hits: Default::default(),
        hits_dirty: true,
        moving: None,
        toolbar: 0,
        hover: None,
    };
    SendMessageW(find, WM_SETFONT, a.fonts.normal.raw() as usize, 1);
    SendMessageW(find, 0xd3, 3, 0); // EM_SETMARGINS, padding is outside the edit control
    if !a.switch_tab(a.session.active_tab) && !a.switch_tab(0) {
        drop(window);
        return Err("无法载入便笺。原文件未更改。".into());
    }
    let focus = a.focus_target();
    APP.with(|slot| slot.replace(Some(a)));
    let launch = activation::Launch::read();
    let isolated = cfg!(test) || space_storage::isolated_station();
    let outcome = launch.show(h, focus, isolated);
    APP.with(|slot| {
        if let Some(a) = slot.borrow_mut().as_mut() {
            a.window_active = activation::foreground() == h || isolated && GetActiveWindow() == h;
        }
    });
    report(h, launch.ticket, outcome);
    UpdateWindow(h);
    notify_host();
    ready(h);
    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
        if msg.message == WM_KEYDOWN
            && APP.with(|slot| {
                slot.borrow_mut().as_mut().is_some_and(|a| {
                    a.key(msg.wParam as u16, GetKeyState(17) < 0, GetKeyState(16) < 0)
                })
            })
        {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    APP.with(|slot| {
        if let Some(a) = slot.borrow_mut().as_mut() {
            a.hide_tip();
            a.tip = Default::default();
        }
    });
    drop(window);
    notify_host();
    if let Some(mut a) = APP.with(|slot| slot.take()) {
        a.worker.finish();
    }
    Ok(())
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let ole = space_platform::com::Apartment::ole();
        let snippets_mode = std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == space_core::snippets::COMMAND);
        let result = if snippets_mode {
            open_collection()
        } else {
            run(|_| {})
        };
        drop(ole);
        let sequence = CLIPBOARD_EXIT.take();
        if sequence != 0 {
            post_host(
                space_protocol::window::NOTES_CLIPBOARD_EXIT,
                sequence as usize,
                0,
            );
        }
        if let Err(e) = result {
            if snippets_mode {
                ask(0, &e, Question::SnippetError);
            } else {
                warn(0, &e)
            }
        }
    }
}

space_core::mark_edition!();

#[cfg(test)]
#[path = "../../tests/output.rs"]
mod test_output;
