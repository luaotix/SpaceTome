use super::*;
use crate::native::wide;
use crate::popup as dismissal;
use windows_sys::Win32::UI::Controls::{
    EM_GETSEL, EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETSEL, WM_MOUSELEAVE,
};

pub(super) const READY: u32 = WM_APP + 303;
pub(super) const BLURRED: u32 = WM_APP + 304;
const INPUT_FOCUS: u32 = WM_APP + 305;
const SCAN: u32 = WM_APP + 306;
pub(super) const QUERY_CHANGED: u32 = WM_APP + 321;
pub(super) const TIMER: usize = 15;
pub(super) const DROP_TILES: usize = 19;
const CONFIG_LOADED: &str = "SpaceTome.Launcher.ConfigLoaded";
const PAPER: &str = "SpaceTome.Launcher.ThemePaper";
const MATERIAL: &str = "SpaceTome.Launcher.ThemeMaterial";
const HOTKEY: &str = "SpaceTome.Launcher.Hotkey";

#[cfg(test)]
#[test]
fn snippets_results_layout() {
    use space_platform::gdi::{MemoryDc, Object, Selection};
    let mut state = State::new(0, [0; 5], None);
    state.scope = Scope::Apps;
    state.hotkey = 1;
    state.query = "收藏".into();
    let tags = [
        ("写作", 4),
        ("翻译", 3),
        ("提示词", 3),
        ("日常回复", 2),
        ("常用链接", 2),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, count))| space_core::snippets::Tag {
        id: i as u32 + 1,
        name: name.into(),
        count,
    })
    .collect::<Vec<_>>();
    state.index.tags = catalog::snippet_tags(&tags, &Default::default());
    state.rebuild(0, false, false);
    assert_eq!(state.count(), tags.len() + 4);
    state.dimensions = state.dimensions();
    state.scale = 1.3;
    assert_eq!(state.results.rows[0].id, "spacetome:snippets");
    let (w, h) = state.dimensions;
    let (w, h) = (
        (w as f64 * state.scale).round() as i32,
        (h as f64 * state.scale).round() as i32,
    );
    unsafe {
        let _drawing = space_platform::gdiplus::Startup::new().unwrap();
        let memory = MemoryDc::new(0);
        let dc = memory.raw();
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biPlanes = 1;
        let mut bits = std::ptr::null_mut();
        let bitmap = Object::from_raw(CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0));
        let selected = Selection::select(dc, bitmap.raw());
        assert!(selected.valid());
        let hits = state.render(dc);
        assert_eq!(
            hits.iter()
                .filter(|hit| matches!(hit.op, Op::Row(_)))
                .count(),
            state.count()
        );
        if let Some(folder) = std::env::var_os("WENXIA_SCREENS") {
            // The native edit is a child window. Supply its text in this memory DC only.
            let font = crate::view::typeface::create("文渊黑体 VF", 29, 400);
            let saved = SaveDC(dc);
            SelectObject(dc, font.raw());
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, rgb(draw::palette(&state.theme).ink));
            DrawTextW(
                dc,
                wide(&state.query).as_ptr(),
                -1,
                &mut Box2(74, 14, 510, 60).rect(state.scale),
                DT_VCENTER | DT_SINGLELINE,
            );
            RestoreDC(dc, saved);
            GdiFlush();
            let mut pixels =
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            for px in pixels.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            let file = std::fs::File::create(PathBuf::from(folder).join("launcher.png")).unwrap();
            let mut png = png::Encoder::new(file, w as _, h as _);
            png.set_color(png::ColorType::Rgba);
            png.write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
    }
}
pub(super) const EDIT_ID: usize = 700;

thread_local! {
    static STATE:RefCell<Option<State>>=const{RefCell::new(None)};
    static ACTIVE:Cell<HWND>=const{Cell::new(0)};
    static CLICK:Cell<Option<POINT>>=const{Cell::new(None)};
    pub(super) static HINTS:Cell<[&'static str;5]>=const{Cell::new(["";5])};
    pub(super) static HINT_SKY: Cell<Option<(f64,(space_theme::Art, space_theme::Framing))>>=const{Cell::new(None)};
    static COMPOSING:Cell<HWND>=const{Cell::new(0)};
}
pub(crate) struct Launcher {
    editor: Option<Popup>,
    popup: Option<Popup>,
    _sta: Option<space_platform::com::Apartment>,
}
impl Drop for Launcher {
    fn drop(&mut self) {
        keys::editor(0);
        keys::bind(0, None);
        ACTIVE.with(|cell| cell.set(0));
        keys::recording(false);
        keys::prefix_editor(0);
        keys::chords(std::iter::empty());
        keys::extra_spaces(std::iter::empty(), std::iter::empty());
        editor::shutdown();
        // Window destruction re-enters proc and the EDIT subclass. Detach
        // state but keep its owning GDI objects alive through WM_NCDESTROY.
        let mut state = STATE.with(|slot| slot.take());
        if let Some(s) = state.as_mut() {
            crate::activation::cancel(s.h);
            desk::art::release();
            unsafe {
                KillTimer(s.h, DROP_TILES);
                s.dismiss_tip();
                s.feedback.tip = Default::default();
                for reg in s.bindings.registered.drain(..) {
                    reg.release(s.h);
                }
                RemovePropW(s.h, wide(HOTKEY).as_ptr());
                RemovePropW(s.h, wide(CONFIG_LOADED).as_ptr());
                RemovePropW(s.h, wide(PAPER).as_ptr());
                RemovePropW(s.h, wide(MATERIAL).as_ptr());
            }
        }
        COLORS.with(|v| v.set((0, [0; 2], [0; 2])));
        HINTS.with(|v| v.set([""; 5]));
        HINT_SKY.with(|v| v.set(None));
        COMPOSING.with(|v| v.set(0));
        CLICK.with(|v| v.set(None));
        drop(self.editor.take());
        drop(self.popup.take());
        drop(state);
    }
}
// EN_CHANGE runs inside the native EDIT. Let it finish updating the text,
// selection and caret before searching, resizing the popup or fetching icons.
// One posted message covers a burst of changes, with no typing delay timer.
fn queue_query(edit: HWND) -> bool {
    STATE.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            // Programmatic edits already have an owner updating the model.
            return true;
        };
        let Some(s) = guard.as_mut() else {
            return false;
        };
        if edit != s.edits[0] || !s.visible || s.modal || s.page == Page::Settings {
            return false;
        }
        if !s.query_queued {
            s.query_queued = unsafe { PostMessageW(s.h, QUERY_CHANGED, 0, 0) != 0 };
        }
        s.query_queued
    })
}

