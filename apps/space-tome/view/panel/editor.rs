//! Native settings hosted as a child of the shared launcher.
//! field is a native child so that Windows IME, selection and clipboard work.
mod appearance;
mod pages;
mod readout;
pub(super) use readout::Readout;
mod space_monitor;
use super::*;
use pages::*;
use space_monitor::Change;
use space_monitor_core::config::{Action, Reply, Settings, Snapshot, ALERTS, ITEMS};
use std::path::{Path, PathBuf};
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};
pub(super) const POLL: usize = 32;
pub(super) const READY: u32 = WM_APP + 307;

pub(super) unsafe fn ready(h: HWND) {
    // A late wake-up from a parked draft cannot start a new request.
    if PAGE.with(|v| {
        v.try_borrow()
            .is_ok_and(|p| p.as_ref().is_some_and(|e| e.ui.pending.is_some()))
    }) {
        poll(h);
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Tag(usize),
    Threshold(usize),
    Cooldown,
    Color,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Back,
    Command(u16),
    Save,
    Reset,
    Undo,
    Font,
    NumberFont,
    Choose(usize),
    Prev,
    Next,
    Step(usize, i32),
    Bold,
    SpaceMonitor(Change),
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Sub {
    #[default]
    None,
    Fonts,
    Numerals,
    Adapters,
    Taskbar(usize),
    Input(Field),
}
struct Input {
    h: HWND,
    _font: Object,
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Appearance,
    SpaceMonitor,
}

// Only the active page (or an explicitly parked draft) owns business state.
enum Content {
    Appearance(appearance::State),
    SpaceMonitor(Box<space_monitor::State>),
}
struct Editor {
    content: Content,
    ui: Ui,
}
#[derive(Default)]
struct Ui {
    sub: Sub,
    offset: usize,
    notice: String,
    controls: Vec<(Op, Box2)>,
    focus: Option<usize>,
    field: Option<Input>,
    pending: Option<(Action, mpsc::Receiver<Reply>)>,
}
impl Editor {
    fn page(&self) -> Page {
        match self.content {
            Content::Appearance(_) => Page::Appearance,
            Content::SpaceMonitor(_) => Page::SpaceMonitor,
        }
    }
    fn render(&mut self, c: &Canvas) {
        let appearance = self.page() == Page::Appearance;
        let ui = &mut self.ui;
        // Reaching or leaving a size limit changes the number of enabled
        // buttons. Keep keyboard focus on its action across the rebuild.
        let focus = ui.focus.and_then(|i| ui.controls.get(i)).map(|v| v.0);
        ui.header(c);
        match &mut self.content {
            Content::Appearance(page) => page.render(ui, c),
            Content::SpaceMonitor(page) => page.render(ui, c),
        }
        if appearance {
            ui.focus = focus.and_then(|op| ui.controls.iter().position(|v| v.0 == op));
        }
        if let Some((_, a)) = ui.focus.and_then(|i| ui.controls.get(i)) {
            unsafe { ring(c, *a, 8, theme().strong) }
        }
    }
}
// The embedded page has its own pixel scale. Use the launcher's device
// bounds so that GDI samples the same surface on either side of the child.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Backdrop {
    bounds: [i32; 4],
    stops: space_theme::Mesh,
}
thread_local! {
 static COLORS:Cell<launcher::Palette>=Cell::new(space_theme::default_theme().palette);
 static BACKDROP:Cell<Option<Backdrop>>=const{Cell::new(None)};
 static ROOT:RefCell<PathBuf>=RefCell::new(PathBuf::new());
 // An explicit tray destination may interrupt another page's unsaved draft.
 static PARKED:RefCell<Vec<Editor>>=const{RefCell::new(Vec::new())};
 static PAGE:RefCell<Option<Editor>>=const{RefCell::new(None)};
}
fn theme() -> launcher::Palette {
    COLORS.with(Cell::get)
}
pub(super) fn background(
    palette: launcher::Palette,
    (width, height): (i32, i32),
    scale: f64,
    child: &RECT,
) {
    let backdrop = palette.surface(height).map(|stops| {
        let area = Box2(0, 0, width, height).rect(scale);
        Backdrop {
            bounds: [
                -child.left,
                -child.top,
                area.right - child.left,
                area.bottom - child.top,
            ],
            stops,
        }
    });
    let changed = BACKDROP.with(|v| v.replace(backdrop)) != backdrop;
    if COLORS.with(|v| v.replace(palette)) != palette || changed {
        frame::invalidate(settings_hwnd())
    }
}
fn label(c: &Canvas, r: Box2, text: &str, px: i32, ink: u32, align: u32, bold: bool) {
    if c.dc == 0 {
        return;
    }
    let style = style();
    let size = match px {
        11 | 12 => style.text_size(13),
        13 => style.text_size(14),
        14 | 15 => style.text_size(16),
        20 => style.text_size(20),
        _ => px,
    };
    preferences::ink(
        c,
        r,
        text,
        size.max(11),
        ink,
        align,
        bold || style.bold,
        &style.font,
    )
}
pub(super) fn root() -> PathBuf {
    ROOT.with(|r| r.borrow().clone())
}
pub fn configure(root: &Path) {
    ROOT.with(|r| *r.borrow_mut() = root.to_owned());
    preferences::apply(Style::load(root).unwrap_or_default())
}
pub(super) fn shutdown() {
    // Drop native child handles after releasing the TLS borrow. Destruction
    // can synchronously dispatch paint, focus and pointer messages.
    let current = PAGE.with(|slot| slot.try_borrow_mut().ok()?.take());
    let parked = PARKED.with(|slot| {
        slot.try_borrow_mut()
            .ok()
            .map(|mut p| std::mem::take(&mut *p))
    });
    drop((current, parked));
}
fn inspect<T>(f: impl FnOnce(&Editor) -> T) -> Option<T> {
    PAGE.with(|slot| slot.try_borrow().ok()?.as_ref().map(f))
}
fn mutate(f: impl FnOnce(&mut Editor)) -> bool {
    PAGE.with(|slot| {
        let Ok(mut page) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(editor) = page.as_mut() else {
            return false;
        };
        f(editor);
        true
    })
}
fn update(f: impl FnOnce(&mut Editor)) {
    if mutate(f) {
        refresh();
    }
}
pub(super) fn draw(c: &Canvas) {
    // A nested paint may arrive during an edit. The outer operation
    // invalidates the window once its new controls have been laid out.
    mutate(|page| page.render(c));
}
pub(super) fn pick(x: i32, y: i32) -> u16 {
    inspect(|p| {
        p.ui.controls
            .iter()
            .position(|(_, a)| a.hit(x, y))
            .map_or(0, |i| i as u16 + 1)
    })
    .unwrap_or(0)
}
pub(super) fn edit_target() -> Option<HWND> {
    inspect(|p| p.ui.field.as_ref().map(|f| f.h)).flatten()
}
pub(super) unsafe fn focus_edit() -> bool {
    if let Some(h) = edit_target() {
        SetFocus(h);
        true
    } else {
        false
    }
}
pub fn edit_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || !matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE | VK_TAB) {
        return false;
    }
    if inspect(|p| p.ui.field.as_ref().map(|f| f.h)).flatten() != Some(msg.hwnd) {
        return false;
    }
    unsafe {
        perform(
            settings_hwnd(),
            if msg.wParam as u16 == VK_ESCAPE {
                Op::Back
            } else {
                Op::SpaceMonitor(Change::Confirm)
            },
        )
    }
    true
}
pub(super) unsafe fn open(view: Page, tab: usize) {
    let h = settings_hwnd();
    if h == 0 {
        return;
    }
    let Some(current) = PAGE.with(|slot| slot.try_borrow_mut().ok().map(|mut p| p.take())) else {
        return;
    };
    let mut resume = None;
    if let Some(old) = current {
        if old.page() == view {
            resume = Some(old)
        } else {
            if let Some(input) = &old.ui.field {
                ShowWindow(input.h, SW_HIDE);
            }
            KillTimer(h, POLL);
            PARKED.with(|pages| pages.borrow_mut().push(old));
        }
    }
    if resume.is_none() {
        resume = PARKED.with(|pages| {
            let mut list = pages.borrow_mut();
            let i = list.iter().position(|e| e.page() == view)?;
            Some(list.swap_remove(i))
        });
    }
    let editor = if let Some(mut old) = resume {
        if let Content::SpaceMonitor(page) = &mut old.content {
            page.resume(&mut old.ui, tab);
        }
        if let Some(input) = &old.ui.field {
            ShowWindow(input.h, SW_SHOWNA);
        }
        if old.ui.pending.is_some() {
            // A reply may have arrived while this draft was parked.
            PostMessageW(h, READY, 0, 0);
            SetTimer(h, POLL, 1000, None);
        }
        old
    } else {
        let mut ui = Ui::default();
        let content = match view {
            Page::Appearance => Content::Appearance(appearance::State::new()),
            Page::SpaceMonitor => {
                ui.request(h, Action::Read);
                Content::SpaceMonitor(Box::new(space_monitor::State::new(tab)))
            }
        };
        Editor { ui, content }
    };
    let installed = PAGE.with(|slot| {
        let Ok(mut p) = slot.try_borrow_mut() else {
            return false;
        };
        if p.is_some() {
            return false;
        }
        *p = Some(editor);
        true
    });
    if !installed {
        return;
    }
    ShowWindow(h, SW_SHOWNA);
    reset(h)
}
unsafe fn reset(h: HWND) {
    // Message dispatch must be independent of WM_PAINT. A covered or private
    // desktop may not issue paint requests even after UpdateWindow.
    let Some(title) = PAGE.with(|e| {
        let mut page = e.try_borrow_mut().ok()?;
        let Some(page) = page.as_mut() else {
            return Some("SpaceTome · 设置".to_string());
        };
        page.render(&Canvas::new(0, 1., false));
        let name = match &page.content {
            Content::Appearance(_) => "面板外观",
            Content::SpaceMonitor(p) => p.title(),
        };
        Some(format!(
            "SpaceTome · {name}{}",
            if page.ui.notice.is_empty() {
                String::new()
            } else {
                format!(" · {}", page.ui.notice)
            }
        ))
    }) else {
        return;
    };
    watch_link(h);
    SetWindowTextW(h, wide(&title).as_ptr());
    HOVER.with(|x| x.set(0));
    refresh();
    UpdateWindow(h);
}
// A suspended child keeps its current picker, field and tab. A save may
// complete while hidden, in which case the editor has to be opened afresh.
pub(super) unsafe fn reopen(page: Page, tab: usize) {
    if inspect(|e| e.page() == page) == Some(true) {
        let h = settings_hwnd();
        ShowWindow(h, SW_SHOWNA);
        reset(h);
    } else {
        open(page, tab);
    }
}
// Leaving a route (as opposed to temporarily hiding its parent) releases
// clean pages so a new visit reads fresh data. Preserve any unsaved draft.
pub(super) unsafe fn release(h: HWND) {
    ShowWindow(h, SW_HIDE);
    let closed = PAGE.with(|slot| slot.try_borrow_mut().ok()?.take_if(|p| !p.dirty()));
    if closed.is_some() {
        drop(closed);
        KillTimer(h, POLL);
        SetWindowTextW(h, wide("SpaceTome · 设置").as_ptr());
    }
}
impl Editor {
    fn dirty(&self) -> bool {
        self.ui.field.is_some()
            || matches!(self.ui.pending, Some((Action::Save { .. }, _)))
            || match &self.content {
                Content::Appearance(page) => page.changed(),
                Content::SpaceMonitor(page) => page.changed(),
            }
    }
}
pub(super) fn draft(page: Page) -> bool {
    PAGE.with(|p| {
        p.try_borrow()
            .ok()
            .is_some_and(|v| v.as_ref().is_some_and(|v| v.page() == page && v.dirty()))
    }) || PARKED.with(|p| p.borrow().iter().any(|v| v.page() == page && v.dirty()))
}
pub(super) fn preview() -> Option<Style> {
    let current = |e: &Editor| match &e.content {
        Content::Appearance(page) => Some(page.style.clone()),
        _ => None,
    };
    PAGE.with(|p| p.try_borrow().ok()?.as_ref().and_then(current))
        .or_else(|| PARKED.with(|pages| pages.borrow().iter().find_map(current)))
}
pub(super) fn monitor_tab() -> Option<usize> {
    PAGE.with(|p| match &p.try_borrow().ok()?.as_ref()?.content {
        Content::SpaceMonitor(page) => Some(page.tab),
        _ => None,
    })
}
// A route never contains the settings draft, an editor HWND or an action to replay.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Location {
    pub tab: usize,
    sub: Sub,
    offset: usize,
}

