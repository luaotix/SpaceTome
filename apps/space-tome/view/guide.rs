//! SpaceTome 操作表. Keyboard groups follow the action catalogue in view.rs.
use super::*;
use space_theme::Finish;

mod overview;

pub(crate) struct Page(&'static str, fn(&mut Canvas, &Model), i32);

pub(crate) fn height(index: usize) -> i32 {
    pages()[index].2
}

pub(crate) const TOOLS_INDEX: usize = 2;

pub(crate) fn pages() -> &'static [Page] {
    const KEYS: Page = Page("快捷键", shortcuts, CARD_HEIGHT);
    const TRAY: Page = Page("托盘与混音", |c, _| tray(c), CARD_HEIGHT);
    const TOOLS: Page = Page("工具与设置", tools, CARD_HEIGHT);
    const MAP: Page = Page("模块架构", |c, _| overview::draw(c), overview::HEIGHT);
    &[KEYS, TRAY, TOOLS, MAP]
}
fn tab(i: usize) -> Box2 {
    Box2(232 + 123 * i as i32, 12, 119, 40)
}
pub(crate) fn pick(x: i32, y: i32) -> Option<usize> {
    (0..pages().len()).find(|&i| tab(i).hit(x, y))
}

pub(super) fn draw(c: &mut Canvas, m: &Model) {
    let skin = crate::view::appearance::colors(space_theme::Module::Guide);
    c.block(Box2(0, 0, WIDTH, height(m.guide)), skin.paper, 0);
    if skin.tactile() {
        let h = height(m.guide);
        c.finish(Box2(0, 0, WIDTH, h), Finish::Maple, 0);
        c.block(Box2(7, 8, WIDTH - 14, h - 13), 0x935c36, 10);
        c.block(Box2(6, 5, WIDTH - 13, h - 14), skin.paper, 10);
        c.block(Box2(10, 8, WIDTH - 20, 53), skin.card, 8);
        c.block(Box2(19, 61, WIDTH - 38, 2), skin.line, 1);
    } else if skin.continuous() {
        c.glaze(Box2(0, 0, WIDTH, height(m.guide)), skin, 0);
        c.block(Box2(18, 63, WIDTH - 36, 1), skin.line, 0);
    } else {
        c.block(Box2(0, 0, WIDTH, 64), skin.card, 0);
    }
    c.text(
        Box2(19, 7, 210, 50),
        "SpaceTome 操作表",
        if skin.tactile() { 16 } else { 17 },
        skin.ink,
        true,
        false,
    );
    for (i, Page(title, ..)) in pages().iter().enumerate() {
        let selected = m.guide == i;
        if skin.tactile() {
            c.keycap(
                tab(i),
                if selected {
                    Finish::Mint
                } else {
                    Finish::Ivory
                },
                7,
            );
            c.block(Box2(tab(i).0 + 7, 21, 5, 20), Finish::index(i), 2);
        } else if selected {
            if !skin.continuous() {
                c.block(tab(i), skin.even, 8);
            }
            c.tab_edge(skin, tab(i));
        }
        c.text(
            tab(i),
            title,
            13,
            if selected { skin.strong } else { skin.soft },
            selected,
            true,
        );
    }
    c.text(
        Box2(724, 13, 201, 38),
        "← → 切页    Esc 收起",
        11,
        skin.soft,
        false,
        true,
    );
    let Page(_, render, _) = pages()[m.guide];
    render(c, m);
    if skin.tactile() && m.guide != 3 {
        let start = if m.guide == 0 { 157 } else { 82 };
        c.block(
            Box2(467, start, 6, height(m.guide) - start - 20),
            skin.line,
            3,
        );
        for y in (start + 35..height(m.guide) - 35).step_by(92) {
            c.ring(470, y);
        }
    }
}

