use super::menus::MenuItem;
use super::*;
use windows_sys::Win32::Globalization::{FindStringOrdinal, FIND_FROMSTART};
use windows_sys::Win32::UI::Controls::EM_SCROLL;
impl App {
    pub unsafe fn action(&mut self, a: Action) {
        if self.ime {
            return;
        }
        self.hide_tip();
        let file = self.current_file();
        match a {
            Action::New => self.new_file(OpenTarget::Tab),
            Action::Save => {
                self.process_write_replies(true);
                self.queue_save(&file, SaveBase::Loaded);
                self.remember();
            }
            Action::Tab(i) => {
                self.switch_tab(i);
            }
            Action::Next(direction) => {
                let count = self.session.tabs.len() as i32;
                self.switch_tab(
                    (self.session.active_tab as i32 + direction).rem_euclid(count) as usize,
                );
            }
            Action::Pin => {
                self.pinned = !self.pinned;
                SetWindowPos(
                    self.h,
                    if self.pinned {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                self.repaint();
            }
            Action::Help | Action::Back => {
                let before = self.location();
                self.helping = !self.helping;
                self.guide = Default::default();
                self.scroll = Default::default();
                self.set_hover(None);
                self.searching = false;
                self.track_view(before, !self.helping);
                self.layout();
                self.focus();
            }
            Action::Minimize => {
                self.hidden = false;
                self.remember();
                ShowWindow(self.h, SW_MINIMIZE);
            }
            Action::Close => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
            }
            Action::Clean => self.run_menu_item(MenuItem::Clean),
            Action::FocusFind => {
                SetFocus(self.find);
            }
            Action::Counter | Action::Meter | Action::Scroll(_) => {}
            Action::Numbers => {
                let p = &mut self.docs.get_mut(&file).unwrap().prefs;
                p.numbers = !p.numbers;
                self.layout();
            }
            Action::Swap => {
                let t = self.session.tab_mut();
                t.files.rotate_left(1);
                t.active_pane = (t.active_pane + t.files.len() - 1) % t.files.len();
                self.scroll.visible[..t.files.len()].rotate_left(1);
                self.hits.strip.reveal = true;
                self.layout();
                self.search(false);
            }
            Action::Gutter(i, n) => {
                if let Some(name) = self.session.tab().files.get(i) {
                    let doc = self.docs.get_mut(name).unwrap();
                    doc.sync();
                    let v = &mut doc.prefs.marks;
                    if let Some(j) = v.iter().position(|&k| k == n) {
                        v.remove(j);
                    } else {
                        v.push(n)
                    }
                    doc.format_lines(n, n);
                    self.repaint();
                }
            }
            Action::Divider(i) => {
                if self.has_divider(i) {
                    SetCapture(self.h);
                    self.moving = (GetCapture() == self.h).then_some(i);
                }
            }
            Action::EndFind => self.find_bar(false),
            Action::Find(step) => {
                self.seek(step);
                SetFocus(self.find);
            }
            Action::Menu(kind) => self.show_menu(kind),
        }
        self.later(TIMER_SESSION, 600);
    }
    pub(super) unsafe fn find_bar(&mut self, show: bool) {
        let before = self.location();
        self.searching = show;
        self.track_view(before, !show);
        if !show {
            self.matches.clear();
            self.hit = None;
        }
        self.layout();
        self.focus();
        if show {
            SendMessageW(self.find, EM_SETSEL, 0, -1);
            self.search(true)
        }
    }
    pub unsafe fn search(&mut self, select: bool) {
        if !self.searching {
            return;
        }
        let previous = self.hit.and_then(|i| self.matches.get(i).copied());
        self.matches.clear();
        self.hit = None;
        let query: Vec<_> = caption(self.find).encode_utf16().collect();
        self.query_empty = query.is_empty();
        if !query.is_empty() {
            for (index, file) in self.session.tab().files.iter().enumerate() {
                // Match Windows ordinal case folding directly in RichEdit's UTF-16 coordinates.
                let source: Vec<_> = edit::raw(self.docs[file].h).encode_utf16().collect();
                let mut start = 0;
                while source.len() - start >= query.len() {
                    let offset = FindStringOrdinal(
                        FIND_FROMSTART,
                        source[start..].as_ptr(),
                        (source.len() - start) as i32,
                        query.as_ptr(),
                        query.len() as i32,
                        1,
                    );
                    if offset < 0 {
                        break;
                    }
                    let a = start + offset as usize;
                    start = a + query.len();
                    self.matches.push((index, a as i32, start as i32));
                }
            }
        }
        if select {
            if let Some((pane, a, b)) = previous {
                if let Some(name) = self.session.tab().files.get(pane) {
                    let last = self.docs[name].h;
                    if edit::range(last) == (a, b) {
                        edit::select(last, a, a);
                    }
                }
            }
            self.seek(1);
        } else if let Some(old) = previous {
            self.hit = self.matches.iter().position(|&item| item == old);
        }
        // Both parts of the counter affect the width (for example 10/10 to 1/10).
        self.layout_find(client(self.h));
        self.repaint();
    }
    unsafe fn seek(&mut self, step: i32) {
        let len = self.matches.len() as i32;
        if len == 0 {
            return;
        }
        let index = self.hit.map_or(if step < 0 { len - 1 } else { 0 }, |n| {
            (n as i32 + step).rem_euclid(len)
        }) as usize;
        let (pane, a, b) = self.matches[index];
        if let Some(&(previous, start, end)) = self.hit.and_then(|i| self.matches.get(i)) {
            if previous != pane {
                if let Some(name) = self.session.tab().files.get(previous) {
                    let last = self.docs[name].h;
                    if edit::range(last) == (start, end) {
                        edit::select(last, start, start);
                    }
                }
            }
        }
        let old_digits = self.hit.map_or(0, |i| i + 1).to_string().len();
        self.hit = Some(index);
        if old_digits != (index + 1).to_string().len() {
            self.layout_find(client(self.h));
        }
        self.session.tab_mut().active_pane = pane;
        let file = self.current_file();
        self.docs.get_mut(&file).unwrap().reveal(a, b);
        self.later(TIMER_STYLE, 80);
        self.repaint();
    }
    // An unmodified Page key moves the focused caret natively. Only scroll the
    // other panes, keeping their independent selections and viewport heights.
    pub(super) unsafe fn follow_page(&mut self, source: HWND, down: bool) {
        if self.helping
            || self.ime
            || !self
                .session
                .tab()
                .files
                .iter()
                .any(|f| self.docs[f].h == source)
        {
            return;
        }
        for i in 0..self.session.tab().files.len() {
            let target = self.docs[&self.session.tab().files[i]].h;
            if target != source {
                SendMessageW(
                    target,
                    EM_SCROLL,
                    if down { SB_PAGEDOWN } else { SB_PAGEUP } as usize,
                    0,
                );
            }
            self.pulse(i);
        }
        self.repaint();
        self.later(TIMER_SESSION, 900);
    }
    pub unsafe fn page(&mut self, direction: i32) {
        if self.ime || IsIconic(self.h) != 0 || !shown(self.h) || IsWindowEnabled(self.h) == 0 {
            return;
        }
        if self.helping {
            let step = (client(self.h).bottom - self.toolbar - self.s(48)).max(48);
            self.guide.by(step * direction);
        } else {
            for i in 0..self.session.tab().files.len() {
                let d = &self.docs[&self.session.tab().files[i]];
                edit::page(d, direction, self.dpi);
                self.pulse(i);
            }
        }
        self.repaint();
        self.later(TIMER_SESSION, 900);
    }
    pub unsafe fn wheel(&mut self, w: usize, child: HWND) {
        let delta = (w >> 16) as i16 as i32;
        if self.ime || delta == 0 {
            return;
        }
        let n = self.session.tab().files.len();
        let target = if self.helping {
            Some(4)
        } else if w & 8 != 0 {
            Some(3)
        } else if w & 4 != 0 {
            self.session
                .tab()
                .files
                .iter()
                .position(|f| self.docs[f].h == child)
        } else {
            None
        };
        if self.scroll.wheel_target != target {
            self.scroll.wheel_remainder = 0;
            self.scroll.wheel_target = target;
        }
        self.scroll.wheel_remainder += delta;
        let steps = self.scroll.wheel_remainder / 120;
        self.scroll.wheel_remainder %= 120;
        if steps == 0 {
            return;
        }
        if self.helping {
            self.guide.by(-self.s(72) * steps);
            self.repaint();
            return;
        }
        if w & 8 != 0 {
            let name = self.current_file();
            self.adjust_font(&name, steps);
            return;
        }
        let lines = if n > 1 { 1 } else { 3 };
        for i in 0..n {
            if target.is_none() || target == Some(i) {
                let h = self.docs[&self.session.tab().files[i]].h;
                SendMessageW(h, EM_LINESCROLL, 0, (-lines * steps) as isize);
                self.pulse(i);
            }
        }
        self.repaint();
        self.later(TIMER_SESSION, 900);
    }
    pub unsafe fn key(&mut self, key: u16, ctrl: bool, shift: bool) -> bool {
        if self.ime || GetKeyState(VK_MENU as i32) < 0 {
            return false;
        }
        self.hide_tip();
        match key {
            VK_ESCAPE => {
                if self.searching {
                    self.find_bar(false)
                } else if self.helping {
                    self.action(Action::Help)
                } else {
                    self.action(Action::Close)
                }
            }
            VK_F1 => self.action(Action::Help),
            VK_F11 => {
                self.hidden = !self.hidden;
                self.layout();
            }
            VK_TAB if ctrl => self.action(Action::Next(if shift { -1 } else { 1 })),
            VK_T if ctrl => self.action(Action::Pin),
            VK_N if ctrl => self.action(Action::New),
            VK_W if ctrl => {
                if self.helping {
                    self.action(Action::Help)
                } else {
                    self.close_tab(self.session.active_tab)
                }
            }
            VK_PRIOR | VK_NEXT if self.helping => self.page(if key == VK_PRIOR { -1 } else { 1 }),
            VK_UP | VK_DOWN | VK_HOME | VK_END if self.helping => {
                let step = self.s(72);
                self.guide.by(match key {
                    VK_UP => -step,
                    VK_DOWN => step,
                    VK_HOME => i32::MIN,
                    _ => i32::MAX,
                });
                self.repaint();
            }
            _ if self.helping => return false,
            VK_F if ctrl => self.find_bar(!self.searching),
            VK_F2 => self.move_current_file(FileOperation::Rename),
            VK_S if ctrl => self.action(Action::Save),
            VK_RETURN if self.searching && GetFocus() == self.find => {
                self.seek(if shift { -1 } else { 1 })
            }
            _ if GetFocus() == self.find => return false,
            VK_RETURN if shift && !ctrl => {
                let editor = self.docs[&self.current_file()].h;
                let (a, b) = edit::range(editor);
                edit::replace(editor, a, b, "\n");
                self.changed(editor);
            }
            VK_L if ctrl && shift => self.action(Action::Numbers),
            VK_E if ctrl => self.run_menu_item(MenuItem::Clean),
            VK_B if ctrl => self.run_menu_item(MenuItem::Bold),
            VK_V if ctrl => self.run_menu_item(MenuItem::Paste),
            VK_Z if ctrl && shift => self.run_menu_item(MenuItem::Redo),
            VK_L | VK_R | VK_J | VK_I | VK_U | VK_1 | VK_2 | VK_5 | VK_OEM_PLUS | VK_OEM_MINUS
            | VK_SPACE
                if ctrl => {}
            _ => return false,
        }
        true
    }
}
