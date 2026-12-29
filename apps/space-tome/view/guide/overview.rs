//! Product roles in the F1 overview. Process boundaries do not affect placement.
use super::*;

#[derive(Clone, Copy)]
struct Item {
    name: &'static str,
    id: &'static str,
    hint: &'static str,
    detail: Option<&'static str>,
    stats: bool,
}

const fn item(name: &'static str, id: &'static str, hint: &'static str) -> Item {
    Item {
        name,
        id,
        hint,
        detail: None,
        stats: false,
    }
}
impl Item {
    const fn with_stats(self) -> Self {
        Self {
            stats: true,
            ..self
        }
    }
    const fn detail(self, line: &'static str) -> Self {
        Self {
            detail: Some(line),
            ..self
        }
    }
}

const FEATURES: &[Item] = &[
    item("键控", "SpaceKeys", "空格组合键").with_stats(),
    item("键迹", "SpaceInput", "键盘与鼠标统计").with_stats(),
    item("混音", "SpaceSound", "应用音量与声音活动").with_stats(),
    item("便笺", "SpaceNotes", ""),
    item("取色", "SpaceColor", "屏幕取色、调色与收藏"),
    item("文匣", "Snippets", ""),
    item("窗序", "SpaceLayout", ""),
    item("机况", "SpaceMonitor", "任务栏读数与提醒").with_stats(),
];
const DATA: &[Item] = &[
    item("数据服务", "SpaceData", "保存、查询与备份").detail("主库  SpaceData.db"),
    item("迹录", "Jilu", "本机统计网页").detail(""),
];
const HELPERS: &[Item] = &[
    item("清风关联", "SpaceWindLink", "关联清风输入法与词云"),
    item("迹录数据迁移", "SpaceTransfer", "跨设备导入与导出统计"),
];

#[derive(Clone, Copy)]
struct Group {
    title: &'static str,
    items: &'static [Item],
    x: i32,
    columns: usize,
    color: fn(space_theme::Palette) -> u32,
}
const GROUPS: &[Group] = &[
    Group {
        title: "功能模块",
        items: FEATURES,
        x: 18,
        columns: 2,
        color: |p| p.strong,
    },
    Group {
        title: "数据体系",
        items: DATA,
        x: 478,
        columns: 1,
        color: |p| p.blue,
    },
    Group {
        title: "辅助工具",
        items: HELPERS,
        x: 708,
        columns: 1,
        color: |p| p.active(),
    },
];

// At 87 units a row still holds the name, identifier and hint at 80% scale.
const fn body_height(groups: &[Group]) -> i32 {
    let mut height = 348;
    let mut i = 0;
    while i < groups.len() {
        let group = &groups[i];
        let mut line = 87;
        let mut j = 0;
        while j < group.items.len() {
            if group.items[j].detail.is_some() {
                line = 116;
                break;
            }
            j += 1;
        }
        let min_height = group.items.len().div_ceil(group.columns) as i32 * line;
        if min_height > height {
            height = min_height;
        }
        i += 1;
    }
    height
}
const BODY: i32 = body_height(GROUPS);
pub(super) const HEIGHT: i32 = CARD_HEIGHT + BODY - 348;

impl Group {
    fn width(&self) -> i32 {
        self.columns as i32 * 230 - 16
    }
    fn center(&self) -> i32 {
        self.x + self.width() / 2
    }

    fn draw(&self, c: &mut Canvas, body: i32) {
        let skin = crate::view::appearance::colors(space_theme::Module::Guide);
        let color = (self.color)(skin);
        let tint = space_theme::mix(skin.card, color, 0.14);
        let x = self.x;
        let w = self.width();
        c.block(Box2(self.center() - 1, 186, 2, 25), skin.rim, 0);
        if skin.continuous() {
            c.block(Box2(x + 8, 210, w - 16, 49), tint, 12);
        } else {
            c.block(Box2(x, 210, w, body + 51), skin.card, 12);
            c.block(Box2(x, 210, w, 49), tint, 12);
            c.block(Box2(x, 241, w, 18), tint, 0);
        }
        c.text(Box2(x, 210, w, 49), self.title, 14, color, true, true);
        let rows = self.items.len().div_ceil(self.columns) as i32;
        for (r, entries) in self.items.chunks(self.columns).enumerate() {
            let top = 260 + body * r as i32 / rows;
            let bottom = 260 + body * (r as i32 + 1) / rows;
            if r > 0 {
                c.block(Box2(x + 19, top, w - 38, 1), skin.line, 0);
            }
            let width = w / entries.len() as i32;
            for (i, entry) in entries.iter().enumerate() {
                let left = x + width * i as i32;
                if i > 0 {
                    c.block(Box2(left, top + 14, 1, bottom - top - 28), skin.line, 0);
                }
                let gap = if bottom - top < 106 { 24 } else { 30 };
                let mid = (top + bottom) / 2 - if entry.detail.is_some() { gap / 2 } else { 0 };
                let area = |line| Box2(left + 4, mid + line * gap - 13, width - 8, 26);
                c.text(area(-1), entry.name, 14, skin.ink, true, true);
                c.text(area(0), entry.id, 12, color, true, true);
                let hint = match entry.id {
                    "SpaceNotes" => space_key(40),
                    "Snippets" => space_key(50),
                    "SpaceLayout" => space_key(41),
                    _ => entry.hint.into(),
                };
                c.text(area(1), &hint, 11, skin.soft, false, true);
                if let Some(text) = entry.detail {
                    let detail = if entry.id == "Jilu" {
                        space_key(42)
                    } else {
                        text.into()
                    };
                    c.text(area(2), &detail, 11, skin.soft, false, true);
                }
            }
        }
    }
}

