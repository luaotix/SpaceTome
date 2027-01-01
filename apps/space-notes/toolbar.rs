//! One fixed row, with an independently scrollable strip between the fixed
//! views and the right-hand controls. All hit targets come from the same layout.
use super::*;
use chrome::*;
use space_theme::Finish;

#[derive(Default)]
pub struct Strip {
    pub offset: i32,
    pub reveal: bool,
    pub left: i32,
    pub right: i32,
    pub max_offset: i32,
    labels: Vec<(String, i32)>,
}

#[derive(Debug)]
struct Metrics {
    view: i32,
    start: i32,
    plus: i32,
    tool: i32,
    font: i32,
    gap: i32,
    meter: i32,
    menu: i32,
    counter: i32,
}
impl Metrics {
    fn new(dpi: i32, width: i32, panes: i32, contextual: bool) -> Self {
        let s = |n: i32| n * dpi / 96;
        let compact = width * 96 < 608 * dpi;
        let tool = s(if compact { 24 } else { 28 });
        let gap = s(if compact { 4 } else { 8 });
        let meter = s(if compact { 42 } else { 54 });
        let view = s(34);
        let start = 2 * view + s(9).max(7);
        let plus = s(28);
        let font = s(56);
        let fixed = meter + font + (6 + contextual as i32) * tool + 2 * gap;
        let wanted = s(match panes {
            3 => 190,
            2 => 160,
            _ => 100,
        });
        let reserve = s(105 + if panes == 3 { 180 } else { 88 });
        let counter = (width - reserve - fixed).clamp(s(46), wanted);
        Self {
            view,
            start,
            plus,
            tool,
            font,
            gap,
            meter,
            menu: width - counter - fixed,
            counter,
        }
    }
}

