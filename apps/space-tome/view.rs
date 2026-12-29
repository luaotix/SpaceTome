//! The F1 reading order is independent of action ID and mode. The preview
//! reuses the same catalog but each button plays a complete physical gesture.
pub(crate) mod appearance;
pub(crate) mod notice;
pub(crate) mod panel;
pub(crate) mod picker;
pub(crate) mod typeface;
use crate::native::wide;
use space_core::engine::{Binding, Modes};
use std::{cell::RefCell, collections::HashMap, mem::zeroed};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
pub const WIDTH: i32 = 940;
pub const HEIGHT: i32 = 700;
pub const CARD_HEIGHT: i32 = 810;
pub const LEFT: u16 = 101;
pub const RIGHT: u16 = 102;
pub const PAUSE: u16 = 103;
pub const RELOAD: u16 = 104;
pub const RESET: u16 = 105;
pub const MENU: u16 = 106;
pub const HIDE: u16 = 107;
pub const EXIT: u16 = space_protocol::window::HostCommand::Exit as u16;
pub const UPPER: u16 = 109;
pub const LOWER: u16 = 110;
pub const SAVE_STATS: u16 = 114;
pub const MONITOR: u16 = 115;
pub const SYS_SETTINGS: u16 = 116;
pub const APPEARANCE: u16 = 117;
pub const KEY_VIEW: u16 = 118;
pub const KEY_PAUSE: u16 = 119;
pub const SYS_ALERTS: u16 = 120;
pub const APP_NETWORK: u16 = 53;
pub const APP_HISTORY: u16 = 122;
pub const TOGGLE_NETWORK: u16 = 123;
pub const TAP: u16 = 112;
pub const COMPOSING: u16 = 113;
pub const SAMPLE:&str="在这里试试空格快捷键。选中这段文字，再点击 G。\r\n夏天的第一场雨落在窗台上，院子里安静了下来。\r\nThe quick brown fox jumps over the lazy dog.";
pub const EDIT: Box2 = Box2(47, 172, 846, 99);
pub fn rgb(n: u32) -> u32 {
    ((n & 255) << 16) | (n & 0xff00) | ((n >> 16) & 255)
}

#[derive(Clone, Copy)]
pub struct Box2(pub i32, pub i32, pub i32, pub i32);
impl Box2 {
    pub fn rect(self, s: f64) -> RECT {
        let p = |n: i32| (s * f64::from(n)).round() as i32;
        RECT {
            left: p(self.0),
            top: p(self.1),
            right: p(self.0 + self.2),
            bottom: p(self.1 + self.3),
        }
    }
    pub fn hit(self, x: i32, y: i32) -> bool {
        x >= self.0 && y >= self.1 && x < self.0 + self.2 && y < self.1 + self.3
    }
}
#[derive(Default)]
pub struct Model {
    pub guide: usize,
    pub guide_visits: space_platform::navigation::History<(usize, [i32; 2])>,
    pub modes: Modes,
    pub right: bool,
    pub disabled: bool,
    pub desktop: bool,
    pub status: String,
    pub hover: u16,
    pub chosen: u16,
    pub composing: bool,
}
thread_local! {pub static MODEL:RefCell<Model>=RefCell::new(Model::default());}
pub fn scale(hwnd: HWND) -> f64 {
    let mut r = unsafe { zeroed() };
    unsafe { GetClientRect(hwnd, &mut r) };
    (r.right.max(1) as f64) / WIDTH as f64
}
use space_platform::gdi::{Layer, Object, Paint, Selection};