pub(super) fn draw(c: &mut Canvas) {
    let skin = crate::view::appearance::colors(space_theme::Module::Guide);
    c.block(Box2(469, 159, 2, 28), skin.rim, 0);
    let first = GROUPS[0].center();
    let last = GROUPS[GROUPS.len() - 1].center();
    c.block(Box2(first - 1, 186, last - first + 2, 2), skin.rim, 0);
    c.block(Box2(306, 84, 328, 80), skin.strong, 14);
    c.text(
        Box2(306, 92, 328, 35),
        "SpaceTome",
        19,
        skin.on_accent(),
        true,
        true,
    );
    c.text(
        Box2(306, 127, 328, 26),
        "托盘  ·  主面板  ·  操作表",
        12,
        skin.on_accent(),
        false,
        true,
    );
    for group in GROUPS {
        group.draw(c, BODY);
    }
    flow(c, HEIGHT - 182);
}

fn flow(c: &mut Canvas, y: i32) {
    let skin = crate::view::appearance::colors(space_theme::Module::Guide);
    let sources = FEATURES
        .iter()
        .filter(|f| f.stats)
        .map(|f| f.name)
        .collect::<Vec<_>>()
        .join("、");
    if skin.continuous() {
        c.block(Box2(26, y, 888, 1), skin.rim, 0);
    } else {
        c.block(Box2(18, y, 904, 164), skin.card, 12);
    }
    heading(c, 36, y + 12, "统计数据流向", "");
    for (top, label, names) in [
        (y + 52, "内部统计", sources.as_str()),
        (y + 107, "外部来源", "清风输入法同步、写作数据手动录入"),
    ] {
        c.text(Box2(36, top, 89, 35), label, 12, skin.strong, true, false);
        c.text(Box2(125, top, 302, 35), names, 12, skin.ink, false, false);
        c.block(Box2(429, top + 17, 24, 2), skin.rim, 0);
    }
    c.block(Box2(451, y + 69, 2, 57), skin.rim, 0);
    c.block(Box2(451, y + 96, 38, 2), skin.rim, 0);
    c.text(Box2(484, y + 75, 36, 42), "→", 18, skin.strong, true, true);
    c.text(Box2(675, y + 75, 53, 42), "→", 18, skin.strong, true, true);
    for (x, name, detail) in [(526, "SpaceData", "本地保存"), (734, "Jilu", "统计展示")] {
        c.block(
            Box2(x, y + 56, 144, 81),
            if skin.continuous() {
                skin.selected
            } else {
                skin.paper
            },
            10,
        );
        c.text(Box2(x, y + 66, 144, 29), name, 13, skin.strong, true, true);
        c.text(Box2(x, y + 96, 144, 29), detail, 11, skin.soft, false, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_expand_without_moving_or_reclassifying_other_groups() {
        const SAMPLE: Item = item("示例", "Example", "测试");
        for (items, expected) in [
            (&[SAMPLE; 6][..], 348),
            (&[SAMPLE; 7][..], 348),
            (&[SAMPLE; 8][..], 348),
            (&[SAMPLE; 9][..], 435),
            (&[SAMPLE; 16][..], 696),
        ] {
            let groups = [Group { items, ..GROUPS[0] }, GROUPS[1], GROUPS[2]];
            assert_eq!(body_height(&groups), expected);
            for g in groups {
                let rows = g.items.len().div_ceil(g.columns) as i32;
                assert!(expected / rows >= 87);
            }
        }
    }
    #[test]
    fn groups_are_disjoint_and_stats_come_only_from_collectors() {
        assert_eq!(
            GROUPS.iter().map(|g| g.title).collect::<Vec<_>>(),
            ["功能模块", "数据体系", "辅助工具"]
        );
        let mut ids = std::collections::HashSet::new();
        let mut right = 0;
        for g in GROUPS {
            assert!(g.x > right);
            right = g.x + g.width();
            for entry in g.items {
                assert!(ids.insert(entry.id));
            }
        }
        assert_eq!(right, WIDTH - 18);
        let stats: Vec<_> = FEATURES.iter().filter(|f| f.stats).map(|f| f.id).collect();
        let expected: &[&str] = &["SpaceKeys", "SpaceInput", "SpaceSound", "SpaceMonitor"];
        assert_eq!(stats, expected);
    }
}