fn space_key(id: u8) -> String {
    let key = crate::shortcuts::binding_label(id);
    if key.is_empty() {
        "未设置".into()
    } else {
        key.replace(" + ", "＋")
    }
}
fn heading(c: &mut Canvas, x: i32, y: i32, title: &str, tag: &str) {
    let skin = crate::view::appearance::colors(space_theme::Module::Guide);
    if skin.tactile() {
        let width = (title.chars().count() as i32 * 20 + 25)
            .clamp(106, if tag.is_empty() { 394 } else { 182 });
        c.block(
            Box2(x - 4, y + 3, width, 23),
            Finish::index(((x + y) / 37) as usize),
            4,
        );
    }
    c.block(Box2(x, y + 6, 4, 17), skin.strong, 2);
    c.text(
        Box2(x + 10, y, if tag.is_empty() { 397 } else { 170 }, 29),
        title,
        14,
        skin.ink,
        true,
        false,
    );
    if !tag.is_empty() {
        c.text(Box2(x + 186, y, 224, 29), tag, 11, skin.soft, false, false);
    }
}
fn shortcuts(c: &mut Canvas, m: &Model) {
    let skin = crate::view::appearance::colors(space_theme::Module::Guide);
    let mode = if m.modes.word { "按词" } else { "逐字" };
    let alt = if m.modes.word { "逐字" } else { "按词" };
    for (x, key, state, desc) in [
        (
            24,
            space_key(47),
            m.modes.word,
            format!("J/L {mode}移动，D＋J/L {alt}"),
        ),
        (
            478,
            space_key(43),
            m.modes.third,
            if m.modes.third {
                "右空格选第 3 项候选"
            } else {
                "右空格输入普通空格"
            }
            .into(),
        ),
    ] {
        if x == 478 && !m.modes.split {
            c.text(
                Box2(x, 78, 432, 30),
                "单按空格正常输入，按住再组合。",
                12,
                skin.ink,
                false,
                false,
            );
            continue;
        }
        c.text(Box2(x, 77, 110, 30), &key, 12, skin.strong, true, false);
        c.block(
            Box2(x + 113, 78, 54, 28),
            if state { skin.selected } else { skin.line },
            6,
        );
        c.text(
            Box2(x + 113, 78, 54, 28),
            if state { "已开" } else { "已关" },
            11,
            if state { skin.active() } else { skin.soft },
            true,
            true,
        );
        c.text(
            Box2(x + 176, 77, 258, 30),
            &desc,
            12,
            skin.ink,
            false,
            false,
        );
    }
    c.text(
        Box2(24, 113, 900, 26),
        if !m.modes.split {
            "按住空格，再按移动、编辑或符号键。PotPlayer 屏蔽空格＋V。"
        } else {
            "按住左空格或右空格（F13），再按下表按键。PotPlayer 屏蔽空格＋V。"
        },
        11,
        skin.soft,
        false,
        false,
    );
    if skin.continuous() {
        c.block(Box2(470, 156, 1, 623), skin.line, 0);
    } else {
        for x in [18, 479] {
            c.block(Box2(x, 151, 443, 641), skin.card, 12);
        }
    }
    let mut top = [162, 162];
    let extra = (51..=55)
        .filter(|&id| !crate::shortcuts::binding_label(id).is_empty())
        .count() as i32;
    let left_step = if extra == 0 {
        30
    } else {
        (525 / (16 + extra)).min(30)
    };
    for Group(title, col, rows, note) in card_groups() {
        let x = 34 + col as i32 * 461;
        let mut y = top[col];
        heading(c, x, y, title, "");
        y += if col == 0 { 32 } else { 37 };
        for &(key, value) in rows {
            if key[0] >= 51 && crate::shortcuts::binding_label(key[0]).is_empty() {
                continue;
            }
            let step = if col == 0 { left_step } else { 31 };
            let h = step - 3;
            let key_text = if matches!(key[0],3|40..=42|50..=55) {
                space_key(key[0])
            } else {
                chord(key)
            };
            let value = match (m.modes.word, key[0]) {
                (true, 4) => "↑ / ↓，按词 ← / →",
                (true, 10) => "Ctrl＋上 / 下，逐字 ← / →",
                _ => value,
            };
            if skin.tactile() {
                c.keycap(Box2(x, y, 131, h - 1), Finish::Ivory, 5);
            } else {
                c.block(Box2(x, y, 131, h), skin.even, 5);
            }
            c.text(
                Box2(x, y, 131, h),
                if key_text.is_empty() {
                    "未设置"
                } else {
                    &key_text
                },
                12,
                skin.strong,
                true,
                true,
            );
            c.text(Box2(x + 143, y, 269, h), value, 12, skin.ink, false, false);
            y += step;
        }
        if !note.is_empty() {
            c.text(Box2(x, y + 2, 415, 25), note, 11, skin.soft, false, false);
            y += 28;
        }
        top[col] = y + if col == 0 { 9 } else { 26 };
    }
}

