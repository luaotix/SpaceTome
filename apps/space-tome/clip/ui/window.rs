//! HWND ownership, activation/return, pinning, child controls and message dispatch.
use super::*;
use crate::popup::{self, Cause};
use space_platform::{
    gdi::Paint,
    gdiplus::Startup,
    window::{Window, WindowClass},
};
use std::ptr::null;
use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::HiDpi::*};

// tests/clip_station.py only. Never return a search term or clipboard data.
const PICKER_STATUS: u32 = WM_APP + 621;
const LIST_STATUS: u32 = WM_APP + 623;
const SEARCH: usize = 501;
pub(super) const PREVIEW: usize = 569;
pub(super) const MULTI: usize = 570;
pub(super) const ZOOM: usize = 571;
pub(super) const ANIMATION: usize = 579;
pub(super) const OPENED: u32 = WM_APP + 66;
pub(super) const MANAGE_STORAGE: u32 = WM_APP + 65;
pub(super) const FRAME_READY: u32 = WM_APP + 64;
const FIELD: usize = 503;
pub(super) const REDRAW: u32 = WM_APP + 61;
const BLUR: u32 = WM_APP + 62;
pub(super) const CHOOSE_DIR: u32 = WM_APP + 63;
const SEARCH_TICK: usize = 566;
const STATUS: usize = 567;
pub(super) const HINT: usize = 568;

// Drop the window (and its native children) before the class, GDI+ and fonts.
pub(super) struct Controls {
    window: Window,
    _class: WindowClass,
    _plus: Startup,
    pub(super) search: HWND,
    pub(super) search_pending: bool,
    pub(super) field: HWND,
    pub(super) edit: Object,
    pub(super) large: Object,
}

impl Controls {
    pub(super) fn set_query(&mut self, term: &str) {
        self.cancel_search();
        unsafe {
            SetWindowTextW(self.search, wide(term).as_ptr());
            // WM_SETTEXT leaves the caret at zero. A restored query must be
            // editable from the end, including after leaving a character tab.
            if !term.is_empty() {
                self.end_query();
            }
        }
    }

    pub(super) fn end_query(&self) {
        unsafe {
            let end = GetWindowTextLengthW(self.search);
            SendMessageW(self.search, EM_SETSEL, end as usize, end as isize);
            SendMessageW(self.search, EM_SCROLLCARET, 0, 0);
        }
    }

    pub(super) fn cancel_search(&mut self) {
        if std::mem::take(&mut self.search_pending) {
            unsafe {
                KillTimer(self.window.raw(), SEARCH_TICK);
            }
        }
    }
}

impl State {
    // Hold one deadline for the current burst. Resetting it for every key
    // starves the results while Backspace (including F14/F15) auto-repeats.
    pub(super) fn queue_search(&mut self) {
        // A paired-editor request that has not completed belongs to the
        // previous query. Typing must not return it to the other control.
        self.cancel_insert();
        if !self.controls.search_pending {
            self.controls.search_pending =
                unsafe { SetTimer(self.hwnd(), SEARCH_TICK, 40, None) != 0 };
            if !self.controls.search_pending {
                self.search_now();
            }
        }
    }
}

pub(super) fn read(edit: HWND) -> String {
    String::from_utf16_lossy(&read_utf16(edit))
}

pub(super) fn read_utf16(edit: HWND) -> Vec<u16> {
    unsafe {
        let mut buf = vec![0u16; GetWindowTextLengthW(edit).clamp(0, MAX_TEXT as i32) as usize + 1];
        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        buf.truncate(n as usize);
        buf
    }
}

