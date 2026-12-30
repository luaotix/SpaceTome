use super::{Art, Material};

/// Surface colours sampled at five evenly spaced x positions. The y stops
/// are in thousandths of the window height so short controls and tall panels
/// share the same soft falloff without starting a new gradient in each card.
type Stops = &'static [(u16, [u32; 5])];
/// Surface stops, light ribbon, mist and refracted light. The renderer
/// only receives colours and amplitudes, never theme or module IDs.
pub type Mesh = (Stops, Option<[u32; 3]>, Option<[u8; 3]>, Option<[u8; 3]>);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glaze {
    pub regular: Stops,
    pub popup: Stops,
    pub compact: Stops,
    pub light: Option<[u32; 3]>,
    pub mist: Option<[u8; 3]>,
    pub ice: Option<[u8; 3]>,
}

// Smaller panels need more room for the colour at the lower edge. The
// title area and both endpoints stay fixed, including on one-line notices.
const fn lift<const N: usize>(
    mut stops: [(u16, [u32; 5]); N],
    percent: u32,
) -> [(u16, [u32; 5]); N] {
    let mut i = 0;
    while i < N {
        let pos = stops[i].0 as u32;
        if pos > 500 {
            let t = (pos - 500) * 2;
            let k = (t * t / 1000) * percent / 100;
            stops[i].0 = (pos - (1000 - pos) * k / 1000) as u16;
        }
        i += 1;
    }
    stops
}
const CELADON: [(u16, [u32; 5]); 11] = [
    (0, [0xf8f8f2; 5]),
    (45, [0xf8f8f2; 5]),
    (160, [0xf3f8f1, 0xf4f8f2, 0xf4f8f2, 0xf3f8f1, 0xf2f7f0]),
    (360, [0xeff8f0, 0xf1f9f2, 0xf0f9f2, 0xeff8f1, 0xedf7ee]),
    (640, [0xedf8ef, 0xeff8f1, 0xeff8f1, 0xecf7ef, 0xe9f6ed]),
    (808, [0xeaf7ed, 0xecf7f0, 0xeff8f1, 0xeaf6ee, 0xe2f4eb]),
    (892, [0xe6f5eb, 0xe9f6ee, 0xebf7f0, 0xe3f4eb, 0xd9f1e5]),
    (930, [0xe3f4e9, 0xe7f5ed, 0xe5f5ec, 0xdcf2e8, 0xcfeee2]),
    (964, [0xdaf1e5, 0xdcf2e7, 0xd9f1e6, 0xccece1, 0xc0e8dc]),
    (987, [0xcdecde, 0xceecdf, 0xc6eadc, 0xb5e4d8, 0xa3dfd3]),
    (1000, [0xc4eada, 0xc1e9d9, 0xb8e5d7, 0xa7e0d3, 0x93dacc]),
];

// Calm top for native inputs, deep blue through the reading area. The
// reflected light is drawn only at the foot of the entire window.
const POLAR: [(u16, [u32; 5]); 8] = [
    (0, [0x101e30; 5]),
    (45, [0x101e30; 5]),
    (195, [0x112337, 0x12273b, 0x13293e, 0x13283e, 0x12263b]),
    (410, [0x13283c, 0x142d43, 0x153048, 0x17334a, 0x19354e]),
    (640, [0x11253a, 0x142c42, 0x16334b, 0x193a51, 0x1b3853]),
    (810, [0x102337, 0x142d42, 0x18354e, 0x193850, 0x1c3653]),
    (942, [0x102337, 0x132d43, 0x19374f, 0x1c3d56, 0x223f64]),
    (1000, [0x132a40, 0x153449, 0x1a4055, 0x1c465b, 0x243f68]),
];

