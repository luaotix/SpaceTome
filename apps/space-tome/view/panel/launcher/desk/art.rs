//! Only a visible object can request a decoded sheet. Cache transparent tiles
//! without any underlying wood, text or surrounding objects.
use super::super::super::buffer::Dib;
use super::super::{Box2, Canvas};
use space_theme::Raster;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
};
use windows_sys::Win32::Foundation::RECT;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    Tin,
    Cards,
    Calendar,
    Box,
    Seal,
    Album,
    Spread,
    Cup,
    Pencil,
    Tape,
    Lid,
    Cover,
    Tray,
    Paper,
    Index,
    Tool(usize),
    Sticker(usize),
    Toy(usize),
}

impl Art {
    pub fn collection(n: usize) -> Self {
        if n < 12 {
            Self::Sticker(n)
        } else {
            Self::Toy(n - 12)
        }
    }
    pub fn tool(slug: &str) -> Self {
        Self::Tool(match slug.trim_start_matches("spacetome:") {
            "notes" => 0,
            "layout" => 1,
            "jilu" => 2,
            "guide" | "input" | "hotkey" | "modes" => 3,
            "sound" => 4,
            "picker" | "color-studio" | "appearance" => 5,
            "monitor" | "network" | "state" | "traffic" | "display" => 7,
            "filters" | "snippets" | "snippets.new" | "snippets.favorites" => 8,
            "listening" => 9,
            "writing" => 10,
            "sites" | "adapter" => 11,
            "storage" => 12,
            "alerts" | "interval" => 14,
            "emoji" | "kaomoji" | "symbols" => 15,
            key if key.starts_with("clip") => 6,
            _ => 13,
        })
    }
}

struct Pixels {
    width: i32,
    height: i32,
    data: Vec<u8>,
}
mod tile;
pub use tile::Part;
use tile::Tiles;
struct Sprite {
    color: Pixels,
    shadow: Pixels,
    cutout: Vec<u64>,
}
impl Art {
    /// Use the exact same letterboxing for hit testing and rasterisation.
    fn fit(self, pixels: &Pixels, area: Box2) -> Box2 {
        let Box2(x, y, w, h) = area;
        if matches!(
            self,
            Self::Lid
                | Self::Cover
                | Self::Tray
                | Self::Paper
                | Self::Index
                | Self::Tape
                | Self::Spread
        ) {
            return area;
        }
        let scale = (w as f64 / pixels.width as f64).min(h as f64 / pixels.height as f64);
        let (width, height) = (
            (scale * pixels.width as f64).round() as i32,
            (scale * pixels.height as f64).round() as i32,
        );
        Box2(x + (w - width) / 2, y + (h - height) / 2, width, height)
    }
    /// A transparent corner of the top sticker must let the pointer through
    /// to another sticker beneath it. Leave a small tolerance at a cut edge.
    pub fn contains(self, area: Box2, angle: i16, x: i32, y: i32) -> bool {
        STUDIO.with(|cache| {
            let studio = cache.borrow();
            let Some(sprite) = studio.tiles.get(&self) else {
                return area.hit(x, y);
            };
            if sprite.cutout.is_empty() {
                return area.hit(x, y);
            }
            let src = &sprite.color;
            let Box2(left, top, w, h) = self.fit(src, area);
            let (sn, cs) = f64::from(angle).to_radians().sin_cos();
            let u = f64::from(x - left) + 0.5 - f64::from(w) / 2.;
            let v = f64::from(y - top) + 0.5 - f64::from(h) / 2.;
            let dx = u * cs + v * sn + f64::from(w) / 2.;
            let dy = v * cs - u * sn + f64::from(h) / 2.;
            [(0., 0.), (2., 0.), (-2., 0.), (0., 2.), (0., -2.)]
                .iter()
                .any(|(ox, oy)| {
                    let px = ((dx + ox) * f64::from(src.width) / f64::from(w)).floor() as i32;
                    let py = ((dy + oy) * f64::from(src.height) / f64::from(h)).floor() as i32;
                    if !(0..src.width).contains(&px) || !(0..src.height).contains(&py) {
                        return false;
                    }
                    let i = (py * src.width + px) as usize;
                    sprite.cutout[i / 64] & (1 << (i % 64)) != 0
                })
        })
    }
}
impl Sprite {
    fn load(src: &Raster, bounds: [usize; 4], ornament: bool) -> Self {
        let [x, y, right, bottom] = bounds;
        let w = right - x;
        let h = bottom - y;
        let mut color = Vec::with_capacity(w * h * 4);
        // Hit testing stays available with the full-size sheets dropped.
        let mut cutout = if ornament {
            vec![0; (w * h).div_ceil(64)]
        } else {
            Vec::new()
        };
        // A quarter-resolution silhouette with two softening passes. Share it
        // across DPI and elevation changes. Transparent gutters are discarded.
        let sw = w.div_ceil(4) + 12;
        let sh = h.div_ceil(4) + 12;
        let mut mask = vec![0u16; sw * sh];
        for row in 0..h {
            let first = ((y + row) * src.width + x) * 4;
            for (col, p) in src.data[first..first + w * 4].chunks_exact(4).enumerate() {
                let a = if p[3] < 9 { 0 } else { p[3] };
                if ornament && a >= 48 {
                    let i = row * w + col;
                    cutout[i / 64] |= 1 << (i % 64);
                }
                let channel = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
                color.extend([channel(p[2]), channel(p[1]), channel(p[0]), a]);
                mask[(row / 4 + 6) * sw + col / 4 + 6] += u16::from(a);
            }
        }
        for step in [1, sw, 1, sw] {
            let mut out = vec![0; mask.len()];
            for i in 2 * step..mask.len() - 2 * step {
                out[i] = (mask[i - 2 * step]
                    + mask[i - step]
                    + mask[i]
                    + mask[i + step]
                    + mask[i + 2 * step])
                    / 5;
            }
            mask = out;
        }
        let mut shadow = Vec::with_capacity(sw * sh * 4);
        for v in mask {
            let a = (v / 40) as u8;
            shadow.extend([a / 18, a / 9, a / 4, a]);
        }
        Self {
            cutout,
            color: Pixels {
                width: w as i32,
                height: h as i32,
                data: color,
            },
            shadow: Pixels {
                width: sw as i32,
                height: sh as i32,
                data: shadow,
            },
        }
    }
}

