//! A piece and its shadow are sized before touching the destination DC.
//! Workers can render cold tiles into private pixels while the UI draws
//! the wood. Only the window thread creates, selects and releases DIBs.
use super::*;
use space_platform::gdiplus::TileRenderer;

const LIMIT: usize = 6 * 1024 * 1024;

#[derive(Clone, Copy)]
pub struct Part(pub Art, pub Box2, pub i16, pub i32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key(Art, bool, i32, i32, i16);

struct Tile {
    key: Key,
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
}

impl Part {
    fn layers(self, scale: f64, t: &Sprite) -> impl Iterator<Item = Tile> {
        let Self(id, area, angle, depth) = self;
        let face @ Box2(x, y, w, h) = id.fit(&t.color, area);
        let shadow = (depth > 0).then(|| {
            let px = (24 * w + t.color.width / 2) / t.color.width;
            let py = (24 * h + t.color.height / 2) / t.color.height;
            Box2(x - px + depth / 2, y - py + depth, w + 2 * px, h + 2 * py)
        });
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        let pad = move |a, b| {
            let span = cos.abs() * f64::from(a) + sin.abs() * f64::from(b);
            ((span - f64::from(a)) * 0.5).ceil().max(0.) as i32 + 2
        };
        [(true, shadow), (false, Some(face))]
            .into_iter()
            .filter_map(move |(shadow, r)| {
                // At fractional scales, rounding both edges separately makes
                // a moving piece oscillate by one pixel and miss its cache.
                let area = r?;
                let r = area.rect(scale);
                let extent = |n| (f64::from(n) * scale).round() as i32;
                let (w, h) = (extent(area.2), extent(area.3));
                if w <= 0 || h <= 0 {
                    return None;
                }
                let (dx, dy) = if angle == 0 {
                    (0, 0)
                } else {
                    (pad(w, h), pad(h, w))
                };
                let tile = Tile {
                    key: Key(id, shadow, w, h, angle),
                    x: r.left - dx,
                    y: r.top - dy,
                    dx,
                    dy,
                };
                (tile.pixels() <= LIMIT).then_some(tile)
            })
    }
}

impl Tile {
    fn width(&self) -> i32 {
        self.key.2 + self.dx * 2
    }
    fn height(&self) -> i32 {
        self.key.3 + self.dy * 2
    }
    fn pixels(&self) -> usize {
        self.width() as usize * self.height() as usize
    }
    fn render(&self, renderer: TileRenderer<'_>, sprite: &Sprite, output: &mut [u32]) -> bool {
        let Key(_, shadow, w, h, angle) = self.key;
        let src = if shadow {
            &sprite.shadow
        } else {
            &sprite.color
        };
        // The projecting lid and tray change shape on every frame. Avoid
        // a GDI+ surface and high-cost bicubic interpolation for axis-aligned
        // layers close to source resolution. Tiny previews retain the area
        // filter, and turned pieces keep their original transform.
        if angle == 0 && (shadow || w * 2 >= src.width) {
            space_theme::stretch_layer(
                (src.width as usize, src.height as usize, &src.data),
                (w as usize, h as usize, output),
            );
            return true;
        }
        let dst = RECT {
            left: self.dx,
            top: self.dy,
            right: self.dx + w,
            bottom: self.dy + h,
        };
        renderer.render_tile(
            output,
            self.width(),
            (&src.data, src.width, src.height),
            dst,
            f32::from(angle),
        )
    }
}

pub(super) struct Prepared(Tile, Vec<u32>);

#[test]
fn fractional_motion_changes_position_without_resizing_the_tiles() {
    let sample = Raster {
        width: 32,
        height: 47,
        channels: 4,
        data: vec![255; 32 * 47 * 4],
    };
    let seal = Sprite::load(&sample, [0, 0, 32, 47], false);
    let dimensions = |x, y, scale| {
        Part(Art::Seal, Box2(x, y, 78, 78), 6, 4)
            .layers(scale, &seal)
            .map(|t| (t.width(), t.height()))
            .collect::<Vec<_>>()
    };
    for scale in [1.25, 1.5, 1.95] {
        let sizes = dimensions(791, 7, scale);
        assert_eq!(sizes.len(), 2);
        for n in 0..30 {
            assert_eq!(dimensions(791 - n, 7 + n, scale), sizes);
        }
    }
}

pub(super) fn prepare(
    scale: f64,
    parts: &[Part],
    sheet: &HashMap<Art, Sprite>,
    renderer: Option<TileRenderer<'_>>,
) -> Vec<Prepared> {
    let Some(renderer) = renderer else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // The regular cache can construct very large / unusual sizes on demand.
    if scale <= 2.25 {
        for &part in parts {
            let Some(t) = sheet.get(&part.0) else {
                continue;
            };
            for tile in part.layers(scale, t) {
                let mut pixels = vec![0; tile.pixels()];
                if tile.render(renderer, t, &mut pixels) {
                    out.push(Prepared(tile, pixels));
                }
            }
        }
    }
    out
}

#[derive(Default)]
pub(super) struct Tiles {
    pub(super) entries: VecDeque<(Key, Dib)>,
    pub(super) pixels: usize,
}
impl Tiles {
    pub(super) fn trim(&mut self, pixels: usize, count: usize) {
        while self.pixels > pixels || self.entries.len() > count {
            let (_, dib) = self.entries.pop_back().unwrap();
            self.pixels -= (dib.width * dib.height) as usize;
        }
    }
    fn insert(&mut self, tile: &Tile, bitmap: Dib) {
        let Key(id, shadow, ..) = tile.key;
        // Keep the home and preview sizes. Animated lids need only their
        // current frame, even if the available pixel budget is larger.
        if matches!(id, Art::Lid | Art::Cover | Art::Tray | Art::Index) {
            if let Some(i) = self
                .entries
                .iter()
                .position(|(k, _)| k.0 == id && k.1 == shadow)
            {
                let (_, dib) = self.entries.remove(i).unwrap();
                self.pixels -= (dib.width * dib.height) as usize;
            }
        }
        // A populated desk, tool drawer and theme thumbnail can together
        // exceed 100 small layers. Prefer evicting by pixel cost, retaining
        // the count guard to bound the GDI handles for tiny layers.
        self.trim(LIMIT - tile.pixels(), 191);
        self.entries.push_front((tile.key, bitmap));
        self.pixels += tile.pixels();
    }
    pub(super) fn install(&mut self, pending: Vec<Prepared>) {
        for Prepared(tile, data) in pending {
            if let Some(bitmap) = Dib::pixels(tile.width(), tile.height(), |dst| {
                dst.copy_from_slice(&data)
            }) {
                self.insert(&tile, bitmap);
            }
        }
    }
    // A miniature can reuse a larger rendering at the same angle after
    // hiding has released the original atlas. Always start with the largest
    // matching view, so the calendar flip never scales the previous frame.
    fn thumbnail(&self, c: &Canvas, t: &Tile) -> Option<Dib> {
        let Key(art, shadow, w, h, angle) = t.key;
        let (_, source) = self
            .entries
            .iter()
            .filter(|(k, _)| k.0 == art && k.1 == shadow && k.4 == angle && k.2 >= w && k.3 >= h)
            .max_by_key(|(_, d)| d.width * d.height)?;
        source.thumbnail(c.graphics()?.tiles(), t.width(), t.height())
    }
    pub(super) fn paint(
        &mut self,
        c: &Canvas,
        part: Part,
        sprites: &mut HashMap<Art, Sprite>,
        small: bool,
    ) {
        let id = part.0;
        for t in part.layers(c.s, &sprites[&id]) {
            if let Some(i) = self.entries.iter().position(|(k, _)| *k == t.key) {
                let entry = self.entries.remove(i).unwrap();
                entry.1.composite(c.dc, t.x, t.y);
                self.entries.push_front(entry);
                continue;
            }
            if small && sprites[&id].color.data.is_empty() {
                if let Some(dib) = self.thumbnail(c, &t) {
                    dib.composite(c.dc, t.x, t.y);
                    self.insert(&t, dib);
                    continue;
                }
            }
            // A warm show uses the device tiles. Reload the sheet only if
            // this scale, angle or size is absent.
            if sprites[&id].color.data.is_empty() {
                sprites.extend(Studio::sheet(id));
            }
            let Some(g) = c.graphics() else { continue };
            let mut ok = false;
            let bitmap = Dib::pixels(t.width(), t.height(), |pixels| {
                ok = t.render(g.tiles(), &sprites[&id], pixels);
            });
            if let Some(bitmap) = bitmap.filter(|_| ok) {
                bitmap.composite(c.dc, t.x, t.y);
                self.insert(&t, bitmap);
            }
        }
    }
}