// Cold slate at the top, diffuse light above the centre and a teal
// reflection on the lower right. Even the brightest area stays below Nord 5.
const SNOW: [(u16, [u32; 5]); 12] = [
    (0, [0xbfcfe0; 5]),
    (38, [0xbfcfe0; 5]),
    (116, [0xc1d0e1, 0xc6d4e4, 0xc9d7e6, 0xc6d7e6, 0xbfd4e3]),
    (260, [0xc9d4e4, 0xd1dbea, 0xd6e0ec, 0xd4e2ec, 0xc9dfea]),
    (424, [0xd1d9e7, 0xd9dfe9, 0xd9e2ec, 0xd3e1eb, 0xc6dce7]),
    (582, [0xd0d9e7, 0xd4ddea, 0xd1deea, 0xcadae7, 0xbfd5e3]),
    (722, [0xc7d3e4, 0xcad8e7, 0xccdce8, 0xc5dbe6, 0xbfd9e2]),
    (812, [0xc0cfe1, 0xc6d6e6, 0xcadbe7, 0xc6dce5, 0xb9d5df]),
    (894, [0xbccce0, 0xc5d4e5, 0xc9dce7, 0xbdd6e1, 0xb0cddc]),
    (939, [0xbacbdf, 0xc2d4e5, 0xc1d9e5, 0xb9d4df, 0xadcbdb]),
    (976, [0xb5c7dd, 0xbacae1, 0xbad3e3, 0xb6d2de, 0xb2cfdc]),
    (1000, [0xb0c3da, 0xb6c9df, 0xb2ccde, 0xb0cedc, 0xa9c5d9]),
];