type Entry<'a> = (&'a str, &'a str);
fn section(c: &mut Canvas, col: i32, y: i32, title: &str, tag: &str, rows: &[Entry]) {
    let skin = crate::view::appearance::colors(space_theme::Module::Guide);
    let x = 18 + 461 * col;
    let height = 63 + rows.len() as i32 * 36;
    debug_assert!(y + height <= CARD_HEIGHT - 8);
    if skin.continuous() {
        if y > 82 {
            c.block(Box2(x + 16, y - 7, 411, 1), skin.rim, 0);
        }
        if col == 0 {
            c.block(Box2(470, y + 6, 1, height - 12), skin.line, 0);
        }
    } else {
        c.block(Box2(x, y, 443, height), skin.card, 12);
    }
    heading(c, x + 16, y + 11, title, tag);
    for (i, (action, target)) in rows.iter().enumerate() {
        let top = y + 49 + 36 * i as i32;
        if i > 0 && !skin.continuous() {
            c.block(Box2(x + 17, top - 3, 409, 1), skin.paper, 0);
        }
        c.text(
            Box2(x + 14, top, 166, 30),
            action,
            12,
            skin.strong,
            true,
            false,
        );
        c.text(
            Box2(x + 183, top, 246, 30),
            target,
            12,
            skin.ink,
            false,
            false,
        );
    }
}
fn tray(c: &mut Canvas) {
    use crate::shortcuts as k;
    let pair = |a, b| format!("{} / {}", space_key(a), space_key(b));
    section(
        c,
        0,
        82,
        "托盘 S 图标",
        "SpaceTome",
        &[
            ("左键", "打开或收起数据概览"),
            ("右键", "打开或收起混音"),
            ("中键", "打开管理菜单"),
            (&space_key(0), "唤出或关闭快捷首页"),
        ],
    );
    section(
        c,
        0,
        303,
        "主面板",
        "",
        &[
            (&space_key(k::RECENT), "打开最近使用，长按前缀显示编号"),
            (&space_key(k::FIXED), "打开已固定，第十项按 0"),
            (&space_key(k::RESULTS), "按位置打开本页结果"),
            (&pair(k::NEXT, k::PREV), "下一项 / 上一项"),
            (&pair(k::OPEN, k::OVERVIEW), "打开选中项 / 切换概览"),
            (&pair(k::FILES, k::HISTORY), "切换 Everything / 查看历史"),
            (&space_key(k::OPTIONS), "打开设置，Esc 逐级返回"),
        ],
    );
    section(
        c,
        0,
        627,
        "管理菜单",
        "",
        &[
            ("暂停键控", "键迹与普通全局键仍可用"),
            ("暂停键迹", "保留键控功能"),
            ("重载 / 退出", "重载设置或退出整套工具"),
        ],
    );
    section(
        c,
        1,
        82,
        "混音",
        "SpaceSound",
        &[
            ("顶部滑条", "调节默认设备总音量"),
            ("系统", "列表首行，调节系统提示音"),
            ("应用滑条", "单独调节该程序音量"),
            ("点击图标或系统", "静音或恢复声音"),
            ("滑条上滚轮", "每格调节 2%，保留静音"),
            ("悬停应用", "在顶栏查看应用名"),
            ("点击标题或按 D", "展开或收起输出设备名"),
            ("滑条下方色带", "显示播放电平，数字为音量"),
            ("条外滚轮 / 箭头", "应用较多时翻页"),
        ],
    );
    section(
        c,
        1,
        483,
        "混音键盘操作",
        "先选择，再调节",
        &[
            ("Tab / ↑ / ↓", "选择总音量或应用"),
            ("Shift＋Tab", "选择上一项"),
            ("← / →", "降低或提高音量"),
            ("回车 / 空格", "静音或恢复声音"),
            ("PgUp / PgDn", "上一页或下一页"),
            ("Esc / 点击外部", "收起混音面板"),
            ("应用退出后", "重新选择要调节的项目"),
        ],
    );
}
fn tools(c: &mut Canvas, m: &Model) {
    section(
        c,
        0,
        82,
        "便笺",
        "SpaceNotes",
        &[
            (&space_key(40), "打开、恢复或关闭便笺"),
            ("空格＋7 / 8", "向上或向下翻屏"),
            ("Ctrl＋N / S", "新建文件或保存当前栏"),
            ("Ctrl＋Tab", "切换标签"),
            ("Ctrl＋F", "打开查找，回车到下一处"),
            ("Ctrl＋滚轮", "调整正文字号"),
            ("Win＋滚轮", "调整便笺透明度"),
            ("Shift＋滚轮", "单独滚动所在栏"),
            ("Ctrl＋T / F11", "切换置顶或隐藏顶栏"),
            ("F1", "查看完整便笺操作"),
        ],
    );
    section(
        c,
        0,
        519,
        "窗序",
        "SpaceLayout",
        &[
            (&space_key(41), "打开、恢复或关闭布局"),
            ("添加窗口", "勾选一个或多个窗口"),
            ("刷新列表", "保留仍可用的选择"),
            ("重新记录", "更新单项并保留贴边"),
            ("回车 / 双击方案", "恢复已打开的窗口"),
            ("启动布局", "启动缺少的软件并归位"),
        ],
    );
    section(
        c,
        1,
        82,
        "迹录与数据",
        "Jilu / SpaceData",
        &[
            (&space_key(42), "打开本机统计页面"),
            ("刷新", "更新统计与每日词云"),
            ("每日词云", "按日期查看，可勾选屏蔽词库"),
            ("SpaceWindLink", "关联清风与词云扩展"),
            ("SpaceTransfer", "导出或导入迹录数据"),
        ],
    );
    section(
        c,
        1,
        339,
        "机况与键迹",
        "SpaceMonitor / SpaceInput",
        &[
            ("应用网络", "左键点击任务栏读数"),
            ("机况设置", "右键读数或从设置进入"),
            ("机况提醒", "设置阈值或测试通知"),
            ("运行状态", "显示或隐藏任务栏读数"),
            ("保存统计", "提交最新键鼠计数"),
        ],
    );
    section(
        c,
        1,
        591,
        "键控",
        "SpaceKeys",
        &[
            ("单按空格", "松开时输入普通空格"),
            if m.modes.split {
                ("右空格 / F13", "开启第三候选后可选第 3 项")
            } else {
                ("标准 108 键", "F13 至 F15 保留原功能")
            },
            if m.modes.split {
                ("F14 / F15", "按住连续退格")
            } else {
                ("键盘配列", "可在键控设置中导入")
            },
            (&space_key(3), "打开或收起操作表"),
        ],
    );
}
