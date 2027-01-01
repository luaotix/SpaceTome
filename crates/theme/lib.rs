#![forbid(unsafe_code)]
//! Native suite theme contract. No window handles, files, or platform callbacks here.
mod finish;
pub mod icons;
mod palette;
#[cfg(feature = "artwork")]
mod panorama;
pub use finish::Finish;
pub use palette::{mix, Mesh, Palette};
#[cfg(feature = "artwork")]
pub use panorama::{stretch_layer, stretch_texture, Exposure, Framing, Panorama};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Decoded embedded artwork. Only the launcher and layout viewer enable this codec.
#[cfg(feature = "webp")]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    pub data: Vec<u8>,
}

#[cfg(feature = "webp")]
impl Raster {
    pub fn decode(bytes: &'static [u8]) -> Self {
        let mut reader =
            image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).expect("embedded WebP");
        let (width, height) = reader.dimensions();
        let channels = if reader.has_alpha() { 4 } else { 3 };
        let mut data = vec![0; reader.output_buffer_size().expect("artwork dimensions")];
        reader.read_image(&mut data).expect("artwork pixels");
        Self {
            width: width as usize,
            height: height as usize,
            channels,
            data,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Solid,
    Frosted,
    Stationery,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Aurora,
    Frost,
    Hills,
    Plain,
    Lake,
    Snow,
    Desktop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    Off,
    #[default]
    Subtle,
    Natural,
}
impl Motion {
    pub const OPTIONS: [(Self, &'static str); 3] = [
        (Self::Off, "关闭"),
        (Self::Subtle, "轻微"),
        (Self::Natural, "自然"),
    ];
    pub fn level(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Subtle => 1,
            Self::Natural => 2,
        }
    }
}

/// A theme opts in to the effects implemented by its artwork. Registration
/// alone does not start a clock or transfer pixels between processes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    pub panorama: bool,
    pub rim: bool,
    /// Physical objects replace the fixed home rows. Their motion is
    /// driven entirely by input, even when background animation is off.
    pub objects: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub available: bool,
    pub palette: Palette,
    pub effects: Effects,
}
const fn theme(id: &'static str, name: &'static str, available: bool, palette: Palette) -> Theme {
    Theme {
        id,
        name,
        available,
        palette,
        effects: Effects {
            panorama: false,
            rim: false,
            objects: false,
        },
    }
}
// The ordinal is exposed to window diagnostics only. Preferences always use the stable id.
pub static THEMES: &[Theme] = &[
    Theme {
        effects: Effects {
            panorama: true,
            rim: true,
            objects: false,
        },
        ..theme("Nord", "Nord 深色", true, palette::NORD)
    },
    theme("Mist", "晨雾青", false, palette::MIST),
    theme("Glass", "磨砂玻璃", true, palette::GLASS),
    theme("White", "极简白", false, palette::WHITE),
    Theme {
        effects: Effects {
            panorama: true,
            rim: true,
            objects: false,
        },
        ..theme("Senyu", "森屿", true, palette::SENYU)
    },
    Theme {
        effects: Effects {
            panorama: true,
            rim: true,
            objects: false,
        },
        ..theme("NordLight", "Nord 浅色", true, palette::NORD_LIGHT)
    },
    Theme {
        effects: Effects {
            panorama: false,
            rim: false,
            objects: true,
        },
        ..theme("Desk", "方寸书桌", true, palette::DESK)
    },
];
pub fn available() -> impl Iterator<Item = &'static Theme> {
    THEMES.iter().filter(|t| t.available)
}
pub fn search(query: &str) -> impl Iterator<Item = &'static Theme> {
    search_in(THEMES, query)
}
pub fn search_in<'a>(catalog: &'a [Theme], query: &str) -> impl Iterator<Item = &'a Theme> {
    let query = query.trim().to_lowercase();
    catalog.iter().filter(move |t| {
        if !t.available {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        let p = t.palette;
        let terms = format!(
            "{} {} {} {} {}",
            t.id,
            t.name,
            p.art.keywords(),
            if p.dark {
                "深色 dark"
            } else {
                "浅色 light"
            },
            if p.frosted() {
                "磨砂 玻璃"
            } else {
                "实色"
            }
        )
        .to_lowercase();
        query.split_whitespace().all(|word| terms.contains(word))
    })
}
pub fn find(id: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|t| t.id == id)
}
pub fn default_theme() -> &'static Theme {
    available().next().expect("built-in theme")
}
pub fn index(id: &str) -> usize {
    THEMES.iter().position(|t| t.id == id).unwrap_or(0)
}
pub fn palette(id: &str) -> Palette {
    find(id).unwrap_or(default_theme()).palette
}
pub fn next(id: &str) -> &'static Theme {
    available()
        .skip_while(|t| t.id != id)
        .nth(1)
        .unwrap_or(default_theme())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    Host,
    Guide,
    Sound,
    Network,
    Color,
    Layout,
    Notes,
    Clip,
    Tools,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    #[default]
    Whole,
    Controls,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "Mode", content = "Theme")]
