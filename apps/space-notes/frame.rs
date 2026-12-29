//! The native boundary for pane positioning, RichEdit queries and the
//! current hit map. A resize need not wait for a WM_PAINT round trip.
use super::*;
use chrome::*;

#[derive(Default)]
pub(super) struct Hits {
    pub zones: Vec<(RECT, Action)>,
    pub thumbs: [Option<scroll::Thumb>; scroll::HELP + 1],
    pub strip: toolbar::Strip,
}

pub(super) struct Gutter {
    pub rect: RECT,
    pub line: usize,
    pub y: i32,
    pub height: i32,
    pub label: bool,
}

impl App {
    pub fn s(&self, n: i32) -> i32 {
        n * self.dpi / 96
    }
    pub(super) fn divider(&self) -> i32 {
        self.s(7).max(5)
    }
    pub(super) fn pane_space(&self, width: i32) -> (i32, i32) {
        let n = self.session.tab().files.len() as i32;
        let space = (width - (n - 1) * self.divider()).max(0);
        let fraction = if n == 2 { 15 } else { 10 };
        let min = self.s(64).max((space * fraction + 99) / 100).min(space / n);
        (space, min)
    }
    pub(super) fn pane_span(&self, i: usize, width: i32) -> (i32, i32) {
        let tab = self.session.tab();
        let (space, min) = self.pane_space(width);
        let mut lo = 0;
        for j in 0..tab.files.len() {
            let hi = if let Some(&e) = tab.edges.get(j) {
                let pos = if tab.files.len() == 3 && tab.edges == [333, 666] {
                    (space * (j as i32 + 1) + 1) / 3
                } else {
                    (e as f64 * space as f64 / 1000.).round_ties_even() as i32
                };
                pos.clamp(lo + min, space - min * (tab.files.len() - j - 1) as i32)
            } else {
                space
            };
            if j == i {
                let gap = j as i32 * self.divider();
                return (lo + gap, hi + gap);
            }
            lo = hi;
        }
        (0, width)
    }
    pub(super) fn margin(&self, d: &Doc) -> i32 {
        self.s(8)
            + if d.prefs.numbers {
                let units = (d.view.lines.len().to_string().len() as i32 * 7 + 16).max(28);
                (units * self.dpi + 95) / 96
            } else {
                0
            }
    }
    pub(super) fn content(&self, i: usize, width: i32, bar: i32, bottom: i32) -> RECT {
        let d = &self.docs[&self.session.tab().files[i]];
        let (left, right) = self.pane_span(i, width);
        area(
            left + self.margin(d),
            bar + self.s(8),
            right - self.s(4) - self.s(10).max(10),
            bottom,
        )
    }
    pub(super) unsafe fn layout_find(&self, r: RECT) {
        let (field, height, _) = self.find_field(r);
        let pad = self.s(8);
        let y = field.top + (field.bottom - field.top - height) / 2;
        MoveWindow(
            self.find,
            field.left + pad,
            y,
            (field.right - field.left - 2 * pad).max(1),
            height,
            1,
        );
    }
    pub(super) fn pane_bottom(&self, c: RECT) -> i32 {
        c.bottom - if self.searching { self.s(40) } else { 0 }
    }

    pub(super) fn divider_bounds(&self, i: usize, c: RECT) -> Option<RECT> {
        if !self.has_divider(i) {
            return None;
        }
        let right = self.pane_span(i, c.right).1;
        Some(area(
            right,
            self.toolbar,
            right + self.divider(),
            self.pane_bottom(c),
        ))
    }

    pub(super) fn has_divider(&self, i: usize) -> bool {
        let tab = self.session.tab();
        !self.helping && i < tab.edges.len() && i < tab.files.len().saturating_sub(1)
    }

