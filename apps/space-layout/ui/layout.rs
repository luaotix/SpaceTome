//! All dimensions are logical until the native input or drawing boundary.
//! A layout can be rebuilt without allocating a bitmap or showing a window.
use super::Act;

mod page;
pub(super) use page::{compose, Glyph, Surface, View};
mod projection;
pub(super) use projection::{project, screen_pairs, screens_fallback};

/// Width, height, x and y, in native edit order.
pub(super) fn locked_fields(edges: u8) -> [bool; 4] {
    [
        edges & 3 == 3,
        edges & 12 == 12,
        edges & 3 != 0,
        edges & 12 != 0,
    ]
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl R {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn center(self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    pub fn inset(self, horizontal: i32, vertical: i32) -> R {
        R::new(
            self.x + horizontal,
            self.y + vertical,
            self.w - 2 * horizontal,
            self.h - 2 * vertical,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub dpi: i32,
    pub width: i32,
    pub height: i32,
}

impl Viewport {
    pub fn new(width: i32, height: i32, dpi: i32) -> Self {
        let dpi = dpi
            .max(96)
            .min((width * 96 / 648).max(48))
            .min((height * 96 / 507).max(48));
        Self {
            dpi,
            width: (width * 96 + dpi / 2) / dpi,
            height: (height * 96 + dpi / 2) / dpi,
        }
    }

    pub fn pixel(dpi: i32, n: i32) -> i32 {
        (n * dpi + 48).div_euclid(96)
    }

    pub fn point(self, x: i32, y: i32) -> (i32, i32) {
        // Invert rounding at the actual pixel edge, including 125% / 175%.
        let logical = |n: i32| (n * 96 + 47).div_euclid(self.dpi);
        (logical(x), logical(y))
    }

    pub fn sidebar(self) -> i32 {
        match self.width {
            1000.. => 218,
            781.. => 185,
            _ => 164,
        }
    }

    pub fn content(self) -> R {
        let margin = if self.width > 780 { 24 } else { 15 };
        let side = self.sidebar();
        R::new(
            side + margin,
            53,
            self.width - side - 2 * margin,
            self.height - 53,
        )
    }

    pub fn menu(self, x: i32, y: i32, rows: usize) -> R {
        let h = (rows as i32 * 34 + 10).min(self.height - 50);
        R::new(
            (x - 40).clamp(5, (self.width - 193).max(5)),
            y.clamp(4, self.height - h - 5),
            188,
            h,
        )
    }
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            dpi: 96,
            width: 0,
            height: 0,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Scroll {
    pub rect: R,
    pub max: i32,
    pub at: i32,
    pub thumb: R,
    pub show: bool,
}
impl Scroll {
    pub fn place(&mut self, rect: R, total: i32, show: Option<(i32, i32)>) -> i32 {
        self.rect = rect;
        self.max = (total - rect.h).max(0);
        if let Some((y, h)) = show {
            if y < self.at {
                self.at = y;
            } else if y + h > self.at + rect.h {
                self.at = y + h - rect.h;
            }
        }
        self.at = self.at.clamp(0, self.max);
        rect.y - self.at
    }

    pub fn rail(&mut self, hot: bool) -> Option<R> {
        let b = self.rect;
        if self.max <= 0 || b.h <= 0 {
            return None;
        }
        let height = (b.h * b.h / (self.max + b.h)).max(22).min(b.h);
        let rail = R::new(b.x + b.w - 11, b.y, 11, b.h);
        self.thumb = R::new(
            rail.x + if hot { 1 } else { 5 },
            b.y + self.at * (b.h - height) / self.max,
            if hot { 8 } else { 3 },
            height,
        );
        Some(rail)
    }

    pub fn grab(&self, x: i32, y: i32) -> i32 {
        if self.thumb.contains(x, y) {
            y - self.thumb.y
        } else {
            self.thumb.h / 2
        }
    }

    pub fn drag(&mut self, y: i32, grab: i32) {
        self.at = (((y - grab - self.rect.y) as i64 * self.max as i64)
            / (self.rect.h - self.thumb.h).max(1) as i64)
            .clamp(0, self.max as i64) as i32;
    }

    pub fn hover(&self, x: i32, y: i32, wheel: bool) -> bool {
        self.max > 0 && self.rect.contains(x, y) && (wheel || x > self.rect.x + self.rect.w - 21)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub viewport: Viewport,
    pub hits: Vec<(R, Act)>,
    pub fields: Vec<(usize, R)>,
    pub scroll: [Scroll; 3],
    pub ratio: f64,
    pub icons: Vec<String>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            viewport: Viewport::default(),
            ratio: 1.,
            hits: vec![],
            fields: vec![],
            scroll: [Scroll::default(); 3],
            icons: vec![],
        }
    }
}
impl Layout {
    pub fn next(viewport: Viewport, previous: &Layout) -> Self {
        let scroll = previous.scroll.map(|s| Scroll {
            at: s.at,
            show: s.show,
            ..Default::default()
        });
        Self {
            viewport,
            scroll,
            ..Self::default()
        }
    }

    pub fn target(&self, x: i32, y: i32) -> Option<(R, Act)> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .copied()
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Act> {
        self.target(x, y).map(|(_, act)| act)
    }
    pub fn bounds(&self, action: Act) -> Option<R> {
        self.hits
            .iter()
            .find(|(_, a)| *a == action)
            .map(|(b, _)| *b)
    }
    pub fn tab_order(&self) -> Vec<Act> {
        self.hits
            .iter()
            .map(|(_, a)| *a)
            .filter(|a| !matches!(a, Act::Drag | Act::Handle(_) | Act::Scroll(_) | Act::Blank))
            .collect()
    }
    pub fn field(&mut self, b: R, id: usize) {
        let unit = if (super::WIDTH..super::ARGS).contains(&id) && b.w >= 118 {
            26
        } else {
            0
        };
        self.fields.push((
            id,
            R::new(b.x + 8, b.y + (b.h - 21) / 2, b.w - 16 - unit, 21),
        ));
    }
    pub fn add_hit(&mut self, mut b: R, a: Act, clip: Option<R>) -> Option<R> {
        if let Some(c) = clip {
            let top = c.y.max(b.y);
            let left = c.x.max(b.x);
            b.h = (b.y + b.h).min(c.y + c.h) - top;
            b.w = (b.x + b.w).min(c.x + c.w) - left;
            b.y = top;
            b.x = left;
        }
        if b.h <= 0 || b.w <= 0 {
            return None;
        }
        self.hits.push((b, a));
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logical_edges_agree_with_drawn_pixels_at_fractional_dpi() {
        assert_eq!(Viewport::pixel(120, 15), 19);
        assert_eq!(Viewport::pixel(144, 15), 23);
        for dpi in [96, 120, 144, 168, 192, 240] {
            let v = Viewport::new(1136 * dpi / 96, 844 * dpi / 96, dpi);
            assert_eq!((v.dpi, v.width, v.height), (dpi, 1136, 844));
            for edge in -4..v.width {
                let px = Viewport::pixel(dpi, edge);
                assert_eq!(v.point(px, px - 1), (edge, edge - 1));
            }
            assert_eq!(v.content(), R::new(242, 53, 870, 791));
            let menu = v.menu(3000, 2000, 100);
            assert_eq!(menu.x + menu.w, v.width - 5);
            assert_eq!(menu.y + menu.h, v.height - 5);
            let narrow = Viewport::new(684 * dpi / 96, 540 * dpi / 96, dpi);
            assert_eq!(narrow.content(), R::new(179, 53, 490, 487));
            assert_eq!(narrow.sidebar(), 164);
        }
        assert_eq!(Viewport::new(780, 700, 96).sidebar(), 164);
        assert_eq!(Viewport::new(781, 700, 96).sidebar(), 185);
        assert_eq!(Viewport::new(999, 700, 96).sidebar(), 185);
        assert_eq!(Viewport::new(1000, 700, 96).sidebar(), 218);
    }

    #[test]
    fn clipped_targets_scroll_and_tab_use_the_same_layout_without_paint() {
        let mut l = Layout::default();
        let view = R::new(10, 20, 200, 100);
        assert_eq!(l.scroll[1].place(view, 500, Some((250, 40))), -170);
        let rail = l.scroll[1].rail(true).unwrap();
        l.add_hit(R::new(4, 4, 220, 26), Act::Row(4), Some(view));
        l.add_hit(R::new(4, 110, 220, 26), Act::Row(5), Some(view));
        l.add_hit(rail, Act::Scroll(1), None);
        assert_eq!(l.hit(9, 20), None);
        assert_eq!(l.hit(10, 20), Some(Act::Row(4)));
        assert_eq!(l.hit(10, 119), Some(Act::Row(5)));
        assert_eq!(l.hit(10, 120), None);
        assert_eq!(l.hit(209, 119), Some(Act::Scroll(1)));
        assert_eq!(l.tab_order(), [Act::Row(4), Act::Row(5)]);
        let s = &mut l.scroll[1];
        let (x, y) = s.thumb.center();
        let grab = s.grab(x, y);
        s.drag(view.y + grab, grab);
        assert_eq!(s.at, 0);
        s.drag(view.y + view.h - s.thumb.h + grab, grab);
        assert_eq!(s.at, s.max);
        l.field(R::new(5, 20, 118, 35), super::super::WIDTH);
        assert_eq!(l.fields[0].1, R::new(13, 27, 76, 21));
        let next = Layout::next(Viewport::new(850, 610, 96), &l);
        assert!(next.hits.is_empty() && next.fields.is_empty());
        assert_eq!(next.scroll[1].at, 400);
        assert_eq!(next.scroll[1].thumb, R::default());
    }
}
