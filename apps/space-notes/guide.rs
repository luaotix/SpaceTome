//! Read-only shortcut cards share the editor's toolbar and keyboard routing.
use super::*;
use chrome::*;

const PAGE: u32 = 0xf4efe6;
const BORDER: u32 = 0xd9d2c5;
const SOFT: u32 = 0x5c6777;
const GROUP: u32 = 0x45688e;
const CAP: u32 = 0xe7edf4;
type Entry = (&'static str, &'static str);
const GROUPS: &[(&str, &[Entry])] = &[
    (
        "编辑与排版",
        &[
            ("Ctrl+S", "保存当前文档"),
            ("Ctrl+Z/Ctrl+Y", "撤销 / 重做"),
            ("Ctrl+B", "加粗（**文字**）"),
            ("Ctrl+E", "清理空白行（有选区时仅清选区）"),
            ("Ctrl+F", "查找（Enter / Shift+Enter 跳转）"),
            ("Shift+Enter", "强制换行"),
        ],
    ),
    (
        "标签与文件",
        &[
            ("Ctrl+N", "新建便笺标签"),
            ("Ctrl+W", "关闭自由标签（速查页下返回）"),
            ("Ctrl+Tab", "切换到下一个标签"),
            ("Ctrl+Shift+Tab", "切换到上一个标签"),
            ("F2", "重命名当前文件"),
            ("中键点击标签", "关闭自由标签"),
        ],
    ),
    (
        "视图与窗口",
        &[
            ("Ctrl+T", "切换窗口置顶"),
            ("Ctrl+Shift+L", "显示 / 隐藏段号"),
            ("F11", "临时隐藏 / 恢复顶栏"),
            ("F1", "打开 / 关闭本速查页"),
            ("Esc", "关查找 / 退出速查页 / 关闭窗口"),
        ],
    ),
    (
        "鼠标与分栏",
        &[
            ("Ctrl+滚轮", "调字号（12–30 pt）"),
            ("Win+滚轮", "调窗口不透明度（30%–100%）"),
            ("Shift+滚轮", "多栏仅滚鼠标所在栏"),
            ("点击段号", "切换段落标记"),
            ("双击分隔线", "均分多栏宽度"),
        ],
    ),
    (
        "全局联动",
        &[
            ("默认空格+F2", "呼出 / 恢复 / 关闭便笺"),
            ("空格+7/空格+8", "后台上 / 下翻一屏（保留 2 行）"),
            ("默认空格+F1", "操作表（全局键可在主面板修改）"),
        ],
    ),
];
const HINT: &str = "无法修改 · 按 Esc / F1 或点击右上角「?」返回便笺";
const FOOT:&str="已禁用系统 RichEdit 原生格式快捷键（如 Ctrl+L / R / J / I / U / 1 / 2 / 5 等），保持纯 Markdown 排版一致。";