struct Canvas {
    graphics: std::cell::OnceCell<Option<space_platform::gdiplus::Graphics>>,
    card: bool,
    dc: HDC,
    s: f64,
    fonts: HashMap<(i32, bool), Object>,
}
impl Canvas {
    // The canvas is scoped to the paint call, before RestoreDC and the end
    // of the enclosing bitmap selection. Never share graphics across HDCs.
    fn new(dc: HDC, s: f64, card: bool) -> Self {
        Self {
            dc,
            s,
            card,
            fonts: HashMap::new(),
            graphics: Default::default(),
        }
    }
    fn graphics(&self) -> Option<&space_platform::gdiplus::Graphics> {
        if self.dc == 0 {
            return None;
        }
        self.graphics
            .get_or_init(|| unsafe { space_platform::gdiplus::Graphics::new(self.dc) })
            .as_ref()
    }
    unsafe fn solid(&self, color: u32, draw: impl FnOnce(HBRUSH)) {
        let old = SetDCBrushColor(self.dc, rgb(color));
        draw(GetStockObject(DC_BRUSH));
        SetDCBrushColor(self.dc, old);
    }
    unsafe fn fill(&self, r: &RECT, color: u32) {
        self.solid(color, |brush| {
            FillRect(self.dc, r, brush);
        });
    }
    fn block(&self, area: Box2, color: u32, radius: i32) {
        if self.dc == 0 {
            return;
        }
        let r = area.rect(self.s);
        unsafe {
            if radius == 0 {
                self.fill(&r, color);
            } else {
                self.solid(color, |brush| {
                    let _brush = Selection::select(self.dc, brush);
                    let _pen = Selection::select(self.dc, GetStockObject(NULL_PEN));
                    let d = (self.s * radius as f64 * 2.).round() as i32;
                    RoundRect(self.dc, r.left, r.top, r.right + 1, r.bottom + 1, d, d);
                });
            }
        }
    }
    fn glaze(&self, area: Box2, skin: space_theme::Palette, radius: i32) {
        if let Some(colors) = skin.surface(area.3) {
            let r = area.rect(self.s);
            space_platform::gdi::gradient(
                self.dc,
                r,
                colors,
                (radius as f64 * self.s).round() as i32,
            );
        }
    }
    fn tab_edge(&self, skin: space_theme::Palette, area: Box2) {
        if skin.continuous() {
            let w = area.2.min(64) / 3;
            self.block(
                Box2(area.0 + (area.2 - w) / 2, area.1, w, 2),
                skin.accent,
                1,
            );
        }
    }
    fn text(&mut self, area: Box2, text: &str, size: i32, color: u32, bold: bool, center: bool) {
        unsafe {
            let font = self.fonts.entry((size, bold)).or_insert_with(|| {
                // WinForms uses point sizes, rounded once at the actual scale.
                if self.card {
                    font(
                        1.0,
                        (self.s * size as f64 * 96.0 / 72.0).round_ties_even() as i32,
                        bold,
                    )
                } else {
                    font(self.s, size, bold)
                }
            });
            let _font = Selection::select(self.dc, font.raw());
            SetTextColor(self.dc, rgb(color));
            SetBkMode(self.dc, TRANSPARENT as i32);
            let mut r = area.rect(self.s);
            if self.card {
                if !center {
                    r.left += (3.0 * self.s).round() as i32;
                }
                let mut metrics = zeroed();
                if GetTextMetricsW(self.dc, &mut metrics) != 0 {
                    let extra = (metrics.tmHeight - (r.bottom - r.top)).max(0);
                    r.top -= extra / 2;
                    r.bottom += extra - extra / 2;
                }
            }
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE
                    | DT_VCENTER
                    | DT_NOPREFIX
                    | DT_END_ELLIPSIS
                    | if center { DT_CENTER } else { DT_LEFT },
            );
        }
    }
}
pub fn font(scale: f64, px: i32, bold: bool) -> Object {
    typeface::create(
        "Microsoft YaHei UI",
        (scale * px as f64).round() as i32,
        if bold { 700 } else { 400 },
    )
}