impl App {
    pub(super) unsafe fn compose_button(
        &self,
        zones: &mut Vec<(RECT, Action)>,
        target: Option<HDC>,
        r: RECT,
        a: Action,
        icon: Option<Glyph>,
        label: &str,
    ) {
        let (selected, dirty) = match a {
            Action::Tab(i) => (
                !self.helping && self.session.active_tab == i,
                self.session.tabs[i]
                    .files
                    .iter()
                    .any(|f| self.docs.get(f).is_some_and(|d| d.dirty)),
            ),
            Action::Help => (self.helping, false),
            Action::Pin => (self.pinned, false),
            _ => (false, false),
        };
        let enabled = match a {
            Action::Clean | Action::Menu(MenuKind::Font | MenuKind::Paper) => {
                !self.helping && !self.ime
            }
            Action::Find(_) => !self.matches.is_empty(),
            _ => true,
        };
        if enabled {
            zones.push((r, a));
        }
        let Some(dc) = target else {
            return;
        };
        let ink = if !enabled {
            skin::ui().line
        } else if selected {
            skin::ui().accent
        } else {
            skin::ui().ink
        };
        let u = self.dpi as f32 / 96.;
        if let Some(v) = Vector::new(dc) {
            if enabled && skin::controls().is_some_and(|p| p.tactile()) {
                let pressed = self.pressed == Some(a) && (self.hover == Some(a) || self.menu_open);
                let cap = area(
                    r.left + self.s(2),
                    r.top + self.s(5),
                    r.right - self.s(2),
                    r.bottom - self.s(3),
                );
                let material = if pressed {
                    Finish::Inset
                } else if selected {
                    Finish::Mint
                } else if self.hover == Some(a) {
                    Finish::Amber
                } else {
                    Finish::Ivory
                };
                finish(dc, cap, material, self.s(6));
                if let Action::Tab(i) = a {
                    let center = (cap.left + cap.right) / 2;
                    let l = (self.s(13)).min((cap.right - cap.left) / 3);
                    fill(
                        dc,
                        area(center - l, cap.top, center + l, cap.top + self.s(3)),
                        Finish::index(i),
                    );
                }
            } else if selected
                || self.pressed == Some(a) && (self.hover == Some(a) || self.menu_open)
            {
                v.tile(r, u, skin::ui().tile);
            } else if enabled && self.hover == Some(a) {
                v.tile(r, u, skin::ui().hover);
            }
            if let Some(glyph) = icon {
                v.glyph(r, u, glyph, ink, selected);
            }
            if let Some(palette) = skin::controls()
                .filter(|p| p.continuous())
                .filter(|_| selected && matches!(a, Action::Tab(_)))
            {
                let center = (r.left + r.right) / 2;
                let half = self.s(9).min((r.right - r.left) / 3);
                fill(
                    dc,
                    area(center - half, r.bottom - self.s(2), center + half, r.bottom),
                    palette.accent,
                );
            }
            if dirty {
                v.badge(r, u);
            }
        }
        if !label.is_empty() {
            let reserve = if icon == Some(Glyph::Font) {
                12
            } else if dirty {
                9
            } else {
                0
            };
            let rect = area(
                r.left + self.s(5),
                r.top,
                r.right - self.s(5) - self.s(reserve),
                r.bottom,
            );
            center(dc, self.fonts.normal.raw(), rect, label, ink);
        }
    }
    unsafe fn counter(&self, dc: HDC, r: RECT) {
        let tab = self.session.tab();
        let doc = &self.docs[&self.current_file()];
        let (a, b) = edit::range(doc.h);
        let selected = a != b && !self.ime;
        let mut parts = Vec::with_capacity(5);
        if self.helping {
            parts.push(("速查".into(), true));
        } else {
            for (i, file) in tab.files.iter().enumerate() {
                if i > 0 {
                    parts.push(("|".into(), false));
                }
                let active = i == tab.active_pane;
                let mut count = grouped(self.docs[file].view.total);
                if selected && active {
                    count = format!("{}/{count}", grouped(doc.view.selected(a, b)));
                }
                parts.push((count, active && (tab.files.len() > 1 || selected)));
            }
        }
        let space = self.s(4);
        let avail = (r.right - r.left - 2 * space).max(1);
        let widths = |parts: &[(String, bool)], reg: HFONT, strong: HFONT| {
            parts
                .iter()
                .map(|(s, b)| measure(dc, if *b { strong } else { reg }, s).cx)
                .collect::<Vec<_>>()
        };
        let mut regular = self.fonts.normal.raw();
        let mut bold = self.fonts.strong.raw();
        let mut sizes = widths(&parts, regular, bold);
        let total = |s: &[i32]| s.iter().sum::<i32>() + (s.len() as i32 - 1) * space;
        if parts.len() == 5 && total(&sizes) > avail {
            parts = vec![parts[2 * tab.active_pane].clone()];
            sizes = widths(&parts, regular, bold);
        }
        let (small, strong);
        if total(&sizes) > avail {
            let gaps = space * (parts.len() as i32 - 1);
            let factor = ((avail - gaps - parts.len() as i32) as f32
                / (total(&sizes) - gaps).max(1) as f32)
                .max(0.1);
            small = Font::ui(self.dpi, 9.5 * factor, false);
            strong = Font::ui(self.dpi, 9.5 * factor, true);
            regular = small.raw();
            bold = strong.raw();
            sizes = widths(&parts, regular, bold);
        }
        let mut left = (r.right - space - total(&sizes)).max(r.left + space);
        for ((value, on), width) in parts.iter().zip(sizes) {
            let rect = area(left, r.top, (left + width).min(r.right), r.bottom);
            let color = if *on {
                skin::ui().accent
            } else if value == "|" {
                skin::ui().muted
            } else {
                skin::ui().ink
            };
            words(
                dc,
                if *on { bold } else { regular },
                rect,
                value,
                color,
                DT_VCENTER | DT_SINGLELINE,
            );
            left += width + space;
        }
    }