pub enum Mode {
    #[default]
    Follow,
    Fixed(String),
    Native,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Policy {
    #[serde(flatten)]
    pub mode: Mode,
    #[serde(default)]
    pub scope: Scope,
}
#[derive(Debug, Clone, Copy)]
pub struct Descriptor {
    pub module: Module,
    pub key: &'static str,
    pub name: &'static str,
    pub paper: bool,
    pub icon: &'static str,
    default: fn() -> Policy,
}
impl Descriptor {
    pub fn initial(self) -> Policy {
        (self.default)()
    }
}
const fn tool(
    module: Module,
    key: &'static str,
    name: &'static str,
    icon: &'static str,
) -> Descriptor {
    Descriptor {
        module,
        key,
        name,
        icon,
        paper: false,
        default: Policy::default,
    }
}
pub static MODULES: &[Descriptor] = &[
    tool(Module::Guide, "Guide", "操作表", "keys"),
    tool(Module::Sound, "SpaceSound", "混音", "mix"),
    tool(Module::Network, "Network", "机况弹窗", "network"),
    tool(Module::Color, "SpaceColor", "取色", "palette"),
    tool(Module::Layout, "SpaceLayout", "窗序", "layout"),
    Descriptor {
        paper: true,
        default: || Policy {
            mode: Mode::Native,
            scope: Scope::Controls,
        },
        ..tool(Module::Notes, "SpaceNotes", "便笺", "note")
    },
    tool(Module::Clip, "SpaceClip", "剪藏", "drawer"),
    tool(Module::Tools, "Tools", "其他辅助工具", "grid"),
];
pub fn descriptor(module: Module) -> Option<&'static Descriptor> {
    MODULES.iter().find(|d| d.module == module)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub motion: Motion,
    pub theme: &'static Theme,
    pub follows: bool,
    pub native: bool,
    pub scope: Scope,
}
impl Resolved {
    pub fn rim(self) -> Motion {
        if self.native || !self.theme.effects.rim {
            Motion::Off
        } else {
            self.motion
        }
    }
    pub fn panorama(self) -> Motion {
        if self.native || !self.theme.effects.panorama {
            Motion::Off
        } else {
            self.motion
        }
    }
    pub fn controls(self) -> Option<Palette> {
        (!self.native).then_some(self.theme.palette)
    }
    pub fn paper(self) -> Option<Palette> {
        self.controls().filter(|_| self.scope == Scope::Whole)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Settings {
    pub version: u32,
    pub theme: String,
    #[serde(default)]
    pub motion: Motion,
    #[serde(default)]
    pub modules: BTreeMap<String, Policy>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            theme: default_theme().id.into(),
            motion: Motion::default(),
            modules: BTreeMap::new(),
        }
    }
}
impl Settings {
    pub fn legacy(launcher: Option<&str>, layout: Option<&str>) -> Self {
        let mut s = Self::default();
        if let Some(t) = launcher.and_then(find) {
            s.theme = t.id.into()
        }
        if let Some(t) = layout.and_then(find) {
            s.set(
                Module::Layout,
                Policy {
                    mode: Mode::Fixed(t.id.into()),
                    scope: Scope::Whole,
                },
            );
        }
        s
    }
    pub fn valid(&self) -> bool {
        self.version == 1
            && find(&self.theme).is_some()
            && self.modules.iter().all(|(key, p)| {
                let known = MODULES.iter().find(|d| d.key == key);
                let valid_mode = match &p.mode {
                    Mode::Fixed(id) => find(id).is_some(),
                    Mode::Native => known.is_none_or(|d| d.paper),
                    Mode::Follow => true,
                };
                valid_mode && (p.scope == Scope::Whole || known.is_none_or(|d| d.paper))
            })
    }
    pub fn reset(&mut self, module: Module) {
        if let Some(d) = descriptor(module) {
            self.modules.remove(d.key);
        }
    }
    pub fn policy(&self, module: Module) -> Policy {
        descriptor(module)
            .map(|d| {
                self.modules
                    .get(d.key)
                    .cloned()
                    .unwrap_or_else(|| d.initial())
            })
            .unwrap_or_default()
    }
    pub fn set(&mut self, module: Module, p: Policy) {
        if let Some(d) = descriptor(module) {
            if p == d.initial() {
                self.modules.remove(d.key);
            } else {
                self.modules.insert(d.key.into(), p);
            }
        }
    }
    pub fn resolve(&self, module: Module) -> Resolved {
        let desc = descriptor(module);
        let fallback;
        let policy = if let Some(p) = desc.and_then(|d| self.modules.get(d.key)) {
            p
        } else {
            fallback = desc.map(|d| d.initial()).unwrap_or_default();
            &fallback
        };
        let id = match &policy.mode {
            Mode::Fixed(id) => id,
            _ => &self.theme,
        };
        Resolved {
            motion: self.motion,
            theme: find(id).unwrap_or(default_theme()),
            follows: policy.mode == Mode::Follow,
            native: policy.mode == Mode::Native,
            scope: policy.scope,
        }
    }
    pub fn follow(&mut self, module: Module, follow: bool) {
        let current = self.resolve(module);
        self.set(
            module,
            Policy {
                mode: if follow {
                    Mode::Follow
                } else {
                    Mode::Fixed(current.theme.id.into())
                },
                scope: current.scope,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn motion_follows_the_resolved_art_and_respects_native_appearance() {
        let mut s: Settings =
            serde_json::from_str(r#"{"Version":1,"Theme":"Nord","Modules":{}}"#).unwrap();
        assert_eq!(s.resolve(Module::Host).panorama(), Motion::Subtle);
        assert_eq!(s.resolve(Module::Notes).rim(), Motion::Off);
        s.follow(Module::Layout, false);
        s.theme = "Senyu".into();
        for (level, _) in Motion::OPTIONS {
            s.motion = level;
            let saved: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
            assert_eq!(saved, s);
            assert_eq!(saved.resolve(Module::Layout).rim(), level);
            assert_eq!(saved.resolve(Module::Sound).rim(), level);
            assert_eq!(saved.resolve(Module::Host).panorama(), level);
            assert_eq!(saved.resolve(Module::Notes).rim(), Motion::Off);
            assert_eq!(saved.resolve(Module::Clip).rim(), level);
        }
        s.theme = "Glass".into();
        assert_eq!(s.resolve(Module::Layout).rim(), s.motion);
        s.reset(Module::Layout);
        assert_eq!(s.resolve(Module::Layout).rim(), Motion::Off);
        assert_eq!(s.resolve(Module::Host).panorama(), Motion::Off);
    }
    #[test]
    fn snow_uses_its_own_motion_and_respects_independent_scopes() {
        let mut s = Settings {
            theme: "NordLight".into(),
            ..Settings::default()
        };
        let p = s.resolve(Module::Color).controls().unwrap();
        assert!(!p.dark && p.continuous() && !p.frosted());
        assert_eq!(p.paper, 0xd2deea);
        assert_eq!(p.bar, 0xbfcfe0);
        assert!(p.paper < p.card && p.card < p.field);
        assert!(matches!(p.surface(320), Some((_, None, None, Some(_)))));
        s.set(
            Module::Sound,
            Policy {
                mode: Mode::Fixed("Nord".into()),
                scope: Scope::Whole,
            },
        );
        s.follow(Module::Layout, false);
        for (level, _) in Motion::OPTIONS {
            s.motion = level;
            assert_eq!(s.resolve(Module::Host).panorama(), level);
            assert_eq!(s.resolve(Module::Color).rim(), level);
            assert_eq!(s.resolve(Module::Sound).rim(), level);
        }
        s.theme = "Senyu".into();
        let saved: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert!(saved.valid());
        assert_eq!(saved.resolve(Module::Layout).theme.id, "NordLight");
        assert_eq!(saved.resolve(Module::Layout).rim(), Motion::Natural);
        assert_eq!(saved.resolve(Module::Host).panorama(), Motion::Natural);
    }
    #[test]
    fn registration_and_rotation() {
        assert_eq!(
            THEMES.iter().map(|d| d.id).collect::<HashSet<_>>().len(),
            THEMES.len()
        );
        assert_eq!(
            MODULES.iter().map(|d| d.key).collect::<HashSet<_>>().len(),
            MODULES.len()
        );
        for d in MODULES {
            assert_eq!(descriptor(d.module).unwrap().key, d.key)
        }
        let catalog = available().collect::<Vec<_>>();
        assert!(!catalog.is_empty());
        assert_eq!(catalog[0], default_theme());
        for (i, theme) in catalog.iter().enumerate() {
            assert_eq!(next(theme.id), catalog[(i + 1) % catalog.len()]);
        }
        for parked in THEMES.iter().filter(|t| !t.available) {
            assert_eq!(next(parked.id), default_theme());
        }
        assert_eq!(next("missing"), default_theme());
    }
    #[test]
    fn filter_uses_the_registry_and_never_exposes_parked_themes() {
        assert_eq!(search(" 深色 NoRd ").next().unwrap().id, "Nord");
        assert_eq!(
            search("nord").map(|t| t.id).collect::<Vec<_>>(),
            ["Nord", "NordLight"]
        );
        assert_eq!(search("浅色 峡湾").next().unwrap().id, "NordLight");
        assert_eq!(search("snow light").next().unwrap().id, "NordLight");
        assert_eq!(search("Light 玻璃").next().unwrap().id, "Glass");
        assert_eq!(search("青绿 松林").next().unwrap().id, "Senyu");
        assert_eq!(search("senyu").next().unwrap().id, "Senyu");
        let desk = search("浅色 拟物").next().unwrap();
        assert_eq!(desk.id, "Desk");
        assert!(!desk.effects.panorama && !desk.effects.rim);
        assert!(desk.effects.objects && desk.palette.tactile());
        assert!(available().all(|t| t.effects.objects == (t.palette.art == Art::Desktop)));
        assert_eq!(search("书桌").next(), Some(desk));
        assert!(search("晨雾").next().is_none());
        assert_eq!(search("").count(), available().count());
    }
    #[test]
    fn saved_legacy_module_stays_fixed() {
        let mut s = Settings::legacy(Some("White"), Some("Mist"));
        assert_eq!(s.resolve(Module::Host).theme.id, "White");
        s.theme = "Glass".into();
        assert_eq!(s.resolve(Module::Layout).theme.id, "Mist");
        s.follow(Module::Layout, true);
        assert!(s.modules.is_empty());
        assert_eq!(s.resolve(Module::Layout).theme.id, "Glass");
    }
    #[test]
    fn scopes_and_pin_are_independent() {
        let mut s = Settings::default();
        assert!(s.resolve(Module::Notes).controls().is_none());
        assert!(s.resolve(Module::Clip).paper().is_some());
        assert!(s.resolve(Module::Clip).follows);
        // Preserve settings of an older build without applying the editor's
        // paper policy to the new clipboard window.
        s.modules.insert(
            "Snippets".into(),
            Policy {
                mode: Mode::Native,
                scope: Scope::Controls,
            },
        );
        assert!(s.valid() && s.resolve(Module::Clip).follows);
        s.modules.remove("Snippets");
        s.follow(Module::Notes, false);
        s.follow(Module::Sound, false);
        s.theme = "Glass".into();
        assert_eq!(s.resolve(Module::Sound).theme.id, "Nord");
        assert!(s.resolve(Module::Notes).controls().unwrap().dark);
        assert!(s.resolve(Module::Notes).paper().is_none());
        s.set(Module::Notes, Policy::default());
        assert!(s.resolve(Module::Notes).paper().unwrap().frosted());
        assert_eq!(s.resolve(Module::Network).theme.id, "Glass");
        let bytes = serde_json::to_vec(&s).unwrap();
        assert_eq!(s, serde_json::from_slice(&bytes).unwrap());
        s.follow(Module::Sound, true);
        assert_eq!(s.resolve(Module::Sound).theme.id, "Glass");
        s.set(
            Module::Sound,
            Policy {
                mode: Mode::Native,
                scope: Scope::Whole,
            },
        );
        assert!(!s.valid());
    }
    #[test]
    fn decorations_do_not_select_control_or_chart_colors() {
        let states = |p: Palette| {
            (
                p.warning(0x775500),
                p.danger(0x942e30),
                p.active(),
                p.meter_mid(),
                p.series(),
                std::array::from_fn::<_, 6, _>(|i| p.group(i)),
            )
        };
        for theme in THEMES {
            for other in THEMES {
                let mut restyled = theme.palette;
                restyled.art = other.palette.art;
                restyled.glaze = other.palette.glaze;
                restyled.material = other.palette.material;
                assert_eq!(states(restyled), states(theme.palette), "{}", theme.id);
            }
        }
    }
    #[test]
    fn foreground_contrast() {
        let luma = |n: u32| {
            let c = |shift| {
                let v = f64::from((n >> shift) & 255u32) / 255.;
                if v < 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0)
        };
        for t in available() {
            let p = t.palette;
            let check = |a, b| {
                let (x, y) = (luma(a), luma(b));
                assert!(
                    (x.max(y) + 0.05) / (x.min(y) + 0.05) >= 4.5,
                    "{} {a:x} {b:x}",
                    t.id
                );
            };
            for (a, b) in [
                (p.ink, p.paper),
                (p.ink, p.card),
                (p.ink, p.field),
                (p.strong, p.selected),
                (p.soft, p.card),
                (p.on_accent(), p.strong),
            ] {
                check(a, b);
            }
            // Test the most saturated ends too, including secondary labels.
            if t.id == "NordLight" {
                for ink in [
                    p.ink,
                    p.soft,
                    p.strong,
                    p.active(),
                    p.warning(0),
                    p.danger(0),
                ]
                .into_iter()
                .chain(p.series())
                .chain((0..6).map(|i| p.group(i)))
                {
                    for bg in [p.paper, p.bar, p.field, p.even, p.hover, p.selected] {
                        check(ink, bg);
                    }
                    // Test the full negative excursion of the lower edge,
                    // even though the foreground mask excludes the glyphs.
                    let (stops, _, _, ice) = p.surface(600).unwrap();
                    let [red, green, blue] = ice.unwrap();
                    let trough = u32::from_be_bytes([0, red, green, blue]);
                    for bg in stops.iter().flat_map(|row| row.1) {
                        check(ink, bg - trough);
                        check(p.accent, bg - trough);
                    }
                }
                check(p.on_accent(), p.accent);
                check(p.danger(0), p.danger_fill());
                check(p.warning(0), p.warning_fill());
            }
            for (stops, ..) in [120, 320, 600].into_iter().filter_map(|h| p.surface(h)) {
                assert_eq!(stops[0], (0, [p.bar; 5]));
                assert_eq!(stops.last().unwrap().0, 1000);
                assert!(stops.windows(2).all(|w| w[0].0 < w[1].0));
                for bg in stops
                    .iter()
                    .flat_map(|row| row.1)
                    .chain(p.art.backdrop(false).into_iter().flatten())
                    .chain(p.art.backdrop(true).into_iter().flatten())
                {
                    for ink in [p.ink, p.soft, p.strong] {
                        check(ink, bg);
                    }
                }
            }
        }
    }
}

impl Art {
    pub fn cue_opacity(self) -> f64 {
        match self {
            Self::Aurora => 0.88,
            Self::Snow => 0.79,
            _ => 0.60,
        }
    }
    fn keywords(self) -> &'static str {
        match self {
            Self::Aurora => "极夜 峡湾 极光 北欧 雪山 灯塔 polar aurora fjord",
            Self::Lake => "青绿色 松林 幽谷 山谷 青山绿水 水面 雾 湖 小岛 sen yu",
            Self::Snow => "雪灰 冰蓝 晨光 峡湾 北欧 雪山 灯塔 snow fjord",
            Self::Desktop => "微缩 木纹 文具 贴纸 书桌 拟物 desk shuzhuo",
            _ => "",
        }
    }

    /// The home view and gallery decode the landscape once. Native
    /// utilities can share the palette without the artwork dependency.
    #[cfg(feature = "artwork")]
    pub fn panorama(self) -> Option<&'static Panorama> {
        static LAKE: std::sync::OnceLock<Panorama> = std::sync::OnceLock::new();
        static FJORD: std::sync::OnceLock<Panorama> = std::sync::OnceLock::new();
        static SNOW: std::sync::OnceLock<Panorama> = std::sync::OnceLock::new();
        match self {
            Self::Snow => {
                Some(SNOW.get_or_init(|| Panorama::load(include_bytes!("nord-light.webp"), self)))
            }
            Self::Lake => {
                Some(LAKE.get_or_init(|| Panorama::load(include_bytes!("senyu.webp"), self)))
            }
            Self::Aurora => {
                Some(FJORD.get_or_init(|| Panorama::load(include_bytes!("nord.webp"), self)))
            }
            _ => None,
        }
    }

    pub fn backdrop(self, navigation: bool) -> Option<[u32; 5]> {
        match (self, navigation) {
            (Self::Frost, true) => Some([0xeff4fc, 0xe6f4fb, 0xeceefa, 0xf7faff, 0xe3edfa]),
            (Self::Hills, true) => Some([0xeff6f3, 0xe1f1eb, 0xedf6f2, 0xf8fbfa, 0xe5f1ed]),
            (Self::Frost, false) => Some([0xe0eafb, 0xa1dfea, 0xc8bdff, 0xf6f9ff, 0xa7c2f6]),
            (Self::Hills, false) => Some([0xeaf4f1, 0xc4e8de, 0xd7e8e5, 0xf8fbf8, 0xd3ebe6]),
            (Self::Aurora | Self::Lake | Self::Plain | Self::Snow | Self::Desktop, _) => None,
        }
    }
}