    pub(super) unsafe fn layout(&mut self) {
        self.clear_hits();
        if IsIconic(self.h) != 0 {
            return;
        }
        let r = client(self.h);
        let bar = if self.window_active && !self.hidden {
            self.s(36)
        } else {
            0
        };
        let bottom = self.pane_bottom(r);
        if self.searching {
            self.layout_find(r);
            ShowWindow(self.find, SW_SHOWNA);
        } else {
            ShowWindow(self.find, SW_HIDE);
        }
        for (file, d) in &self.docs {
            if self.helping || !self.session.tab().files.contains(file) {
                ShowWindow(d.h, SW_HIDE);
            }
        }
        if !self.helping {
            for (i, file) in self.session.tab().files.iter().enumerate() {
                let view = self.content(i, r.right, bar, bottom);
                let d = self.docs.get_mut(file).unwrap();
                let old = client(d.h);
                if !d.view.tables.is_empty() && old.right != view.right - view.left {
                    SetTimer(self.h, TIMER_RESIZE, 130, None);
                }
                let previous = edit::scroll(d.h);
                let opening = !shown(d.h);
                let anchor =
                    if !d.restore && old.right != view.right - view.left && self.toolbar == bar {
                        edit::ReadingPosition::capture(d.h, 0)
                    } else {
                        None
                    };
                let mut y = if d.restore { d.prefs.scroll } else { previous };
                if !d.restore && !opening && self.toolbar != bar {
                    if bar == 0 {
                        y = (previous - self.toolbar).max(0);
                        d.blur = Some((previous, y));
                    } else {
                        y = match d.blur.take() {
                            Some((a, b)) if (previous - b).abs() <= 2 => a,
                            _ if previous > 0 => previous + bar,
                            _ => 0,
                        }
                    }
                }
                canvas::paper(d.h, skin::paper(d.prefs.paper));
                scroll::fit(d.h, view, self.dpi);
                if opening {
                    ShowWindow(d.h, SW_SHOWNA);
                }
                if opening && !d.restore {
                    SendMessageW(d.h, 0x448, 0, 0);
                }
                if d.restore {
                    // RichEdit caches visual line positions at the first format.
                    // Wait for the real pane width before measuring or restoring.
                    d.format(true);
                    // Force MSFTEDIT to recompute its word-wrap target before
                    // the very first caret, line-number or reading-position query.
                    SendMessageW(d.h, 0x448, 0, 0); // EM_SETTARGETDEVICE
                    if let Some(first) = d.prefs.top_character {
                        let first = first.clamp(0, d.view.end());
                        let offset = (d.prefs.top_offset.clamp(-512., 512.) * self.dpi as f64 / 96.)
                            .round() as i32;
                        y = edit::ReadingPosition {
                            character: first,
                            offset,
                        }
                        .target(d.h);
                    }
                } else if let Some(anchor) = anchor {
                    y = anchor.target(d.h);
                }
                edit::jump(d.h, y);
                d.restore = false;
            }
        }
        if self.toolbar != bar {
            self.set_hover(None);
        }
        self.toolbar = bar;
        self.repaint();
    }
    pub(super) unsafe fn font(&mut self) {
        let fonts = Fonts::new(self.dpi);
        SendMessageW(self.find, WM_SETFONT, fonts.normal.raw() as usize, 1);
        SendMessageW(self.find, 0xd3, 3, 0);
        self.fonts = fonts;
        self.hits.strip = Default::default();
    }
    pub(super) fn clear_hits(&mut self) {
        self.hits_dirty = true;
        self.hits.zones.clear();
        self.hits.thumbs.fill(None);
    }

    pub(super) unsafe fn ensure_hits(&mut self) {
        if !self.hits_dirty || IsIconic(self.h) != 0 {
            return;
        }
        let dc = space_platform::gdi::WindowDc::get(self.h);
        self.compose(dc.raw(), false);
    }

    pub unsafe fn zone(&mut self, x: i32, y: i32) -> Option<Action> {
        if IsIconic(self.h) != 0 {
            return None;
        }
        self.ensure_hits();
        self.current_zone(x, y)
    }

    pub(super) unsafe fn current_zone(&self, x: i32, y: i32) -> Option<Action> {
        if !self.helping && y >= self.toolbar && !self.session.tab().edges.is_empty() {
            let c = client(self.h);
            for i in 0..self.session.tab().edges.len() {
                if self.divider_bounds(i, c).is_some_and(|r| inside(r, x, y)) {
                    return Some(Action::Divider(i));
                }
            }
        }
        self.hits
            .zones
            .iter()
            .rev()
            .find_map(|(r, a)| inside(*r, x, y).then_some(*a))
    }
    pub(super) unsafe fn paint(&mut self) {
        let paint = space_platform::gdi::Paint::begin(self.h, 0);
        let dc = paint.raw();
        self.draw(dc);
    }
    pub(super) unsafe fn draw(&mut self, dc: HDC) {
        let state = SaveDC(dc);
        SetBkMode(dc, TRANSPARENT as i32);
        self.compose(dc, true);
        RestoreDC(dc, state);
    }

