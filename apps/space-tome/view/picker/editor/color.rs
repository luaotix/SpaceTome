//! The wheel keeps hue even when a channel becomes achromatic. RGB storage is sRGB8.
use std::f64::consts::PI;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Hsv(pub f64, pub f64, pub f64);
pub(super) const LABEL: [&str; 7] = ["HEX", "RGB", "HSV/HSB", "HSL", "CMYK", "HSI", "CIE Lab"];
fn pack(rgb: [f64; 3]) -> u32 {
    rgb.into_iter()
        .fold(0, |n, x| (n << 8) | (x.clamp(0., 1.) * 255.).round() as u32)
}
fn channels(rgb: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| ((rgb >> s) & 255) as f64 / 255.)
}
pub(super) fn ink(rgb: u32) -> u32 {
    let [_, y, _] = xyz(rgb);
    if y > 0.18 {
        0x080b0e
    } else {
        0xffffff
    }
}
pub(super) fn hex(rgb: u32, prefix: bool) -> String {
    if prefix {
        format!("#{rgb:06X}")
    } else {
        format!("{rgb:06X}")
    }
}
pub(super) fn number(x: f64) -> String {
    ((x * 100.).round() / 100. + 0.).to_string()
}
fn pc(x: f64) -> String {
    format!("{}%", number(100. * x))
}
impl Hsv {
    pub fn from(rgb: u32) -> Self {
        let [r, g, b] = channels(rgb);
        let v = r.max(g).max(b);
        let delta = v - r.min(g).min(b);
        if delta == 0. {
            return Self(0., 0., v);
        }
        let h = if v == r {
            (g - b) / delta
        } else if v == g {
            2. + (b - r) / delta
        } else {
            4. + (r - g) / delta
        };
        Self((60. * h).rem_euclid(360.), delta / v, v)
    }
    pub fn rgb(self) -> u32 {
        let Self(h, s, v) = self;
        let a = h.rem_euclid(360.) / 60.;
        let d = s * v;
        let x = d * (1. - (a % 2. - 1.).abs());
        pack(
            match a as u8 {
                0 => [d, x, 0.],
                1 => [x, d, 0.],
                2 => [0., d, x],
                3 => [0., x, d],
                4 => [x, 0., d],
                _ => [d, 0., x],
            }
            .map(|n| n + v - d),
        )
    }
    pub fn family(self) -> usize {
        let Self(h, s, v) = self;
        if v < 0.19 {
            return 9;
        }
        if s < 0.12 {
            return if v > 0.9 {
                7
            } else if v < 0.32 {
                9
            } else {
                8
            };
        }
        [15., 42., 68., 160., 198., 252., 330.]
            .iter()
            .position(|&x| h < x)
            .unwrap_or(0)
    }
    pub fn value(self, i: usize, prefix: bool) -> String {
        let Self(h, s, v) = self;
        let rgb = self.rgb();
        let [r, g, b] = channels(rgb);
        let triple = |h, s, v| format!("{}°, {}, {}", number(h), pc(s), pc(v));
        match i {
            0 => hex(rgb, prefix),
            1 => format!("{}, {}, {}", rgb >> 16, rgb >> 8 & 255, rgb & 255),
            2 => triple(h, s, v),
            3 => {
                let l = v * (1. - s / 2.);
                triple(
                    h,
                    if l == 0. || l == 1. {
                        0.
                    } else {
                        (v - l) / l.min(1. - l)
                    },
                    l,
                )
            }
            4 => {
                let m = r.max(g).max(b);
                let k = |x| if m == 0. { 0. } else { 1. - x / m };
                [k(r), k(g), k(b), 1. - m].map(pc).join(", ")
            }
            5 => {
                let a = (r + g + b) / 3.;
                let delta = (3f64.sqrt() * (g - b)).atan2(2. * r - g - b);
                triple(
                    if r == g && g == b {
                        h
                    } else {
                        delta.to_degrees().rem_euclid(360.)
                    },
                    if a == 0. {
                        0.
                    } else {
                        1. - r.min(g).min(b) / a
                    },
                    a,
                )
            }
            _ => {
                let [x, y, z] = xyz(rgb).map(|t| {
                    if t > (6f64 / 29.).powi(3) {
                        t.cbrt()
                    } else {
                        t * 841. / 108. + 4. / 29.
                    }
                });
                [116. * y - 16., 500. * (x - y), 200. * (y - z)]
                    .map(number)
                    .join(", ")
            }
        }
    }
}
// D65 white point, normalized XYZ.
fn xyz(rgb: u32) -> [f64; 3] {
    let [r, g, b] = channels(rgb).map(|x| {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    [
        (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047,
        0.2126729 * r + 0.7151522 * g + 0.072175 * b,
        (0.0193339 * r + 0.119192 * g + 0.9503041 * b) / 1.08883,
    ]
}
fn lab(l: f64, a: f64, b: f64) -> [f64; 3] {
    let y = (l + 16.) / 116.;
    let [x, y, z] = [y + a / 500., y, y - b / 200.].map(|n| {
        if n > 6. / 29. {
            n.powi(3)
        } else {
            (n - 4. / 29.) * 108. / 841.
        }
    });
    let (x, z) = (x * 0.95047, z * 1.08883);
    [
        3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
        -0.969266 * x + 1.8760108 * y + 0.041556 * z,
        0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
    ]
    .map(|n| {
        if n <= 0.0031308 {
            12.92 * n
        } else {
            1.055 * n.powf(1. / 2.4) - 0.055
        }
    })
}
fn hsi(h: f64, s: f64, i: f64) -> [f64; 3] {
    let a = (h % 120.).to_radians();
    let x = i * (1. + s * a.cos() / (PI / 3. - a).cos());
    let z = i * (1. - s);
    let y = 3. * i - x - z;
    match (h / 120.) as u8 % 3 {
        0 => [x, y, z],
        1 => [z, x, y],
        _ => [y, z, x],
    }
}
pub(super) fn parse(idx: usize, text: &str) -> Option<(Hsv, bool)> {
    let mut src = text.trim();
    if idx == 0 {
        let s = src.strip_prefix('#').unwrap_or(src);
        if !matches!(s.len(), 3 | 6) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(s, 16).ok()?;
        let n = if s.len() == 3 {
            ((n & 0xf00) << 8 | (n & 0xf0) << 4 | n & 15) * 17
        } else {
            n
        };
        return Some((Hsv::from(n), false));
    }
    if let Some((tag, rest)) = src.split_once('(') {
        if !["", "rgb", "hsv", "hsl", "cmyk", "hsi", "lab"]
            .get(idx)?
            .eq_ignore_ascii_case(tag)
            && !(idx == 2 && tag.eq_ignore_ascii_case("hsb"))
        {
            return None;
        }
        src = rest.strip_suffix(')')?.trim();
    }
    let parts = if src.contains([',', '，']) {
        src.split([',', '，']).map(str::trim).collect::<Vec<_>>()
    } else {
        src.split_whitespace().collect()
    };
    if parts.len() != if idx == 4 { 4 } else { 3 } {
        return None;
    }
    let mut a = [0.; 4];
    for (j, t) in parts.iter().enumerate() {
        let (lo, hi, unit) = match (idx, j) {
            (1, _) => (0., 255., ""),
            (6, 1 | 2) => (-128., 127., ""),
            (6, 0) => (0., 100., "%"),
            (2 | 3 | 5, 0) => (0., 360., "°"),
            _ => (0., 100., "%"),
        };
        let num = t.strip_suffix(unit).unwrap_or(t);
        if num.contains(['e', 'E']) {
            return None;
        }
        let x = num.parse::<f64>().ok()?;
        if !(lo..=hi).contains(&x) {
            return None;
        }
        a[j] = if hi == 100. && idx != 6 { x / 100. } else { x }
    }
    let [x, y, z, k] = a;
    let c = match idx {
        1 => [x, y, z].map(|n| n / 255.),
        2 => return Some((Hsv(x % 360., y, z), false)),
        3 => {
            let v = z + y * z.min(1. - z);
            return Some((
                Hsv(x % 360., if v == 0. { 0. } else { 2. * (1. - z / v) }, v),
                false,
            ));
        }
        4 => [x, y, z].map(|n| (1. - n) * (1. - k)),
        5 => hsi(x, y, z),
        6 => lab(x, y, z),
        _ => return None,
    };
    Some((
        Hsv::from(pack(c)),
        c.iter().any(|x| !(-0.0001..=1.0001).contains(x)),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_values() {
        for (i, t, n) in [
            (0, "#F00", 0xff0000),
            (1, "rgb(0, 255, 0)", 0xff00),
            (2, "HSB(240°, 100%, 100%)", 255),
            (3, "60 100 50", 0xffff00),
            (4, "0,100,0,0", 0xff00ff),
            (5, "0 100% 33.33%", 0xff0000),
            (6, "100,0,0", 0xffffff),
            (6, "53.24,80.09,67.2", 0xff0000),
        ] {
            assert_eq!(parse(i, t).unwrap().0.rgb(), n, "{t}");
        }
        for (i, t) in [
            (0, "#ab"),
            (1, "1,,2,3"),
            (2, "361,0,1"),
            (3, "-1 0 0"),
            (4, "0 0 0"),
            (5, "NaN 1 1"),
            (6, "50 128 0"),
        ] {
            assert!(parse(i, t).is_none());
        }
    }
    #[test]
    fn roundtrip() {
        for rgb in (0..=0xffffff)
            .step_by(9973)
            .chain([0, 0xffffff, 0x808080, 0x000001, 0x00f2b1])
        {
            let c = Hsv::from(rgb);
            for i in 0..7 {
                let t = c.value(i, true);
                let n = parse(i, &t).unwrap().0.rgb();
                assert_eq!(rgb, n, "{i} {t}");
            }
        }
    }
}