// After an offline restore the newly started host owns the result. Consume
// it once, in the usual Data section. The report is never a write request.
pub(crate) fn recovery_result() {
    use space_storage::protection::recovery::{Report, RESULT};
    let path = space_storage::profile().join("Runtime").join(RESULT);
    let Ok(Some(bytes)) = space_storage::config::read(&path) else {
        return;
    };
    let Ok(report) = serde_json::from_slice::<Report>(&bytes) else {
        return;
    };
    if !recovery::SCOPES.iter().any(|x| x.0 == report.scope) {
        return;
    }
    if use_state(|s| {
        if !s.reset_view(true) {
            return false;
        }
        s.options.section = Section::Data;
        s.load_backups();
        s.options.recovery = Some(report.scope);
        s.recovery.view = recovery::View::Finished(report);
        s.resume(None);
        true
    }) == Some(true)
    {
        let _ = std::fs::remove_file(path);
    }
}

pub(super) fn use_state<T>(work: impl FnOnce(&mut State) -> T) -> Option<T> {
    let (result, mut prompt, h) = STATE.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let state = guard.as_mut()?;
        // Enter, a click or an old Everything reply can get here before the
        // posted message. Always resolve them against the latest edit.
        if std::mem::take(&mut state.query_queued) {
            state.input(state.edits[0]);
        }
        let result = work(state);
        Some((result, state.prompt.take(), state.h))
    })?;
    while let Some(request) = prompt {
        // No RefCell guard across a menu, common dialog or notification.
        let finish = request.run(h);
        prompt = STATE.with(|cell| {
            let mut guard = cell.try_borrow_mut().ok()?;
            let s = guard.as_mut().filter(|s| s.h == h && s.modal)?;
            s.modal = false;
            s.publish_focus();
            if std::mem::take(&mut s.close_after_modal) {
                s.dismiss(false);
            } else {
                finish(s);
            }
            s.prompt.take()
        });
    }
    publish_fixture();
    Some(result)
}

// A noninteractive desktop may never receive WM_PAINT. Publish the test
// snapshot after state changes and after the host delivers new totals.
fn publish_fixture() {
    if space_storage::isolated_station() {
        STATE.with(|cell| {
            if let Ok(slot) = cell.try_borrow() {
                if let Some(s) = slot.as_ref() {
                    unsafe { s.fixture_status() }
                }
            }
        });
    }
}
pub(crate) fn create(service: Option<service::Commands>) -> Result<Launcher, String> {
    let sta = space_platform::com::Apartment::new().ok();
    let (popup, h) = unsafe { super::super::popup("SpaceTome.Launcher", "SpaceTome", Some(proc))? };
    let page = unsafe { super::super::create_editor(h)? };
    let mut edits = [0; 5];
    unsafe {
        for (i, slot) in edits.iter_mut().enumerate() {
            let edit = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                null(),
                WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                0,
                0,
                1,
                1,
                h,
                (EDIT_ID + i) as isize,
                GetModuleHandleW(null()),
                null(),
            );
            if edit == 0 || SetWindowSubclass(edit, Some(edit_proc), i + 1, h as usize) == 0 {
                return Err("无法创建主面板输入框".into());
            }
            SendMessageW(edit, EM_SETLIMITTEXT, [1024, 72, 128, 4096, 64][i], 0);
            SendMessageW(edit, EM_SETMARGINS, 3, 0);
            *slot = edit;
        }
        DragAcceptFiles(h, 1);
    }
    if service.is_none() {
        super::super::read_failed();
    }
    let mut s = State::new(h, edits, service);
    s.publish_appearance();
    if cfg!(test) || !space_storage::daily_mode() {
        s.hotkey = 1;
    } else {
        s.install_bindings(None, false);
    }
    s.publish_config_state();
    let failed = s.hotkey == 0 || !s.bindings.unavailable.is_empty();
    if failed {
        s.options.section = Section::Keys;
    }
    STATE.with(|slot| slot.replace(Some(s)));
    ACTIVE.with(|cell| cell.set(h));
    // Let the host finish setting up its message loop before kicking off
    // the asynchronous catalog scan. No activity data is read while hidden.
    unsafe {
        PostMessageW(h, SCAN, 0, 0);
    }
    if failed {
        use_state(|s| s.external(Section::Keys, 0, Origin::External));
    }
    Ok(Launcher {
        editor: Some(page),
        popup: Some(popup),
        _sta: sta,
    })
}
pub(crate) fn preview_changed() {
    use_state(|s| {
        if s.native_page
            .is_some_and(|(p, _)| p == editor::Page::Appearance)
        {
            s.arrange(false);
        }
    });
}
pub(crate) fn invalidate() {
    let h = ACTIVE.with(Cell::get);
    if h != 0 {
        publish_fixture();
        frame::invalidate(h)
    }
}
pub(crate) fn hwnd() -> HWND {
    ACTIVE.with(Cell::get)
}
pub(crate) fn open_module(settings: bool) {
    use_state(|s| {
        let same = if settings {
            s.page == Page::Settings
        } else {
            s.display() == Some(Tab::Monitor)
        };
        if !s.switch_existing(same) {
            s.reveal((!settings).then_some(Tab::Monitor), settings);
        }
    });
}
pub(crate) fn open() {
    use_state(|s| s.reveal(Some(Tab::Today), false));
}