impl State {
    pub(super) unsafe fn create(target: HWND) -> Output<Self> {
        let plus = Startup::new().map_err(|_| "无法初始化剪藏绘图")?;
        let instance = GetModuleHandleW(null());
        let class = WindowClass::register(&WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(0, IDC_ARROW),
            hIcon: LoadIconW(instance, 4 as _),
            lpszClassName: w!("SpaceTome.Clip"),
            ..zeroed()
        })
        .map_err(|_| "无法注册剪藏窗口")?;
        let monitor = MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        let (mut dx, mut dy) = (0, 0);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let dpi = if dx == 0 { GetDpiForWindow(target) } else { dx };
        let s = f64::from(dpi.max(96)) / 96.;
        let prefs = crate::clip::settings();
        let width = ((prefs.window_size[0] as f64 * s).round() as i32)
            .min((work.right - work.left - 20).max(420));
        let height = ((prefs.window_size[1] as f64 * s).round() as i32)
            .min((work.bottom - work.top - 20).max(360));
        let [left, top] = prefs
            .position
            .filter(|[x, y]| {
                *x >= work.left
                    && x.saturating_add(width) <= work.right
                    && *y >= work.top
                    && y.saturating_add(height) <= work.bottom
            })
            .unwrap_or([
                (work.left + work.right - width) / 2,
                (work.top + work.bottom - height) / 2,
            ]);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("SpaceTome.Clip"),
            w!("剪藏 · SpaceTome"),
            WS_POPUP
                | WS_THICKFRAME
                | WS_SYSMENU
                | WS_MAXIMIZEBOX
                | WS_MINIMIZEBOX
                | WS_CLIPCHILDREN,
            left,
            top,
            width,
            height,
            0,
            0,
            instance,
            null(),
        );
        if hwnd == 0 {
            return Err("无法创建剪藏窗口");
        }
        let window = Window::from_raw(hwnd);
        crate::native::module_icon(hwnd, instance, 4, "SpaceTome.SpaceClip");
        let edit = |id, style: u32| {
            CreateWindowExW(
                0,
                w!("EDIT"),
                null(),
                WS_CHILD | WS_TABSTOP | style,
                0,
                0,
                1,
                1,
                hwnd,
                id as isize,
                instance,
                null(),
            )
        };
        let search = edit(SEARCH, ES_AUTOHSCROLL as u32);
        let field = edit(
            FIELD,
            (ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL) as u32,
        );
        if search == 0 || field == 0 {
            return Err("无法创建剪藏输入框");
        }
        SendMessageW(search, EM_SETLIMITTEXT, 512, 0);
        SendMessageW(
            search,
            EM_SETCUEBANNER,
            1,
            w!("搜索内容、来源或分组") as isize,
        );
        SendMessageW(field, EM_SETLIMITTEXT, MAX_TEXT, 0);
        let mut state = Self {
            controls: Controls {
                window,
                _class: class,
                _plus: plus,
                search,
                search_pending: false,
                field,
                edit: Default::default(),
                large: Default::default(),
            },
            hint: Default::default(),
            lens: Default::default(),
            bar: Default::default(),
            cards: Default::default(),
            sidebar: prefs.sidebar,
            splitting: None,
            category_width: prefs.category_width,
            style: Typography::read(),
            s: 0.,
            w: 0,
            h: 0,
            picker: None,
            history: Default::default(),
            bookmark: None,
            pinned: false,
            opening: None,
            busy: false,
            editor: Default::default(),
            batch: Default::default(),
            target: Target::default(),
            handoff: Default::default(),
            settings: false,
            prefs: Default::default(),
            menu: None,
            hits: vec![],
            hot: None,
            status: String::new(),
        };
        state.layout();
        Ok(state)
    }
    pub(super) fn hwnd(&self) -> HWND {
        self.controls.window.raw()
    }
    pub(super) fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd(), null(), 0);
        }
    }
    pub(super) fn note(&mut self, msg: &str) {
        self.status = msg.into();
        unsafe {
            SetTimer(self.hwnd(), STATUS, 4200, None);
        }
        self.invalidate();
    }
    pub(super) fn clear_label_note(&mut self) {
        if !self.status.is_empty()
            && matches!(
                self.editor.prompt,
                Some(Prompt::Label(_) | Prompt::CollectNew)
            )
        {
            unsafe {
                KillTimer(self.hwnd(), STATUS);
            }
            self.status.clear();
            self.invalidate();
        }
    }
    pub(super) fn save_geometry(&mut self, frame: bool) {
        let mut prefs = crate::clip::settings();
        if frame {
            unsafe {
                let h = self.hwnd();
                let mut r: RECT = zeroed();
                if IsZoomed(h) != 0 || IsIconic(h) != 0 || GetWindowRect(h, &mut r) == 0 {
                    return;
                }
                let scale = GetDpiForWindow(h).max(96) as f64 / 96.;
                prefs.window_size = [
                    ((r.right - r.left) as f64 / scale).round() as i32,
                    ((r.bottom - r.top) as f64 / scale).round() as i32,
                ];
                prefs.position = Some([r.left, r.top]);
            }
        }
        prefs.sidebar = self.sidebar;
        prefs.category_width = self.category_width;
        self.apply(prefs);
    }
    pub(super) fn layout(&mut self) {
        unsafe {
            let h = self.hwnd();
            let mut r = zeroed();
            GetClientRect(h, &mut r);
            if r.right < 100 || r.bottom < 100 {
                return;
            }
            let mut s = layout::scale(r.right, r.bottom, GetDpiForWindow(h));
            // Character grids adapt to the available content area. Scaling
            // the whole window here would move the main rail on every tab switch.
            let fixed_form = self.picker.is_none()
                && !matches!(
                    self.editor.prompt,
                    None | Some(Prompt::Label(_) | Prompt::CollectNew)
                );
            if self.settings || fixed_form {
                let (w, h) = if self.settings {
                    if self.information() {
                        (680., 574.)
                    } else {
                        (858., 574.)
                    }
                } else {
                    (600., 482.)
                };
                s = s.min(r.right as f64 / w).min(r.bottom as f64 / h).max(0.45);
            }
            self.layout_type(s);
            self.hits.clear();
            self.w = (r.right as f64 / s).round() as i32;
            self.h = (r.bottom as f64 / s).round() as i32;
            if self.information() {
                self.prefs.offset = self.prefs.offset.clamp(0, self.info_limit());
            }
            if let Some(m) = self.menu.as_ref() {
                let top = m.top.min(m.rows.len().saturating_sub(m.capacity(self)));
                self.menu.as_mut().unwrap().top = top;
            }
            let (a, b) = self.sides();
            if let Some(p) = self.picker.as_mut() {
                let grid = Grid::new(p.tab, a, self.w, self.h, self.category_width);
                p.align(grid);
            }
            self.history.group_row = self
                .history
                .group_row
                .min(self.nav_count().saturating_sub(self.group_rows()));
            self.reflow();
            let controls = self.editor.prompt.is_none() && !self.settings;
            let move_control = |hwnd: HWND, area: B, show: bool| {
                if !show {
                    ShowWindow(hwnd, SW_HIDE);
                    return;
                }
                let r = area.rect(s);
                SetWindowPos(
                    hwnd, // Keep native text selections intact while the in-client menu is open.
                    0,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE
                        | SWP_NOZORDER
                        | if self.menu.is_some() {
                            SWP_HIDEWINDOW
                        } else {
                            SWP_SHOWWINDOW
                        },
                );
            };
            move_control(
                self.controls.search,
                self.search_box(a),
                controls
                    && (GetFocus() == self.controls.search
                        || GetWindowTextLengthW(self.controls.search) > 0),
            );
            let field = self.editor_box(a, b);
            move_control(
                self.controls.field,
                field,
                self.editor.prompt.is_some_and(Prompt::has_field),
            );
            self.invalidate();
        }
    }

    // A click can arrive before WM_PAINT. Use the same shapes and order even
    // without a drawing target. Rendering does not mutate the page.
    pub(super) fn rebuild_hits(&mut self) {
        self.hits = self.render(0);
    }

    pub(super) fn track_target(&mut self, h: HWND) {
        if !self.pinned || self.gestures() || self.editor.prompt.is_some() || h == self.hwnd() {
            return;
        }
        if !popup::paired(h, self.hwnd()) {
            self.set_destination(h, None);
        }
    }
    pub(super) fn pin(&mut self, on: bool) {
        if self.pinned == on {
            return;
        }
        self.pinned = on;
        let h = self.hwnd();
        popup::taskbar_pin(h, on);
        self.layout();
    }
    pub(super) fn blur(&mut self) {
        // A cancelled OLE drag can return without a separate activation message.
        let active = unsafe { GetForegroundWindow() };
        if active != self.hwnd()
            && (active == 0 || unsafe { GetAncestor(active, GA_ROOTOWNER) } != self.hwnd())
        {
            self.implicit_close(Cause::Blur);
        }
    }
    fn implicit_close(&mut self, cause: Cause) {
        let h = self.hwnd();
        if self.menu.is_some() {
            self.dismiss_menu();
            if cause == Cause::Click {
                popup::menu_consumed(h, true);
                return;
            }
        }
        if self.prefs.editing() {
            self.prefs.stop();
            self.invalidate();
        }
        if popup::dismiss(
            h,
            visible(),
            self.pinned,
            self.editor.prompt.is_some() || self.gestures(),
            cause,
        ) {
            self.hide(false);
        }
    }

    pub(super) fn hide(&mut self, restore: bool) {
        if let Some(request) = &mut self.opening {
            request.item = 0;
        }
        self.bar.reset(self.hwnd());
        self.remember();
        let field = self.take_editor();
        crate::activation::cancel(self.hwnd());
        self.close_preview();
        self.cancel_collapse();
        self.end_pointer(false);
        self.dismiss_menu();
        self.prefs.cancel();
        self.clear_marks();
        self.pin(false);
        self.hint.cancel(self.hwnd(), HINT);
        self.editor.prompt = None;
        self.batch.removal = None;
        self.leave_picker();
        self.settings = false;
        self.hot = None;
        self.hits.clear();
        unsafe {
            // Hidden views must not issue a late search. The status timer is
            // kept so a transient notice still expires while the view is hidden.
            self.controls.cancel_search();
            let target = self.target.valid().then_some(self.target.hwnd);
            handoff::leave(self.hwnd(), true, restore, field.as_ref(), target);
            SetWindowTextW(self.controls.field, w!(""));
            self.controls.set_query("");
        }
        // Only the bookmark can carry a previous search into a new session.
        self.history = state::History {
            today: self.history.today,
            ..Default::default()
        };
        self.cards = Default::default();
        super::super::card(0);
        super::super::preview(0);
    }
}
fn coords(l: LPARAM) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(result) = space_platform::window::client_frame(h, msg, w) {
        return result;
    }
    if crate::activation::message(h, msg, w) {
        return 0;
    }
    match msg {
        WM_DESTROY => crate::native::clear_module_id(h),
        LIST_STATUS if space_storage::isolated_station() => {
            // The tests resolve the id against their own synthetic fixture.
            // No text, path, application or clipboard format leaves the view.
            return with(|s| match w {
                0 if s.list_view() && s.menu.is_none() && s.history.loaded => {
                    s.history.selected as isize
                }
                1 => s.sides().0 as isize,
                2 => s.style.reading as isize,
                3 => s.batch.marked.len() as isize,
                4 => s.lens.scroll as isize,
                5 => s.lens.zoom as isize,
                6 => s.menu.is_some() as isize,
                7 => (s.s * 10000.).round() as isize,
                8 => s.history.page.total as isize,
                9 => s.lens.plain() as isize,
                10 => s.history.today.map_or(-1, |v| v[0] as isize),
                11 => s.history.today.map_or(-1, |v| v[1] as isize),
                12 => s.history.query.source.is_some() as isize,
                13 => s.cards.ready.len() as isize,
                14 => s.lens.flow.lines.len() as isize,
                15 => s
                    .cards
                    .flows
                    .values()
                    .any(|f| f.lines.iter().flatten().any(|run| run.style.bold))
                    as isize,
                16 => s.cards.expanded as isize,
                17 => s.item().map_or(-1, |e| e.kind as isize),
                18 => s.history.query.offset as isize,
                19 => s.history.row as isize,
                74 => s.history.formats.markdown() as isize,
                75 => s.lens.flow.lines.iter().flatten().any(|run| run.style.code) as isize,
                76 => s
                    .lens
                    .flow
                    .lines
                    .iter()
                    .flatten()
                    .any(|run| run.style.heading) as isize,
                77 | 78 => {
                    let rail = if w == 77 {
                        s.history_rail()
                    } else {
                        s.lens.rail()
                    };
                    rail.map_or(0, |r| {
                        let rect = r.thumb.rect(s.s);
                        ((rect.left + rect.right) / 2 + (((rect.top + rect.bottom) / 2) << 16))
                            as isize
                    })
                }
                79 => s.bar.visible(s.history_rail()).is_some() as isize,
                80 => s.lens.bar.visible(s.lens.rail()).is_some() as isize,
                81 => s
                    .lens
                    .flow
                    .lines
                    .iter()
                    .flatten()
                    .filter(|r| r.style.decoration == crate::clip::rich::Decoration::Rule)
                    .count() as isize,
                82 => s
                    .lens
                    .flow
                    .lines
                    .iter()
                    .flatten()
                    .filter(|r| r.style.decoration == crate::clip::rich::Decoration::Chain)
                    .count() as isize,
                83 => s
                    .lens
                    .flow
                    .paragraphs
                    .iter()
                    .rev()
                    .find(|v| v.1 <= s.lens.scroll)
                    .map_or(-1, |r| r.0 as isize),
                84 => s
                    .cards
                    .flows
                    .get(&s.history.selected)
                    .is_some_and(|f| f.markdown) as isize,
                85 => s.lens.max_scroll() as isize,
                86 => s.bar.dragging() as isize,
                87 => s.lens.bar.dragging() as isize,
                88 => s.lens.id as isize,
                89 => s.insertion().map_or(0, |g| if g.after { 2 } else { 1 }),
                90 => s.batch.order.edge as isize,
                // The timestamp is part of the ordinary card, with no
                // separate button or hover-only hit region.
                91 => s.visible_cards().nth(l as usize).map_or(0, |(_, b)| {
                    let x = ((b.0 + 30) as f64 * s.s).round() as isize;
                    let y = ((b.1 + 16) as f64 * s.s).round() as isize;
                    x | (y << 16)
                }),
                92 => {
                    ((s.list_top() as f64 * s.s).round() as isize)
                        | (((s.list_bottom() as f64 * s.s).round() as isize) << 16)
                }
                93 => s
                    .visible_cards()
                    .nth(l as usize)
                    .map_or(0, |(i, _)| s.history.page.items[i].id as isize),
                94 => matches!(s.hot, Some(Op::Card(_, actions::CardOp::Source))) as isize,
                95 => s.lifting() as isize,
                96 => s
                    .label_insertion()
                    .map_or(0, |(_, after, _)| if after { 2 } else { 1 }),
                97 => s.history.group_row as isize,
                98 => s
                    .history
                    .page
                    .labels
                    .get(l as usize)
                    .map_or(0, |v| v.0 as isize),
                99 => match s.history.query.shelf {
                    Shelf::Label(id) => id as isize,
                    _ => 0,
                },
                59 => s.lens.zooming() as isize,
                67 => !s.status.is_empty() as isize,
                // Read the existing generation, without counting redraws
                // or instrumenting the normal desktop.
                68 => super::super::ROUTE
                    .try_read()
                    .ok()
                    .and_then(|route| {
                        route.as_ref().map(|r| {
                            r.queue.list.load(std::sync::atomic::Ordering::Relaxed) as isize
                        })
                    })
                    .unwrap_or(-1),
                60 => s.menu.as_ref().is_some_and(|m| {
                    m.rows
                        .iter()
                        .any(|r| matches!(r.command, menu::Command::Run(Op::FilterSource)))
                }) as isize,
                101 => s.lens.playback.running() as isize,
                102 => s.prefs.offset as isize,
                103 => s.prefs.storage.is_some() as isize,
                109 => {
                    (s.information() && s.prefs.section == Section::Storage && !s.prefs.loading)
                        as isize
                }
                104 => s.lens.playback.limited as isize,
                108 => s
                    .prefs
                    .storage
                    .as_ref()
                    .map_or(-1, |v| v.text.used as isize),
                111 => s
                    .menu
                    .as_ref()
                    .and_then(|menu| {
                        menu.rows.iter().position(|row| {
                            matches!(
                                row.command,
                                menu::Command::Run(Op::Card(_, actions::CardOp::Open))
                            )
                        })
                    })
                    .map_or(0, |i| (i + 1) as isize),
                112 => s.opening.is_some() as isize,
                20..=58 | 61..=66 | 69..=73 | 105..=107 | 110 => {
                    s.rebuild_hits();
                    let pos = s
                        .hits
                        .iter()
                        .filter(|(_, op)| {
                            matches!(
                                (w, op),
                                (20, Op::Select(_))
                                    | (21, Op::Label(_))
                                    | (22, Op::MenuItem(_))
                                    | (23, Op::Prefs)
                                    | (24, Op::ResetFilter)
                                    | (25, Op::NewLabel)
                                    | (26, Op::NewPhrase)
                                    | (27, Op::Favorites)
                                    | (28, Op::Important)
                                    | (29, Op::Untagged)
                                    | (30, Op::History)
                                    | (31, Op::Tools(_))
                                    | (32, Op::Tab(_))
                                    | (33, Op::Reverse)
                                    | (34, Op::Report)
                                    | (35, Op::Divider)
                                    | (36, Op::Card(_, actions::CardOp::Source))
                                    | (37, Op::Card(_, actions::CardOp::Expand))
                                    | (38, Op::Card(_, actions::CardOp::Copy))
                                    | (39, Op::ClearSource)
                                    | (40, Op::Card(_, actions::CardOp::Star))
                                    | (41, Op::Collapse)
                                    | (42, Op::Card(_, actions::CardOp::More))
                                    | (43, Op::CategoryDivider)
                                    | (44, Op::Category(_))
                                    | (45, Op::Cell(_))
                                    | (46, Op::FaceMenu)
                                    | (47, Op::Face(Manage::New))
                                    | (48, Op::Face(Manage::Add))
                                    | (49, Op::ClearRecent)
                                    | (50, Op::Ok)
                                    | (51, Op::Slots)
                                    | (52, Op::SlotCount(true))
                                    | (53, Op::SlotCount(false))
                                    | (54, Op::SlotPage(true))
                                    | (55, Op::Resume)
                                    | (56, Op::Bind(_))
                                    | (57, Op::Section(Section::Slots))
                                    | (58, Op::Section(Section::General))
                                    | (61, Op::Badge(Some(_)))
                                    | (62, Op::Badge(None))
                                    | (63, Op::CopyText)
                                    | (64, Op::Variants)
                                    | (65, Op::Use)
                                    | (66, Op::DraftTag(_))
                                    | (69, Op::Groups)
                                    | (70, Op::Section(Section::History))
                                    | (71, Op::Deduplicate)
                                    | (72, Op::PromoteOnCopy)
                                    | (73, Op::Section(Section::Keys))
                                    | (105, Op::Section(Section::Images))
                                    | (106, Op::Section(Section::Storage))
                                    | (107, Op::ManageStorage)
                                    | (110, Op::Card(_, actions::CardOp::Open))
                            )
                        })
                        .nth(l as usize);
                    pos.map_or(0, |(b, _)| {
                        let r = b.rect(s.s);
                        let x = (r.left + r.right) / 2;
                        let y = if w == 20 {
                            (r.top + (s.s * 44.) as i32).min(r.bottom - 1)
                        } else {
                            (r.top + r.bottom) / 2
                        };
                        (x + (y << 16)) as isize
                    })
                }
                _ => 0,
            })
            .unwrap_or(0);
        }
        PICKER_STATUS if space_storage::isolated_station() => {
            return with(|s| {
                let Some(p) = &s.picker else { return 0 };
                let tab = match p.tab {
                    Tab::Emoji => 10,
                    Tab::Symbols => 20,
                    Tab::Kaomoji => 30,
                };
                let blocked = s.settings
                    || s.menu.is_some()
                    || s.editor.prompt.is_some()
                    || s.editor.writing
                    || s.busy
                    || p.term != read(s.controls.search);
                tab + p.fixture_status(blocked)
            })
            .unwrap_or(0);
        }
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            return space_storage::fixture::paint(h, space_theme::Module::Clip, w)
        }
        WM_ERASEBKGND => return 1,
        WM_GETMINMAXINFO => {
            let scale = (GetDpiForWindow(h) as f64 / 96.).max(1.);
            let mm = &mut *(l as *mut MINMAXINFO);
            let mut m: MONITORINFO = zeroed();
            m.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) != 0 {
                mm.ptMaxPosition = POINT {
                    x: m.rcWork.left - m.rcMonitor.left,
                    y: m.rcWork.top - m.rcMonitor.top,
                };
                mm.ptMaxSize = POINT {
                    x: m.rcWork.right - m.rcWork.left,
                    y: m.rcWork.bottom - m.rcWork.top,
                };
                mm.ptMinTrackSize = POINT {
                    x: ((460. * scale) as i32).min(mm.ptMaxSize.x),
                    y: ((420. * scale) as i32).min(mm.ptMaxSize.y),
                };
            }
            return 0;
        }
        WM_DISPLAYCHANGE => {
            with(State::close_preview);
        }
        WM_DPICHANGED => {
            with(State::close_preview);
            let r = &*(l as *const RECT);
            SetWindowPos(
                h,
                0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            PostMessageW(h, REDRAW, 0, 0);
            return 0;
        }
        WM_ACTIVATE => {
            if w & 65535 == WA_INACTIVE as usize {
                // A subsequent activation must acquire its own destination.
                // Never return to an edit after the user switched windows.
                with(|s| {
                    s.bar.reset(h);
                    s.close_preview();
                    s.take_editor();
                });
                popup::defer_blur(h, BLUR);
            } else {
                popup::menu_consumed(h, false);
                if l != 0 {
                    with(|s| s.track_target(l));
                }
            }
        }
        BLUR | popup::DOWN | popup::SWITCH => {
            if let Some(cause) = popup::event(h, msg, w, l) {
                with(|s| s.implicit_close(cause));
            }
            return 0;
        }
        OPENED => {
            with(State::opened);
            return 0;
        }
        MANAGE_STORAGE => {
            if with(|s| s.information() && s.prefs.section == Section::Storage) == Some(true) {
                if view::panel::launcher::data_settings() {
                    with(|s| {
                        if !s.pinned && visible() {
                            s.hide(false)
                        }
                    });
                } else {
                    with(|s| s.note("请先完成主面板中正在进行的操作"));
                }
            }
            return 0;
        }
        CHOOSE_DIR => {
            batch::choose_dir(h);
            return 0;
        }
        WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize && !with(|s| s.pinned).unwrap_or(false) => {
            return 0
        }
        WM_CLOSE => {
            with(|s| {
                if s.editor.prompt.is_none() && !s.busy {
                    s.hide(false)
                } else {
                    s.note("请先保存或取消当前操作")
                }
            });
            return 0;
        }
        WM_FONTCHANGE | WM_SETTINGCHANGE => {
            PostMessageW(h, REDRAW, 0, 0);
            return 0;
        }
        WM_SIZE | REDRAW => {
            with(|s| {
                if msg == WM_SIZE && w == SIZE_MINIMIZED as usize {
                    s.close_preview();
                    return;
                }
                s.layout();
                if s.lens.id != 0 && s.history.detail.is_some() {
                    s.show_preview();
                }
            });
            return 0;
        }
        WM_NCHITTEST => {
            let (x, y) = coords(l);
            let mut point = POINT { x, y };
            ScreenToClient(h, &mut point);
            if let Some(hit) = with(|s| s.hit_test(point.x, point.y)) {
                return hit as isize;
            }
        }
        WM_PAINT | WM_PRINTCLIENT => {
            let dc = Paint::begin(h, if msg == WM_PRINTCLIENT { w as isize } else { 0 });
            with(|s| s.hits = s.render(dc.raw()));
            return 0;
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            // EDIT can paint synchronously inside layout, while VIEW is borrowed.
            // Its background must also be correct below the last line of text.
            let dc = w as isize;
            let palette = paint::theme();
            let color = rgb(palette.field);
            SetTextColor(dc, rgb(palette.ink));
            SetBkColor(dc, color);
            return typography::edit_brush(color);
        }
        WM_COMMAND if (w & 65535) == FIELD && w >> 16 == EN_CHANGE as usize => {
            with(|s| {
                if s.controls.field == l {
                    s.clear_label_note();
                }
            });
            return 0;
        }
        WM_COMMAND if (w & 65535) == SEARCH && w >> 16 == EN_KILLFOCUS as usize => {
            PostMessageW(h, REDRAW, 0, 0);
            return 0;
        }
        WM_COMMAND if (w & 65535) == SEARCH && w >> 16 == EN_CHANGE as usize => {
            with(|s| {
                if s.controls.search == l {
                    s.queue_search();
                }
            });
            return 0;
        }
        WM_EXITSIZEMOVE => {
            with(|s| s.save_geometry(true));
            return 0;
        }
        WM_TIMER if w == reorder::EDGE_SCROLL => {
            with(State::drag_scroll_tick);
            return 0;
        }
        WM_TIMER if w == MULTI => {
            with(State::collapse_selection);
            return 0;
        }
        FRAME_READY => {
            with(|s| s.frame_ready(false));
            return 0;
        }
        WM_TIMER if w == ANIMATION => {
            with(|s| s.frame_ready(true));
            return 0;
        }
        WM_TIMER if w == ZOOM => {
            with(State::zoom_tick);
            return 0;
        }
        WM_TIMER if w == PREVIEW => {
            KillTimer(h, w);
            with(State::open_hover);
            return 0;
        }
        WM_TIMER if w == HINT => {
            with(State::show_hint);
            return 0;
        }
        WM_TIMER if w == scroll::HIDE_SCROLL => {
            with(|s| {
                if s.bar.expire(h) {
                    s.invalidate();
                }
            });
            return 0;
        }
        WM_MOUSELEAVE | WM_KILLFOCUS | WM_ENTERSIZEMOVE => {
            with(|s| {
                if msg == WM_MOUSELEAVE {
                    s.bar.leave(h);
                } else {
                    s.bar.reset(h);
                }
                if msg != WM_MOUSELEAVE || !s.lens.manual {
                    s.close_preview();
                }
                s.hint.cancel(h, HINT);
                s.cards.hover = 0;
                s.hot = None;
                s.invalidate();
            });
        }
        WM_TIMER if w == SEARCH_TICK => {
            with(|s| {
                if s.controls.search_pending {
                    s.search_now();
                }
            });
            return 0;
        }
        WM_TIMER if w == STATUS => {
            KillTimer(h, w);
            with(|s| {
                s.status.clear();
                s.invalidate();
            });
            return 0;
        }
        WM_MOUSEWHEEL => {
            let (x, y) = coords(l);
            let mut p = POINT { x, y };
            ScreenToClient(h, &mut p);
            with(|s| s.wheel(p.x, p.y, (w >> 16) as i16));
            return 0;
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            with(|s| {
                if s.bar.dragging() {
                    s.bar.reset(h);
                    s.invalidate();
                }
                s.splitting = None;
                s.end_pointer(false);
            });
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK => {
            let (x, y) = coords(l);
            with(|s| s.pointer(msg, w, x, y));
            return 0;
        }
        WM_SETCURSOR if (l & 65535) == HTCLIENT as isize => {
            if with(|s| {
                s.splitting.is_some() || matches!(s.hot, Some(Op::Divider | Op::CategoryDivider))
            })
            .unwrap_or(false)
            {
                SetCursor(LoadCursorW(0, IDC_SIZEWE));
                return 1;
            }
            if with(|s| s.bar.hover || s.hot.is_some() && s.hot != Some(Op::DismissMenu))
                .unwrap_or(false)
            {
                SetCursor(LoadCursorW(0, IDC_HAND));
                return 1;
            }
        }
        _ => {}
    }
    DefWindowProcW(h, msg, w, l)
}
