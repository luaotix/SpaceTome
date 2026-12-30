//! Translate keyboard, pointer and capture messages into shared commands.
use super::ui::Menu as Tools;
use super::*;
use std::result::Result::Ok;
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use Act::*;

impl App {
    pub(super) unsafe fn matches_pin(&self, vk: u16) -> bool {
        let (mods, key) = self.ui.pin_chord;
        if key == 0 || key != vk as u32 {
            return false;
        }
        let held = |k: u16| u32::from(GetKeyState(k as i32) < 0);
        let current = held(VK_MENU)
            | held(VK_CONTROL) << 1
            | held(VK_SHIFT) << 2
            | (held(VK_LWIN) | held(VK_RWIN)) << 3;
        current == mods && !(mods & 2 != 0 && held(VK_RMENU) != 0)
    }
    pub(super) unsafe fn key(&mut self, msg: &MSG, composing: bool) -> io::Result<bool> {
        let key = msg.wParam as u16;
        if key == VK_PROCESSKEY || composing {
            return Ok(false);
        }
        if self.state.press.is_some() {
            self.cancel_pointer();
            if key == VK_ESCAPE {
                return Ok(true);
            }
        }
        let focus = GetFocus();
        let id = GetDlgCtrlID(focus) as usize;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        if key == VK_ESCAPE {
            self.act(Cancel, false)?;
            return Ok(true);
        }
        if key == VK_RETURN || key == VK_SPACE && focus == self.ui.h {
            let action = if self.state.naming().is_some() {
                Act::Ok
            } else if self.state.prompt().is_some() {
                self.state
                    .focus
                    .filter(|f| self.state.tab_order().contains(f))
                    .unwrap_or(Dismiss)
            } else if self.state.menu().is_some() {
                self.state.focus.unwrap_or(Cancel)
            } else if let Some(act) = self.state.focus {
                act
            } else {
                Act::Ok
            };
            if matches!(action, Menu(_)) {
                if let Some(trigger) = self.state.layout.bounds(action) {
                    self.state.point = trigger.center();
                }
            }
            let action = if let Row(j) = action { Edit(j) } else { action };
            self.act(action, false)?;
            return Ok(true);
        }
        if key == VK_TAB {
            self.rebuild_hits(None);
            let list = self.state.tab_order();
            if self.state.naming().is_some() && id != INPUT {
                self.state.focus = None;
                SetFocus(GetDlgItem(self.ui.h, INPUT as i32));
                return Ok(true);
            }
            if !list.is_empty() {
                if self.state.page == Page::Edit && matches!(self.state.overlay, Overlay::None) {
                    let fields: Vec<_> = self
                        .state
                        .layout
                        .fields
                        .iter()
                        .map(|(id, _)| *id)
                        .filter(|id| (WIDTH..=ARGS).contains(id))
                        .collect();
                    if !fields.is_empty()
                        && (self.state.focus.is_none()
                            || self.state.focus
                                == Some(if shift {
                                    list[0]
                                } else {
                                    *list.last().unwrap()
                                }))
                    {
                        let old = fields.iter().position(|k| *k == id);
                        let new = if shift {
                            old.unwrap_or(fields.len()).checked_sub(1)
                        } else {
                            Some(old.map_or(0, |x| x + 1))
                        };
                        if let Some(k) = new.and_then(|j| fields.get(j)) {
                            self.state.focus = None;
                            self.ui.focus_input(*k);
                            return Ok(true);
                        }
                    }
                }
                let n = list.len();
                let old = list.iter().position(|a| Some(*a) == self.state.focus);
                let j = if shift {
                    (old.unwrap_or(0) + n - 1) % n
                } else {
                    old.map_or(0, |k| (k + 1) % n)
                };
                SetFocus(self.ui.h);
                self.state.focus = Some(list[j]);
                if let Some(r) = self.state.layout.bounds(list[j]) {
                    self.state.point = r.center()
                }
            }
            return Ok(true);
        }
        if matches!(key, VK_UP | VK_DOWN) {
            let delta = if key == VK_UP { 1 } else { -1 };
            if (WIDTH..WIDTH + 4).contains(&id) {
                if let Ok(n) = title(focus).parse::<i32>() {
                    self.ui.value(
                        id,
                        &n.saturating_add(delta * if shift { 10 } else { 1 })
                            .to_string(),
                    );
                    SendMessageW(focus, EM_SETSEL, 0, -1);
                    self.update_fields()
                }
                return Ok(true);
            }
            if self.state.page == Page::Home
                && self.state.menu().is_none()
                && self.state.naming().is_none()
                && self.state.prompt().is_none()
                && !self.lib.items.is_empty()
            {
                let j = (self.state.index as i32 - delta).clamp(0, self.lib.items.len() as i32 - 1);
                self.act(Plan(j as usize), false)?;
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) unsafe fn cancel_pointer(&mut self) {
        self.state.press = None;
        self.state.hover = None;
        self.state.point = (-1, -1);
        self.ui.dismiss_hint();
        if GetCapture() == self.ui.h {
            ReleaseCapture();
        }
    }

    pub(super) unsafe fn pointer(&mut self, m: &MSG) -> io::Result<bool> {
        let h = self.ui.h;
        let mut pt = POINT {
            x: m.lParam as i16 as i32,
            y: (m.lParam >> 16) as i16 as i32,
        };
        if m.message == WM_MOUSEWHEEL {
            ScreenToClient(h, &mut pt);
        }
        // Resize notifications are posted. A click may reach us before REFLOW.
        if m.message != WM_MOUSEMOVE || self.geometry_changed() {
            self.rebuild_hits(Some(pt));
        }
        let (x, y) = self.state.layout.viewport.point(pt.x, pt.y);
        let a = self.state.layout.hit(x, y).unwrap_or(Blank);
        if m.message == WM_MOUSEMOVE {
            if self.state.hover != Some(a) {
                self.ui.dismiss_hint();
                if self.state.press.is_none() && self.hint_for(a).is_some() {
                    self.ui.hint.arm(h, HOVER_TIMER);
                }
            } else {
                self.ui.hint.moved(h, pt);
            }
        }
        let old = self.state.point;
        self.state.point = (x, y);
        let mut change = false;
        let menu_open = self.state.menu().is_some();
        let modal = self.state.prompt().is_some() || self.state.naming().is_some();
        if modal && a == Blank && matches!(m.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            return Ok(false);
        }
        for (index, s) in self.state.layout.scroll.iter_mut().enumerate() {
            if modal || menu_open != (index == 2) {
                continue;
            }
            if s.hover(x, y, m.message == WM_MOUSEWHEEL) {
                if m.message == WM_MOUSEWHEEL {
                    s.at = (s.at - (m.wParam >> 16) as i16 as i32 * 4 / 5).clamp(0, s.max)
                }
                s.show = true;
                change = true;
                SetTimer(h, IDLE, 1200, None);
            }
        }
        match m.message {
            WM_MOUSEWHEEL => return Ok(change),
            WM_MOUSEMOVE => {
                let target = self.state.press.map_or(a, Press::action);
                let cursor = match target {
                    Handle(0) => IDC_SIZEALL,
                    Handle(1 | 2) => IDC_SIZEWE,
                    Handle(_) => IDC_SIZENS,
                    Blank | Drag | Scroll(_) => IDC_ARROW,
                    _ => IDC_HAND,
                };
                SetCursor(LoadCursorW(0, cursor));
                if self.state.hover.is_none() {
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    });
                }
                match self.state.press {
                    Some(Press::Handle {
                        edge,
                        x: sx,
                        y: sy,
                        origin,
                    }) => {
                        self.preview_drag(edge, origin, x - sx, y - sy);
                    }
                    Some(Press::Scroll { index, grab }) => {
                        let s = &mut self.state.layout.scroll[index];
                        s.drag(y, grab);
                        change = true;
                    }
                    _ => {}
                }
                if self.state.hover != Some(a) || self.state.press.is_some() && old != (x, y) {
                    self.state.hover = Some(a);
                    change = true
                }
                return Ok(change);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if a == Drag {
                    return self
                        .act(
                            if m.message == WM_LBUTTONDBLCLK {
                                Maximize
                            } else {
                                a
                            },
                            false,
                        )
                        .map(|_| true);
                }
                if self.state.menu().is_some() && a == Blank {
                    self.act(Cancel, false)?;
                    return Ok(true);
                }
                if m.message == WM_LBUTTONDBLCLK && matches!(a, Plan(_) | Row(_)) {
                    self.act(a, true)?;
                    return Ok(true);
                }
                SetCapture(h);
                if GetCapture() != h {
                    self.cancel_pointer();
                    return Ok(true);
                }
                self.state.press = Some(match a {
                    Scroll(index) => {
                        let s = &mut self.state.layout.scroll[index];
                        let grab = s.grab(x, y);
                        s.drag(y, grab);
                        Press::Scroll { index, grab }
                    }
                    Handle(edge) => {
                        let Some(ed) = self.edit.as_ref() else {
                            self.cancel_pointer();
                            return Ok(true);
                        };
                        Press::Handle {
                            edge,
                            x,
                            y,
                            origin: ed.entry.bounds,
                        }
                    }
                    action => Press::Item { action, x, y },
                });
            }
            WM_LBUTTONUP => {
                let down = self.state.press.take();
                if GetCapture() != h || down.is_none() {
                    return Ok(false);
                }
                ReleaseCapture();
                if let Some(Press::Handle {
                    edge,
                    x: sx,
                    y: sy,
                    origin,
                }) = down
                {
                    self.preview_drag(edge, origin, x - sx, y - sy);
                    return Ok(true);
                }
                if let Some(Press::Item {
                    action: start,
                    x: sx,
                    y: sy,
                }) = down
                {
                    if let Plan(j) = start {
                        if (sx - x).abs() + (sy - y).abs() > 6 && self.state.can_reorder() {
                            match a {
                                Fold(g) => self.act(Move(j, Some(g)), false)?,
                                Plan(k) if k != j => {
                                    let below = self
                                        .state
                                        .layout
                                        .bounds(a)
                                        .is_some_and(|b| y > b.center().1);
                                    self.act(Reorder(j, k, below), false)?;
                                }
                                Blank if self.state.layout.scroll[0].rect.contains(x, y) => {
                                    self.act(Move(j, None), false)?
                                }
                                _ => {}
                            }
                            return Ok(true);
                        }
                    }
                    if start == a && !matches!(a, Scroll(_)) {
                        self.act(a, false)?
                    }
                }
            }
            WM_RBUTTONUP => {
                let menu = match a {
                    Plan(j) => Some(Tools::Plan(j)),
                    Fold(j) => Some(Tools::Group(j)),
                    Row(j) => Some(Tools::Entry(j)),
                    _ => None,
                };
                if let Some(k) = menu {
                    self.act(Menu(k), false)?
                }
            }
            _ => {}
        }
        Ok(true)
    }
}