/// One-shot trial of the real launcher. No Frame, services or global hotkeys.
pub(crate) fn preview(desk: bool) -> Result<(), String> {
    let root = editor::root();
    std::fs::create_dir_all(root.join("Config/SpaceKeys")).map_err(|e| e.to_string())?;
    if desk {
        let mut source = space_storage::theme::Source::open(&root, 0);
        if source.settings().theme != "Desk" {
            source
                .update(|s| s.theme = "Desk".into())
                .map_err(|e| e.to_string())?;
        }
    }
    let _drawing = unsafe { space_platform::gdiplus::Startup::new()? };
    let _popup = create(None)?;
    use_state(|s| {
        if desk {
            unsafe {
                DragAcceptFiles(s.h, 0);
            }
            s.show_trial();
            return;
        }
        s.index.scanned = Some(Instant::now());
        s.index
            .tools
            .retain(|row| matches!(row.source, Source::Tool(catalog::SNIPPETS)));
        s.index.sync(&s.cfg);
        s.reveal(None, false);
        s.scope = Scope::Apps;
        s.query = "收藏".into();
        set(s.edits[0], &s.query);
        s.refresh();
        unsafe {
            SendMessageW(s.edits[0], EM_SETSEL, 0, -1);
        }
    });
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while shown(hwnd()) && GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if !filter(&msg) && !editor::edit_key(&msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}
pub(crate) fn tray() {
    use_state(|s| {
        if s.modal {
            return;
        }
        if s.visible && s.display() == Some(Tab::Today) {
            s.dismiss(false);
        } else if !s
            .blurred
            .is_some_and(|at| at.elapsed() < Duration::from_millis(350))
        {
            s.reveal(Some(Tab::Today), false);
        }
        s.blurred = None;
    });
}
pub(crate) fn data_settings() -> bool {
    use_state(|s| {
        if s.interaction_busy()
            || s.visible
                && s.page == Page::Settings
                && (s.pending_form() || s.native_page.is_some_and(|(page, _)| editor::draft(page)))
        {
            return false;
        }
        if !s.reset_view(true) {
            return false;
        }
        s.show_external(Section::Data, 0, Origin::External);
        true
    })
    .unwrap_or(false)
}
pub fn external_settings(appearance: bool, alarms: bool) {
    use_state(|s| {
        s.external(
            if appearance {
                Section::Appearance
            } else {
                Section::Monitor
            },
            if alarms { 3 } else { 0 },
            Origin::External,
        )
    });
}
// The settings child is on the same UI thread. Return synchronously, so a
// delayed completion cannot dismiss a newly opened route.
pub(crate) fn editor_done() {
    use_state(|s| {
        if s.visible && s.native_page.is_some() {
            s.track(true, |s| {
                s.release_native();
                s.settings_back();
            });
        }
    });
}
pub(crate) fn network_settings(source: Box<network::ReturnView>) {
    let mut source = Some(source);
    use_state(|s| {
        if s.reset_view(true) {
            let mut view = source.take().unwrap();
            if let Some(trail) = view.take_settings() {
                s.origin = Origin::Network(view);
                s.resume_network_settings(trail);
                s.resume(None);
            } else {
                s.show_external(Section::Monitor, 4, Origin::Network(view));
            }
        }
    });
    if let Some(source) = source {
        unsafe { source.resume(None) }
    }
}
pub(crate) fn shortcut_busy() -> bool {
    STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|s| s.as_ref().map(State::interaction_busy))
            .unwrap_or(true)
    })
}
pub(crate) fn toggle_pin(h: HWND) {
    use_state(|s| {
        if s.visible && s.h == h {
            s.pinned = !s.pinned;
            dismissal::pin(s.h, s.pinned);
            s.invalidate();
        }
    });
}
pub(crate) fn filter(msg: &MSG) -> bool {
    if !matches!(
        msg.message,
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
    ) {
        return false;
    }
    use_state(|s| {
        if !s.visible || s.modal {
            return false;
        }
        let vk = msg.wParam as u16;
        if msg.hwnd == s.edits[0] && vk == VK_SPACE {
            // Let the IME and normal search EDIT process text directly.
            // Neither replay edge can start or finish a native shortcut.
            if COMPOSING.with(Cell::get) == msg.hwnd {
                return false;
            }
            if unsafe { GetMessageExtraInfo() } as usize == space_keys::output::SPACE_REPLAY {
                return s.home_space() && !s.ime_owns_space();
            }
        }
        // Never treat cursor movement or Enter in the search edit as
        // consent, even if the posted focus notification is still queued.
        if msg.hwnd == s.edits[1] && s.recovery.review.is_some() && msg.message == WM_KEYDOWN {
            s.perform(Op::Back);
            return matches!(vk, VK_RETURN | VK_ESCAPE);
        }
        (msg.hwnd == s.h
            || s.edits.contains(&msg.hwnd)
            || (msg.hwnd == settings_hwnd() && vk == VK_F && modifiers() == 2))
            && s.key(
                msg.wParam as u16,
                matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN),
                msg.lParam & (1 << 30) != 0,
            )
    })
    .unwrap_or(false)
}
pub(super) fn text(edit: HWND) -> String {
    let mut data = vec![0u16; 4097];
    let len = unsafe { GetWindowTextW(edit, data.as_mut_ptr(), data.len() as i32) };
    String::from_utf16_lossy(&data[..len.max(0) as usize])
}
pub(super) fn set(edit: HWND, text: &str) {
    unsafe {
        SetWindowTextW(edit, wide(text).as_ptr());
        // WM_SETTEXT resets the caret to zero. Deselecting (-1, -1) alone
        // would make the first Backspace after restoring a query a no-op.
        let start = if GetDlgCtrlID(edit) == EDIT_ID as i32 {
            GetWindowTextLengthW(edit) as usize
        } else {
            usize::MAX
        };
        SendMessageW(edit, EM_SETSEL, start, -1);
    }
}
pub(super) fn selection(edit: HWND) -> bool {
    let mut a = 0u32;
    let mut b = 0u32;
    unsafe {
        SendMessageW(
            edit,
            EM_GETSEL,
            (&mut a as *mut u32) as usize,
            (&mut b as *mut u32) as _,
        );
    }
    a != b
}
pub(crate) fn shown(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE != 0 }
}
use std::mem;
impl State {
    pub(super) fn publish_config_state(&self) {
        if self.h == 0 {
            return;
        }
        unsafe {
            if matches!(self.revision, Revision::Known(Some(_))) {
                SetPropW(self.h, wide(CONFIG_LOADED).as_ptr(), 1);
            } else {
                RemovePropW(self.h, wide(CONFIG_LOADED).as_ptr());
            }
        }
    }