#[derive(Default)]
pub struct Guide {
    pub scroll: i32,
    max: i32,
    fonts: Option<GuideFonts>,
}
impl Guide {
    pub fn by(&mut self, amount: i32) {
        self.scroll = self.scroll.saturating_add(amount).clamp(0, self.max);
    }
}
struct GuideFonts {
    dpi: i32,
    title: Font,
    badge: Font,
    key: Font,
    group: Font,
    body: Font,
    hint: Font,
}
struct Page<'a> {
    dc: HDC,
    fonts: &'a GuideFonts,
}
impl Page<'_> {
    fn s(&self, n: i32) -> i32 {
        (n as f64 * self.fonts.dpi as f64 / 96.).round_ties_even() as i32
    }
    unsafe fn wrap(&self, font: HFONT, s: &str, width: i32) -> i32 {
        let mut r = area(0, 0, width, 0);
        let old = SelectObject(self.dc, font);
        DrawTextW(
            self.dc,
            wide(s).as_mut_ptr(),
            -1,
            &mut r,
            DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK,
        );
        SelectObject(self.dc, old);
        r.bottom
    }
    unsafe fn panel(&self, r: RECT, radius: i32, bg: u32, edge: u32) {
        if let Some(v) = Vector::new(self.dc) {
            v.rounded(
                r,
                radius as f32 * self.fonts.dpi as f32 / 96.,
                bg,
                Some(edge),
            );
        }
    }
    // Measuring and painting use the same key sequence and separators.
    unsafe fn keys(&self, chord: &str, where_: Option<(i32, i32)>) -> (i32, i32) {
        let (left, y) = where_.unwrap_or_default();
        let mut x = left;
        let font = self.fonts.key.raw();
        let h = measure(self.dc, font, "+").cy + 2 * self.s(3);
        for (combo, keys) in chord.split('/').enumerate() {
            for (index, key) in keys.split('+').enumerate() {
                if combo > 0 || index > 0 {
                    let (sep, gap) = if index == 0 {
                        ("/", self.s(8))
                    } else {
                        ("+", self.s(5))
                    };
                    let width = measure(self.dc, font, sep).cx;
                    x += gap;
                    // The slash has ink on both sides of its advance width.
                    if where_.is_some() {
                        words(
                            self.dc,
                            font,
                            area(x, y, x + width, y + h),
                            sep,
                            skin::controls().map_or(SOFT, |p| p.soft),
                            DT_SINGLELINE | DT_VCENTER | DT_NOCLIP,
                        );
                    }
                    x += width + gap;
                }
                let width = measure(self.dc, font, key).cx + self.s(9) * 2;
                if where_.is_some() {
                    let r = area(x, y, x + width, y + h);
                    self.panel(
                        r,
                        5,
                        skin::controls().map_or(CAP, |p| p.selected),
                        skin::controls().map_or(0xc1ccd9, |p| p.rim),
                    );
                    center(self.dc, font, r, key, skin::ui().text);
                }
                x += width;
            }
        }
        (x - left, h)
    }
    unsafe fn card(&self, r: RECT, title: &str, entries: &[Entry], paint: bool) -> i32 {
        let s = |v| self.s(v);
        let x = r.left + s(20);
        let right = r.right - s(20);
        let inner = (right - x).max(80);
        let title_h = measure(self.dc, self.fonts.group.raw(), title).cy;
        let title_y = r.top + s(16);
        let line = title_y + title_h + s(10);
        let top = line + s(12);
        let mut y = top;
        let mut rows = Vec::with_capacity(entries.len());
        for &(keys, desc) in entries {
            let (kw, kh) = self.keys(keys, None);
            let avail = inner - kw - s(16);
            let bounds = measure(self.dc, self.fonts.body.raw(), desc);
            let stacked = bounds.cx > avail && avail < s(240);
            let row = if stacked {
                kh + s(6) + self.wrap(self.fonts.body.raw(), desc, inner)
            } else if bounds.cx > avail {
                kh.max(self.wrap(self.fonts.body.raw(), desc, avail))
            } else {
                kh.max(bounds.cy)
            };
            rows.push((y, kw, kh, bounds.cx, stacked, row));
            y += row + s(14);
        }
        let bottom = y - s(14) + s(16);
        if paint && bottom >= 0 && r.top < r.bottom {
            if !skin::controls().is_some_and(|p| p.continuous()) {
                self.panel(
                    area(r.left, r.top, r.right, bottom),
                    8,
                    skin::controls().map_or(0xfbf9f5, |p| p.card),
                    skin::controls().map_or(BORDER, |p| p.line),
                );
            }
            words(
                self.dc,
                self.fonts.group.raw(),
                area(x, title_y, right, line),
                title,
                skin::controls().map_or(GROUP, |p| p.strong),
                DT_SINGLELINE,
            );
            if let Some(v) = Vector::new(self.dc) {
                v.rule(x, right, line, skin::controls().map_or(BORDER, |p| p.line));
            }
            for (&(keys, desc), (y, kw, kh, dw, stacked, row)) in entries.iter().zip(rows) {
                self.keys(
                    keys,
                    Some((x, if stacked { y } else { y + (row - kh) / 2 })),
                );
                let (left, top, flags) = if stacked {
                    (x, y + kh + s(6), DT_WORDBREAK)
                } else if dw <= inner - kw - s(16) {
                    (right - dw, y, DT_SINGLELINE | DT_VCENTER)
                } else {
                    (x + kw + s(16), y, DT_WORDBREAK)
                };
                words(
                    self.dc,
                    self.fonts.body.raw(),
                    area(left, top, right, y + row),
                    desc,
                    skin::ui().text,
                    flags,
                );
            }
        }
        bottom
    }
}
impl App {
    pub(super) unsafe fn draw_guide(&mut self, hits: &mut frame::Hits, dc: HDC, c: RECT) {
        let live = WindowFromDC(dc) == self.h;
        canvas::buffered(dc, c.right, c.bottom, |dc| {
            let _frame = (live && WindowFromDC(dc) == 0)
                .then(|| space_platform::gdi::motion::Frame::begin(self.h, dc, c, skin::motion()));
            self.guide_page(hits, dc, c, true);
        });
    }

    pub(super) unsafe fn guide_page(
        &mut self,
        hits: &mut frame::Hits,
        dc: HDC,
        c: RECT,
        paint: bool,
    ) {
        let dpi = self.dpi;
        if self.guide.fonts.as_ref().map(|f| f.dpi) != Some(dpi) {
            let f = |pt, bold| Font::ui(dpi, pt, bold);
            self.guide.fonts = Some(GuideFonts {
                dpi,
                title: f(24., true),
                badge: f(14., true),
                key: f(19., true),
                group: f(22., true),
                body: f(22., false),
                hint: f(15., false),
            });
        }
        let p = Page {
            dc,
            fonts: self.guide.fonts.as_ref().unwrap(),
        };
        let top = self.toolbar;
        let page = c.bottom - top;
        let s = |n| p.s(n);
        let content = |scroll| p.content(c, top, scroll, self.hover, self.pressed, paint);
        let (mut back, max) = content(self.guide.scroll);
        self.guide.max = max;
        if self.guide.scroll > max {
            // Reflow can turn a long column into two short ones. Draw the
            // clamped view into this same buffer before publishing its hits.
            self.guide.scroll = max;
            back = content(max).0;
        }
        if back.bottom > top {
            hits.zones.push((
                RECT {
                    top: back.top.max(top),
                    ..back
                },
                Action::Back,
            ));
        }
        let x = c.right - s(3);
        let track = area(x - s(10), top + s(8), x, c.bottom - s(8));
        self.compose_scroll(
            hits,
            paint.then_some(dc),
            scroll::HELP,
            scroll::Thumb::help(track, page, self.guide.max, self.guide.scroll, s(28)),
        );
    }
}