    unsafe fn compose(&mut self, dc: HDC, paint: bool) {
        let c = client(self.h);
        self.clear_hits();
        // Reuse the last frame's Vec and tab metrics. Painting borrows the
        // page immutably and writes only the new geometry and its caches.
        let mut hits = std::mem::take(&mut self.hits);
        if self.helping {
            if paint {
                self.draw_guide(&mut hits, dc, c);
            } else {
                self.guide_page(&mut hits, dc, c, false);
            }
        } else {
            if paint {
                if self.toolbar <= 0 || self.searching {
                    space_platform::gdi::motion::stop(self.h);
                }
                self.update_bands(c);
            }
            self.compose_pages(&mut hits, paint.then_some(dc), c);
        }
        if self.toolbar > 0 {
            if paint {
                let live = !self.helping && !self.searching && WindowFromDC(dc) == self.h;
                canvas::buffered(dc, c.right, self.toolbar, |target| {
                    // The text controls and paper have their own surfaces.
                    let _frame = (live && WindowFromDC(target) == 0).then(|| {
                        let level = if skin::controls().and_then(|p| p.surface(0)?.2).is_some() {
                            skin::motion()
                        } else {
                            0
                        };
                        space_platform::gdi::motion::Frame::begin(self.h, target, c, level)
                    });
                    self.compose_toolbar(&mut hits, target, c.right, true)
                });
            } else {
                self.compose_toolbar(&mut hits, dc, c.right, false);
            }
        }
        if self.searching {
            self.compose_find(&mut hits, paint.then_some(dc), c);
        }
        self.hits = hits;
        self.hits_dirty = false;
    }

    unsafe fn update_bands(&self, c: RECT) {
        let w = c.right;
        let top = self.toolbar;
        let bottom = self.pane_bottom(c);
        let active = self.session.tab().active_pane;
        let current = &self.docs[&self.current_file()];
        let (caret_y, caret_height) = caret_band(current, self.dpi);
        let center_y = caret_y + caret_height / 2;
        for i in 0..self.session.tab().files.len() {
            let view = self.content(i, w, top, bottom);
            let d = &self.docs[&self.session.tab().files[i]];
            let band = if i == active {
                Some((caret_y, caret_height, true))
            } else if center_y >= 0 && center_y < view.bottom - view.top {
                let probe = POINT {
                    x: (view.right - view.left) / 2,
                    y: center_y,
                };
                let index = SendMessageW(d.h, 0x427, 0, &probe as *const _ as isize) as i32;
                let nearest = SendMessageW(d.h, 0x436, 0, index as isize) as i32;
                (nearest - 1..=nearest + 1)
                    .filter_map(|line| d.view.visual(d.h, &d.prefs, self.dpi, line))
                    .map(|(y, dy)| ((y - center_y).max(center_y - y - dy + 1).max(0), y, dy))
                    .filter(|v| v.0 <= self.s(2))
                    .min_by_key(|v| v.0)
                    .map(|(_, y, dy)| (y, dy, false))
            } else {
                None
            };
            canvas::band(
                d.h,
                band.filter(|(y, dy, _)| *y + *dy > 0 && *y < view.bottom - view.top),
            );
        }
    }

    pub(super) unsafe fn gutters(&self, d: &Doc, x: i32, view: RECT) -> Vec<Gutter> {
        let bottom = view.bottom;
        let mut rows = Vec::new();
        let first = SendMessageW(d.h, EM_GETFIRSTVISIBLELINE, 0, 0);
        let pos = SendMessageW(d.h, EM_LINEINDEX, first.max(0) as usize, 0) as i32;
        for (line, &index) in d.view.lines.iter().enumerate().skip(d.view.line(pos)) {
            let y = view.top + edit::point(d.h, index).y;
            if y >= bottom {
                break;
            }
            let fence = d.view.fence_height(line, d.line, self.dpi);
            let table = grid::height(d.h, index);
            let height = fence
                .or(table)
                .unwrap_or_else(|| d.view.row_height(line, d.prefs.size, self.dpi));
            let next = if let Some(h) = fence {
                y + h
            } else if let Some(&next) = d.view.lines.get(line + 1) {
                view.top + edit::point(d.h, next).y
            } else {
                view.top + edit::point(d.h, d.view.end()).y + height
            }
            .max(y + 1);
            if next <= view.top {
                continue;
            }
            let gutter = area(x, y.max(view.top), view.left, next.min(bottom));
            rows.push(Gutter {
                rect: gutter,
                line,
                y,
                height,
                label: next - y >= self.s(10),
            });
        }
        rows
    }
}

unsafe fn caret_band(d: &Doc, dpi: i32) -> (i32, i32) {
    let (pos, end) = edit::range(d.h);
    // A selection has no visible caret. Its cached size can still be the
    // previous font, especially when a heading or list prefix was revealed.
    if d.view.preview || pos != end || GetFocus() != d.h {
        let line = SendMessageW(d.h, 0x436, 0, pos as isize) as i32;
        if let Some(band) = d.view.visual(d.h, &d.prefs, dpi, line) {
            return band;
        }
    }
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..zeroed()
    };
    if GetGUIThreadInfo(
        windows_sys::Win32::System::Threading::GetCurrentThreadId(),
        &mut info,
    ) != 0
        && info.hwndCaret == d.h
        && info.rcCaret.bottom > info.rcCaret.top
    {
        return (info.rcCaret.top, info.rcCaret.bottom - info.rcCaret.top);
    }
    (
        edit::point(d.h, pos).y,
        d.view.row_height(d.view.line(pos), d.prefs.size, dpi),
    )
}