    pub(super) fn announce(&self) {
        if self.h == 0 {
            return;
        }
        self.publish_config_state();
        let key = self.cfg.hotkey;
        keys::bind(self.h, (self.hotkey != 0).then_some(key));
        let globals = shortcuts::GLOBALS.into_iter().map(|id| self.key_for(id));
        let prefixes = hotkey::LOCAL
            .into_iter()
            .filter(|&id| hotkey::is_prefix(id))
            .map(|id| self.key_for(id));
        keys::chords(globals.clone().chain(prefixes));
        keys::extra_spaces(
            globals.filter(|k| {
                !self
                    .bindings
                    .unavailable
                    .iter()
                    .any(|&id| self.key_for(id) == *k)
            }),
            hotkey::LOCAL.into_iter().map(|id| self.key_for(id)),
        );
        keys::registrations(
            self.bindings
                .registered
                .iter()
                .filter(|r| {
                    r.key.key_code == 32
                        && !cfg!(test)
                        && !space_storage::isolated_station()
                        && space_storage::daily_mode()
                })
                .map(|r| (r.key.mods, r.token)),
        );
        if !space_storage::isolated_station() && !cfg!(test) {
            unsafe {
                if self.hotkey == 0 {
                    RemovePropW(self.h, wide(HOTKEY).as_ptr());
                } else {
                    SetPropW(
                        self.h,
                        wide(HOTKEY).as_ptr(),
                        ((key.mods << 16) | key.key_code) as isize,
                    );
                }
            }
        }
    }
    fn focus_target(&self) -> HWND {
        if self.decorating() {
            return self.h;
        }
        if self.page == Page::Settings {
            if self.native_page.is_some() {
                editor::edit_target().unwrap_or_else(settings_hwnd)
            } else if self.options.recording.is_some()
                || self.options.prefix.is_some()
                || self.recovery.busy()
            {
                self.h
            } else if shown(self.edits[2]) {
                self.edits[2]
            } else {
                self.edits[1]
            }
        } else {
            self.edits[0]
        }
    }
    pub(super) fn focus(&self) {
        if !self.visible {
            return;
        }
        space_platform::activation::Focus::Control(self.focus_target())
            .apply(self.h, cfg!(test) || space_storage::isolated_station());
        self.publish_focus();
    }
    fn present(&mut self, edit: Option<usize>) {
        let focus = edit
            .map(|idx| self.edits[idx])
            .filter(|&h| shown(h))
            .unwrap_or_else(|| self.focus_target());
        if crate::activation::show(
            self.h,
            crate::activation::PANEL,
            self.pinned,
            space_platform::activation::Focus::Control(focus),
        ) {
            unsafe {
                self.glass.follow(self.h);
                if GetActiveWindow() == self.h {
                    self.recovery.activated();
                }
            }
        } else {
            self.visible = space_platform::activation::visible(self.h);
        }
        self.publish_focus();
    }
    // The launcher key targets the whole panel. A module key targets its
    // own page, so switching between settings and monitor remains navigation.
    fn switch_existing(&mut self, same: bool) -> bool {
        use crate::activation::{self, Transition};
        if self.modal {
            return true;
        }
        if !self.visible {
            return false;
        }
        let protected = self.interaction_busy()
            || self.page == Page::Settings
                && (self.pending_form()
                    || self
                        .native_page
                        .is_some_and(|(page, _)| editor::draft(page)));
        match activation::transition(self.h, same, protected) {
            Transition::Open => return false,
            Transition::Recall => {
                let from = activation::current_target();
                if from != 0 && from != self.h {
                    self.previous = from;
                }
                self.present(None);
            }
            Transition::Dismiss => self.dismiss(true),
            Transition::Busy => {}
        }
        true
    }

    pub(super) fn invoke(&mut self) {
        if self.switch_existing(true) {
            return;
        }
        if let Some(closed) = self
            .closed
            .take()
            .filter(|c| c.within(self.cfg.resume_seconds, Instant::now()))
        {
            self.previous = unsafe { GetForegroundWindow() };
            self.notice.clear();
            self.resume(Some(closed));
        } else {
            self.reveal(None, false);
        }
    }
    fn external(&mut self, section: Section, tab: usize, origin: Origin) {
        if self.reset_view(true) {
            self.show_external(section, tab, origin);
        }
    }
    fn show_external(&mut self, section: Section, tab: usize, origin: Origin) {
        self.options.section = section;
        self.load_backups();
        self.monitor_tab = tab;
        self.origin = origin;
        self.resume(None);
    }
    pub(super) fn reveal(&mut self, tab: Option<Tab>, options: bool) {
        if self.reset_view(options) {
            if let Some(tab) = tab {
                // A direct tray or monitor shortcut expands the launcher.
                // Its Back button leads to a fresh home, never the last query.
                self.visits.visit(self.panel_visit(Default::default()));
                self.expanded = Some(tab);
            }
            self.resume(None);
        }
    }
    fn reset_view(&mut self, options: bool) -> bool {
        if self.modal {
            return false;
        }
        if self.recovery.keep_open() {
            self.present(None);
            return false;
        }
        let last = unsafe { GetForegroundWindow() };
        if last != 0 && last != self.h {
            self.previous = last;
        }
        // Tray, dedicated module/settings commands, and expired shortcuts
        // always start at the requested destination.
        self.closed = None;
        self.visits.clear();
        self.notice.clear();
        self.remember();
        self.release_native();
        self.origin = Origin::External;
        self.find_return = None;
        self.monitor_tab = 0;
        self.cumulative = false;
        self.tool_page = 0;
        self.hour = None;
        self.hover = None;
        self.expanded = None;
        self.history_from = Page::Main;
        self.page = if options { Page::Settings } else { Page::Main };
        self.scope = Scope::Auto;
        self.clear_filters();
        self.query.clear();
        self.pending_query = false;
        self.options = Options::new();
        self.recovery.close();
        set(self.edits[0], "");
        set(self.edits[1], "");
        true
    }
    // Read-only health probes, valid even when the launcher is hidden. No
    // pointers or account data. Zero means absent (RGB + 1, solid 1, frosted 2).
    pub(super) fn publish_appearance(&self) {
        let p = crate::view::appearance::host();
        unsafe {
            SetPropW(self.h, wide(PAPER).as_ptr(), p.paper as isize + 1);
            SetPropW(
                self.h,
                wide("SpaceTome.Launcher.ThemeMotion").as_ptr(),
                isize::from(
                    self.appearance
                        .settings()
                        .resolve(space_theme::Module::Host)
                        .rim()
                        .level(),
                ) + 1,
            );
            SetPropW(
                self.h,
                wide(MATERIAL).as_ptr(),
                1 + isize::from(p.frosted()),
            );
        }
    }
    fn resume(&mut self, closed: Option<resume::Closed>) {
        // Rebuild cannot move or size the old view before we choose the opening monitor.
        unsafe {
            KillTimer(self.h, DROP_TILES);
        }
        self.visible = false;
        self.put_desk_away();
        self.refresh_appearance();
        self.blurred = None;
        self.composing = false;
        self.index.refresh_tags(&editor::root(), &self.cfg);
        self.index.scan(&self.cfg, self.h, false);
        let edit = closed.as_ref().and_then(|c| c.edit);
        if let Some(closed) = closed {
            self.restore_position(closed.position);
        } else {
            self.rebuild(0, false, false);
        }
        self.visible = true;
        self.arrange(true);
        self.present(edit);
        self.invalidate();
    }
    pub(super) fn remember(&mut self) {
        if mem::take(&mut self.pending_query) && !self.composing && self.cfg.remember(&self.query) {
            self.persist();
        }
    }
    pub(super) fn auto_hide(&mut self, restore: bool) {
        if !self.pinned {
            self.hide(restore);
        }
    }
    pub(super) fn hide(&mut self, restore: bool) {
        if self.recovery.applying() {
            return;
        }
        crate::activation::cancel(self.h);
        if !self.visible {
            return;
        }
        self.visible = false;
        self.put_desk_away();
        self.stop_icons();
        space_platform::gdi::motion::stop(self.h);
        // Preserve navigation, never an armed recorder, destructive prompt
        // or drag. Hide the child too so live reads pause until reopening.
        self.options.prefix = None;
        self.options.recording = None;
        self.options.held_space = None;
        self.options.exchange = None;
        self.options.confirm = None;
        self.recovery.review = None;
        self.pinned = false;
        if self.closed.is_none() {
            self.recovery.close();
            self.visits.clear();
            self.release_native();
            self.find_return = None;
        } else if self.native_page.is_some() {
            unsafe {
                ShowWindow(settings_hwnd(), SW_HIDE);
            }
        }
        if self.closed.is_none() || matches!(self.origin, Origin::Network(_)) {
            self.origin = Origin::External;
        }
        self.buffer.clear();
        draw::release();
        // Only a recently used Desk keeps its scaled artwork. Reuse the
        // configured return interval, up to 30 seconds. One eviction, no poll.
        let delay = self.cfg.resume_seconds.min(resume::DEFAULT_SECONDS);
        if !self.is_desk()
            || delay == 0
            || !desk::art::park()
            || unsafe { SetTimer(self.h, DROP_TILES, delay * 1000, None) } == 0
        {
            desk::art::release();
        }
        buffer::release_page();
        print::clear();
        self.change_generation();
        if let Some(client) = self.client.as_mut() {
            client.cancel();
        }
        unsafe {
            KillTimer(self.h, TIMER);
            self.glass.hide();
            space_platform::activation::leave(self.h, restore.then_some(self.previous), true);
        }
        self.remember();
        self.composing = false;
        self.drag = false;
        self.down = None;
        self.drop_at = None;
        self.hour = None;
    }
}
#[path = "pointer.rs"]
mod pointer;
use pointer::point;