impl Page<'_> {
    unsafe fn content(
        &self,
        c: RECT,
        top: i32,
        scroll: i32,
        hover: Option<Action>,
        pressed: Option<Action>,
        paint: bool,
    ) -> (RECT, i32) {
        let p = self;
        let dc = p.dc;
        let s = |n| p.s(n);
        let left = s(22);
        let right = c.right - s(16) - s(10);
        let width = (right - left).max(180);
        let y = top + s(18) - scroll;
        if paint {
            fill(dc, c, skin::controls().map_or(PAGE, |p| p.paper));
            if let Some(stops) =
                skin::controls().and_then(|palette| palette.surface(c.bottom * 96 / p.fonts.dpi))
            {
                space_platform::gdi::gradient(dc, c, stops, 0);
            }
        }
        let name = "快捷键与操作速查";
        let t = measure(dc, p.fonts.title.raw(), name);
        let b = measure(dc, p.fonts.badge.raw(), "只读");
        let close = measure(dc, p.fonts.hint.raw(), "返回便笺");
        let close_h = close.cy + 2 * s(6);
        let header_h = close_h.max(t.cy);
        let close_y = y + (header_h - close_h) / 2;
        let back = area(
            right - close.cx - 2 * s(13),
            close_y,
            right,
            close_y + close_h,
        );
        let bw = b.cx + 2 * s(9);
        let bh = b.cy + 2 * s(3);
        let same = left + t.cx + s(10) + bw <= back.left - s(12);
        let (bx, by) = if same {
            (left + t.cx + s(10), y + (header_h - bh) / 2)
        } else {
            (left, y + header_h + s(6))
        };
        if paint {
            let tag = area(bx, by, bx + bw, by + bh);
            words(
                dc,
                p.fonts.title.raw(),
                area(left, y, back.left, y + header_h),
                name,
                skin::ui().text,
                DT_SINGLELINE | DT_VCENTER,
            );
            p.panel(
                area(tag.left, tag.top, tag.right + 1, tag.bottom + 1),
                5,
                skin::controls().map_or(CAP, |p| p.selected),
                skin::controls().map_or(0xa6b8cc, |p| p.line),
            );
            center(
                dc,
                p.fonts.badge.raw(),
                tag,
                "只读",
                skin::controls().map_or(GROUP, |p| p.strong),
            );
            let hot = hover == Some(Action::Back);
            p.panel(
                back,
                6,
                if pressed == Some(Action::Back) {
                    skin::controls().map_or(BORDER, |p| p.line)
                } else if hot {
                    skin::controls().map_or(0xe1dacb, |p| p.hover)
                } else {
                    skin::controls().map_or(0xece6da, |p| p.even)
                },
                if hot {
                    skin::ui().blue
                } else {
                    skin::controls().map_or(BORDER, |p| p.line)
                },
            );
            center(dc, p.fonts.hint.raw(), back, "返回便笺", skin::ui().text);
        }
        let hint = y + header_h + if same { 0 } else { bh + s(6) } + s(8);
        let end = hint + p.wrap(p.fonts.hint.raw(), HINT, width);
        if paint {
            words(
                dc,
                p.fonts.hint.raw(),
                area(left, hint, right, end + 2),
                HINT,
                skin::controls().map_or(SOFT, |p| p.soft),
                DT_WORDBREAK,
            );
        }
        let two = width >= s(1120);
        let col = if two { (width - s(18)) / 2 } else { width };
        let mut next = [end + s(18); 2];
        for &(group, rows) in GROUPS {
            let i = usize::from(two && next[1] < next[0]);
            let x = left + i as i32 * (col + s(18));
            next[i] = p.card(area(x, next[i], x + col, c.bottom), group, rows, paint) + s(16);
        }
        let foot = next[0].max(next[1]) + s(4);
        let end = foot + p.wrap(p.fonts.hint.raw(), FOOT, width);
        if paint {
            words(
                dc,
                p.fonts.hint.raw(),
                area(left, foot, right, end + 2),
                FOOT,
                skin::controls().map_or(SOFT, |p| p.soft),
                DT_WORDBREAK,
            );
        }
        (back, (end + scroll + s(20) - c.bottom).max(0))
    }
}
