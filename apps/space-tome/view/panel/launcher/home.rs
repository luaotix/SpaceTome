//! One set of logical bounds for the window, painting, hit testing and navigation.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct HomeLayout {
    extra: i32,
    pub cols: usize,
    pub rows: usize,
    pub width: i32,
    pub height: i32,
    pub recent: Option<Box2>,
    pub pins: Option<Box2>,
    pub footer: Option<Box2>,
    pub more_pins: bool,
}

impl HomeLayout {
    pub fn new(cfg: &Config, pin_count: usize) -> Self {
        Self::with_leading(cfg, pin_count, preferences::leading())
    }
    fn with_leading(cfg: &Config, pin_count: usize, leading: preferences::Leading) -> Self {
        let extra = leading.single();
        let n = if cfg.show_pins { pin_count } else { 0 };
        let cols = n.clamp(cfg.min_columns, cfg.max_columns);
        let rows = if cfg.show_pins {
            n.div_ceil(cols).clamp(1, cfg.pin_rows)
        } else {
            0
        };
        // Grow the slot before abbreviating names. Five Han characters
        // still fit at the largest body size in the standard eight columns.
        let width = 36
            + 99 * cols.min(8) as i32
            + 72 * cols.saturating_sub(8) as i32
            + 3 * leading.body * cols as i32;
        let mut y = 85;
        let mut section = |height| {
            let r = Box2(13, y, width - 26, height);
            y += height + 9;
            r
        };
        let recent = cfg.show_recent.then(|| section(135 + extra));
        let pins = cfg.show_pins.then(|| {
            section(if rows == 2 {
                183 + 2 * extra
            } else {
                135 + extra
            })
        });
        let footer = cfg
            .show_summary
            .then_some(Box2(20, y + 1, width - 40, 55 + extra));
        Self {
            extra,
            cols,
            rows,
            width,
            height: y + 3 + (58 + extra) * i32::from(cfg.show_summary),
            recent,
            pins,
            footer,
            more_pins: n > cols * rows,
        }
    }

    /// The second section's heading is the horizon, regardless of how many
    /// pin rows sit below it. With one group we have less room above the shore.
    pub(super) fn framing(
        self,
        p: space_theme::Palette,
        more: bool,
    ) -> Option<space_theme::Framing> {
        let title = self.pins.or(self.recent)?;
        let both = self.recent.is_some() && self.pins.is_some();
        let horizon = title.1 + 19;
        let span = self.width.min(if both { 758 } else { 460 });
        let right = self.width - if more { 148 } else { 18 };
        let center = (self.width * 3 / 4).min(right - span / 9);
        Some(space_theme::Framing {
            width: self.width,
            height: self.height,
            center,
            horizon,
            span,
            clear: 68,
            sky: p.sky(),
        })
    }

    pub fn cell(self, pins: bool, pos: usize) -> Box2 {
        let compact = pins && self.rows == 2;
        let col = (pos % self.cols) as i32;
        let x = |i: i32| 20 + i * (self.width - 36) / self.cols as i32;
        let y = if pins { self.pins } else { self.recent }.unwrap().1;
        let offset = if compact {
            35 + (pos / self.cols) as i32 * (71 + self.extra)
        } else {
            38
        };
        Box2(
            x(col),
            y + offset,
            x(col + 1) - 5 - x(col),
            (if compact { 68 } else { 88 }) + self.extra,
        )
    }

    pub fn icon_size(self, pins: bool) -> i32 {
        if pins && self.rows == 2 {
            32
        } else {
            40
        }
    }

    pub fn vertical(self, top: usize, count: usize, pos: usize, down: bool) -> usize {
        if pos >= count {
            return pos;
        }
        if pos < top {
            if down && top < count {
                (top + pos).min(count - 1)
            } else {
                pos
            }
        } else if down {
            let next = top + ((pos - top) / self.cols + 1) * self.cols;
            if next < count {
                (pos + self.cols).min(count - 1)
            } else {
                pos
            }
        } else if pos - top >= self.cols {
            pos - self.cols
        } else if top > 0 {
            (pos - top).min(top - 1)
        } else {
            pos
        }
    }
}