    unsafe fn tabs(&self, hits: &mut frame::Hits, dc: HDC, m: &Metrics, bottom: i32, paint: bool) {
        let (left, end) = (m.start, m.menu - m.plus);
        let available = (end - left).max(0);
        let mut total = 0;
        let mut target = None;
        let strip = &mut hits.strip;
        if strip.left != left || strip.right != m.menu {
            strip.reveal = true;
        }
        strip.left = left;
        strip.right = m.menu;
        strip
            .labels
            .truncate(self.session.tabs.len().saturating_sub(2));
        let s = |n: i32| n * self.dpi / 96;
        for (j, tab) in self.session.tabs.iter().skip(2).enumerate() {
            let title = tab.name();
            if strip.labels.get(j).is_none_or(|item| item.0 != title) {
                let extent = measure(dc, self.fonts.normal.raw(), &title);
                // WinForms TextRenderer adds overhang padding on both sides.
                let pad = (extent.cy + 5) / 6 + (extent.cy + 3) / 4;
                let width = (extent.cx + pad + s(32)).clamp(s(78), s(180));
                if j == strip.labels.len() {
                    strip.labels.push((title, width));
                } else {
                    strip.labels[j] = (title, width);
                }
                strip.reveal = true;
            }
            let width = strip.labels[j].1.min(available.max(s(18)));
            if self.session.active_tab == j + 2 {
                target = Some((total, width));
            }
            total += width + 3;
        }
        strip.max_offset = (total - available).max(0);
        if strip.reveal {
            if let Some((x, width)) = target {
                if x < strip.offset {
                    strip.offset = x;
                } else if x + width > strip.offset + available {
                    strip.offset = if x + width + 3 == total {
                        strip.max_offset
                    } else {
                        x + width - available
                    };
                }
            }
            strip.reveal = false;
        }
        strip.offset = strip.offset.clamp(0, strip.max_offset);
        let mut x = left - strip.offset;
        let clip = paint.then(|| {
            let saved = SaveDC(dc);
            IntersectClipRect(dc, left, 0, end, bottom);
            saved
        });
        for j in 0..hits.strip.labels.len() {
            if x >= end {
                break;
            }
            let (name, width) = &hits.strip.labels[j];
            let width = (*width).min(available.max(self.s(18)));
            if x + width > left {
                let rect = area(x, 1, x + width, bottom - 1);
                self.compose_button(
                    &mut hits.zones,
                    paint.then_some(dc),
                    rect,
                    Action::Tab(j + 2),
                    None,
                    name,
                );
                if let Some((hit, _)) = hits.zones.last_mut() {
                    hit.left = hit.left.max(left);
                    hit.right = hit.right.min(end);
                }
            }
            x += width + 3;
        }
        if let Some(clip) = clip {
            RestoreDC(dc, clip);
        }
        let plus = left + total.min(available);
        self.compose_button(
            &mut hits.zones,
            paint.then_some(dc),
            area(plus, 1, plus + m.plus, bottom - 1),
            Action::Menu(MenuKind::Files),
            Some(Glyph::Plus),
            "",
        );
    }