pub(super) fn location() -> Location {
    PAGE.with(|p| {
        let Ok(current) = p.try_borrow() else {
            return Location::default();
        };
        let Some(e) = current.as_ref() else {
            return Location::default();
        };
        let tab = match &e.content {
            Content::SpaceMonitor(page) => page.tab,
            _ => 0,
        };
        let sub = match e.ui.sub {
            Sub::Input(_) => Sub::None,
            sub => sub,
        };
        Location {
            tab,
            sub,
            offset: if sub == Sub::None { 0 } else { e.ui.offset },
        }
    })
}

pub(super) fn can_navigate() -> bool {
    PAGE.with(|p| {
        p.try_borrow().is_ok_and(|page| {
            page.as_ref().is_none_or(|e| {
                e.ui.field.is_none() && !matches!(e.ui.pending, Some((Action::Save { .. }, _)))
            })
        })
    })
}

pub(super) unsafe fn restore(location: Location) {
    if !can_navigate() {
        return;
    }
    update(|e| {
        if let Content::SpaceMonitor(page) = &mut e.content {
            page.tab = location.tab;
        }
        e.ui.focus = None;
        e.ui.sub = location.sub;
        e.ui.offset = location.offset;
    });
    reset(settings_hwnd());
}

pub(super) fn nested() -> bool {
    inspect(|v| v.ui.sub != Sub::None).unwrap_or(false)
}
pub(super) unsafe fn back(h: HWND) {
    perform(h, Op::Back)
}
pub(super) unsafe fn click(h: HWND, id: u16) {
    let op = PAGE.with(|e| {
        e.try_borrow()
            .ok()?
            .as_ref()?
            .ui
            .controls
            .get(id.checked_sub(1)? as usize)
            .map(|p| p.0)
    });
    if let Some(op) = op {
        perform(h, op)
    }
}
pub(super) unsafe fn pointer(h: HWND, msg: u32, lp: LPARAM) -> bool {
    let scale = factor(h);
    let x = (lp as i16 as f64 / scale).floor() as i32;
    let y = ((lp >> 16) as i16 as f64 / scale).floor() as i32;
    if msg == WM_LBUTTONDOWN {
        let commit = PAGE.with(|page| {
            let Ok(p) = page.try_borrow() else {
                return false;
            };
            let Some(e) = p.as_ref() else { return false };
            matches!(e.ui.sub, Sub::Input(Field::Tag(_)))
                && !e
                    .ui
                    .controls
                    .iter()
                    .any(|(op, a)| a.hit(x, y) && matches!(op, Op::Reset | Op::Back))
        });
        if commit {
            perform(h, Op::SpaceMonitor(Change::Confirm));
        }
    }
    let handled = PAGE.with(|page| {
        let Ok(mut p) = page.try_borrow_mut() else {
            return false;
        };
        let Some(Editor {
            content: Content::SpaceMonitor(state),
            ui,
        }) = p.as_mut()
        else {
            return false;
        };
        state.pointer(ui, msg, x, y)
    });
    if handled {
        if msg == WM_LBUTTONUP {
            reset(h)
        } else if msg == WM_MOUSEMOVE {
            SetCursor(LoadCursorW(0, IDC_SIZEALL));
            refresh();
        }
    }
    handled
}
pub(super) unsafe fn key(h: HWND, k: u16) {
    if k == VK_ESCAPE {
        if pointer(h, WM_CANCELMODE, 0) {
            ReleaseCapture();
            refresh();
            return;
        }
        back(h);
        return;
    }
    if matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) && GetKeyState(VK_CONTROL as _) < 0 {
        let mut moved = false;
        update(|e| {
            if let Content::SpaceMonitor(p) = &mut e.content {
                if e.ui.pending.is_none() && e.ui.sub == Sub::None {
                    moved = p.move_focused(
                        &mut e.ui,
                        match k {
                            VK_LEFT => -1,
                            VK_RIGHT => 1,
                            VK_UP => -2,
                            _ => 2,
                        },
                    );
                }
            }
        });
        if moved {
            reset(h);
            return;
        }
    }
    let mut selected = None;
    update(|e| {
        let n = e.ui.controls.len();
        if n == 0 {
            return;
        }
        match k {
            VK_RETURN | VK_SPACE => {
                selected = e.ui.focus.and_then(|i| e.ui.controls.get(i)).map(|p| p.0)
            }
            VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
                let rev =
                    matches!(k, VK_LEFT | VK_UP) || (k == VK_TAB && GetKeyState(VK_SHIFT as _) < 0);
                e.ui.focus = Some(match e.ui.focus {
                    None if rev => n - 1,
                    None => 0,
                    Some(i) if rev => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                });
                HOVER.with(|v| v.set(0));
            }
            _ => (),
        }
    });
    if let Some(op) = selected {
        perform(h, op)
    }
}
pub(super) unsafe fn scroll(delta: i16) {
    if inspect(|p| matches!(p.ui.sub, Sub::Fonts | Sub::Numerals | Sub::Adapters)).unwrap_or(false)
    {
        perform(settings_hwnd(), if delta > 0 { Op::Prev } else { Op::Next })
    }
}
unsafe fn finish(h: HWND, saved: bool) {
    if saved {
        let removed = PAGE.with(|slot| slot.try_borrow_mut().ok()?.take());
        if removed.is_none() {
            return;
        }
        drop(removed);
        KillTimer(h, POLL);
    }
    launcher::editor_done();
}
// The launcher explicitly hides this child before leaving a settings page.
// Poll while the page is active, even if Windows is hiding its desktop.
fn active(h: HWND) -> bool {
    launcher::shown(h)
}
unsafe fn watch_link(h: HWND) {
    PAGE.with(|e| {
        let Ok(page) = e.try_borrow() else {
            return;
        };
        let Some(e) = page.as_ref() else {
            return;
        };
        if let Content::SpaceMonitor(p) = &e.content {
            if e.ui.pending.is_none() && p.watch_link(&e.ui) && active(h) {
                SetTimer(h, POLL, 2500, None);
            }
        }
    });
}
// Background reads neither steal keyboard focus nor block an edit.
pub(super) unsafe fn poll(h: HWND) {
    let mut done = false;
    let mut redraw = false;
    PAGE.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            return;
        };
        let Some(e) = slot.as_mut() else { return };
        let ui = &mut e.ui;
        let Some((_, rx)) = &ui.pending else {
            KillTimer(h, POLL);
            if active(h) {
                match &e.content {
                    Content::SpaceMonitor(p) if p.watch_link(ui) => {
                        ui.request(h, p.background_read())
                    }
                    _ => (),
                }
            }
            return;
        };
        let result = match rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("连接已中断，请重试".into()),
        };
        KillTimer(h, POLL);
        let (action, _) = ui.pending.take().unwrap();
        match &mut e.content {
            Content::SpaceMonitor(p) if matches!(action, Action::Link | Action::Live) => {
                if p.watch_link(ui) && active(h) {
                    // A tab switch can overtake a periodic read. Never apply
                    // a status-only reply to the adapter selector.
                    if std::mem::discriminant(&action)
                        == std::mem::discriminant(&p.background_read())
                        && p.update_link(result)
                    {
                        refresh();
                    }
                    SetTimer(h, POLL, 2500, None);
                }
                return;
            }
            Content::SpaceMonitor(p) => done = p.complete(ui, action, result),
            Content::Appearance(_) => return,
        }
        redraw = true;
    });
    if done {
        finish(h, true)
    } else if redraw {
        reset(h)
    }
}
unsafe fn perform(h: HWND, op: Op) {
    if inspect(|_| ()).is_none() {
        return;
    }
    let before = location();
    let mut leave = false;
    update(|e| {
        let ui = &mut e.ui;
        let override_read = matches!(ui.pending, Some((Action::Link | Action::Live, _)));
        if ui.pending.is_some() && !matches!(op, Op::Command(_)) && !override_read {
            leave = op == Op::Back && !matches!(ui.pending, Some((Action::Save { .. }, _)));
            return;
        }
        if !matches!(op, Op::Command(_)) {
            ui.notice.clear();
        }
        if matches!(ui.sub, Sub::Input(Field::Tag(_)))
            && !matches!(op, Op::Back | Op::SpaceMonitor(Change::Confirm))
        {
            if let Content::SpaceMonitor(page) = &mut e.content {
                page.perform(
                    ui,
                    h,
                    if op == Op::Reset {
                        Op::Back
                    } else {
                        Op::SpaceMonitor(Change::Confirm)
                    },
                );
                if ui.field.is_some() {
                    return;
                }
            }
        }
        if !matches!(op, Op::Step(..) | Op::Bold)
            && !matches!(op,Op::SpaceMonitor(change) if change.keep_focus())
        {
            ui.focus = None;
        }
        match op {
            Op::Command(id) => frame::queue(id),
            Op::Back if ui.sub == Sub::None => leave = true,
            Op::Prev => ui.offset = ui.offset.saturating_sub(9),
            _ => {
                leave = match &mut e.content {
                    Content::Appearance(p) => p.perform(ui, op),
                    Content::SpaceMonitor(p) => p.perform(ui, h, op),
                }
            }
        }
    });
    if leave {
        finish(h, op == Op::Save)
    } else {
        let after = location();
        if before != after {
            launcher::native_moved(
                before,
                after,
                matches!(
                    op,
                    Op::Back | Op::Choose(_) | Op::SpaceMonitor(Change::Brush(..))
                ),
            );
        }
        reset(h);
        if matches!(
            op,
            Op::Step(..) | Op::Bold | Op::Reset | Op::Undo | Op::Choose(_)
        ) {
            launcher::preview_changed();
        }
        if !focus_edit() {
            SetFocus(h);
        }
    }
}
impl Ui {
    fn on_page(&self) -> bool {
        matches!(self.sub, Sub::None | Sub::Input(Field::Tag(_)))
    }
    unsafe fn request(&mut self, h: HWND, action: Action) {
        if !matches!(action, Action::Display(None) | Action::Link | Action::Live) {
            self.notice = match action {
                Action::Read => "正在连接机况…",
                Action::Save { .. } => "正在保存…",
                Action::ExportCsv => "正在导出流量…",
                Action::Display(_) => "正在读取机况…",
                _ => "正在发送…",
            }
            .into();
        }
        let rx = query(&action, (h, READY));
        self.pending = Some((action, rx));
        // READY is the normal completion path. Recover from a lost post
        // or a disconnected worker only while a request is outstanding.
        SetTimer(h, POLL, 1000, None);
    }
}
pub(super) fn query(action: &Action, wake: (HWND, u32)) -> mpsc::Receiver<Reply> {
    let path = root();
    let (tx, rx) = mpsc::channel();
    let raw = serde_json::to_vec(action).unwrap();
    if let Some(rt) = crate::service::module_runtime() {
        rt.spawn(async move {
            let reply = match space_transport::space_monitor(&path, &raw).await {
                Ok(reply) => serde_json::from_slice::<Reply>(&reply)
                    .unwrap_or_else(|_| Err("机况回复异常".into())),
                Err(_) => Err("机况暂时无法连接，请重试".into()),
            };
            if tx.send(reply).is_ok() {
                unsafe {
                    PostMessageW(wake.0, wake.1, 0, 0);
                }
            }
        });
    }
    rx
}
#[cfg(test)]
pub(crate) unsafe fn fixture() {
    update(|page| {
        page.ui.pending = None;
        page.ui.notice.clear();
        match &mut page.content {
            Content::SpaceMonitor(p) => p.fixture(),
            Content::Appearance(_) => (),
        }
    });
    KillTimer(settings_hwnd(), POLL);
    reset(settings_hwnd());
}

#[cfg(test)]
#[test]
fn nested_editor_messages_skip_an_in_progress_change() {
    PAGE.with(|slot| {
        let _busy = slot.borrow_mut();
        assert_eq!(pick(0, 0), 0);
        assert_eq!(monitor_tab(), None);
        assert!(!can_navigate());
        assert!(!nested());
        draw(&Canvas::new(0, 1., false));
        assert!(!mutate(|_| panic!("nested mutation")));
        unsafe {
            poll(0);
            click(0, 1);
        }
    });
}
