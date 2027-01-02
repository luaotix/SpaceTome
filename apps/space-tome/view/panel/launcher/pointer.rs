//! Hit testing, drag feedback and painting for the launcher window.
use super::*;

pub(super) fn point(lp: LPARAM) -> POINT {
    POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    }
}
impl State {
    pub(in super::super) fn at(&self, x: i32, y: i32) -> Option<&Hit> {
        self.hits.iter().rev().find(|hit| {
            if let Op::Desk(desk::Action::Pick(id)) = hit.op {
                if let Some(n) = id.decoration() {
                    let Box2(l, t, w, h) = hit.area;
                    if !Box2(l - 20, t - 20, w + 40, h + 40).hit(x, y) {
                        return false;
                    }
                    return self.board().0.get(&id).is_some_and(|p| {
                        desk::art::Art::collection(n).contains(hit.area, p.turn, x, y)
                    });
                }
            }
            hit.area.hit(x, y)
        })
    }
    // Interactions repaint their previous and new target. Hovering a row
    // never hides the keyboard selection. Chart cursors update the values.
    pub(in super::super) fn damage(&self, op: Option<Op>) {
        let Some(op) = op else { return };
        if self.on_desk() && self.desk_group().is_some() {
            // A case spans both rows and the shade underneath. Clipping the
            // middle of a neighbouring application glyph changes its edge
            // coverage at fractional DPI. Repaint the complete open layer.
            self.invalidate();
            return;
        }
        let pad = if self.on_desk() { 32 } else { 3 };
        let dirty = |b: Box2| self.damage_area(b, pad);
        match op {
            Op::ResetFunction(_) => {
                dirty(Box2(240, 218, 625, 40));
                dirty(Box2(818, 196, 46, 472));
            }
            Op::Plot | Op::Figure(0 | 1) if self.display() == Some(Tab::Today) => {
                dirty(Box2(0, 135, 828, 333))
            }
            Op::Plot => dirty(Box2(0, 304, 828, 210)),
            // The delete button also changes its containing stripe. Other
            // rows keep their keyboard outline independently of hover.
            Op::DeleteHistory(i) => {
                for hit in &self.hits {
                    if hit.op == Op::Row(i) || hit.op == op {
                        dirty(hit.area);
                    }
                }
            }
            _ => {
                for hit in self.hits.iter().filter(|h| h.op == op) {
                    dirty(hit.area);
                }
            }
        }
    }
    pub(in super::super) fn damage_area(&self, b: Box2, pad: i32) {
        if self.h != 0 {
            let r = Box2(b.0 - pad, b.1 - pad, b.2 + 2 * pad, b.3 + 2 * pad).rect(self.scale);
            unsafe {
                InvalidateRect(self.h, &r, 0);
            }
        }
    }
    pub(in super::super) fn cancel_press(&mut self) {
        let moving = self.desk.dragging.take().is_some();
        if !moving && self.down.is_none() && !self.drag {
            return;
        }
        self.down = None;
        self.drag = false;
        self.drop_at = None;
        unsafe {
            if self.h != 0 && GetCapture() == self.h {
                ReleaseCapture();
            }
        }
        if moving && self.decorating() {
            self.desk_rehit();
        } else {
            self.invalidate();
        }
    }
    pub(in super::super) fn pointer(&mut self, msg: u32, lp: LPARAM) {
        let pt = point(lp);
        let x = (f64::from(pt.x) / self.scale).floor() as i32;
        let y = (f64::from(pt.y) / self.scale).floor() as i32;
        let hit = self.at(x, y).cloned();
        let op = hit.as_ref().map(|a| a.op);
        match msg {
            WM_LBUTTONDOWN => {
                self.dismiss_tip();
                if self.on_desk()
                    && matches!(op, Some(Op::Row(_) | Op::Desk(desk::Action::Interior)))
                {
                    // A mouse press takes over a momentary number preview.
                    // Keep the row under the pointer until button-up.
                    self.desk.opened = self.desk_group();
                    self.align_desk_selection();
                }
                self.layer(None);
                if hit.as_ref().is_some_and(|h| h.icon) {
                    self.damage(self.hover);
                    self.hover = op;
                    self.damage(op);
                }
                self.down = op.map(|op| (op, x, y));
                if self.down.is_some() {
                    unsafe {
                        SetCapture(self.h);
                    }
                }
            }
            WM_MOUSEMOVE => {
                if op == self.hover {
                    self.feedback.tip.moved(self.h, pt);
                }
                if let Some((Op::Desk(desk::Action::Pick(id)), dx, dy)) = self.down {
                    if self.drag || (x - dx).abs() + (y - dy).abs() >= 6 {
                        self.drag = true;
                        self.desk_drag(id, (x - dx, y - dy));
                        unsafe {
                            SetCursor(LoadCursorW(0, IDC_SIZEALL));
                        }
                        return;
                    }
                }
                if let Some((Op::Slot(group, _), dx, dy)) = self.down {
                    if self.drag || (x - dx).abs() + (y - dy).abs() >= 6 {
                        self.drag = true;
                        let dest = op.and_then(|op| match op {
                            Op::Slot(other, j) if group == other => Some((j, false)),
                            _ => None,
                        });
                        if self.drop_at != dest {
                            self.drop_at = dest;
                            self.invalidate()
                        }
                        unsafe {
                            SetCursor(LoadCursorW(
                                0,
                                if dest.is_some() { IDC_SIZEALL } else { IDC_NO },
                            ));
                        }
                        return;
                    }
                }
                if let Some((Op::Row(i), dx, dy)) = self.down {
                    if self.can_drag(i) && (self.drag || (x - dx).abs() + (y - dy).abs() >= 6) {
                        self.drag = true;
                        let drop = hit.as_ref().and_then(|a| match a.op {
                            Op::Row(j) if self.can_drag(j) => Some((
                                j,
                                if self.home() {
                                    x >= a.area.0 + a.area.2 / 2
                                } else {
                                    y >= a.area.1 + a.area.3 / 2
                                },
                            )),
                            _ => None,
                        });
                        if drop != self.drop_at {
                            self.drop_at = drop;
                            self.invalidate();
                        }
                        unsafe {
                            SetCursor(LoadCursorW(
                                0,
                                if drop.is_some() { IDC_SIZEALL } else { IDC_NO },
                            ));
                        }
                        return;
                    }
                }
                let hour = if self.display() == Some(Tab::Today) && op == Some(Op::Plot) {
                    print::hour_at(x as f64, y as f64)
                } else {
                    hit.as_ref()
                        .filter(|h| h.op == Op::Plot)
                        .map(|h| (((x - h.area.0) * 24 / h.area.2.max(1)).clamp(0, 23)) as usize)
                };
                let keyboard = self.dashboard_key.take();
                if keyboard.is_some() || op != self.hover || hour != self.hour {
                    self.damage(keyboard);
                    self.damage(self.hover);
                    self.damage(op);
                    self.hover = op;
                    self.arm_tip();
                    self.hour = hour;
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.h,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        TrackMouseEvent(&mut t);
                    }
                }
                if op.is_some() {
                    unsafe {
                        SetCursor(LoadCursorW(
                            0,
                            if hour.is_some() { IDC_CROSS } else { IDC_HAND },
                        ));
                    }
                }
            }
            WM_LBUTTONUP => {
                let down = self.down.take();
                if let Some((op, _, _)) = down {
                    if self.hits.iter().any(|h| h.icon && h.op == op) {
                        self.damage(Some(op));
                    }
                }
                let drag = mem::take(&mut self.drag);
                let dest = self.drop_at.take();
                if down.is_some() {
                    unsafe {
                        ReleaseCapture();
                    }
                }
                if let Some((a, _, _)) = down {
                    if drag {
                        if matches!(a, Op::Desk(desk::Action::Pick(_))) {
                            self.desk_drop();
                        }
                        if let (Op::Slot(group, from), Some((to, _))) = (a, dest) {
                            self.move_slot(group, from, to);
                        }
                        if let (Op::Row(i), Some((j, after))) = (a, dest) {
                            self.reorder(i, j, after);
                        }
                        self.invalidate();
                    } else if op == Some(a) {
                        self.perform(a);
                    }
                }
            }
            WM_RBUTTONUP => {
                self.dismiss_tip();
                if let Some(a) = op {
                    self.context(a);
                }
            }
            _ => {}
        }
    }
    pub(super) unsafe fn paint(&mut self, external: HDC) {
        let mut buffer = mem::take(&mut self.buffer);
        let style = self
            .appearance
            .settings()
            .resolve(space_theme::Module::Host);
        let motion = if self.composing
            || self.search()
            || self.finding()
            || self.options.editor != Editor::None
        {
            space_theme::Motion::Off
        } else if self.quick() {
            style.panorama()
        } else {
            style.rim()
        };
        buffer.draw(self.h, external, self.scale, motion.level(), |c| {
            self.hits = self.render(c.dc)
        });
        self.buffer = buffer;
        if external == 0 {
            return;
        }
        for edit in self.edits.into_iter().chain([settings_hwnd()]) {
            if !shown(edit) {
                continue;
            }
            let mut p = POINT { x: 0, y: 0 };
            MapWindowPoints(edit, self.h, &mut p, 1);
            let saved = SaveDC(external);
            SetViewportOrgEx(external, p.x, p.y, std::ptr::null_mut());
            let mut rect: RECT = zeroed();
            GetClientRect(edit, &mut rect);
            IntersectClipRect(external, 0, 0, rect.right, rect.bottom);
            SendMessageW(edit, WM_PRINTCLIENT, external as usize, PRF_CLIENT as isize);
            RestoreDC(external, saved);
        }
    }
    // The system will not share a drawing DC between detached processes.
    // Expose only synthetic counters in the guarded, noninteractive fixture.
    pub(super) unsafe fn fixture_status(&self) {
        if !space_storage::isolated_station() {
            return;
        }
        // Publish generation last and retire it after hiding. The isolated
        // station can then wait for a completed open or close, even without paint.
        if !self.visible {
            RemovePropW(self.h, wide("SpaceTome.Fixture.Generation").as_ptr());
            return;
        }
        let today = TOTALS.with(|t| t.borrow().as_ref().and_then(|d| d.today_keys));
        let browser = &self.recovery;
        let selection = if let recovery::View::Ready(s) = &browser.view {
            Some(s)
        } else {
            None
        };
        for (key, value) in [
            ("BudgetDraft", u64::from(self.options.budget.is_some())),
            (
                "DataSettings",
                u64::from(
                    self.page == Page::Settings
                        && self.options.section == Section::Data
                        && self.options.editor == Editor::None,
                ),
            ),
            (
                "RecoveryScope",
                recovery::SCOPES
                    .iter()
                    .position(|x| Some(x.0) == self.options.recovery)
                    .map_or(0, |i| i as u64 + 1),
            ),
            (
                "RecoveryPhase",
                match &browser.view {
                    recovery::View::Closed => 0,
                    recovery::View::Loading => 1,
                    recovery::View::Ready(_) if browser.review.is_some() => 3,
                    recovery::View::Ready(_) => 2,
                    recovery::View::Applying(_) => 4,
                    recovery::View::Finished(r) if r.result.is_ok() => 5,
                    recovery::View::Failed { .. } | recovery::View::Finished(_) => 6,
                },
            ),
            (
                "RecoveryCursor",
                selection.map_or(0, |s| {
                    if s.matches.is_empty() {
                        0
                    } else {
                        s.cursor as u64 + 1
                    }
                }),
            ),
            (
                "RecoveryItems",
                selection.map_or(0, |s| s.matches.len() as u64),
            ),
            (
                "RecoverySelected",
                selection.map_or(0, |s| s.checked.len() as u64),
            ),
            (
                "RecoveryVersion",
                selection.map_or(0, |s| {
                    if s.page.versions.is_empty() {
                        0
                    } else {
                        s.page.active as u64 + 1
                    }
                }),
            ),
            (
                "RecoveryVersions",
                selection.map_or(0, |s| s.page.versions.len() as u64),
            ),
            (
                "RecoveryValid",
                u64::from(selection.is_some_and(|s| s.page.preview.is_ok())),
            ),
            ("Theme", space_theme::index(&self.theme) as u64 + 1),
            (
                "Appearance",
                if self.page == Page::Settings
                    && self.options.section == Section::Appearance
                    && !self.finding()
                {
                    match self.options.appearance {
                        AppearancePage::Overview => 1,
                        AppearancePage::Typography => 2,
                        AppearancePage::Choose(space_theme::Module::Host) => 3,
                        AppearancePage::Choose(_) => 4,
                    }
                } else {
                    0
                },
            ),
            (
                "ThemeResults",
                if self.gallery().is_some() {
                    self.options.themes().count() as u64 + 1
                } else {
                    0
                },
            ),
            ("Keys", today.unwrap_or_default()),
            (
                "Clicks",
                TOTALS
                    .with(|t| t.borrow().as_ref().and_then(|d| d.clicks[0]))
                    .unwrap_or_default(),
            ),
            (
                "Writing",
                TOTALS
                    .with(|t| t.borrow().as_ref().and_then(|d| d.writing[0]))
                    .unwrap_or_default(),
            ),
            ("Monitor", u64::from(self.stats.monitor.is_some())),
            ("Live", u64::from(self.stats.live.is_some())),
            (
                "View",
                match self.display() {
                    Some(Tab::Today) => 2,
                    Some(Tab::Monitor) => 3,
                    Some(Tab::Tools) => 4,
                    None if self.home() => 1,
                    None => 0,
                },
            ),
            ("Selected", self.results.selected as u64 + 1),
            ("LogicalWidth", self.dimensions.0 as u64),
            ("Numbers", self.feedback.active.map_or(0, |g| g as u64 + 1)),
            ("FileMode", u64::from(self.file_mode)),
            (
                "QuickItems",
                if self.quick() { self.count() as u64 } else { 0 },
            ),
            // Publish only once the actual duration buttons are actionable.
            // A zero timeout is valid, so reserve zero for "not ready".
            (
                "ResumeSeconds",
                if !self.modal && self.hits.iter().any(|h| matches!(h.op, Op::ResumeFor(_))) {
                    u64::from(self.cfg.resume_seconds) + 1
                } else {
                    0
                },
            ),
            (
                "KeyboardLayout",
                if !self.modal && self.hits.iter().any(|h| h.op == Op::Keyboard) {
                    1 + u64::from(
                        self.hits
                            .iter()
                            .any(|h| h.op == Op::Command(crate::commands::THIRD)),
                    )
                } else {
                    0
                },
            ),
            ("KeyOffset", self.options.key_offset as u64),
            ("Start", self.results.start as u64 + 1),
            ("Cumulative", u64::from(self.cumulative)),
            (
                "Dashboard",
                u64::from(
                    self.page == Page::Settings
                        && self.options.section == Section::Dashboard
                        && self.options.editor == Editor::None,
                ),
            ),
            (
                "Readout",
                self.readout.hidden.map_or(0, |hide| 1 + u64::from(hide)),
            ),
            (
                "ReadoutStatus",
                u64::from(self.readout.description() == "等待读数刷新"),
            ),
            ("Zoom", self.typography().percent() as u64),
            ("Matches", self.results.total as u64),
            ("Focus", u64::from(GetFocus() == self.edits[0])),
            ("Generation", self.generation as u64),
        ] {
            SetPropW(
                self.h,
                wide(&format!("SpaceTome.Fixture.{key}")).as_ptr(),
                value as _,
            );
        }
    }
}