const ROWS: [(&str, &[u8]); 6] = [
    ("移动及翻页", &[4, 5, 6, 7, 8, 9, 1, 2, 48, 49]),
    ("段落与文档", &[10, 11, 12, 13, 14, 15]),
    ("选择文字", &[16, 17, 18, 19, 20, 21]),
    ("编辑与插入", &[22, 23, 24, 25, 32, 33, 34]),
    ("标点与符号", &[26, 27, 28, 29, 30, 44, 45]),
    ("包裹选区", &[46, 35, 36, 31, 37, 38, 39]),
];
fn cells(split: bool, mut emit: impl FnMut(u16, Box2, &str)) {
    for (id, box2, label) in [
        (crate::frame::JILU_ACTION, Box2(412, 23, 103, 36), "迹录"),
        (3, Box2(525, 23, 103, 36), "操作表"),
        (
            crate::frame::SPACE_NOTES_ACTION,
            Box2(638, 23, 103, 36),
            "便笺",
        ),
        (
            crate::frame::SPACE_LAYOUT_ACTION,
            Box2(751, 23, 103, 36),
            "布局",
        ),
        (MENU, Box2(864, 23, 42, 36), "···"),
        (LEFT, Box2(34, 100, 115, 37), "左空格"),
        (RIGHT, Box2(154, 100, 135, 37), "右空格  F13"),
        (47, Box2(310, 100, 182, 37), ""),
        (43, Box2(502, 100, 202, 37), ""),
        (PAUSE, Box2(720, 100, 97, 37), ""),
        (RELOAD, Box2(825, 100, 81, 37), "重载"),
        (RESET, Box2(792, 293, 114, 32), "恢复示例"),
        (UPPER, Box2(34, 645, 145, 33), "F14  上方退格"),
        (LOWER, Box2(188, 645, 145, 33), "F15  左侧退格"),
        (TAP, Box2(350, 645, 123, 33), "单按空格"),
        (COMPOSING, Box2(482, 645, 171, 33), ""),
    ] {
        if !split {
            match id {
                LEFT | RIGHT | UPPER | LOWER | COMPOSING | 43 => continue,
                TAP => {
                    emit(TAP, Box2(34, 100, 260, 37), label);
                    continue;
                }
                _ => {}
            }
        }
        if matches!(id, 3 | 40 | 41 | 42) {
            emit(
                id,
                box2,
                &format!(
                    "{}  {label}",
                    &crate::shortcuts::binding_label(id as u8)
                        .replace(" + ", "+")
                        .replace("空格+", "")
                ),
            );
        } else {
            emit(id, box2, label);
        }
    }
    for (row, (_, keys)) in ROWS.iter().enumerate() {
        let n = keys.len() as i32;
        for (i, &id) in keys.iter().enumerate() {
            let x = 145 + 768 * (i as i32) / n;
            let right = 145 + 768 * (i as i32 + 1) / n;
            emit(
                id as u16,
                Box2(x, 343 + row as i32 * 49, right - x - 7, 41),
                "",
            );
        }
    }
}
pub fn hit(x: i32, y: i32) -> u16 {
    let mut found = 0;
    cells(MODEL.with(|m| m.borrow().modes.split), |id, area, _| {
        if area.hit(x, y) {
            found = id;
        }
    });
    found
}

fn preview(c: &mut Canvas, m: &Model) {
    let skin = crate::view::appearance::colors(space_theme::Module::Tools);
    c.block(Box2(0, 0, WIDTH, HEIGHT), skin.paper, 0);
    if skin.continuous() {
        c.glaze(Box2(0, 0, WIDTH, HEIGHT), skin, 0);
    } else {
        c.block(Box2(0, 0, WIDTH, 81), skin.even, 0);
    }
    c.text(
        Box2(34, 16, 229, 45),
        "SpaceTome",
        29,
        skin.ink,
        true,
        false,
    );
    c.block(
        Box2(208, 24, 150, 32),
        if m.disabled {
            skin.danger_fill()
        } else {
            skin.selected
        },
        6,
    );
    c.text(
        Box2(208, 24, 150, 32),
        if m.disabled {
            "快捷键已禁用"
        } else if m.desktop {
            "桌面模式"
        } else {
            "隔离试用"
        },
        15,
        if m.disabled {
            skin.danger(0x824231)
        } else {
            skin.active()
        },
        true,
        true,
    );
    c.block(Box2(34, 155, 872, 132), skin.card, 8);
    c.text(
        Box2(37, 292, 740, 34),
        &m.status,
        15,
        skin.strong,
        false,
        false,
    );
    if !m.modes.split {
        c.text(
            Box2(34, 644, 640, 35),
            "按住空格，再按上方标出的按键。也可以点击按钮练习。",
            15,
            skin.soft,
            false,
            false,
        );
    }
    c.text(
        Box2(676, 644, 231, 35),
        "练习框内的内容不会保存。",
        15,
        skin.soft,
        false,
        false,
    );
    for (i, (name, _)) in ROWS.iter().enumerate() {
        c.text(
            Box2(34, 343 + i as i32 * 49, 108, 41),
            name,
            16,
            skin.soft,
            true,
            false,
        );
    }
    cells(m.modes.split, |id, area, label| {
        let on = match id {
            LEFT => !m.right,
            RIGHT => m.right,
            47 => m.modes.word,
            43 => m.modes.third,
            PAUSE => m.disabled,
            COMPOSING => m.composing,
            _ => id == m.chosen,
        };
        let hover = m.hover == id;
        let bg = if on {
            if id == LEFT || id == RIGHT {
                skin.strong
            } else {
                skin.hover
            }
        } else if hover {
            skin.selected
        } else if area.1 >= 340 {
            skin.card
        } else {
            skin.even
        };
        c.block(area, bg, 6);
        let mode;
        let txt = match id {
            43 | 47 => {
                let (name, enabled) = if id == 47 {
                    ("默认按词", m.modes.word)
                } else {
                    ("第三候选", m.modes.third)
                };
                mode = format!(
                    "{}   {name}  ·  {}",
                    &crate::shortcuts::binding_label(id as u8)
                        .replace(" + ", "+")
                        .replace("空格+", ""),
                    if enabled { "开" } else { "关" }
                );
                &mode
            }
            PAUSE => {
                if m.disabled {
                    "恢复"
                } else {
                    "禁用"
                }
            }
            COMPOSING => {
                if m.composing {
                    "模拟候选窗  ·  可见"
                } else {
                    "模拟候选窗  ·  隐藏"
                }
            }
            _ => label,
        };
        if !txt.is_empty() {
            c.text(
                area,
                txt,
                15,
                if on && matches!(id, LEFT | RIGHT) {
                    skin.on_accent()
                } else {
                    skin.ink
                },
                true,
                true,
            );
            return;
        }
        if let Some(b) = Binding::by_id(id as u8) {
            let b2 = b.mapped(m.modes);
            let label = match b2.id {
                10 => "上段",
                12 => "下段",
                24 => "粘贴",
                26 => "冒号",
                27 => "问号",
                28 => "感叹号",
                29 => "省略号",
                30 => "小数点",
                32 => "日期时间",
                34 => "：“ ”",
                44 => "斜杠",
                45 => "反斜杠",
                48 => "便笺上翻",
                49 => "便笺下翻",
                _ => b2.label.strip_prefix("包裹").unwrap_or(b2.label),
            };
            c.text(
                Box2(area.0, area.1, area.2, 21),
                b.keys,
                16,
                skin.strong,
                true,
                true,
            );
            c.text(
                Box2(area.0, area.1 + 20, area.2, 19),
                label,
                13,
                skin.soft,
                false,
                true,
            );
        }
    });
}

