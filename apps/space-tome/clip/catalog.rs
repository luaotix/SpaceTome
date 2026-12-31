//! QcClip categories and CLDR names, prepared offline by scripts/clip-catalog.cjs.
//! Keep glyph sequences intact (including VS16, ZWJ and skin modifiers).
use std::{borrow::Cow, sync::OnceLock};

pub const EMOJI: &[&str] = &[
    "表情与情感",
    "人物与身体",
    "动物与自然",
    "食物与饮品",
    "旅行与地点",
    "活动",
    "物品",
    "标志",
];
pub const SYMBOLS: &[&str] = &[
    "标点",
    "箭头",
    "数学",
    "货币",
    "几何图形",
    "方框制图",
    "杂项符号",
    "技术符号",
    "字母",
    "数字",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Emoji,
    Symbols,
    Kaomoji,
}

#[derive(Clone)]
pub struct Item {
    pub category: usize,
    pub name: &'static str,
    pub glyphs: Vec<Cow<'static, str>>,
    pub tile: usize,
    search: String,
}
impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Self::Emoji => "表情",
            Self::Symbols => "符号",
            Self::Kaomoji => "颜文字",
        }
    }
    pub fn categories(self) -> &'static [&'static str] {
        match self {
            Self::Emoji => EMOJI,
            Self::Symbols => SYMBOLS,
            Self::Kaomoji => &[
                "开心", "喜欢", "招呼", "加油", "安慰", "难过", "生气", "惊讶", "疑惑", "无奈",
                "动物", "日常",
            ],
        }
    }
    pub fn items(self) -> &'static [Item] {
        static FACES: OnceLock<Vec<Item>> = OnceLock::new();
        static KAOMOJI: OnceLock<Vec<Item>> = OnceLock::new();
        static SIGNS: OnceLock<Vec<Item>> = OnceLock::new();
        match self {
            Self::Emoji => FACES.get_or_init(|| self.parse(include_str!("catalog/emoji.tsv"))),
            Self::Kaomoji => {
                KAOMOJI.get_or_init(|| self.parse(include_str!("catalog/kaomoji.tsv")))
            }
            Self::Symbols => SIGNS.get_or_init(|| self.parse(include_str!("catalog/symbols.tsv"))),
        }
    }
    fn parse(self, data: &'static str) -> Vec<Item> {
        let mut tile = 0;
        data.lines()
            .filter_map(|line| {
                let mut words = line.split('\t');
                let category = words.next()?.parse::<usize>().ok()?;
                let name = words.next()?;
                let terms = words.next()?;
                let glyphs: Vec<_> = words.map(Cow::Borrowed).collect();
                let cp = glyphs.first()?.chars().next()?;
                let group = self.categories().get(category)?;
                let search = format!("{name} {terms} {group} u+{:04x}", cp as u32).to_lowercase();
                let item = Item {
                    category,
                    name,
                    glyphs,
                    tile,
                    search,
                };
                tile += item.glyphs.len();
                Some(item)
            })
            .collect()
    }
    pub fn find(self, glyph: &str) -> Option<Choice> {
        Choice::find(self.items(), glyph)
    }
}

impl Choice {
    pub fn find(items: &[Item], glyph: &str) -> Option<Self> {
        items.iter().enumerate().find_map(|(index, item)| {
            let variant = item.glyphs.iter().position(|g| g == glyph)?;
            Some(Choice { index, variant })
        })
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub index: usize,
    pub variant: usize,
}
impl Choice {
    pub fn base(index: usize) -> Self {
        Self { index, variant: 0 }
    }
}
impl Item {
    pub fn custom(category: usize, group: &str, face: &str) -> Self {
        Self {
            category,
            name: "自定义颜文字",
            glyphs: vec![Cow::Owned(face.to_owned())],
            tile: 0,
            search: format!("自定义 {group} {face}").to_lowercase(),
        }
    }
    pub fn in_group(&self, group: &str) -> Self {
        let mut item = self.clone();
        item.search.push(' ');
        item.search.push_str(&group.to_lowercase());
        item
    }

    pub fn matches(&self, words: &[&str]) -> bool {
        words
            .iter()
            .all(|word| self.search.contains(word) || self.glyphs.iter().any(|g| g.contains(word)))
    }
    pub fn codes(&self, variant: usize) -> String {
        self.glyphs[variant]
            .chars()
            .map(|ch| format!("U+{:04X}", ch as u32))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

// This is a static, trusted resource, never user clipboard data. Each visible
// 48 px glyph is decoded independently. Hidden windows keep no decoded tiles.
pub fn pixels(tile: usize) -> Option<Vec<u32>> {
    let bytes = include_bytes!("catalog/glyphs.bin");
    let offset = |i: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(i * 4..i * 4 + 4)?.try_into().ok()?) as usize)
    };
    let data = bytes.get(offset(tile)?..offset(tile + 1)?)?;
    let img = image::load_from_memory_with_format(data, image::ImageFormat::WebP)
        .ok()?
        .into_rgba8();
    if img.dimensions() != (48, 48) {
        return None;
    }
    Some(
        img.pixels()
            .map(|p| {
                let [r, g, b, a] = p.0;
                u32::from_be_bytes([a, r, g, b])
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_embedded_tiles_match() {
        let mut tile = 0;
        for (tab, count) in [
            (Tab::Emoji, 1644),
            (Tab::Symbols, 2128),
            (Tab::Kaomoji, 164),
        ] {
            let mut seen = std::collections::HashSet::new();
            assert_eq!(tab.items().len(), count);
            for item in tab.items() {
                assert!(!item.name.is_empty());
                assert!(item.category < tab.categories().len());
                for glyph in &item.glyphs {
                    assert!(!glyph.is_empty() && !glyph.contains(char::is_control));
                    assert!(seen.insert(glyph));
                    if tab == Tab::Emoji {
                        let data = pixels(tile).unwrap();
                        assert!(data.iter().any(|&v| v >> 24 > 0));
                        tile += 1;
                    }
                }
            }
        }
        assert_eq!(tile, 3674);
        assert!(pixels(tile).is_none());
        for s in ["👩🏽‍💻", "🤝", "🫱🏻‍🫲🏾", "❤️", "👍🏿"] {
            assert!(Tab::Emoji.find(s).is_some(), "{s}");
        }
    }
}
