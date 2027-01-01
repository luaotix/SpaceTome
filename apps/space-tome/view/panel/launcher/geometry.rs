//! Panel bounds, monitor scaling and placement of the native edit controls.
use super::window::{shown, COLORS, HINTS};
use super::*;

impl State {
    pub(super) fn dimensions(&self) -> (i32, i32) {
        let n = self.count() as i32;
        let leading = preferences::leading();
        let footer = if self.results.total > self.limit() {
            42
        } else {
            0
        };
        let height = if self.home() {
            match self.expanded {
                None if self.on_desk() => desk::HEIGHT,
                None => self.layout().height,
                Some(_) => 640,
            }
        } else {
            match self.page {
                Page::Settings => 724,
                Page::History => 138 + n.max(1) * leading.history(),
                Page::Main if self.scope == Scope::Google => 88,
                Page::Main if self.picker.is_some() => 178 + 40 * n + footer,
                Page::Main if self.file_mode => 175 + n.max(1) * leading.result(true) + footer,
                Page::Main => 96 + n.max(1) * leading.result(false) + footer,
                _ => 139 + n.max(1) * leading.result(false) + footer,
            }
        };
        (
            if self.page == Page::Settings {
                896
            } else if self.expanded.is_some() {
                828
            } else if self.is_desk() {
                desk::width(self.layout())
            } else {
                self.layout().width
            },
            height + if self.issue().is_empty() { 0 } else { 42 },
        )
    }
    pub(super) fn arrange(&mut self, opening: bool) {
        self.position_panel(opening, true);
    }
    fn position_panel(&mut self, opening: bool, refresh_data: bool) {
        if !self.visible {
            return;
        }
        if !self.on_desk() {
            self.put_desk_away();
        }
        self.dismiss_tip();
        unsafe {
            let (w, h) = self.dimensions();
            let mut old: RECT = zeroed();
            GetWindowRect(self.h, &mut old);
            let saved = self.cfg.panel_x.zip(self.cfg.panel_y);
            let mut m = if opening {
                saved.map_or(0, |(x, y)| {
                    MonitorFromPoint(
                        POINT {
                            x: x.saturating_add(24),
                            y: y.saturating_add(24),
                        },
                        MONITOR_DEFAULTTONULL,
                    )
                })
            } else {
                MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST)
            };
            let restored = opening && m != 0;
            if m == 0 {
                m = MonitorFromWindow(
                    if self.previous != 0 {
                        self.previous
                    } else {
                        GetForegroundWindow()
                    },
                    MONITOR_DEFAULTTONEAREST,
                );
            }
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as _;
            if GetMonitorInfoW(m, &mut info) == 0 {
                return;
            }
            let r = info.rcWork;
            if r.right - r.left < 120 || r.bottom - r.top < 120 {
                return;
            }
            if opening && MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST) != m {
                SetWindowPos(
                    self.h,
                    0,
                    r.left + 10,
                    r.top + 10,
                    1,
                    1,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            // Reserve the tallest possible results page up front. Otherwise
            // high DPI or a short work area changes the width while typing.
            let reserve = if self.page == Page::Settings {
                h
            } else {
                let leading = preferences::leading();
                h.max(661 + 10 * leading.single())
                    .max(218 + leading.result(true) * self.cfg.file_rows as i32)
            };
            let s = (GetDpiForWindow(self.h).max(96) as f64 / 96. * self.typography().zoom as f64
                / 100.)
                .min((r.right - r.left - 18) as f64 / w as f64)
                .min((r.bottom - r.top - 18) as f64 / reserve as f64);
            let unit = |n: i32| (n as f64 * s).round() as i32;
            let (width, height) = (unit(w), unit(h));
            let (x, y) = if restored {
                saved.unwrap()
            } else if opening {
                (
                    r.left + (r.right - r.left - width) / 2,
                    r.top + ((r.bottom - r.top - unit(600)) as f64 * 0.39) as i32,
                )
            } else {
                (old.left, old.top)
            };
            let (x, y) = (
                x.clamp(r.left, r.right - width),
                y.clamp(r.top, r.bottom - height),
            );
            self.dimensions = (w, h);
            self.scale = s;
            self.want_icons();
            self.glass.outline(self.h, width, height, unit(19));
            if old.right - old.left != width
                || old.bottom - old.top != height
                || old.left != x
                || old.top != y
            {
                SetWindowPos(
                    self.h,
                    0,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_DEFERERASE | SWP_NOZORDER,
                );
            }
            self.glass
                .style(self.h, draw::palette(&self.theme).frosted(), unit(19));
            self.arrange_edits();
            if refresh_data {
                self.sync_readout();
                self.fetch(false);
            }
            self.hits = self.render(0);
            self.publish_focus();
            self.invalidate();
        }
    }
    // Theme changes cannot invalidate a search generation, start a data
    // request, move the panel, or dismiss a currently shown layered hint.
    pub(super) fn recolor(&mut self) {
        if !self.visible {
            return;
        }
        if self.dimensions() != self.dimensions {
            self.position_panel(false, false);
            return;
        }
        unsafe {
            let radius = (19. * self.scale).round() as i32;
            self.glass
                .style(self.h, draw::palette(&self.theme).frosted(), radius);
            self.arrange_edits();
        }
        self.hits = self.render(0);
        self.invalidate();
    }

