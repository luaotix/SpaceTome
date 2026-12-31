//! F1 guide and shared drawing primitives for the native windows.
pub(crate) mod appearance;
pub(crate) mod notice;
pub(crate) mod panel;
pub(crate) mod picker;
pub(crate) mod typeface;
pub(crate) mod wenxia;
use crate::native::wide;
use space_core::engine::{Binding, Modes};
use std::{cell::RefCell, collections::HashMap, mem::zeroed};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
pub const WIDTH: i32 = 940;
pub const CARD_HEIGHT: i32 = 810;
pub const PAUSE: u16 = 103;
pub const RELOAD: u16 = 104;
pub const MENU: u16 = 106;
pub const EXIT: u16 = space_protocol::window::HostCommand::Exit as u16;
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
    pub disabled: bool,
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
pub unsafe fn paint_guide(hwnd: HWND, external: HDC) {
    buffered(
        hwnd,
        true,
        external,
        scale(hwnd).max(0.8),
        space_theme::Module::Guide,
        |canvas| {
            MODEL.with(|m| guide::draw(canvas, &m.borrow()));
        },
    );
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
