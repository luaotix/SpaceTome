//! Own the message loop. No live App borrow is held by the window procedure.
use super::*;

impl App {
    fn protects_work(&self) -> bool {
        self.restore.is_some()
            || self.state.naming().is_some()
            || self.state.prompt().is_some()
            || self.state.menu().is_some()
            || self.state.press.is_some()
            || self.edit.is_some()
            || self.picker.is_some()
            || matches!(self.state.page, Page::Edit | Page::Add | Page::Pick)
    }
    unsafe fn activated(&mut self) {
        use space_protocol::window::{DEFAULT_PIN, PIN_CHORD};
        self.ui.pin_chord = self
            .state
            .desktop
            .then(host_window)
            .flatten()
            .map(|h| GetPropW(h, wide(PIN_CHORD).as_ptr()) as u32)
            .and_then(|raw| raw.checked_sub(1))
            .map(|v| (v >> 16, v & 0xffff))
            .unwrap_or(DEFAULT_PIN);
    }

    pub(super) unsafe fn event(&mut self, m: &MSG) -> io::Result<()> {
        let h = self.ui.h;
        // Sent cancellation and queued input can arrive in either order.
        // Never commit a press after another control has taken the mouse.
        let lost = self.state.press.is_some() && GetCapture() != h;
        if m.hwnd == h && m.message == DISMISS_HINT {
            self.ui.dismiss_hint();
            let visible = self.ui.visible();
            if !visible {
                KillTimer(h, IDLE);
                self.ui.stop_icon_timer();
                for scroll in &mut self.state.layout.scroll {
                    scroll.show = false;
                }
            }
            // A later press may already have reacquired capture by the
            // time this queued cancellation reaches the owner.
            let cancel = m.wParam != 0 && (GetCapture() != h || !visible);
            let close = cancel && self.state.menu().is_some();
            let repaint = lost || close || (cancel && self.state.hover.is_some());
            // Defer deactivation until the owner can check the current page.
            // Never discard a gesture, an unfinished edit or a layout transaction.
            if m.lParam != 0
                && visible
                && !self.state.pin
                && self.pending.is_none()
                && !self.protects_work()
                && IsWindowEnabled(h) != 0
                && GetActiveWindow() != h
                && !navigation::composing(h)
            {
                self.quitting = true;
                return Ok(());
            }
            if lost || cancel {
                self.cancel_pointer();
            }
            if close {
                self.state.close_overlay();
            }
            if repaint && visible {
                self.refresh_ui();
            }
            return Ok(());
        }
        if lost {
            self.cancel_pointer();
            if self.ui.visible() {
                self.refresh_ui();
            }
        }
        if m.hwnd == h && m.message == CAPTURE_ENDED {
            return Ok(());
        }
        if m.hwnd == h && m.message == space_storage::theme::CHANGED {
            self.refresh_theme();
            return Ok(());
        }
        let mut handled = true;
        if m.hwnd == h && m.message == WM_TIMER && m.wParam == space_platform::gdi::motion::TIMER {
            DispatchMessageW(m);
            return Ok(());
        }
        if m.hwnd == h && m.message == WM_TIMER && m.wParam == HOVER_TIMER {
            if self.ui.visible() && self.ui.hint.ready(h, HOVER_TIMER) && self.pending.is_none() {
                if let Some(pt) = space_platform::hint::Popup::pointer(h) {
                    self.show_hint(pt);
                }
            }
            return Ok(());
        }
        if (m.hwnd == h || IsChild(h, m.hwnd) != 0)
            && matches!(
                m.message,
                REFLOW
                    | ACTION
                    | WM_KEYDOWN
                    | WM_SYSKEYDOWN
                    | WM_MOUSEWHEEL
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONDBLCLK
                    | WM_RBUTTONDOWN
                    | WM_RBUTTONUP
                    | 0x02A3
            )
        {
            self.ui.dismiss_hint();
        }
        if m.hwnd == h && m.message == space_protocol::window::LAYOUT_PROGRESS && self.state.desktop
        {
            self.read_report();
            if self.state.message.starts_with("正在启动布局") {
                self.state.message.clear();
            }
        } else if m.hwnd == h
            && matches!(m.message, TOGGLE | REVEAL_ONLY | SENT_TOGGLE | SENT_REVEAL)
        {
            use activation::{Intent, Transition};
            let result = if !activation::current_toggle(m.lParam) {
                Outcome::Superseded
            } else if self.quitting || self.pending.is_some() {
                // Applying a layout intentionally hides its controller until
                // completion. A shortcut cannot reopen it mid-transaction.
                Outcome::Busy
            } else {
                let intent = if matches!(m.message, TOGGLE | SENT_TOGGLE) {
                    Intent::Toggle
                } else {
                    Intent::Open
                };
                let protected =
                    self.protects_work() || GetCapture() != 0 || navigation::composing(h);
                match intent.resolve(
                    h,
                    true,
                    protected,
                    cfg!(test) || space_storage::isolated_station(),
                ) {
                    Transition::Busy => Outcome::Busy,
                    Transition::Dismiss => {
                        self.quitting = true;
                        Outcome::Closing
                    }
                    Transition::Open | Transition::Recall => self.show_panel(),
                }
            };
            self.report(m.wParam, result);
            if result == Outcome::Closing {
                self.return_to.dismiss(h);
            }
        } else if m.hwnd == h && m.message == ACTION {
            match m.wParam {
                QUIT => self.quitting = true,
                ACTIVATED => {
                    self.activated();
                    return Ok(());
                }
                VISIT_PREVIOUS => self.travel(space_platform::navigation::Direction::Back),
                VISIT_NEXT => self.travel(space_platform::navigation::Direction::Forward),
                WIDTH..=223 if self.state.page == Page::Edit => self.update_fields(),
                _ => return Ok(()),
            }
        } else if m.hwnd == h && m.message == WM_TIMER {
            match m.wParam {
                TIMER => {
                    self.poll();
                    if self.pending.is_some() {
                        return Ok(());
                    }
                }
                ICON_READY => {
                    self.collect_icons();
                    return Ok(());
                }
                VERIFY => self.verify_trial(),
                IDLE => {
                    KillTimer(h, IDLE);
                    for s in &mut self.state.layout.scroll {
                        s.show = false
                    }
                }
                _ => return Ok(()),
            }
        } else if m.hwnd == h && m.message == REFLOW {
        } else if self.pending.is_none() && (m.hwnd == h || IsChild(h, m.hwnd) != 0) {
            match m.message {
                _ if space_platform::navigation::handle(m.message, m.wParam, m.lParam, |d| {
                    self.travel(d)
                }) => {}
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let composing = navigation::composing(h);
                    if !composing && self.matches_pin(m.wParam as u16) {
                        if m.lParam & (1 << 30) == 0
                            && self.state.press.is_none()
                            && self.state.menu().is_none()
                        {
                            self.act(Act::Pin, false)?;
                        }
                    } else {
                        handled = m.message == WM_KEYDOWN && self.key(m, composing)?;
                    }
                }
                0x02A3 if m.hwnd == h => {
                    // WM_MOUSELEAVE
                    self.state.hover = None;
                    self.state.point = (-1, -1);
                }
                WM_MOUSEWHEEL | WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK
                | WM_RBUTTONUP
                    if m.hwnd == h =>
                {
                    if !self.ui.visible() || !self.pointer(m)? {
                        return Ok(());
                    }
                }
                _ => handled = false,
            }
        } else {
            handled = false
        }
        if handled {
            if !self.quitting {
                self.refresh_ui()
            }
        } else {
            TranslateMessage(m);
            DispatchMessageW(m);
        }
        Ok(())
    }
    pub(super) unsafe fn pump(&mut self) {
        let mut m: MSG = zeroed();
        while !self.quitting && GetMessageW(&mut m, 0, 0, 0) > 0 {
            if let Err(e) = self.event(&m) {
                self.state.status(&e.to_string());
                self.refresh_ui()
            }
        }
    }
}