    pub(super) fn release_native(&mut self) {
        if self.native_page.take().is_some() {
            unsafe {
                editor::release(settings_hwnd());
            }
        }
    }
    pub(super) unsafe fn arrange_edits(&mut self) {
        let target = self.native_target();
        let changed = target != self.native_page;
        if changed {
            self.release_native()
        }
        if let Some((page, tab)) = target {
            let r = Box2(221, 77, 426, 611).rect(self.scale);
            editor::background(draw::palette(&self.theme), self.dimensions, self.scale, &r);
            SetWindowPos(
                settings_hwnd(),
                0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            if changed {
                self.native_page = target;
                editor::open(page, tab);
            } else if !shown(settings_hwnd()) {
                editor::reopen(page, tab);
            }
        }
        let s = self.scale;
        let typography = self.typography();
        let style_key = (
            (s * 10000.).round() as i32,
            format!(
                "{}:{}:{}",
                typography.font, typography.body, typography.bold
            ),
        );
        let pal = draw::palette(&self.theme);
        if self.style_key != style_key {
            self.style_key = style_key;
            // EDIT does not vertically fit a font like our drawn labels.
            // Measure the selected face only when the font or DPI changes.
            let dc = space_platform::gdi::MemoryDc::new(0);
            let fonts = [(typography.body + 3, 42), (typography.text_size(15), 31)]
                .into_iter()
                .enumerate()
                .map(|(i, (px, limit))| {
                    let mut size = (s * px as f64).round().max(1.) as i32;
                    let height = (s * limit as f64).round().max(1.) as i32;
                    loop {
                        let font = typeface::create(
                            &typography.font,
                            size,
                            if typography.bold { 600 } else { 400 },
                        );
                        let mut tm: TEXTMETRICW = zeroed();
                        let measured = {
                            let _selected = Selection::select(dc.raw(), font.raw());
                            GetTextMetricsW(dc.raw(), &mut tm) != 0
                        };
                        if !measured || tm.tmHeight <= height || size <= 1 {
                            self.edit_heights[i] = if measured {
                                tm.tmHeight.min(height)
                            } else {
                                height
                            };
                            break font;
                        }
                        size = (size - 1).min(size * height / tm.tmHeight).max(1);
                    }
                })
                .collect::<Vec<_>>();
            for (i, edit) in self.edits.iter().enumerate() {
                SendMessageW(
                    *edit,
                    WM_SETFONT,
                    fonts[usize::from(i > 0)].raw() as usize,
                    1,
                );
            }
            self.fonts = fonts;
        }
        let input = if self.quick() { pal.sky() } else { pal.bar };
        let (ink, background, _) = COLORS.with(|v| v.get());
        let brushes_changed =
            self.brushes.is_empty() || ink != pal.ink || background != [input, pal.field];
        if brushes_changed {
            self.brushes = vec![Object::solid(rgb(input)), Object::solid(rgb(pal.field))];
            COLORS.with(|c| {
                c.set((
                    pal.ink,
                    [input, pal.field],
                    [self.brushes[0].raw(), self.brushes[1].raw()],
                ))
            });
        }
        let query_hint = if self.scope == Scope::Google {
            "输入关键词，回车搜索"
        } else if self.file_mode {
            "搜索文件或文件夹"
        } else {
            "搜索应用、文件或网页"
        };
        let mut fields = [None; 5];
        if self.recovery.applying() {
            // The pending restore owns the panel, including the native edits.
        } else if self.page == Page::Settings {
            fields[1] = Some((
                Box2(632, 26, 175, 24),
                if self.gallery().is_some() {
                    "搜索主题或明暗"
                } else if self.filters_backups() {
                    "搜索备份内容"
                } else {
                    "搜索全部设置"
                },
            ));
            self.form_fields(&mut fields);
        } else if self.decorating() {
            // The collection shelf temporarily replaces the search paper.
        } else if self.is_desk() {
            fields[0] = Some((Box2(109, 24, self.dimensions.0 - 413, 40), query_hint));
        } else {
            let width = if self.query.is_empty() && pal.art == space_theme::Art::Hills {
                271
            } else {
                515
            };
            let available = self.toolbar_start() - 93;
            let width = if self.query.is_empty() && !pal.continuous() {
                width.min(available)
            } else {
                available
            };
            fields[0] = Some((Box2(67, 24, width, 40), query_hint));
        }
        let sky = draw::camera(pal, self).map(|frame| (s, frame));
        let changed_sky = window::HINT_SKY.with(|slot| slot.replace(sky)) != sky;
        let hints = fields.map(|f| f.map_or("", |(_, hint)| hint));
        let old_hints = HINTS.with(|slot| slot.replace(hints));
        for (i, (edit, field)) in self.edits.iter().zip(fields).enumerate() {
            if let Some((area, _)) = field {
                let r = area.rect(s);
                let ht = self.edit_heights[usize::from(i > 0)];
                let top = (r.top + r.bottom - ht) / 2;
                let mut old: RECT = zeroed();
                GetWindowRect(*edit, &mut old);
                let mut p = POINT {
                    x: old.left,
                    y: old.top,
                };
                ScreenToClient(self.h, &mut p);
                if !shown(*edit)
                    || p.x != r.left
                    || p.y != top
                    || old.right - old.left != r.right - r.left
                    || old.bottom - old.top != ht
                {
                    SetWindowPos(
                        *edit,
                        0,
                        r.left,
                        top,
                        r.right - r.left,
                        ht,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
                    );
                }
                if brushes_changed || old_hints[i] != hints[i] || (i == 0 && changed_sky) {
                    frame::invalidate(*edit);
                }
            } else if shown(*edit) {
                ShowWindow(*edit, SW_HIDE);
            }
        }
    }
}