    pub(super) unsafe fn compose_toolbar(
        &self,
        hits: &mut frame::Hits,
        dc: HDC,
        w: i32,
        paint: bool,
    ) {
        let h = self.toolbar;
        let bottom = h - self.s(2).max(2);
        if paint {
            fill(dc, area(0, 0, w, h), skin::ui().sheet);
            if skin::controls().is_some_and(|p| p.tactile()) {
                space_platform::gdi::gradient(
                    dc,
                    area(0, self.s(5), w, h),
                    Finish::Maple.mesh(),
                    0,
                );
            }
            if let Some(colors) =
                skin::controls().and_then(|p| p.surface(client(self.h).bottom * 96 / self.dpi))
            {
                let mut base = colors;
                base.2 = None;
                space_platform::gdi::gradient(dc, client(self.h), base, 0);
                space_platform::gdi::control_band(dc, area(0, 0, w, h), colors);
            }
        }
        let panes = if self.helping {
            1
        } else {
            self.session.tab().files.len() as i32
        };
        let context = !self.helping && self.session.active_tab != 0;
        let m = Metrics::new(self.dpi, w, panes, context);
        for (i, g) in [Glyph::Single, Glyph::Dual].into_iter().enumerate() {
            let x = i as i32 * m.view;
            self.compose_button(
                &mut hits.zones,
                paint.then_some(dc),
                area(x, 0, x + m.view, bottom),
                Action::Tab(i),
                Some(g),
                "",
            );
        }
        if paint {
            let v = (m.start + 2 * m.view) / 2;
            fill(
                dc,
                area(v, self.s(8), v + 1, bottom - self.s(8) + 1),
                skin::ui().line,
            );
        }
        self.tabs(hits, dc, &m, bottom, paint);
        let mut x = m.menu;
        let counter = area(x, 0, x + m.counter, bottom);
        if paint {
            self.counter(dc, counter);
        }
        hits.zones.push((counter, Action::Counter));
        x += m.counter;
        if context {
            let (action, icon) = if self.session.is_free_tab() {
                (Action::Menu(MenuKind::Split), Glyph::Split)
            } else {
                (Action::Swap, Glyph::Swap)
            };
            self.compose_button(
                &mut hits.zones,
                paint.then_some(dc),
                area(x, 0, x + m.tool, bottom),
                action,
                Some(icon),
                "",
            );
            x += m.tool;
        }
        let size = self.docs[&self.current_file()].prefs.size;
        self.compose_button(
            &mut hits.zones,
            paint.then_some(dc),
            area(x, 0, x + m.font, bottom),
            Action::Menu(MenuKind::Font),
            Some(Glyph::Font),
            &format!("{size} pt"),
        );
        x += m.font;
        let meter = area(x, 0, x + m.meter, bottom);
        if paint {
            let track = area(
                x + self.s(4),
                bottom - self.s(8),
                x + m.meter - self.s(4),
                bottom - self.s(8) + self.s(3).max(2),
            );
            let percent = format!("{}%", self.opacity);
            let height = measure(dc, self.fonts.normal.raw(), &percent).cy;
            words(
                dc,
                self.fonts.normal.raw(),
                area(x, (track.top - height + 1) / 2, meter.right, track.top),
                &percent,
                skin::ui().ink,
                DT_SINGLELINE | DT_CENTER,
            );
            fill(dc, track, skin::ui().line);
            let level = (track.right - track.left) * self.opacity;
            fill(
                dc,
                RECT {
                    right: track.left + (level as f64 / 100.).round_ties_even() as i32,
                    ..track
                },
                skin::ui().accent,
            );
            if skin::controls().is_some_and(|p| p.tactile()) {
                let tx = track.left + (level as f64 / 100.).round_ties_even() as i32;
                let knob = area(
                    tx - self.s(4),
                    track.top - self.s(3),
                    tx + self.s(4),
                    track.bottom + self.s(3),
                );
                finish(dc, knob, Finish::Teal, self.s(4));
            }
        }
        hits.zones.push((meter, Action::Meter));
        x += m.meter;
        for (i, (action, glyph)) in [
            (Action::Clean, Glyph::Clean),
            (Action::Menu(MenuKind::Paper), Glyph::Background),
            (Action::Menu(MenuKind::More), Glyph::More),
            (Action::Help, Glyph::Help),
            (Action::Pin, Glyph::Pin),
            (Action::Minimize, Glyph::Minimize),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 0 || i == 3 {
                if paint {
                    let mid = x + m.gap / 2;
                    fill(
                        dc,
                        area(mid, self.s(10), mid + 1, bottom - self.s(10) + 1),
                        skin::ui().line,
                    );
                }
                x += m.gap;
            }
            self.compose_button(
                &mut hits.zones,
                paint.then_some(dc),
                area(x, 0, x + m.tool, bottom),
                action,
                Some(glyph),
                "",
            );
            x += m.tool;
        }
        if paint {
            fill(dc, area(0, h - 1, w, h), skin::ui().line);
            if panes > 1 {
                let (left, right) = self.pane_span(self.session.tab().active_pane, w);
                fill(dc, area(left, bottom, right, h), skin::ui().accent);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_right_group_leaves_room_for_scrollable_tabs() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            for width in [480, 520, 607, 608, 700, 800, 1024, 1600] {
                for panes in 1..=3 {
                    for context in [false, true] {
                        let w = width * dpi / 96;
                        let m = Metrics::new(dpi, w, panes, context);
                        assert!(m.start + m.plus + 18 * dpi / 96 <= m.menu);
                        assert_eq!(
                            m.menu
                                + m.counter
                                + m.font
                                + m.meter
                                + m.tool * (6 + context as i32)
                                + m.gap * 2,
                            w
                        );
                    }
                }
            }
        }
        let m = Metrics::new(144, 1200, 1, false);
        assert_eq!(
            (m.view, m.start, m.menu, m.counter, m.meter),
            (51, 115, 609, 150, 81)
        );
        let dual = Metrics::new(144, 1200, 2, true);
        assert_eq!((dual.menu, dual.counter), (477, 240));
    }
}