#[derive(Default)]
struct Studio {
    tiles: HashMap<Art, Sprite>,
    raster: Tiles,
    wood: Option<(usize, usize, Vec<u32>)>,
    boards: VecDeque<Dib>,
}
thread_local! {static STUDIO:RefCell<Studio>=RefCell::new(Studio::default());}
impl Studio {
    fn load(&mut self, id: Art) {
        self.tiles.extend(Self::sheet(id));
    }
    fn sheet(id: Art) -> HashMap<Art, Sprite> {
        use Art::*;
        let mut entries = HashMap::new();
        let mut sheet = |data: &'static [u8], tiles: &[(Art, [usize; 4])]| {
            let src = Raster::decode(data);
            assert_eq!(src.channels, 4);
            for &(key, bounds) in tiles {
                let ornament = matches!(key, Art::Toy(_) | Art::Sticker(_));
                entries.insert(key, Sprite::load(&src, bounds, ornament));
            }
        };
        match id {
            Cover => sheet(
                include_bytes!("cover.webp"),
                &[(Cover, [26, 123, 2146, 602])],
            ),
            Spread => sheet(
                include_bytes!("album.webp"),
                &[(Spread, [19, 40, 1685, 891])],
            ),
            Tin | Cards | Calendar | Box | Seal | Album | Cup | Pencil | Tape => sheet(
                include_bytes!("objects.webp"),
                &[
                    (Tin, [19, 146, 411, 341]),
                    (Cards, [453, 75, 799, 376]),
                    (Calendar, [870, 29, 1213, 387]),
                    (Box, [19, 499, 413, 793]),
                    (Seal, [498, 465, 751, 824]),
                    (Album, [848, 473, 1226, 810]),
                    (Cup, [94, 839, 340, 1237]),
                    (Pencil, [426, 1006, 810, 1089]),
                    (Tape, [840, 992, 1228, 1104]),
                ],
            ),
            Lid | Tray | Paper | Index => sheet(
                include_bytes!("paper.webp"),
                &[
                    (Lid, [20, 35, 1235, 326]),
                    (Tray, [13, 350, 1241, 669]),
                    (Paper, [17, 702, 1235, 928]),
                    (Index, [19, 955, 1236, 1220]),
                ],
            ),
            Tool(_) => sheet(
                include_bytes!("tools.webp"),
                &[
                    (Tool(0), [45, 56, 282, 302]),
                    (Tool(1), [363, 58, 604, 302]),
                    (Tool(2), [664, 51, 889, 320]),
                    (Tool(3), [944, 78, 1228, 282]),
                    (Tool(4), [22, 360, 293, 619]),
                    (Tool(5), [327, 366, 602, 619]),
                    (Tool(6), [658, 350, 892, 612]),
                    (Tool(7), [959, 351, 1215, 619]),
                    (Tool(8), [25, 675, 290, 910]),
                    (Tool(9), [339, 657, 600, 921]),
                    (Tool(10), [654, 666, 889, 917]),
                    (Tool(11), [979, 646, 1201, 933]),
                    (Tool(12), [40, 977, 281, 1220]),
                    (Tool(13), [346, 979, 576, 1223]),
                    (Tool(14), [657, 956, 882, 1234]),
                    (Tool(15), [950, 980, 1216, 1219]),
                ],
            ),
            Sticker(_) => sheet(
                include_bytes!("stickers.webp"),
                &[
                    (Sticker(0), [26, 64, 273, 273]),
                    (Sticker(1), [303, 62, 584, 269]),
                    (Sticker(2), [611, 53, 852, 281]),
                    (Sticker(3), [28, 333, 275, 564]),
                    (Sticker(4), [312, 330, 574, 576]),
                    (Sticker(5), [602, 333, 857, 582]),
                    (Sticker(6), [12, 639, 301, 843]),
                    (Sticker(7), [326, 616, 565, 849]),
                    (Sticker(8), [593, 625, 867, 862]),
                    (Sticker(9), [12, 907, 295, 1121]),
                    (Sticker(10), [320, 888, 561, 1139]),
                    (Sticker(11), [583, 912, 876, 1119]),
                ],
            ),
            Toy(_) => sheet(
                include_bytes!("toys.webp"),
                &[
                    (Toy(0), [95, 32, 453, 478]),
                    (Toy(1), [584, 68, 947, 460]),
                    (Toy(2), [1062, 44, 1467, 465]),
                    (Toy(3), [28, 583, 489, 941]),
                    (Toy(4), [515, 588, 1001, 944]),
                    (Toy(5), [1075, 509, 1457, 997]),
                ],
            ),
        }
        entries
    }
    fn paint_wood(&mut self, c: &Canvas, area: Box2) {
        use super::super::super::paint::raster;
        let r = area.rect(c.s);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        if let Some(index) = self
            .boards
            .iter()
            .position(|b| (b.width, b.height) == (w, h))
        {
            let board = self.boards.remove(index).unwrap();
            board.copy(c.dc, r.left, r.top);
            self.boards.push_front(board);
            return;
        }
        let (sw, sh, rgb) = self.wood.get_or_insert_with(|| {
            let src = space_theme::Finish::maple();
            let rgb = src
                .data
                .chunks_exact(src.channels)
                .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
                .collect();
            (src.width, src.height, rgb)
        });
        // Resampling the whole slab for each clipped hover costs more than
        // drawing the objects. Cache only unmarked wood at exact device sizes.
        const LIMIT: i64 = 6 * 1024 * 1024;
        let area_px = i64::from(w) * i64::from(h);
        if area_px <= LIMIT {
            while self.boards.len() >= 4
                || self
                    .boards
                    .iter()
                    .map(|b| i64::from(b.width) * i64::from(b.height))
                    .sum::<i64>()
                    + area_px
                    > LIMIT
            {
                self.boards.pop_back();
            }
            // Small gallery images benefit from HALFTONE's area filter.
            // Avoid its large intermediate surfaces for the main window.
            let board = if w as usize * 2 >= *sw && h as usize * 2 >= *sh {
                Dib::pixels(w, h, |out| {
                    space_theme::stretch_texture((*sw, *sh, rgb), (w as usize, h as usize, out))
                })
            } else {
                Dib::new(w, h).inspect(|board| {
                    board.halftone();
                    raster(
                        &Canvas::new(board.raw(), 1., false),
                        Box2(0, 0, w, h),
                        *sw,
                        *sh,
                        rgb,
                    );
                })
            };
            if let Some(board) = board {
                board.copy(c.dc, r.left, r.top);
                self.boards.push_front(board);
                return;
            }
        }
        raster(c, area, *sw, *sh, rgb)
    }

    fn background(
        &mut self,
        c: &Canvas,
        area: Box2,
        home: Option<&super::Arrangement>,
        parts: &[Part],
        unfolding: bool,
    ) {
        let missing = |id| {
            self.tiles
                .get(&id)
                .is_none_or(|tile| tile.color.data.is_empty())
        };
        let mut ids = Vec::new();
        if let Some(home) = home.filter(|_| !self.tiles.contains_key(&Art::Tin)) {
            let ornaments = || home.0.keys().filter_map(|p| p.decoration());
            ids.extend([Art::Tin, Art::Paper, Art::Tool(0)]);
            if ornaments().any(|n| n < 12) {
                ids.push(Art::Sticker(0));
            }
            if ornaments().any(|n| n >= 12) {
                ids.push(Art::Toy(0));
            }
            if unfolding {
                ids.push(Art::Cover);
            }
        } else if unfolding && missing(Art::Paper) && missing(Art::Cover) {
            // After a quick reopen the tray and the outer lid both need
            // decoding. Request the pair only for a visible moving lid.
            ids.extend([Art::Paper, Art::Cover]);
        } else {
            self.paint_wood(c, area);
            return;
        }
        ids.retain(|id| missing(*id));
        // Decode only the sheets visible on the opening desk. Workers own
        // plain pixels only. The UI thread prepares the wood concurrently,
        // then selects all bitmaps itself. No tasks survive this paint.
        let scale = c.s;
        let renderer = if parts.is_empty() {
            None
        } else {
            c.graphics().map(|g| g.tiles())
        };
        std::thread::scope(|scope| {
            let workers: Vec<_> = ids
                .into_iter()
                .filter_map(|id| {
                    std::thread::Builder::new()
                        .spawn_scoped(scope, move || {
                            let sheet = Self::sheet(id);
                            let ready = tile::prepare(scale, parts, &sheet, renderer);
                            (sheet, ready)
                        })
                        .ok()
                })
                .collect();
            self.paint_wood(c, area);
            for worker in workers {
                if let Ok((sheet, ready)) = worker.join() {
                    self.tiles.extend(sheet);
                    self.raster.install(ready);
                }
            }
            // On a resource-constrained system sprite() can still load a
            // missing sheet synchronously.
        });
    }
}