type Row = (&'static [u8], &'static str);
struct Group(&'static str, usize, &'static [Row], &'static str);
fn label(id: u8) -> &'static str {
    Binding::by_id(id).expect("action ID").keys
}
fn chord(ids: &[u8]) -> String {
    let keys = ids.iter().map(|&id| label(id)).collect::<Vec<_>>();
    if keys.len() == 1 {
        return keys[0].into();
    }
    if keys[0] == "/" {
        return keys.join(" 、 ");
    }
    if let Some((leader, _)) = keys[0].split_once('+') {
        let mut tail = vec![];
        for key in &keys {
            let Some((prefix, letter)) = key.split_once('+') else {
                return keys.join(" / ");
            };
            if prefix != leader {
                return keys.join(" / ");
            }
            tail.push(letter);
        }
        return format!(
            "{} + {}",
            leader,
            tail.join(if keys.len() > 2 { "/" } else { " / " })
        );
    }
    keys.join(" / ")
}
fn card_groups() -> [Group; 5] {
    [
        Group(
            "移动与选择",
            0,
            &[
                (&[4, 5, 6, 7], "↑ / ← / ↓ / →"),
                (&[8, 9], "行首 / 行尾"),
                (&[10, 11, 12, 13], "Ctrl＋上 / 下，按词 ← / →"),
                (&[14, 15], "文首 / 文尾"),
                (&[16, 17, 18, 19], "Shift＋方向键（选择）"),
                (&[20, 21], "按词选择"),
            ],
            "",
        ),
        Group(
            "编辑与翻页",
            0,
            &[
                (&[22, 23], "复制 / 剪切"),
                (&[24, 25], "粘贴 / 撤销"),
                (&[1, 2], "上翻页 / 下翻页"),
                (&[32], "当前日期与时间"),
            ],
            "",
        ),
        Group(
            "面板与工具",
            0,
            &[
                (&[3], "操作表（打开／收起）"),
                (&[40], "便笺（打开／恢复／关闭）"),
                (&[50], "剪藏 · 文匣（打开／恢复／收起）"),
                (&[48, 49], "便笺上／下翻屏"),
                (&[42], "迹录（打开统计）"),
                (&[41], "窗序（打开／退出）"),
                (&[51], "混音"),
                (&[52], "机况"),
                (&[53], "应用网络"),
                (&[54], "SpaceTome 设置"),
                (&[55], "屏幕取色"),
            ],
            "",
        ),
        Group(
            "标点与单个符号",
            1,
            &[
                (&[26, 27], "冒号 : ／ 问号 ?"),
                (&[28], "感叹号 !"),
                (&[29], "省略号 / ^"),
                (&[33], "左双引号 “"),
                (&[30], "半角小数点 ."),
                (&[44, 45], "半角斜杠 /、反斜杠 \\"),
            ],
            "E / R / T / F 随输入法中英文变化。",
        ),
        Group(
            "成对符号",
            1,
            &[
                (&[46], "（ ）"),
                (&[35], "【 】"),
                (&[36], "『 』"),
                (&[31], "反引号  ` `"),
                (&[37], "‘ ’"),
                (&[38], "「 」"),
                (&[39], "“ ”"),
                (&[34], "：“ ”（光标居中）"),
            ],
            "选中文字自动包裹；B 仅输入。",
        ),
    ]
}
#[cfg(test)]
#[test]
fn card_matches_physical_catalogue() {
    {
        let groups = card_groups();
        let mut ids = vec![43, 47];
        let rows = groups
            .iter()
            .flat_map(|g| g.2)
            .map(|(keys, _)| {
                ids.extend_from_slice(keys);
                chord(keys)
            })
            .collect::<Vec<_>>();
        ids.sort_unstable();
        assert_eq!(ids, (1u8..=55).collect::<Vec<_>>());
        assert_eq!(
            rows,
            [
                "I / J / K / L",
                "H / N",
                "D + I/J/K/L",
                "A + H / N",
                "S + I/J/K/L",
                "A + J / L",
                "C / X",
                "V / Z",
                "- / =",
                "6",
                "F1",
                "F2",
                "F3",
                "7 / 8",
                "F6",
                "F7",
                "",
                "",
                "",
                "",
                "",
                "E / R",
                "T",
                "F",
                "Y",
                ".",
                "/ 、 \\",
                "9",
                "[",
                "]",
                "\x60",
                "'",
                "U",
                "G",
                "B"
            ]
        );
    }
}
pub(crate) mod guide;
pub unsafe fn paint(hwnd: HWND, card: bool, external: HDC) {
    let s = if card {
        scale(hwnd).max(0.8)
    } else {
        scale(hwnd)
    };
    let module = if card {
        space_theme::Module::Guide
    } else {
        space_theme::Module::Tools
    };
    buffered(hwnd, card, external, s, module, |canvas| {
        MODEL.with(|m| {
            let state = m.borrow();
            if card {
                guide::draw(canvas, &state);
            } else {
                preview(canvas, &state);
            }
        })
    });
}