/// State and chart colours belong to the theme, independent of its artwork.
/// Legacy light palettes may retain individual controls' light alert colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Accents {
    on_accent: u32,
    warning: Option<u32>,
    danger: Option<u32>,
    active: u32,
    meter_mid: u32,
    series: [u32; 2],
    groups: [u32; 6],
}
const LIGHT: Accents = Accents {
    on_accent: 0xffffff,
    warning: None,
    danger: None,
    active: 0x087552,
    meter_mid: 0x749c2e,
    series: [0x095e55, 0x405f80],
    groups: [0x91c3ff, 0x89e1d6, 0xc6a9ff, 0xf0c78a, 0xeb9eac, 0x9bddab],
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    accents: &'static Accents,
    pub(super) glaze: Option<Glaze>,
    pub dark: bool,
    pub art: Art,
    pub material: Material,
    pub paper: u32,
    pub bar: u32,
    pub rim: u32,
    pub ink: u32,
    pub field: u32,
    pub soft: u32,
    pub accent: u32,
    pub strong: u32,
    pub line: u32,
    pub even: u32,
    pub selected: u32,
    pub hover: u32,
    pub settings: u32,
    pub card: u32,
    pub blue: u32,
}
impl Palette {
    /// Flat content groups expose the same uninterrupted window background.
    pub fn continuous(self) -> bool {
        self.glaze.is_some()
    }
    pub fn surface(self, height: i32) -> Option<Mesh> {
        self.glaze.map(|g| {
            (
                match height {
                    ..=235 => g.compact,
                    236..=400 => g.popup,
                    _ => g.regular,
                },
                g.light,
                g.mist,
                g.ice,
            )
        })
    }
    /// A scanline for software-rendered charts sharing a native window surface.
    pub fn scanline(self, y: f64, width: usize, height: i32) -> Option<impl Iterator<Item = u32>> {
        let row = self.surface_row(y, height)?;
        Some((0..width).map(move |x| {
            let u = (x as f64 + 0.5) * 4. / width as f64;
            let i = u as usize;
            mix(row[i], row[i + 1], u - i as f64)
        }))
    }
    pub(super) fn surface_row(self, y: f64, height: i32) -> Option<[u32; 5]> {
        let (stops, ..) = self.surface(height)?;
        let pos = y.clamp(0., 1.) * 1000.;
        let i = stops
            .partition_point(|s| f64::from(s.0) < pos)
            .clamp(1, stops.len() - 1);
        let (a, top) = stops[i - 1];
        let (b, bottom) = stops[i];
        let v = (pos - f64::from(a)) / f64::from(b - a);
        Some(std::array::from_fn(|k| mix(top[k], bottom[k], v)))
    }
    pub fn sky(self) -> u32 {
        match self.art {
            Art::Lake => 0xebf7f3,
            _ => self.bar,
        }
    }
    pub fn on_accent(self) -> u32 {
        self.accents.on_accent
    }
    pub fn warning(self, light: u32) -> u32 {
        self.accents.warning.unwrap_or(light)
    }
    pub fn danger(self, light: u32) -> u32 {
        self.accents.danger.unwrap_or(light)
    }
    pub fn raised(self) -> u32 {
        if self.dark {
            0x29465e
        } else {
            self.on_accent()
        }
    }
}
pub(super) const SENYU: Palette = Palette {
    glaze: Some(Glaze {
        regular: &CELADON,
        popup: &lift(CELADON, 54),
        compact: &lift(CELADON, 115),
        light: None,
        mist: Some([34, 19, 26]),
        ice: None,
    }),
    accents: &Accents {
        on_accent: 0xffffff,
        warning: Some(0x854d12),
        danger: Some(0xac353b),
        active: 0x005c44,
        meter_mid: 0x53792a,
        series: [0x00765b, 0x12609a],
        groups: [0x087761, 0x24658f, 0x886020, 0x746093, 0x9c5051, 0x426e39],
    },
    art: Art::Lake,
    material: Material::Solid,
    dark: false,
    paper: 0xeff8f1,
    bar: 0xf8f8f2,
    ink: 0x0a2a2b,
    soft: 0x254842,
    accent: 0x006a52,
    strong: 0x005347,
    line: 0xc2e1d4,
    rim: 0x8cc7b6,
    even: 0xe4f4eb,
    selected: 0xbce7d6,
    hover: 0xd9f2e6,
    field: 0xf8fcf7,
    settings: 0xf1f9f2,
    card: 0xf7fbf5,
    blue: 0x125d8f,
};
pub(super) const NORD: Palette = Palette {
    glaze: Some(Glaze {
        regular: &POLAR,
        popup: &lift(POLAR, 38),
        compact: &lift(POLAR, 70),
        light: Some([0x8bffdf, 0x52d5e3, 0x92acff]),
        mist: None,
        ice: None,
    }),
    accents: &Accents {
        on_accent: 0x102237,
        warning: Some(0xffcd87),
        danger: Some(0xff9d94),
        active: 0x92f3db,
        meter_mid: 0xc7e8a0,
        series: [0x8cead5, 0xafc8ff],
        groups: [0x9acaff, 0x90e8de, 0xc7b8ff, 0xf3cb91, 0xffa4b5, 0xa7e4b6],
    },
    art: Art::Aurora,
    material: Material::Solid,
    dark: true,
    paper: 0x142d43,
    bar: 0x101e30,
    ink: 0xf1f6ff,
    soft: 0xc4d9ee,
    accent: 0x97e0ef,
    strong: 0xacf4f5,
    line: 0x446780,
    rim: 0x79a3bd,
    even: 0x1d3a53,
    selected: 0x294e67,
    hover: 0x22435b,
    field: 0x102337,
    settings: 0x11283d,
    card: 0x182f45,
    blue: 0xaeccff,
};
pub(super) const NORD_LIGHT: Palette = Palette {
    glaze: Some(Glaze {
        regular: &SNOW,
        popup: &lift(SNOW, 38),
        compact: &lift(SNOW, 70),
        light: None,
        mist: None,
        ice: Some([13, 9, 6]),
    }),
    accents: &Accents {
        on_accent: 0xe5edf5,
        warning: Some(0x6a3d08),
        danger: Some(0x782b41),
        active: 0x105054,
        meter_mid: 0x576e3c,
        series: [0x105054, 0x30467b],
        groups: [0x214a6d, 0x105054, 0x5e3a6e, 0x6a3d08, 0x782b41, 0x3b4d25],
    },
    art: Art::Snow,
    material: Material::Solid,
    dark: false,
    paper: 0xd2deea,
    bar: 0xbfcfe0,
    ink: 0x202d40,
    soft: 0x34485f,
    accent: 0x244b6b,
    strong: 0x1f4566,
    line: 0xa2b6cc,
    rim: 0x708ba8,
    even: 0xc5d4e4,
    selected: 0xacc9e1,
    hover: 0xbdd5e7,
    field: 0xe1e9f1,
    settings: 0xcbd9e8,
    card: 0xdce5ef,
    blue: 0x30467b,
};
pub(super) const GLASS: Palette = Palette {
    glaze: None,
    accents: &Accents {
        series: [0x066d73, 0x5157ab],
        ..LIGHT
    },
    art: Art::Frost,
    material: Material::Frosted,
    dark: false,
    paper: 0xeaf1fc,
    bar: 0xf6f9ff,
    ink: 0x142c4e,
    soft: 0x455e81,
    accent: 0x325ca9,
    strong: 0x2d5198,
    line: 0xc4d6ee,
    rim: 0x9eb8dc,
    even: 0xe1eafa,
    selected: 0xd1e3ff,
    hover: 0xe4efff,
    field: 0xf6f9ff,
    settings: 0xeef4fc,
    card: 0xf4f9ff,
    blue: 0x3868ae,
};
pub(super) const WHITE: Palette = Palette {
    glaze: None,
    accents: &LIGHT,
    art: Art::Plain,
    material: Material::Solid,
    dark: false,
    paper: 0xffffff,
    bar: 0xffffff,
    ink: 0x1d2531,
    soft: 0x606b79,
    accent: 0x243345,
    strong: 0x1c2634,
    line: 0xe1e5eb,
    rim: 0xb6bdc7,
    even: 0xf5f6f9,
    selected: 0xe8edf4,
    hover: 0xf0f3f7,
    field: 0xf7f8fa,
    settings: 0xf7f8fb,
    card: 0xffffff,
    blue: 0x405c7a,
};
pub(super) const MIST: Palette = Palette {
    glaze: None,
    accents: &LIGHT,
    art: Art::Hills,
    material: Material::Solid,
    dark: false,
    paper: 0xeff7f4,
    bar: 0xf9fcfa,
    ink: 0x143b38,
    soft: 0x4c6b69,
    accent: 0x087d6c,
    strong: 0x0e6257,
    line: 0xd5e7e1,
    rim: 0x9abeb5,
    even: 0xe4f1ed,
    selected: 0xcfece4,
    hover: 0xe2f2ed,
    field: 0xf9fcfa,
    settings: 0xf2f6f5,
    card: 0xffffff,
    blue: 0x346783,
};
impl Palette {
    pub fn get(index: usize) -> Self {
        super::THEMES
            .get(index)
            .unwrap_or(super::default_theme())
            .palette
    }
    pub fn frosted(self) -> bool {
        self.material == Material::Frosted
    }
    pub fn meter_mid(self) -> u32 {
        self.accents.meter_mid
    }
    pub fn muted(self) -> u32 {
        mix(self.soft, self.card, 0.40)
    }
    pub fn active(self) -> u32 {
        self.accents.active
    }
    pub fn danger_fill(self) -> u32 {
        mix(self.card, self.danger(0xb8423e), 0.15)
    }
    pub fn warning_fill(self) -> u32 {
        mix(self.card, self.warning(0xc4772c), 0.15)
    }
    /// Persistent group marks pair a simulated window with its list row.
    /// Keep the same colour on both sides even when the row is selected.
    pub fn group(self, index: usize) -> u32 {
        let colors = &self.accents.groups;
        colors[index % colors.len()]
    }
    pub fn series(self) -> [u32; 2] {
        self.accents.series
    }
    /// Use the normal colours on a continuous surface. Layouts with a dark
    /// landscape behind their simulated displays need a light foreground.
    pub fn over_landscape(self) -> Self {
        if self.continuous() {
            return self;
        }
        let mut overlay = if self.dark { self } else { NORD };
        overlay.bar = mix(overlay.bar, self.strong, 0.11);
        overlay.paper = mix(overlay.paper, self.blue, 0.08);
        overlay.selected = mix(overlay.selected, self.accent, 0.24);
        overlay.rim = mix(overlay.rim, self.strong, 0.28);
        overlay.line = mix(overlay.line, self.blue, 0.16);
        overlay
    }
    pub fn web(self) -> serde_json::Value {
        let hex = |n: u32| format!("#{n:06x}");
        let shore = self
            .glaze
            .and_then(|g| g.regular.last())
            .map_or([self.paper; 5], |r| r.1);
        serde_json::json!({
            "dark":self.dark,"frosted":self.frosted(),"continuous":self.continuous(),
            "mist":self.glaze.is_some_and(|g|g.mist.is_some()),
            "ice":self.glaze.is_some_and(|g|g.ice.is_some()),
            "colors":{"paper":hex(self.paper),"bar":hex(self.bar),"ink":hex(self.ink),
            "muted":hex(self.soft),"line":hex(self.line),"rim":hex(self.rim),
            "field":hex(self.field),"card":hex(self.card),"hover":hex(self.hover),
            "selected":hex(self.selected),"accent":hex(self.accent),"strong":hex(self.strong),
            "on-accent":hex(self.on_accent()),"danger":hex(self.danger(0x943e39)),
            "shallows":hex(shore[0]),"deep":hex(shore[4]),
            "blue":hex(self.blue),"disabled":hex(self.muted()),"even":hex(self.even)}
        })
    }
}
pub fn mix(a: u32, b: u32, t: f64) -> u32 {
    let ch = |shift: u32| {
        let x = f64::from((a >> shift) & 255);
        let y = f64::from((b >> shift) & 255);
        (x + (y - x) * t.clamp(0.0, 1.0)).round() as u32
    };
    ch(16) << 16 | ch(8) << 8 | ch(0)
}
