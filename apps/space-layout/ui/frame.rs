//! Window boundary. Measure the current page before input, then publish
//! layout, native edit positions and a complete back buffer together.
use super::*;

impl App {
    unsafe fn viewport(&self) -> Option<(RECT, Viewport)> {
        let h = self.ui.h;
        if IsIconic(h) != 0 {
            return None;
        }
        let size = rect(h);
        if size.right <= 0 || size.bottom <= 0 {
            return None;
        }
        Some((
            size,
            Viewport::new(size.right, size.bottom, GetDpiForWindow(h) as i32),
        ))
    }

    pub(crate) unsafe fn geometry_changed(&self) -> bool {
        self.viewport()
            .is_some_and(|(_, v)| v != self.state.layout.viewport)
    }

    unsafe fn compose(
        &mut self,
        viewport: Viewport,
        dc: HDC,
        point: Option<POINT>,
        draw: bool,
    ) -> Layout {
        let view = layout::View {
            edit_focus: self
                .ui
                .next_focus
                .unwrap_or_else(|| GetDlgCtrlID(GetFocus()) as usize),
            point: point.map(|p| viewport.point(p.x, p.y)),
            state: &self.state,
            lib: &self.lib,
            report: &self.report,
            edit: self.edit.as_ref(),
            list: &self.list,
            picker: self.picker.as_ref(),
            problems: &self.problems,
        };
        if draw {
            paint::render(
                &view,
                viewport,
                dc,
                &mut self.ui.fonts,
                &self.ui.icons.ready,
                IsZoomed(self.ui.h) != 0,
            )
        } else {
            paint::measure(&view, viewport, dc, &mut self.ui.fonts)
        }
    }

    pub(crate) unsafe fn rebuild_hits(&mut self, point: Option<POINT>) {
        let Some((_, viewport)) = self.viewport() else {
            self.state.layout.hits.clear();
            self.state.layout.fields.clear();
            return;
        };
        // Reuse the compatible back buffer DC for metrics. A fallback is
        // only needed before the first successful frame allocation.
        let fallback;
        let dc = if let Some(layer) = &self.ui.layer {
            layer.raw()
        } else {
            fallback = WindowDc::get(self.ui.h);
            fallback.raw()
        };
        self.state.layout = self.compose(viewport, dc, point, false);
    }

    pub(crate) unsafe fn refresh_ui(&mut self) {
        let Some((size, viewport)) = self.viewport() else {
            return;
        };
        let h = self.ui.h;
        #[cfg(test)]
        {
            self.ui.frames += 1;
        }
        let d = viewport.dpi;
        if d != self.ui.edit_dpi {
            let f = font(Viewport::pixel(d, 15), false);
            for id in [INPUT, WIDTH, WIDTH + 1, WIDTH + 2, WIDTH + 3, ARGS] {
                SendDlgItemMessageW(h, id as i32, WM_SETFONT, f.raw() as usize, 1);
            }
            self.ui.edit_font = f;
            self.ui.edit_dpi = d;
        }
        let source = WindowDc::get(h);
        let Some(layer) = Layer::new(source.raw(), size.right, size.bottom) else {
            self.state.layout = self.compose(viewport, source.raw(), None, false);
            self.ui.show_inputs(&self.state.layout);
            return;
        };
        let motion = space_platform::gdi::motion::Frame::retained(
            h,
            layer.raw(),
            size,
            self.theme_source.motion(),
        );
        SetBkMode(layer.raw(), TRANSPARENT as i32);
        self.state.layout = self.compose(viewport, layer.raw(), None, true);
        drop(motion);
        self.state.reveal = false;
        let theme_key = wide("SpaceLayout.Theme");
        let theme_id = (self.state.theme + 1) as isize;
        let recolor = GetPropW(h, theme_key.as_ptr()) != theme_id;
        if recolor {
            SetPropW(h, theme_key.as_ptr(), theme_id);
        }
        SetWindowLongPtrW(h, GWLP_USERDATA, layer.raw());
        self.ui.layer = Some(layer);

        SetPropW(
            h,
            wide("SpaceLayout.Schemes").as_ptr(),
            (self.lib.items.len() + 1) as isize,
        );
        self.ui.show_inputs(&self.state.layout);
        self.schedule_icons();
        if recolor {
            // Native edits own their backgrounds. Refresh without recreating the draft.
            RedrawWindow(h, null(), 0, RDW_INVALIDATE | RDW_ALLCHILDREN);
        } else {
            InvalidateRect(h, null(), 0);
        }
    }
}

impl App {
    unsafe fn schedule_icons(&mut self) {
        // Only poll while a visible page is waiting. Background work never
        // touches a window and the UI never waits for a slow executable.
        if self.pending.is_none()
            && self.ui.visible()
            && self.ui.icons.schedule(&self.state.layout.icons)
        {
            self.ui.start_icon_timer();
        } else {
            self.ui.stop_icon_timer();
        }
    }

    pub(crate) unsafe fn collect_icons(&mut self) {
        if self.pending.is_some() || !self.ui.visible() || !self.ui.icon_timer {
            self.ui.stop_icon_timer();
            return;
        }
        if self.ui.icons.collect(&self.state.layout.icons) {
            self.refresh_ui();
        } else {
            self.schedule_icons();
        }
    }
}
impl Ui {
    pub(crate) unsafe fn visible(&self) -> bool {
        GetWindowLongW(self.h, GWL_STYLE) as u32 & WS_VISIBLE != 0 && IsIconic(self.h) == 0
    }

    pub(crate) unsafe fn start_icon_timer(&mut self) -> bool {
        if !self.icon_timer {
            self.icon_timer = SetTimer(self.h, ICON_READY, 60, None) != 0;
        }
        self.icon_timer
    }

    #[cfg(test)]
    pub(crate) fn font_work(&self) -> (usize, usize) {
        (self.fonts.allocations, self.fonts.measurements)
    }

    #[cfg(test)]
    pub(crate) fn icon_loaded(&self, path: &str) -> bool {
        matches!(self.icons.ready.get(path), Some(Some(_)))
    }

    pub(crate) unsafe fn stop_icon_timer(&mut self) {
        if std::mem::take(&mut self.icon_timer) {
            KillTimer(self.h, ICON_READY);
        }
    }
}