pub fn release() {
    STUDIO.with(|s| *s.borrow_mut() = Studio::default());
}

/// Keep at most 20 MiB of rendered tiles for a quick second show.
/// No edit text, dates, counts, app icons or other user content is cached.
pub fn park() -> bool {
    STUDIO.with(|cell| {
        let mut s = cell.borrow_mut();
        s.wood = None;
        for tile in s.tiles.values_mut() {
            tile.color.data = Vec::new();
            tile.shadow.data = Vec::new();
        }
        s.boards.truncate(1);
        let budget = 5 * 1024 * 1024;
        let wood = s
            .boards
            .front()
            .map_or(0, |dib| (dib.width * dib.height) as usize);
        if wood >= budget || s.raster.entries.is_empty() {
            *s = Studio::default();
            return false;
        }
        s.raster.trim(budget - wood, 64);
        true
    })
}

#[cfg(test)]
pub fn usage() -> (usize, usize, usize, usize) {
    STUDIO.with(|s| {
        let s = s.borrow();
        let source = s
            .tiles
            .values()
            .map(|t| t.color.data.len() + t.shadow.data.len())
            .sum::<usize>()
            + s.wood.as_ref().map_or(0, |(_, _, v)| 4 * v.len());
        let wood = s
            .boards
            .iter()
            .map(|dib| 4 * (dib.width * dib.height) as usize)
            .sum();
        (
            source,
            wood,
            4 * s.raster.pixels,
            s.boards.len() + s.raster.entries.len(),
        )
    })
}