unsafe fn buffered(
    hwnd: HWND,
    card: bool,
    external: HDC,
    s: f64,
    module: space_theme::Module,
    draw: impl FnOnce(&mut Canvas),
) {
    let paint = Paint::begin(hwnd, external);
    let out = paint.raw();
    if out == 0 {
        return;
    }
    let mut rect = zeroed();
    GetClientRect(hwnd, &mut rect);
    let Some(layer) = Layer::new(out, rect.right.max(1), rect.bottom.max(1)) else {
        return;
    };
    let buffer = layer.raw();
    if card {
        SetViewportOrgEx(
            buffer,
            -GetScrollPos(hwnd, SB_HORZ),
            -GetScrollPos(hwnd, SB_VERT),
            std::ptr::null_mut(),
        );
    }
    let animation = (external == 0).then(|| {
        let mut pt: POINT = zeroed();
        GetViewportOrgEx(buffer, &mut pt);
        let mut dirty = rect;
        OffsetRect(&mut dirty, -pt.x, -pt.y);
        space_platform::gdi::motion::Frame::at(
            hwnd,
            buffer,
            dirty,
            appearance::resolved(module).rim().level(),
            [pt.x, pt.y],
        )
    });
    let mut c = Canvas::new(buffer, s, card);
    draw(&mut c);
    drop(c);
    drop(animation);
    if card {
        SetViewportOrgEx(buffer, 0, 0, std::ptr::null_mut());
    }
    BitBlt(out, 0, 0, rect.right, rect.bottom, buffer, 0, 0, SRCCOPY);
}
