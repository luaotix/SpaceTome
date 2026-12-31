//! Small CSS color subset used by the safe rich-text reader and the color
//! samples. Keep alpha separate from RGB until the actual card is known.
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub rgb: u32,
    pub alpha: u8,
}

impl Color {
    pub const fn solid(rgb: u32) -> Self {
        Self { rgb, alpha: 255 }
    }
    pub fn on(self, paper: u32) -> u32 {
        if self.alpha == 255 {
            self.rgb
        } else {
            space_theme::mix(paper, self.rgb, self.alpha as f64 / 255.)
        }
    }
    pub(super) fn over(self, parent: Option<Self>) -> Option<Self> {
        if self.alpha == 0 {
            return parent;
        }
        let Some(base) = parent.filter(|_| self.alpha < 255) else {
            return Some(self);
        };
        let a = self.alpha as f64;
        let coverage = a + base.alpha as f64 * (1. - a / 255.);
        Some(Self {
            rgb: space_theme::mix(base.rgb, self.rgb, a / coverage),
            alpha: coverage.round() as u8,
        })
    }
    // The optional fourth component is alpha at the end, including in #RGBA.
    fn hex(v: &str) -> Option<Self> {
        if !matches!(v.len(), 3 | 4 | 6 | 8) || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(v, 16).ok()?;
        let rgba = match v.len() {
            3 => n << 4 | 15,
            4 => n,
            6 => return Some(Self::solid(n)),
            _ => {
                return Some(Self {
                    rgb: n >> 8,
                    alpha: n as u8,
                })
            }
        };
        let nibble = |shift: u32| ((rgba >> shift) & 15) * 17;
        Some(Self {
            rgb: nibble(12) << 16 | nibble(8) << 8 | nibble(4),
            alpha: nibble(0) as u8,
        })
    }

    pub(super) fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if let Some(hex) = raw.strip_prefix('#') {
            return Self::hex(hex);
        }
        if let Some((name, args)) = raw.split_once('(') {
            if !name.eq_ignore_ascii_case("rgb") && !name.eq_ignore_ascii_case("rgba") {
                return None;
            }
            let mut args = args
                .strip_suffix(')')?
                .split([',', '/', ' ', '\t', '\r', '\n'])
                .filter(|v| !v.is_empty());
            let value = |v: &str, unit: f64| {
                let (v, max) = v.strip_suffix('%').map_or((v, unit), |p| (p, 100.));
                let x = v.parse::<f64>().ok()?;
                x.is_finite()
                    .then(|| ((x / max).clamp(0., 1.) * 255.).round() as u8)
            };
            let mut rgb = 0;
            for _ in 0..3 {
                rgb = rgb << 8 | u32::from(value(args.next()?, 255.)?);
            }
            let alpha = match args.next() {
                Some(v) => value(v, 1.)?,
                None => 255,
            };
            return args.next().is_none().then_some(Self { rgb, alpha });
        }
        if raw.eq_ignore_ascii_case("transparent") {
            return Some(Self { rgb: 0, alpha: 0 });
        }
        [
            ("red", 0xff0000),
            ("green", 0x008000),
            ("blue", 0xff),
            ("white", 0xffffff),
            ("black", 0),
            ("gray", 0x808080),
            ("grey", 0x808080),
            ("yellow", 0xffff00),
            ("orange", 0xffa500),
            ("purple", 0x800080),
        ]
        .into_iter()
        .find_map(|(name, rgb)| raw.eq_ignore_ascii_case(name).then_some(Self::solid(rgb)))
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06x}", self.rgb)?;
        if self.alpha != 255 {
            write!(f, "{:02x}", self.alpha)?;
        }
        Ok(())
    }
}

/// A swatch has no text position of its own. The renderer uses the byte
/// offset to insert it without changing the source, filtering or paste data.
pub fn samples(text: &str) -> impl Iterator<Item = (usize, Color)> + '_ {
    let word = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'#');
    text.match_indices('#').filter_map(move |(pos, _)| {
        if pos > 0 && (word(text.as_bytes()[pos - 1]) || text.as_bytes()[pos - 1] == b'/') {
            return None;
        }
        let tail = &text[pos + 1..];
        let n = tail
            .bytes()
            .take(9)
            .take_while(u8::is_ascii_hexdigit)
            .count();
        if n > 8 || tail.as_bytes().get(n).is_some_and(|&ch| word(ch)) {
            return None;
        }
        Color::hex(&tail[..n]).map(|v| (pos, v))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn css_formats_and_text_boundaries() {
        let colors: Vec<_> = samples("颜色 #aBc、#0000  #8cfA #123456 #A0B0C080\n#fff，#00f")
            .map(|(_, c)| (c.rgb, c.alpha))
            .collect();
        assert_eq!(
            colors,
            [
                (0xaabbcc, 255),
                (0, 0),
                (0x88ccff, 170),
                (0x123456, 255),
                (0xa0b0c0, 128),
                (0xffffff, 255),
                (255, 255)
            ]
        );
        for text in [
            "#1",
            "#12",
            "#22334",
            "#1234567",
            "#000000000",
            "#22AAX",
            "#123_4",
            "##fff",
            "name#DEC",
            "https://example.test/#abc",
            "#+00",
            "#f中",
            "abc#色",
        ] {
            assert_eq!(samples(text).count(), 0, "{text}");
        }
        assert_eq!(
            Color::parse("RGB(100% 0% 0% / 50%)"),
            Color::parse("#fF000080")
        );
        assert!(Color::parse("rgba(1,2,3,NaN)").is_none());
    }
    #[test]
    fn tint_uses_the_final_paper_and_roundtrips_alpha() {
        let tint = Color::parse("rgba(0, 0, 0, 0.03)").unwrap();
        assert_eq!((tint.alpha, tint.on(0xffffff)), (8, 0xf7f7f7));
        assert_eq!(Color::parse(&tint.to_string()), Some(tint));
        assert_eq!(
            tint.over(Some(Color::solid(0xffffff))),
            Some(Color::solid(0xf7f7f7))
        );
        assert_eq!(Color::parse("#1230").unwrap().over(Some(tint)), Some(tint));
    }
}