pub fn cold() -> bool {
    STUDIO.with(|s| !s.borrow().tiles.contains_key(&Art::Tin))
}

pub fn wood(
    c: &Canvas,
    area: Box2,
    home: Option<&super::Arrangement>,
    parts: &[Part],
    unfolding: bool,
) {
    if c.visible(area) {
        STUDIO.with(|s| s.borrow_mut().background(c, area, home, parts, unfolding));
    }
}

pub fn sprite(c: &Canvas, id: Art, area: Box2, angle: i16, depth: i32) {
    draw(c, Part(id, area, angle, depth), false)
}

pub fn miniature(c: &Canvas, id: Art, area: Box2, angle: i16, depth: i32) {
    draw(c, Part(id, area, angle, depth), true)
}

fn draw(c: &Canvas, part: Part, small: bool) {
    let Part(id, area, ..) = part;
    let Box2(x, y, w, h) = area;
    if w <= 0 || h <= 0 || !c.visible(Box2(x - 32, y - 32, w + 64, h + 64)) {
        return;
    }
    STUDIO.with(|cache| {
        let mut studio = cache.borrow_mut();
        if !studio.tiles.contains_key(&id) {
            studio.load(id)
        }
        let Studio { tiles, raster, .. } = &mut *studio;
        raster.paint(c, part, tiles, small);
    })
}

#[test]
fn layers_have_cutouts_and_independent_shadows() {
    let mut studio = Studio::default();
    for key in [
        Art::Tin,
        Art::Cover,
        Art::Spread,
        Art::Paper,
        Art::Tool(0),
        Art::Sticker(0),
        Art::Toy(0),
    ] {
        studio.load(key);
    }
    assert_eq!(studio.tiles.len(), 49);
    for (id, t) in studio.tiles {
        let count = t.color.data.chunks_exact(4).filter(|p| p[3] > 210).count();
        assert!(count > t.color.data.len() / 24, "empty {id:?}");
        assert!(t.shadow.data.iter().any(|&n| n > 50));
        assert!(t.color.data[3] < 80, "nontransparent corner {id:?}");
    }
}
