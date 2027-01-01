//! Paint the visible pages, or collect the same targets with no output DC.
//! Native control placement and RichEdit line measurement live in frame.rs.
use super::*;
use chrome::*;
pub const PAPERS: [(&str, u32); 5] = [
    ("雪白", 0xeceff4),
    ("霜灰", 0xe5e9f0),
    ("雾蓝", 0xd8dee9),
    ("浅绿", 0xe4ede3),
    ("灰色纸纹", 0xe8e9e8),
];
pub(super) fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',')
        }
        out.push(c)
    }
    out
}
pub fn label(file: &str) -> &str {
    match file {
        MAIN => "主便笺",
        LEFT => "双栏 · 左",
        RIGHT => "双栏 · 右",
        "" => "会话",
        _ => title(file),
    }
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Action {
    Tab(usize),
    Next(i32),
    New,
    Save,
    Menu(MenuKind),
    Pin,
    Help,
    Minimize,
    Close,
    Find(i32),
    EndFind,
    Swap,
    Gutter(usize, usize),
    Divider(usize),
    Clean,
    Counter,
    Meter,
    Scroll(usize),
    FocusFind,
    Back,
    Numbers,
}

impl App {
    pub(super) unsafe fn compose_pages(
        &self,
        hits: &mut frame::Hits,
        target: Option<HDC>,
        c: RECT,
    ) {
        let w = c.right;
        let top = self.toolbar;
        let bottom = self.pane_bottom(c);
        for i in 0..self.session.tab().files.len() {
            let (left, right) = self.pane_span(i, w);
            let view = self.content(i, w, top, bottom);
            let d = &self.docs[&self.session.tab().files[i]];
            if let Some(dc) = target {
                let bg = skin::paper(d.prefs.paper);
                let mid = self.divider() / 2;
                let l = if i == 0 {
                    0
                } else {
                    left - self.divider() + mid + 1
                };
                let edge = if right == w { w } else { right + mid };
                canvas::background(dc, area(l, top, edge, bottom), bg, 0, 0);
                if skin::reading().is_some_and(|p| p.tactile()) {
                    // Keep the original RichEdit, gutter targets and line metrics.
                    // The page stack and the ends of the rings sit in the margin.
                    fill(dc, area(l, top, l + self.s(3), bottom), 0xc99b67);
                    fill(
                        dc,
                        area(l + self.s(3), top, l + self.s(5), bottom),
                        0xfff8e5,
                    );
                    fill(
                        dc,
                        area(l + self.s(5), top, l + self.s(6), bottom),
                        0xdaba8a,
                    );
                    fill(dc, area(l, top, edge, top + self.s(2)), 0xd7be98);
                    let punch = (left + self.s(9)).min(view.left - self.s(4));
                    for y in
                        (top + self.s(30)..bottom - self.s(10)).step_by(self.s(65).max(1) as usize)
                    {
                        chrome::finish(
                            dc,
                            area(
                                punch - self.s(4),
                                y - self.s(5),
                                punch + self.s(5),
                                y + self.s(6),
                            ),
                            space_theme::Finish::Inset,
                            self.s(4),
                        );
                        if let Some(art) = chrome::Vector::new(dc) {
                            art.rounded(
                                area(
                                    punch - self.s(3),
                                    y - self.s(4),
                                    punch + self.s(4),
                                    y + self.s(4),
                                ),
                                self.s(3) as f32,
                                0x69462c,
                                None,
                            );
                        }
                        chrome::finish(
                            dc,
                            area(
                                l - self.s(2),
                                y - self.s(3),
                                punch + self.s(2),
                                y + self.s(3),
                            ),
                            space_theme::Finish::Brass,
                            self.s(3),
                        );
                    }
                }
                // Separate page, gutter, track and divider surfaces used by the
                // original window each have their own 8-pixel hatch origin.
                if bg == PAPERS[4].1 {
                    let pad = self.s(8);
                    canvas::background(
                        dc,
                        area(left + pad, view.top, view.left, bottom),
                        bg,
                        -pad,
                        -pad,
                    );
                    canvas::background(
                        dc,
                        area(view.right, view.top, right - self.s(4), bottom),
                        bg,
                        left - view.right,
                        -pad,
                    );
                    if right < w {
                        canvas::background(dc, area(right, top, edge, bottom), bg, left - right, 0);
                    }
                    if l < left {
                        canvas::background(dc, area(l, top, left, bottom), bg, self.divider(), 0);
                    }
                }
                if let Some(hit) = self.divider_bounds(i, c) {
                    let x = hit.left + mid;
                    fill(dc, area(x, hit.top, x + 1, hit.bottom), skin::page().line);
                    if skin::reading().is_some_and(|p| p.tactile()) {
                        fill(dc, area(hit.left, hit.top, hit.right, hit.bottom), 0xe1bf93);
                    }
                }
            }
            if d.prefs.numbers {
                let x = left + self.s(8);
                let clip = target.map(|dc| {
                    let saved = SaveDC(dc);
                    IntersectClipRect(dc, x, view.top, view.left, bottom);
                    saved
                });
                for frame::Gutter {
                    rect: gutter,
                    line,
                    y,
                    height,
                    label,
                } in self.gutters(d, x, view)
                {
                    hits.zones.push((gutter, Action::Gutter(i, line)));
                    let Some(dc) = target else { continue };
                    let mark = d.prefs.marks.contains(&line);
                    if mark {
                        fill(dc, gutter, skin::mark());
                        if let Some(v) = Vector::new(dc) {
                            v.diamond(
                                (x + self.s(4)) as f32,
                                y as f32 + height as f32 / 2.,
                                2.5 * self.dpi as f32 / 96.,
                            );
                        }
                    }
                    if label {
                        words(
                            dc,
                            self.fonts.numbers.raw(),
                            area(
                                x + self.s(9),
                                y,
                                view.left + self.s(9) - self.s(16),
                                y + height,
                            ),
                            &(line + 1).to_string(),
                            if mark {
                                skin::page().on
                            } else {
                                skin::page().muted
                            },
                            DT_RIGHT | DT_SINGLELINE | DT_VCENTER,
                        );
                    }
                }
                if let (Some(dc), Some(saved)) = (target, clip) {
                    RestoreDC(dc, saved);
                }
            }
            let track = area(view.right, view.top, right - self.s(4), bottom);
            self.compose_scroll(hits, target, i, scroll::Thumb::editor(track, d.h));
        }
    }
    fn find_count(&self) -> String {
        if self.query_empty {
            String::new()
        } else {
            format!("{}/{}", self.hit.map_or(0, |i| i + 1), self.matches.len())
        }
    }
    pub(super) unsafe fn find_field(&self, c: RECT) -> (RECT, i32, i32) {
        let window_dc = space_platform::gdi::WindowDc::get(self.h);
        let dc = window_dc.raw();
        let label = measure(dc, self.fonts.normal.raw(), "查找");
        let overhang = (label.cy + 5) / 6;
        let pad = overhang + (label.cy + 3) / 4;
        let count = if self.query_empty {
            0
        } else {
            measure(dc, self.fonts.normal.raw(), &self.find_count()).cx + pad
        };
        let left = self.s(10) + 9 + label.cx + pad;
        let right = c.right - self.s(6) - 3 * self.s(28) - count - 12;
        // TextBox.PreferredHeight uses the UI face's 2601/2048 line
        // spacing. A measured Chinese label can be taller at low DPI.
        let edit_height = (9.5 * self.dpi as f32 / 72. * 2601. / 2048.).ceil() as i32;
        (
            area(left, c.bottom - self.s(40) + 5, right, c.bottom - 5),
            edit_height,
            overhang,
        )
    }
    pub(super) unsafe fn compose_find(&self, hits: &mut frame::Hits, target: Option<HDC>, c: RECT) {
        let top = c.bottom - self.s(40);
        let (field, _, pad) = self.find_field(c);
        let mut x = c.right - self.s(6) - 3 * self.s(28);
        hits.zones.push((field, Action::FocusFind));
        if let Some(dc) = target {
            let strip = area(0, top, c.right, c.bottom);
            fill(dc, strip, skin::ui().sheet);
            if let Some(stops) = skin::controls().and_then(|p| p.surface(i32::MAX)) {
                space_platform::gdi::gradient_region(dc, c, strip, stops);
            }
            fill(dc, area(0, top, x, top + 1), skin::ui().line);
            fill(
                dc,
                area(c.right - self.s(6), top, c.right, top + 1),
                skin::ui().line,
            );
            words(
                dc,
                self.fonts.normal.raw(),
                area(self.s(10) + 3 + pad, top, field.left - 3, c.bottom),
                "查找",
                skin::ui().text,
                DT_SINGLELINE | DT_VCENTER,
            );
            let state = SaveDC(dc);
            IntersectClipRect(dc, field.left, field.top, field.right, field.bottom);
            if let Some(v) = Vector::new(dc) {
                v.field(
                    field,
                    5. * self.dpi as f32 / 96.,
                    if GetFocus() == self.find {
                        skin::ui().accent
                    } else {
                        skin::ui().line
                    },
                );
            }
            RestoreDC(dc, state);
            if !self.query_empty {
                words(
                    dc,
                    self.fonts.normal.raw(),
                    area(field.right + 9 + pad, top, x, c.bottom),
                    &self.find_count(),
                    skin::ui().text,
                    DT_SINGLELINE | DT_VCENTER,
                );
            }
        }
        for (action, glyph) in [
            (Action::Find(-1), Glyph::Previous),
            (Action::Find(1), Glyph::Next),
            (Action::EndFind, Glyph::Close),
        ] {
            let right = x + self.s(28);
            self.compose_button(
                &mut hits.zones,
                target,
                area(x, top, right, c.bottom),
                action,
                Some(glyph),
                "",
            );
            x = right;
        }
    }
}