impl State {
    pub(super) fn quick(&self) -> bool {
        self.home() && self.expanded.is_none()
    }
    pub(super) fn layout(&self) -> HomeLayout {
        // Count only resolvable pins. An invalid shortcut must not occupy a slot.
        let n = self
            .cfg
            .pins
            .iter()
            .filter(|id| self.index.lookup.contains_key(*id))
            .take(self.cfg.max_columns * self.cfg.pin_rows + 1)
            .count();
        HomeLayout::new(&self.cfg, n)
    }
    pub(super) fn has_more(&self, layout: HomeLayout, pins: bool) -> bool {
        if pins {
            // An empty group has a link to all applications in the same place.
            layout.more_pins || self.results.rows.len() == self.results.top
        } else {
            self.cfg
                .recent
                .iter()
                .filter(|id| self.index.lookup.contains_key(*id))
                .nth(layout.cols)
                .is_some()
        }
    }
    pub(super) fn top_overview(&self) -> bool {
        self.quick() && !self.cfg.show_summary
    }
    pub(super) fn toolbar_start(&self) -> i32 {
        self.dimensions.0 - 194 - 43 * i32::from(self.top_overview())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_capacity_has_unique_aligned_hit_boxes() {
        for cols in 6..=12 {
            for rows in 1..=2 {
                for pins in [cols - 1, cols, cols + 1, cols * 2, cols * 2 + 1] {
                    let cfg = Config {
                        min_columns: cols,
                        max_columns: cols,
                        pin_rows: rows,
                        ..Default::default()
                    };
                    let grid = HomeLayout::new(&cfg, pins);
                    assert_eq!(grid.cols, cols);
                    assert_eq!(grid.more_pins, pins > cols * rows);
                    assert_eq!(grid.rows, if pins > cols { rows } else { 1 });
                    let n = pins.min(cols * rows);
                    for i in 0..n {
                        let r = grid.cell(true, i);
                        assert_eq!(r.0, grid.cell(false, i % cols).0);
                        assert_eq!(r.2, grid.cell(false, i % cols).2);
                        let center = (r.0 + r.2 / 2, r.1 + r.3 / 2);
                        assert_eq!(
                            (0..n)
                                .filter(|&j| grid.cell(true, j).hit(center.0, center.1))
                                .count(),
                            1
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn large_type_keeps_both_pin_rows_and_the_summary_separate() {
        for cols in 6..=12 {
            let cfg = Config {
                min_columns: cols,
                max_columns: cols,
                pin_rows: 2,
                ..Default::default()
            };
            for extra in 0..=10 {
                let g = HomeLayout::with_leading(
                    &cfg,
                    2 * cols,
                    preferences::Leading {
                        body: extra,
                        secondary: extra,
                    },
                );
                assert!(g.cell(false, 0).2 - 4 >= 80 + 2 * extra);
                let recent = g.cell(false, 0);
                let pin = g.cell(true, 0);
                let lower = g.cell(true, cols);
                let footer = g.footer.unwrap();
                assert!(recent.1 + recent.3 < pin.1);
                assert_eq!(pin.1 + pin.3 + 3, lower.1);
                assert!(lower.1 + lower.3 < footer.1);
                assert!(footer.1 + footer.3 <= g.height);
                assert_eq!(
                    g.framing(space_theme::palette("NordLight"), false)
                        .unwrap()
                        .horizon,
                    248 + extra
                );
            }
        }
    }
    #[test]
    fn width_wrap_and_hidden_sections() {
        let mut c = Config::default();
        for (n, cols, rows, more) in [
            (0, 6, 1, false),
            (3, 6, 1, false),
            (7, 7, 1, false),
            (10, 10, 1, false),
            (12, 12, 1, false),
            (13, 12, 2, false),
            (24, 12, 2, false),
            (25, 12, 2, true),
        ] {
            let h = HomeLayout::new(&c, n);
            assert_eq!((h.cols, h.rows, h.more_pins), (cols, rows, more));
            assert_eq!(h.height, if rows == 2 { 482 } else { 434 });
            for i in 0..cols * rows {
                let r = h.cell(true, i);
                assert!(r.0 > 13 && r.0 + r.2 < h.width - 13 && r.1 + r.3 < h.footer.unwrap().1);
                assert_eq!(r.0, h.cell(false, i % cols).0);
            }
        }
        c.max_columns = 8;
        let h = HomeLayout::new(&c, 14);
        assert_eq!(h.width, 828);
        assert_eq!(h.vertical(8, 22, 15, true), 21);
        assert_eq!(h.vertical(8, 22, 21, false), 13);
        assert_eq!(h.vertical(2, 16, 9, false), 1);
        c.pin_rows = 1;
        assert!(HomeLayout::new(&c, 9).more_pins);
        c.show_pins = false;
        assert_eq!(HomeLayout::new(&c, 15).width, 630);
        c.show_summary = false;
        c.show_recent = false;
        assert_eq!(HomeLayout::new(&c, 15).height, 88);
    }
}
