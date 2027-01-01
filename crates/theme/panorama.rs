//! Shared, lazy, platform-independent artwork. All coordinates are in source pixels.

mod lake;
mod radiance;
mod snow;
mod surge;
pub use radiance::Exposure;

// One phase table for the crossing waves, with bounded memory.
fn phase_table() -> &'static [f32; 8192] {
    static TABLE: std::sync::OnceLock<[f32; 8192]> = std::sync::OnceLock::new();
    TABLE
        .get_or_init(|| std::array::from_fn(|i| (std::f32::consts::TAU * (i as f32 / 8192.)).sin()))
}

pub struct Panorama {
    kind: super::Art,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Panorama {
    pub(super) fn load(bytes: &'static [u8], kind: super::Art) -> Self {
        let image = super::Raster::decode(bytes);
        assert_eq!(image.channels, 3);
        let pixels = image
            .data
            .chunks_exact(3)
            .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
            .collect();
        Self {
            kind,
            width: image.width,
            height: image.height,
            pixels,
        }
    }

    /// Render directly into a cached device bitmap. The shoreline stays in
    /// the free space between groups even as pinned items add another row.
    pub fn paint(&self, view: Framing, w: usize, h: usize, out: &mut [u32]) {
        assert_eq!(out.len(), w * h);
        if self.kind == super::Art::Aurora {
            return self.fjord(view, w, out);
        }
        if self.kind == super::Art::Snow {
            return self.snow(view, w, out);
        }
        let scale = w as f64 / view.width as f64;
        let span = view.span as f64 * scale;
        let columns = axis(self.width, w, 0.75, view.center as f64 * scale, span, 0.122);
        let rows = axis(
            self.height,
            h,
            0.57,
            view.horizon as f64 * scale,
            span * self.height as f64 / self.width as f64,
            0.107,
        );
        // Let the sky deepen at the far edge, outside the native EDIT even
        // at maximum panel width. Vary the water tint with distance and depth.
        let mut atmosphere = Vec::with_capacity(w);
        for x in 0..w {
            let u = x as f64 / w as f64;
            let edge = ((u - 0.82) / 0.18).clamp(0., 1.);
            let sky = lerp(view.sky, 0xcbece3, (92. * edge * edge) as u32);
            atmosphere.push((
                sky,
                ((u - 0.1).max(0.) * 56.) as u32,
                ((u * 2.0).min(1.) * 21.) as u32 + 4,
            ));
        }
        for (y, (row, &(v, f))) in out.chunks_exact_mut(w).zip(rows.iter()).enumerate() {
            let logical = y as f64 / scale;
            if logical < view.clear as f64 {
                for (pixel, air) in row.iter_mut().zip(&atmosphere) {
                    *pixel = air.0;
                }
                continue;
            }
            let a = &self.pixels[v * self.width..];
            let b = &a[self.width..];
            let blend = if view.clear == 0 {
                256
            } else {
                let t =
                    ((logical - view.clear as f64) / (view.horizon as f64 * 0.26)).clamp(0., 1.);
                (256. * t * t * (3. - 2. * t)) as u32
            };
            let water = ((logical - view.horizon as f64)
                / (view.height - view.horizon).max(1) as f64)
                .clamp(0., 1.);
            let depth = (water * 256.) as u32;
            for (x, (pixel, &(u, g))) in row.iter_mut().zip(columns.iter()).enumerate() {
                let p = lerp(lerp(a[u], a[u + 1], g), lerp(b[u], b[u + 1], g), f);
                let (sky, tint, falloff) = atmosphere[x];
                // Glaze the picture in the same light as the surrounding UI.
                // Retain the tree silhouettes and the narrow highlights on the lake.
                let p = lerp(p, 0xcededb, 23);
                let p = if depth > 0 {
                    let lake = lerp(p, 0xe0eee8, tint * depth / 256);
                    lerp(lake, 0xac9693, depth * falloff / 256)
                } else {
                    p
                };
                *pixel = if blend < 256 { lerp(sky, p, blend) } else { p };
            }
        }
    }

    /// Centre the island in the free part of the heading. The headland and
    /// lighthouse stay at the same scale on both axes. Only the distant
    /// mountains at the sides expand to fill the wider layouts.
    fn snow(&self, frame: Framing, w: usize, out: &mut [u32]) {
        let dpi = w as f64 / frame.width as f64;
        let span = frame.span as f64 * dpi;
        let columns = axis(
            self.width,
            w,
            snow::ANCHOR,
            frame.center as f64 * dpi,
            span,
            0.12,
        );
        let shore = frame.horizon as f64;
        let clear = frame.clear as f64;
        // Keep the top of the tower inside the gap above the first pin.
        let waterline = snow::waterline(frame);
        let height = frame.span as f64 * self.height as f64 / self.width as f64;
        // The panorama is a layer over the same mesh as the rest of the
        // suite. It must not replace the lower half with a flat colour.
        let columns: Vec<_> = columns
            .into_iter()
            .enumerate()
            .map(|(x, (u, g))| {
                let t = (x as f64 + 0.5) * 4. / w as f64;
                let edge = ((u as f64 / self.width as f64 - 0.55).abs() - 0.28).max(0.);
                (
                    u,
                    g,
                    t as usize,
                    (t.fract() * 256.) as u32,
                    1. - (edge * 3.).min(0.68),
                )
            })
            .collect();
        for (y, row) in out.chunks_exact_mut(w).enumerate() {
            let pos = (y as f64 + 0.5) / dpi;
            if pos < clear {
                row.fill(frame.sky);
                continue;
            }
            let depth = (pos - waterline) / height;
            let source = (snow::SHORE + depth) * self.height as f64;
            let (v, f) = sample(source, self.height);
            let a = &self.pixels[v * self.width..];
            let b = &a[self.width..];
            // Uninterrupted sky behind the native input. Quiet the ridge
            // behind recent captions, and let the lake end in snow grey.
            let sky = ((pos - clear) / (shore - clear).max(1.)).clamp(0., 1.);
            let ridge = ((-depth - 0.11) * 7.).clamp(0., 1.);
            let lake = ((depth - 0.035) * 3.1).clamp(0., 1.);
            let mesh = super::palette::NORD_LIGHT
                .surface_row(
                    (pos - clear) / (frame.height as f64 - clear).max(1.),
                    frame.height,
                )
                .unwrap();
            let opacity = (sky * 1.55).min(1.) * (1. - ridge * 0.77) * (1. - lake);
            for (pixel, &(u, g, i, t, veil)) in row.iter_mut().zip(&columns) {
                let base = lerp(mesh[i], mesh[i + 1], t);
                *pixel = if opacity > 0. {
                    let color = lerp(lerp(a[u], a[u + 1], g), lerp(b[u], b[u + 1], g), f);
                    let frost = lerp(0x4f7599, color, 198);
                    lerp(base, frost, (opacity * veil * 256.) as u32)
                } else {
                    base
                };
            }
        }
    }

    /// A single uniform camera scale preserves the filaments, boathouse
    /// and reflected light. Move the camera for "more" instead of stretching
    /// the edge. Additional rows reveal more water, never a taller sky.
    fn fjord(&self, frame: Framing, w: usize, out: &mut [u32]) {
        let radiance::Camera {
            dpi,
            left,
            top,
            scale,
        } = radiance::Camera::new(self, frame, w);
        let column: Vec<_> = (0..w)
            .map(|x| sample(left + (x as f64 + 0.5) / scale - 0.5, self.width))
            .collect();
        // The text cue in the upper left and the first row's captions
        // always sit over quiet sky. Keep the central folds almost unfiltered.
        let compact = frame.horizon < 140 && frame.clear >= 60;
        let veils: Vec<_> = (0..w)
            .map(|x| {
                let u = x as f64 / w as f64;
                let cue = ((0.47 - u) * 6.).clamp(0., 1.);
                let tools = ((u - 0.70) * 10.).clamp(0., 1.);
                (if compact { 84. } else { 16. }, 62. * cue + 74. * tools)
            })
            .collect();
        for (y, row) in out.chunks_exact_mut(w).enumerate() {
            let source = top + (y as f64 + 0.5) / scale - 0.5;
            let (v, f) = sample(source, self.height);
            let a = &self.pixels[v * self.width..];
            let b = &a[self.width..];
            let pos = (y as f64 + 0.5) / dpi;
            let caption = (1. - ((pos - (frame.horizon - 56) as f64) / 29.).abs()).max(0.);
            let shade = if frame.clear >= 60 && !compact {
                (caption * 86.) as u32
            } else {
                0
            };
            let sky = ((frame.horizon as f64 - pos - 30.) / 34.).clamp(0., 1.);
            let controls = ((frame.clear as f64 + 28. - pos) / 34.).clamp(0., 1.);
            // The reflection grazes the pinned row. Taper it before the
            // label baseline and keep the horizon and the lantern intact.
            let water = ((pos - frame.horizon as f64 - 14.) / 31.).clamp(0., 1.)
                * ((frame.horizon as f64 + 155. - pos) / 55.).clamp(0., 1.);
            let water = (water * 65.) as u32;
            // A very tall view may end beyond the original water. Finish
            // the reflection in deep ink before reaching the last scanline.
            let edge = ((source / self.height as f64 - 0.87) / 0.13).clamp(0., 1.);
            let fade = (edge * edge * 256.) as u32;
            for (x, (pixel, &(u, g))) in row.iter_mut().zip(&column).enumerate() {
                let p = lerp(lerp(a[u], a[u + 1], g), lerp(b[u], b[u + 1], g), f);
                *pixel = if sky > 0. {
                    let (base, edge) = veils[x];
                    lerp(
                        p,
                        frame.sky,
                        (sky * (base + shade as f64 + controls * edge)) as u32,
                    )
                } else if water != 0 {
                    lerp(lerp(p, frame.sky, water), 0x0e2538, fade)
                } else if fade != 0 {
                    lerp(p, 0x0e2538, fade)
                } else {
                    p
                };
            }
        }
    }
}

fn sample(s: f64, size: usize) -> (usize, u32) {
    let s = s.clamp(0., (size - 1) as f64);
    let p = (s as usize).min(size - 2);
    (p, ((s - p as f64) * 256.) as u32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framing {
    pub width: i32,
    pub height: i32,
    pub center: i32,
    pub horizon: i32,
    pub span: i32,
    pub clear: i32,
    pub sky: u32,
}

fn lerp(a: u32, b: u32, t: u32) -> u32 {
    let channel =
        |mask: u32| (((a & mask) * (256 - t) + (b & mask) * t + ((mask / 255) * 128)) >> 8) & mask;
    channel(0xff00ff) | channel(0x00ff00)
}

/// Resample an opaque material directly into a device bitmap. Keep the
/// same pixel-centre convention as the scene renderer, without its tints.
pub fn stretch_texture(src: (usize, usize, &[u32]), dst: (usize, usize, &mut [u32])) {
    resample(src, dst, |pixel| pixel, lerp);
}

/// Interpolate premultiplied BGRA together so moving edges cannot pick up
/// a matte. Process red/blue and alpha/green in pairs of 16-bit lanes.
pub fn stretch_layer(src: (usize, usize, &[u8]), dst: (usize, usize, &mut [u32])) {
    let (pixels, left) = src.2.as_chunks::<4>();
    assert!(left.is_empty());
    let mix = |a: u32, b: u32, t: u32| {
        let pair = |x: u32, y: u32| {
            (((x & 0xff00ff) * (256 - t) + (y & 0xff00ff) * t + 0x800080) >> 8) & 0xff00ff
        };
        pair(a, b) | (pair(a >> 8, b >> 8) << 8)
    };
    resample((src.0, src.1, pixels), dst, u32::from_le_bytes, mix);
}

fn resample<T: Copy>(
    src: (usize, usize, &[T]),
    dst: (usize, usize, &mut [u32]),
    pixel: impl Fn(T) -> u32,
    mix: impl Fn(u32, u32, u32) -> u32,
) {
    let (sw, sh, pixels) = src;
    let (w, h, out) = dst;
    assert!(sw >= 2 && sh >= 2 && w > 0 && h > 0);
    assert_eq!(sw.checked_mul(sh), Some(pixels.len()));
    assert_eq!(w.checked_mul(h), Some(out.len()));
    let step = |n, m| (0..m).map(move |i| sample((i as f64 + 0.5) * n as f64 / m as f64 - 0.5, n));
    let cols: Vec<_> = step(sw, w).collect();
    for (row, (y, fy)) in out.chunks_exact_mut(w).zip(step(sh, h)) {
        let a = &pixels[y * sw..];
        let b = &a[sw..];
        for (px, &(x, fx)) in row.iter_mut().zip(&cols) {
            let blend = |row: &[T]| mix(pixel(row[x]), pixel(row[x + 1]), fx);
            *px = mix(blend(a), blend(b), fy);
        }
    }
}

/// Only the margins are elastic. The centre interval preserves the scale
/// of the original drawing. Store one bilinear sample and weight per column.
fn axis(src: usize, dst: usize, focus: f64, at: f64, span: f64, radius: f64) -> Vec<(usize, u32)> {
    let left = at - radius * span;
    let right = at + radius * span;
    (0..dst)
        .map(|i| {
            let x = i as f64 + 0.5;
            let t = if x < left {
                x / left * (focus - radius)
            } else if x > right {
                focus + radius + (x - right) / (dst as f64 - right) * (1. - focus - radius)
            } else {
                focus + (x - at) / span
            };
            sample(t * src as f64 - 0.5, src)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_aligns_corners_and_centres() {
        let src = (2, 2, &[0x010101, 0xf10101, 0x01f101, 0x0101f1][..]);
        let mut dst = [0; 9];
        stretch_texture(src, (3, 3, &mut dst));
        assert_eq!([dst[0], dst[2], dst[6], dst[8]], src.2);
        assert_eq!(dst[4], 0x3d3d3d);
        let mut same = [0; 4];
        stretch_texture(src, (2, 2, &mut same));
        assert_eq!(same, src.2);
    }

    #[test]
    fn lid_edges_keep_their_alpha_through_the_hinge() {
        let src = [0x00000000u32, 0xffff8143, 0x80028061, 0x00000000];
        let src = src.map(u32::to_le_bytes);
        let mut row = [0; 3];
        stretch_layer((2, 2, src.as_flattened()), (3, 1, &mut row));
        assert_eq!(row, [0x40014031, 0x6041412a, 0x80804122]);
        for n in row {
            let [a, r, g, b] = n.to_be_bytes();
            assert!(r <= a && g <= a && b <= a);
        }
    }

    #[test]
    fn crest_crosses_sky_and_water_without_touching_controls() {
        let image = crate::Art::Aurora.panorama().unwrap();
        let view = Framing {
            width: 828,
            height: 434,
            horizon: 248,
            center: 621,
            span: 758,
            clear: 68,
            sky: 0x142d43,
        };
        let (w, h) = (view.width as usize, view.height as usize);
        let mut original = vec![0; w * h];
        image.paint(view, w, h, &mut original);
        assert_eq!(image.opening_count(), 4);
        let mut openings = vec![];
        for index in 0..image.opening_count() {
            let fields = image.exposures(view, view.width, view.height, index, 0);
            assert_eq!(fields.len(), 3);
            for mut field in fields {
                let [l, t, r, b] = field.bounds.map(|n| n as usize);
                assert!(t >= view.clear as usize && b <= h && r <= w);
                let mut base = Vec::new();
                for y in t..b {
                    base.extend_from_slice(&original[y * w + l..y * w + r]);
                }
                for p in base.iter_mut().step_by(29) {
                    *p |= 1 << 31;
                }
                let cadence = field.cadence;
                let mut sample = |ms, level| {
                    let mut output = vec![0x102030; base.len()];
                    field.paint(ms, level, r - l, &base, &mut output);
                    assert!(output.iter().step_by(29).all(|&p| p == 0x102030));
                    assert!(output.iter().all(|&p| p <= 0xffffff));
                    output
                };
                let mut energy = |ms| {
                    let a = sample(ms, 1);
                    let b = sample(ms + 125, 1);
                    let delta: u64 = a
                        .iter()
                        .zip(&b)
                        .map(|(&x, &y)| u64::from(((x >> 8) as u8).abs_diff((y >> 8) as u8)))
                        .sum();
                    delta as f64 / a.len() as f64
                };
                let (start, crest, quiet, next) =
                    (energy(0), energy(990), energy(4365), energy(9030));
                println!(
                    "WAVE y={t} index={index} opening={start:.3} peak={crest:.3} rest={quiet:.3} return={next:.3}"
                );
                if b < view.horizon as usize - 30 {
                    let a = sample(0, 1);
                    let b = sample(500, 1);
                    let early = sample(250, 1);
                    let diff =
                        |a: u32, b: u32| i32::from((b >> 8) as u8) - i32::from((a >> 8) as u8);
                    let changes = |frame: &[u32], predicate: fn(i32) -> bool| {
                        a.iter()
                            .zip(frame)
                            .filter(|(x, y)| predicate(diff(**x, **y)))
                            .count()
                    };
                    let early = changes(&early, |v| v.abs() >= 6);
                    let rise = changes(&b, |v| v >= 8);
                    let fall = changes(&b, |v| v <= -8);
                    println!("GLANCE {index} early={early} rise={rise} fall={fall}");
                    assert!(early.min(rise).min(fall) > w * h / 300);
                    assert!(cadence(990) < cadence(4365));
                    openings.push(b);
                    assert!(crest > 2.0 * quiet && crest > 1.4 * start && next > 1.5 * quiet);
                } else if t > view.horizon as usize {
                    assert!(quiet > 0.3 && crest > quiet);
                }
                assert!(sample(990, 1) != sample(990, 2));
                assert!(sample(0, 1) == sample(0, 1));
            }
        }
        for (i, frame) in openings.iter().enumerate() {
            for other in &openings[..i] {
                let difference = frame
                    .iter()
                    .zip(other)
                    .filter(|(x, y)| ((**x >> 8) as u8).abs_diff((**y >> 8) as u8) >= 8)
                    .count();
                assert!(
                    difference > frame.len() / 20,
                    "indistinct openings {difference}"
                );
            }
        }
    }

    #[test]
    fn panorama_places_the_shore_in_the_open_gutter() {
        let mut count = 0;
        for theme in crate::available() {
            let Some(art) = theme.palette.art.panorama() else {
                continue;
            };
            count += 1;
            assert_eq!(art.pixels.len(), art.width * art.height);
            for (width, height, horizon, center, span) in [
                (630, 232, 104, 389, 460),
                (828, 434, 248, 621, 758),
                (1116, 482, 248, 837, 758),
                (630, 376, 248, 404, 617),
            ] {
                let view = Framing {
                    width,
                    height,
                    horizon,
                    center,
                    span,
                    clear: 68,
                    sky: theme.palette.sky(),
                };
                let mut pixels = vec![0; (width * height) as usize];
                art.paint(view, width as usize, height as usize, &mut pixels);
                if art.kind == crate::Art::Snow {
                    assert_eq!(art.opening_count(), snow::OPENINGS);
                    assert!(pixels[..(view.clear * width) as usize]
                        .iter()
                        .all(|&p| p == view.sky));
                    // The slate cap of the lighthouse is the darkest part
                    // of this pale picture, between the caption and pins.
                    let (pos, _) = pixels
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, p)| **p >> 16)
                        .unwrap();
                    let (x, y) = (pos as i32 % width, pos as i32 / width);
                    assert!(
                        (x - center).abs() < span / 24 && (horizon - 32..horizon).contains(&y),
                        "lighthouse at {x}, {y} for {view:?}"
                    );
                    continue;
                }
                if art.kind == crate::Art::Aurora {
                    // The light that identifies the island must stay above
                    // the shore and out of the two rows of applications.
                    let gold = pixels
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| {
                            let r = **p >> 16;
                            r > 174 && r > (**p & 255) + 45
                        })
                        .map(|(i, _)| (i as i32 % width, i as i32 / width))
                        .collect::<Vec<_>>();
                    assert!(gold
                        .iter()
                        .any(|&(x, y)| (x - center).abs() < width / 40 && y < horizon));
                    assert!(gold
                        .iter()
                        .all(|&(x, y)| (x - center).abs() < width / 15 && y > horizon - 40));
                    continue;
                }
                let mut trees = 0;
                for (i, pixel) in pixels.iter().enumerate() {
                    let (x, y) = (i as i32 % width, i as i32 / width);
                    if y < view.clear && x < width * 82 / 100 {
                        assert_eq!(*pixel, view.sky);
                    }
                    if (pixel >> 8) & 255 < 150 {
                        trees += 1;
                        assert!(
                            (x - center).abs() < span / 9 && (y - horizon).abs() <= span / 19 + 1
                        );
                    }
                }
                assert!(trees > 12);
            }
        }
        assert!(count > 0);
    }
}