impl State {
    pub(super) fn input(&mut self, edit: HWND) {
        if edit == self.edits[0] || edit == self.edits[1] {
            self.track(false, |s| s.update_input(edit));
        } else {
            self.update_input(edit);
        }
    }
    fn update_input(&mut self, edit: HWND) {
        if !self.visible || self.modal || self.recovery.applying() {
            return;
        }
        self.notice.clear();
        if edit == self.edits[0] && self.page != Page::Settings {
            let mut query = text(edit);
            // A pasted or directly delivered space can bypass key filtering.
            // Only an all-ASCII-space value on the quick page is blank.
            if self.page == Page::Main
                && matches!(self.scope, Scope::Auto | Scope::Apps)
                && self.expanded.is_none()
                && self.picker.is_none()
                && !query.is_empty()
                && query.bytes().all(|c| c == b' ')
                && COMPOSING.with(Cell::get) != edit
                && !self.ime_owns_space()
            {
                query.clear();
                set(edit, "");
            }
            self.query = query;
            self.pending_query = !self.query.trim().is_empty();
            self.picker = None;
            self.page = Page::Main;
            if self.query.is_empty() && self.scope == Scope::Apps {
                self.scope = Scope::Auto;
            }
            self.rebuild(0, false, true);
        } else if edit == self.edits[1] && self.page == Page::Settings {
            if self.native_page.is_some() {
                if let Some(tab) = editor::monitor_tab() {
                    self.monitor_tab = tab;
                }
            }
            self.options.recording = None;
            self.options.prefix = None;
            self.options.exchange = None;
            self.options.find = text(edit);
            self.filter_recovery();
            self.options.find_selected = 0;
            if self.options.find.is_empty() {
                self.highlight_current_theme();
            }
            self.options.offset = 0;
            self.options.confirm = None;
            self.arrange(false);
        }
    }
}
// Keep the edit colors available during synchronous WM_PAINT/WM_PRINT calls
// from inside another window message, without re-borrowing the UI state.
thread_local! {
    pub(super) static COLORS:Cell<(u32,[u32;2],[HBRUSH;2])>=const{Cell::new((0,[0;2],[0;2]))};
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if crate::activation::message(h, msg, wp) {
        return 0;
    }
    if buttons(msg, wp, lp) {
        return 1;
    }
    match msg {
        WM_SHOWWINDOW if wp == 0 => draw::end_opening(),
        space_storage::theme::CHANGED | WM_SHOWWINDOW
            if msg == space_storage::theme::CHANGED || wp != 0 =>
        {
            use_state(|s| s.refresh_appearance());
        }
        WM_MEASUREITEM | WM_DRAWITEM if wp == 0 && actions::paint_menu(msg, lp) => return 1,
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            let (ink, background, brush) = COLORS.with(Cell::get);
            let i = usize::from(GetDlgCtrlID(lp) != EDIT_ID as i32);
            if brush[i] != 0 {
                SetTextColor(wp as _, rgb(ink));
                SetBkColor(wp as _, rgb(background[i]));
                return brush[i];
            }
        }
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            return space_storage::fixture::paint(h, space_theme::Module::Host, wp)
        }
        WM_PRINTCLIENT | WM_PAINT => {
            if use_state(|s| {
                if msg == WM_PAINT {
                    s.sync_icons(s.appearance.settings().motion);
                    s.paint(0);
                } else {
                    s.paint(wp as _);
                }
            })
            .is_some()
            {
                return 0;
            }
        }
        WM_FONTCHANGE | WM_SETTINGCHANGE => {
            typeface::refresh();
            use_state(|s| {
                s.style_key.0 = 0;
                s.arrange(false)
            });
        }
        keys::PREFIX_SPACE => {
            use_state(|s| {
                if s.visible
                    && !s.modal
                    && s.page == Page::Settings
                    && GetFocus() == s.h
                    && s.generation == lp as usize
                {
                    s.prefix_space(wp as u32);
                }
            });
            return 0;
        }
        keys::HOLD => {
            use_state(|s| {
                if s.options.recording.is_some()
                    && s.visible
                    && s.page == Page::Settings
                    && GetFocus() == s.h
                    && (1..=7).contains(&wp)
                {
                    s.options.held_space = Some(wp as u32);
                    s.invalidate();
                }
            });
            return 0;
        }
        keys::FIXTURE_EDGE => return keys::fixture_edge(h, wp, lp),
        keys::CAPTURE | keys::CHORD => {
            let message = wp;
            let wp = wp & 255;
            let dispatch =
                || {
                    use_state(|s| {
                        if s.modal {
                            return;
                        }
                        let k = prefs::key(wp as u32, lp as u32);
                        if msg == keys::CAPTURE {
                            if let Some(id) = s.options.recording.filter(|_| {
                                s.visible && s.page == Page::Settings && GetFocus() == s.h
                            }) {
                                s.assign_function(id, k);
                            }
                        } else if s.options.recording.is_none()
                            && (k.mods >= prefs::SPACE || k.key_code == 32)
                        {
                            if k.key_code == 32
                                && s.visible
                                && GetFocus() == s.edits[0]
                                && !s.composing
                                && hotkey::LOCAL.into_iter().any(|id| s.key_for(id) == k)
                            {
                                s.local_key(k, false);
                            } else {
                                s.dispatch_shortcut(k);
                            }
                        }
                    });
                };
            if msg == keys::CAPTURE {
                dispatch();
            } else if let Some(request) = keys::receive(message, lp) {
                request.deliver(dispatch);
            }
            return 0;
        }
        WM_HOTKEY => {
            if keys::acknowledged(wp as i32, lp) {
                return 0;
            }
            use_state(|s| {
                if !s.modal {
                    s.registered_key(wp as i32, lp);
                }
            });
            return 0;
        }
        keys::LAYER => {
            use_state(|s| {
                if s.visible
                    && s.generation == lp as usize
                    && !s.composing
                    && !s.modal
                    && GetFocus() == s.edits[0]
                {
                    s.layer(wp.checked_sub(1));
                }
            });
            return 0;
        }
        keys::CHOOSE | keys::CONFIRM => {
            use_state(|s| {
                if s.visible
                    && s.generation == lp as usize
                    && !s.composing
                    && !s.modal
                    && GetFocus() == s.edits[0]
                    && (space_storage::isolated_station() || GetForegroundWindow() == h)
                {
                    if msg == keys::CHOOSE {
                        s.native_space = None;
                        s.choose_number(wp / 10, wp % 10);
                    } else if let Some(third) = keys::take_tap(h, wp, s.generation) {
                        if s.native_space.is_none() {
                            s.confirm_space(actions::SpaceSource::Hook { third });
                        }
                    }
                }
            });
            return 0;
        }
        WM_COPYDATA => return use_state(|s| s.receive(wp as _, lp)).unwrap_or(false) as isize,
        READY => {
            use_state(|s| s.events());
            return 0;
        }
        SCAN => {
            use_state(|s| s.index.scan(&s.cfg, h, false));
            return 0;
        }
        WM_SETFOCUS => {
            PostMessageW(h, INPUT_FOCUS, 0, 0);
        }
        WM_KILLFOCUS => keys::prefix_editor(0),
        INPUT_FOCUS => {
            use_state(|s| {
                if s.recovery.review.is_some() && GetFocus() == s.edits[1] {
                    s.perform(Op::Back);
                } else if s.options.prefix.is_some() && GetFocus() == s.edits[1] {
                    s.perform(Op::CancelFunction);
                } else {
                    s.publish_focus();
                }
            });
            return 0;
        }
        WM_TIMER if wp == DROP_TILES => {
            KillTimer(h, DROP_TILES);
            use_state(|s| {
                if !s.visible {
                    desk::art::release();
                }
            });
            return 0;
        }
        WM_TIMER if matches!(wp, feedback::NUMBERS | feedback::TIP | feedback::ICONS) => {
            use_state(|s| s.feedback_timer(wp));
            return 0;
        }
        WM_TIMER if wp == TIMER => {
            use_state(|s| {
                if s.visible {
                    s.events();
                    s.fetch(false);
                }
            });
            return 0;
        }
        WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 => {
            keys::editor(0);
            keys::prefix_editor(0);
            use_state(|s| {
                if let Some(draft) = &mut s.options.prefix {
                    draft.space_down = false;
                }
                s.native_space = None;
                s.layer(None);
                s.dismiss_tip();
            });
            dismissal::defer_blur(h, BLURRED);
        }
        WM_ACTIVATE => {
            use_state(|s| s.recovery.activated());
        }
        BLURRED | dismissal::DOWN | dismissal::SWITCH => {
            if let Some(cause) = dismissal::event(h, msg, wp, lp) {
                use_state(|s| {
                    let busy = s.modal
                        || s.recovery.keep_open()
                        || s.drag
                        || s.composing
                        || (cause == dismissal::Cause::Blur && GetActiveWindow() == h);
                    if dismissal::dismiss(h, s.visible, s.pinned, busy, cause) {
                        if s.display() == Some(Tab::Today) {
                            s.blurred = Some(Instant::now());
                        }
                        s.dismiss(false);
                    }
                });
            }
            return 0;
        }
        QUERY_CHANGED => {
            use_state(|_| ());
            return 0;
        }
        WM_COMMAND if wp >> 16 == EN_CHANGE as usize => {
            if !queue_query(lp) {
                use_state(|s| s.input(lp));
            }
            return 0;
        }
        WM_CLOSE => {
            use_state(|s| {
                if s.recovery.applying() {
                    return;
                } else if s.recovery.review.is_some() {
                    s.perform(Op::Back);
                } else if s.modal {
                    s.close_after_modal = true;
                } else {
                    s.dismiss(false)
                }
            });
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_RBUTTONUP => {
            use_state(|s| {
                if s.visible && !s.modal {
                    s.pointer(msg, lp)
                }
            });
            return 0;
        }
        WM_CAPTURECHANGED => {
            use_state(State::cancel_press);
        }
        WM_MOUSELEAVE => {
            use_state(|s| {
                s.damage(s.hover);
                s.dismiss_tip();
                s.hover = None;
                s.hour = None;
            });
        }
        WM_CANCELMODE => {
            use_state(|s| {
                s.dismiss_tip();
                s.cancel_press();
            });
        }
        WM_ENTERSIZEMOVE | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            use_state(|s| s.dismiss_tip());
        }
        WM_MOUSEWHEEL => {
            use_state(|s| {
                s.dismiss_tip();
                if !s.modal {
                    s.scroll(((wp >> 16) as i16) < 0);
                }
            });
            return 0;
        }
        WM_NCHITTEST => {
            let mut p = point(lp);
            ScreenToClient(h, &mut p);
            if use_state(|s| {
                let (x, y) = ((p.x as f64 / s.scale) as i32, (p.y as f64 / s.scale) as i32);
                s.at(x, y).is_none() && y >= 0 && y < if s.page == Page::Settings { 74 } else { 84 }
            }) == Some(true)
            {
                return HTCAPTION as _;
            }
        }
        WM_WINDOWPOSCHANGED => {
            use_state(|s| {
                if s.visible {
                    s.glass.follow(s.h);
                }
            });
        }
        WM_EXITSIZEMOVE => {
            use_state(|s| {
                s.arrange(false);
                let mut r: RECT = zeroed();
                if GetWindowRect(h, &mut r) != 0 {
                    s.update(|cfg| {
                        cfg.panel_x = Some(r.left);
                        cfg.panel_y = Some(r.top);
                    });
                }
            });
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            use_state(|s| s.arrange(false));
            return 0;
        }
        WM_DROPFILES => {
            let mut list = vec![];
            let drop = wp as HDROP;
            for i in 0..DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0).min(200) {
                let mut path = vec![0u16; 32768];
                let n = DragQueryFileW(drop, i, path.as_mut_ptr(), path.len() as u32);
                if n > 0 {
                    list.push(String::from_utf16_lossy(&path[..n as usize]));
                }
            }
            DragFinish(drop);
            use_state(|s| {
                if s.visible && !s.modal {
                    s.add_paths(list)
                }
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

// Paint a cue even on EDIT versions where focus suppresses native banners.
// Keep the edit's caret, IME, selection, undo and accessibility semantics.
unsafe fn hint(edit: HWND, id: usize, dc: HDC) {
    if dc == 0 || GetWindowTextLengthW(edit) != 0 || COMPOSING.with(Cell::get) == edit {
        return;
    }
    let text = HINTS.with(|hints| hints.get()[id - 1]);
    if text.is_empty() {
        return;
    }
    let mut rect: RECT = zeroed();
    GetClientRect(edit, &mut rect);
    // The edit has its own DC. Match the parent bitmap's physical pixel
    // origin even when the edit is composited via WM_PRINTCLIENT.
    let sky = HINT_SKY.with(Cell::get).filter(|_| id == 1);
    if let Some((scale, frame)) = sky {
        let saved = SaveDC(dc);
        if saved != 0 {
            let mut origin = POINT { x: 0, y: 0 };
            MapWindowPoints(edit, GetParent(edit), &mut origin, 1);
            IntersectClipRect(dc, 0, 0, rect.right, rect.bottom);
            OffsetViewportOrgEx(dc, -origin.x, -origin.y, std::ptr::null_mut());
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
            draw::scenery(&Canvas::new(dc, scale, false), frame);
            RestoreDC(dc, saved);
        }
    }
    rect.left += if id == 1 { 5 } else { 1 };
    let saved = SaveDC(dc);
    SelectObject(dc, SendMessageW(edit, WM_GETFONT, 0, 0));
    let (ink, paper, _) = COLORS.with(Cell::get);
    SetTextColor(
        dc,
        rgb(draw::blend(
            paper[usize::from(id != 1)],
            ink,
            sky.map_or(0.60, |(_, (art, _))| art.cue_opacity()),
        )),
    );
    SetBkMode(dc, TRANSPARENT as i32);
    super::super::preferences::single(dc, text, rect, DT_END_ELLIPSIS);
    RestoreDC(dc, saved);
}
unsafe extern "system" fn edit_proc(
    edit: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    user: usize,
) -> LRESULT {
    let h = user as HWND;
    if buttons(msg, wp, lp) {
        return 1;
    }
    match msg {
        WM_CHAR
            if id == 1
                && wp == 32
                && GetWindowTextLengthW(edit) == 0
                && COMPOSING.with(Cell::get) != edit =>
        {
            // A character alone has no matching physical press. It cannot
            // confirm a row, nor should a late repeat start a blank query.
            let block = STATE.with(|cell| {
                let Ok(guard) = cell.try_borrow() else {
                    return false;
                };
                guard
                    .as_ref()
                    .is_some_and(|s| s.visible && !s.modal && s.home_space() && !s.ime_owns_space())
            });
            if block {
                return 0;
            }
        }
        WM_PAINT | WM_PRINTCLIENT if GetWindowTextLengthW(edit) == 0 => {
            let result = DefSubclassProc(edit, msg, wp, lp);
            if msg == WM_PRINTCLIENT {
                hint(edit, id, wp as _);
            } else {
                let dc = space_platform::gdi::WindowDc::get(edit);
                hint(edit, id, dc.raw());
            }
            return result;
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            if msg == WM_KILLFOCUS {
                COMPOSING.with(|v| v.set(0));
                keys::editor(0);
                CLICK.with(|p| p.set(None));
                use_state(|s| {
                    s.composing = false;
                    s.change_generation();
                    keys::editor(0);
                });
            }
            PostMessageW(h, INPUT_FOCUS, 0, 0);
        }
        WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => {
            COMPOSING.with(|v| {
                v.set(if msg == WM_IME_STARTCOMPOSITION {
                    edit
                } else {
                    0
                })
            });
            frame::invalidate(edit);
            use_state(|s| {
                s.composing = msg == WM_IME_STARTCOMPOSITION;
                s.change_generation();
            });
        }
        WM_LBUTTONDOWN if id == 1 => CLICK.with(|p| p.set(Some(point(lp)))),
        WM_MOUSEMOVE if id == 1 && (wp & 1) != 0 => {
            if let Some(start) = CLICK.with(Cell::get) {
                let p = point(lp);
                if (start.x - p.x).abs() + (start.y - p.y).abs() > 6 {
                    CLICK.with(|p| p.set(None));
                    if GetWindowTextLengthW(edit) == 0 {
                        ReleaseCapture();
                        let mut screen = point(lp);
                        ClientToScreen(edit, &mut screen);
                        SendMessageW(
                            h,
                            WM_NCLBUTTONDOWN,
                            HTCAPTION as usize,
                            ((screen.y << 16) | (screen.x & 0xffff)) as _,
                        );
                        return 0;
                    }
                }
            }
        }
        WM_LBUTTONUP if id == 1 => {
            let click = CLICK.with(Cell::take).is_some();
            let result = DefSubclassProc(edit, msg, wp, lp);
            if click && !selection(edit) {
                use_state(|s| {
                    if !s.composing {
                        s.perform(Op::ToggleHistory);
                    }
                });
            }
            return result;
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(edit, Some(edit_proc), id);
        }
        _ => {}
    }
    DefSubclassProc(edit, msg, wp, lp)
}

#[test]
fn modal_callback_can_reenter_launcher_state() {
    STATE.with(|slot| slot.replace(Some(State::new(0, [0; 5], None))));
    use_state(|s| s.ask(interaction::Prompt::Reenter));
    let state = STATE.with(|slot| slot.take()).unwrap();
    assert!(!state.modal);
    assert_eq!(state.notice, "OK");
}

#[test]
fn readonly_refresh_recovers_full_config_before_writing() -> std::io::Result<()> {
    let root = crate::test_output::root().join(space_platform::random_id()?);
    let dir = root.join("Config/SpaceKeys");
    std::fs::create_dir_all(&dir)?;
    let mut state = State::new(0, [0; 5], None);
    state.path = dir.join("launcher.json");
    state.revision = Revision::Blocked(RELOAD_CONFIG.into());
    let mut restored = Config::default();
    restored.pins.push("app:test".into());
    restored.aliases.insert("app:test".into(), "别名".into());
    restored.history.push("旧历史".into());
    restored.save(&state.path)?;
    STATE.with(|slot| slot.replace(Some(state)));
    shortcuts::refresh_bindings(false).unwrap();
    let mut state = STATE.with(|slot| slot.take()).unwrap();
    assert!(!state.revision.blocked(), "{}", state.notice);
    state.cfg.remember("新历史");
    assert!(state.persist());
    let saved = Config::load(&state.path)?;
    assert_eq!(saved.pins, restored.pins);
    assert_eq!(saved.aliases, restored.aliases);
    assert_eq!(saved.sites.len(), restored.sites.len());
    assert_eq!(saved.history, ["新历史", "旧历史"]);
    std::fs::remove_dir_all(root)
}

#[test]
fn external_reload_keeps_registration_error_and_guards_the_file() -> std::io::Result<()> {
    let root = crate::test_output::root().join(space_platform::random_id()?);
    let dir = root.join("Config/SpaceKeys");
    std::fs::create_dir_all(&dir)?;
    let mut state = State::new(0, [0; 5], None);
    state.path = dir.join("launcher.json");
    assert!(state.persist());
    let mut changed = state.cfg.clone();
    changed.hotkey = crate::shortcuts::key(7, 75);
    changed.save(&state.path)?;
    let external = std::fs::read(&state.path)?;
    // No native hotkeys in tests. Exhaust the registration tokens so
    // install returns a real error even in the non-saving reload path.
    state.bindings.registered = (1..=32)
        .map(|token| crate::shortcuts::Registered {
            action: 50,
            key: crate::shortcuts::key(3, 65),
            token,
        })
        .collect();
    STATE.with(|slot| slot.replace(Some(state)));
    let reason = shortcuts::refresh_bindings(false).unwrap_err();
    let mut state = STATE.with(|slot| slot.take()).unwrap();
    assert!(reason.contains("注册位置不足"), "{reason}");
    assert_eq!(state.issue(), reason);
    assert!(state.revision.blocked());
    assert_ne!(state.cfg.hotkey, changed.hotkey);
    // Opening the panel clears transient notices. Write protection still
    // explains why a subsequent settings change cannot be committed.
    state.notice.clear();
    assert_eq!(state.issue(), reason);
    assert!(!state.persist());
    assert_eq!(state.issue(), reason);
    assert_eq!(std::fs::read(&state.path)?, external);
    state.bindings.registered.clear();
    STATE.with(|slot| slot.replace(Some(state)));
    shortcuts::refresh_bindings(false).unwrap();
    let state = STATE.with(|slot| slot.take()).unwrap();
    assert!(!state.revision.blocked());
    assert!(state.notice.is_empty());
    assert_eq!(state.cfg.hotkey, changed.hotkey);
    std::fs::remove_dir_all(root)
}

#[test]
fn failed_reload_and_external_changes_guard_history_and_key_writes() -> std::io::Result<()> {
    let root = crate::test_output::root().join(space_platform::random_id()?);
    let dir = root.join("Config/SpaceKeys");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("launcher.json");
    let mut state = State::new(0, [0; 5], None);
    state.path = path.clone();
    assert!(state.update(|c| c.pins.push("app:first".into())));
    assert!(state.persist());
    let reload = |s: State, success| {
        STATE.with(|slot| slot.replace(Some(s)));
        let result = shortcuts::refresh_bindings(false);
        assert_eq!(result.is_ok(), success, "{result:?}");
        let state = STATE.with(|slot| slot.take()).unwrap();
        assert_ne!(state.revision.blocked(), success);
        state
    };
    let mut external = Config::load(&path)?;
    std::fs::write(&path, b"{")?;
    state = reload(state, false);
    assert_eq!(state.cfg.pins, ["app:first"]);
    state.query = "search".into();
    state.pending_query = true;
    state.remember();
    assert_eq!(std::fs::read(&path)?, b"{");
    external
        .aliases
        .insert("app:first".into(), "outside".into());
    external.save(&path)?;
    assert!(!state.update(|c| c.pins.clear()));
    assert_eq!(state.cfg.pins, ["app:first"]);
    state = reload(state, true);
    assert_eq!(state.cfg.aliases, external.aliases);
    assert!(state.persist());

    external.pins.push("app:second".into());
    external.save(&path)?;
    let original = std::fs::read(&path)?;
    assert!(!state.install_bindings(Some(state.cfg.clone()), true));
    assert!(state.revision.blocked());
    assert_eq!(std::fs::read(&path)?, original);
    state = reload(state, true);
    assert_eq!(state.cfg.pins, external.pins);
    assert!(state.install_bindings(Some(state.cfg.clone()), true));

    external.pins.push("app:third".into());
    external.save(&path)?;
    state = reload(state, true);
    assert!(state.persist());
    assert_eq!(Config::load(&path)?.pins, external.pins);
    std::fs::remove_file(&path)?;
    state = reload(state, false);
    assert!(!state.persist());
    assert!(!path.exists());
    std::fs::remove_dir_all(root)
}
