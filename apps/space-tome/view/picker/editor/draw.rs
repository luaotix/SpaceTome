//! One logical layout for pointer targets, rendering and the single native text control.
use super::*;
use space_platform::{
    gdi::{Layer, Paint, Selection},
    gdiplus::{Graphics, Path},
};
use space_theme::{mix, Finish, Palette};
use std::collections::BTreeMap;
use windows_sys::Win32::Graphics::GdiPlus as gp;
pub(super) fn palette() -> Palette {
    crate::view::appearance::colors(space_theme::Module::Color)
}
#[derive(Default)]
pub(super) struct Scene {
    pub hits: Vec<(B, A)>,
    pub k: f64,
    pub offset: (i32, i32),
    pub limit: i32,
    wheel: Vec<u32>,
    key: (i32, u32, u32),
}
impl Scene {
    pub fn hit(&self, lp: isize) -> (i32, i32, Option<A>) {
        let (dx, dy) = self.offset;
        let x = ((lp as i16 as i32 - dx) as f64 / self.k).round() as i32;
        let y = (((lp >> 16) as i16 as i32 - dy) as f64 / self.k).round() as i32;
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(b, a)| {
                b.hit(x, y)
                    && (!matches!(a, A::Tile(_) | A::Name(_) | A::Group(_))
                        || (204..554).contains(&y))
                    && (*a != A::Control(0) || (x - 278).pow(2) + (y - 331).pow(2) <= 132 * 132)
            })
            .map(|(_, a)| *a);
        (x, y, hit)
    }
    fn thumb(&self) -> i32 {
        (350 * 350 / (350 + self.limit)).max(26)
    }
    pub fn track_scroll(&self, y: i32) -> i32 {
        let len = (350 - self.thumb()).max(1);
        (y - 204 - self.thumb() / 2).clamp(0, len) * self.limit / len
    }
}
pub(super) fn font(style: &picker::Fonts, k: f64, size: i32, kind: u8, bold: bool) -> Object {
    let (name, delta) = match kind {
        2 => ("Segoe MDL2 Assets", 0),
        1 => (style.digits.as_str(), style.numbers - 20),
        _ => (
            style.ui.as_str(),
            if size < 14 {
                style.secondary - 17
            } else {
                style.body - 20
            },
        ),
    };
    let size = (size + delta.clamp(-4, 5) / 2).max(9);
    unsafe {
        Object::from_raw(CreateFontW(
            -(k * size as f64).round().max(1.) as i32,
            0,
            0,
            0,
            if kind == 2 {
                400
            } else if bold || style.bold {
                700
            } else {
                400
            },
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            0,
            0,
            CLEARTYPE_QUALITY.into(),
            0,
            name.encode_utf16().chain([0]).collect::<Vec<_>>().as_ptr(),
        ))
    }
}
struct Canvas<'a> {
    dc: isize,
    k: f64,
    scene: &'a mut Scene,
    style: picker::Fonts,
    p: Palette,
    hot: Option<A>,
    fonts: BTreeMap<(i32, u8, bool), Object>,
}
impl Canvas<'_> {
    // Validate the font handles selected for real labels and numbers on the isolated station.
    fn font_probe(&self) -> isize {
        for (kind, name) in [(0, &self.style.ui), (1, &self.style.digits)] {
            let Some((_, font)) = self
                .fonts
                .iter()
                .find(|((_, role, bold), _)| *role == kind && !*bold)
            else {
                return 0;
            };
            let mut lf: LOGFONTW = unsafe { zeroed() };
            if unsafe {
                GetObjectW(
                    font.raw(),
                    std::mem::size_of::<LOGFONTW>() as i32,
                    (&mut lf as *mut LOGFONTW).cast(),
                )
            } == 0
            {
                return 0;
            }
            let face = String::from_utf16_lossy(&lf.lfFaceName);
            if face.trim_end_matches('\0') != name
                || lf.lfWeight != if self.style.bold { 700 } else { 400 }
            {
                return 0;
            }
        }
        self.style.bold as isize + 1
    }
    fn rect(&self, b: B, c: u32, r: i32) {
        self.tint(b, c, r, 255);
    }
    fn finish(&self, b: B, material: Finish, radius: i32) {
        let r = b.rect(self.k);
        let px = (self.k * radius as f64).round() as i32;
        if !gdi::bevel(self.dc, r, material.mesh(), material.edges(), px) {
            self.rect(b, material.edges().1, radius);
            gdi::gradient(self.dc, r, material.mesh(), px);
        }
    }
    fn bed(&self, b: B, radius: i32, alpha: u32) {
        if self.p.tactile() {
            self.finish(
                B(b.0 - 2, b.1 - 2, b.2 + 4, b.3 + 6),
                Finish::Inset,
                radius + 2,
            );
            self.rect(b, self.p.card, radius);
        } else {
            self.tint(b, self.p.card, radius, alpha);
        }
    }
    fn paints(&mut self, page: Page) {
        // Real paint wells. Reuse the harmony/undo path while editing, and
        // the library's colour-family filters on the other two pages.
        let editing = page == Page::Edit;
        self.finish(B(17, 297, 54, 274), Finish::Inset, 22);
        for (i, (paint, tone)) in [
            (0xed7357, 0),
            (0xf5bc4a, 2),
            (0x77b876, 3),
            (0x32aba0, 4),
            (0x558bc7, 5),
            (0xb78bd3, 6),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 306 + i as i32 * 44;
            let action = if editing {
                A::Harmony(paint)
            } else {
                A::Tone(tone)
            };
            self.hit(B(21, y - 3, 46, 42), action);
            self.finish(
                B(25, y, 38, 38),
                if self.hot == Some(action) {
                    Finish::Amber
                } else {
                    Finish::Ivory
                },
                19,
            );
            self.rect(B(28, y + 3, 32, 31), mix(paint, 0x482c20, 0.4), 16);
            self.rect(B(29, y + 4, 30, 27), paint, 14);
            self.tint(B(34, y + 7, 12, 5), 0xffffff, 3, 141);
        }
    }
    fn tint(&self, b: B, c: u32, r: i32, alpha: u32) {
        unsafe {
            if r == 0 {
                let fill = Object::solid(rgb(c));
                FillRect(self.dc, &b.rect(self.k), fill.raw());
                return;
            }
            let (Some(g), Some(path)) = (Graphics::new(self.dc), Path::new()) else {
                return;
            };
            let k = self.k as f32;
            let [x, y, w, h, d] =
                [b.0, b.1, b.2, b.3, (r * 2).min(b.2).min(b.3)].map(|n| n as f32 * k);
            for (a, b, start) in [
                (x, y, 180.),
                (x + w - d, y, 270.),
                (x + w - d, y + h - d, 0.),
                (x, y + h - d, 90.),
            ] {
                gp::GdipAddPathArc(path.raw(), a, b, d, d, start, 90.);
            }
            gp::GdipClosePathFigure(path.raw());
            gp::GdipSetSolidFillColor(g.brush(), alpha << 24 | c);
            gp::GdipFillPath(g.graphics(), g.brush(), path.raw());
        }
    }
    fn text(&mut self, b: B, t: &str, size: i32, c: u32, kind: u8, flags: u32) {
        if t.is_empty() {
            return;
        }
        let key = (size.abs(), kind, size < 0);
        let f = self
            .fonts
            .entry(key)
            .or_insert_with(|| font(&self.style, self.k, key.0, kind, key.2));
        unsafe {
            let _s = Selection::select(self.dc, f.raw());
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, rgb(c));
            DrawTextW(
                self.dc,
                t.encode_utf16().chain([0]).collect::<Vec<_>>().as_ptr(),
                -1,
                &mut b.rect(self.k),
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | flags,
            );
        }
    }
    fn label(&mut self, b: B, t: &str, size: i32, c: u32) {
        self.text(b, t, size, c, 0, DT_CENTER)
    }
    fn icon(&mut self, b: B, t: &str, size: i32, c: u32) {
        self.text(b, t, size, c, 2, DT_CENTER)
    }
    fn hit(&mut self, b: B, a: A) {
        self.scene.hits.push((b, a));
    }
    fn button(&mut self, b: B, a: A, active: bool) {
        self.hit(b, a);
        if self.p.tactile() {
            let face = if self.hot == Some(a) {
                if a == A::Close {
                    Finish::Coral
                } else {
                    Finish::Amber
                }
            } else if active {
                Finish::Mint
            } else {
                Finish::Ivory
            };
            self.finish(b, face, 10);
        } else if active || self.hot == Some(a) {
            self.rect(
                b,
                if active {
                    self.p.selected
                } else if a == A::Close {
                    self.p.danger_fill()
                } else {
                    self.p.hover
                },
                11,
            );
        }
    }
    fn header(&mut self, s: &Studio, t: &State) {
        let p = self.p;
        let pinned = s.pinned.get();
        if p.tactile() {
            self.rect(B(88, 6, 818, 572), p.paper, 21);
            self.paints(t.visit.page);
        }
        // Same geometry as SpaceColor.svg. Use the current theme for the shell.
        self.rect(B(30, 12, 28, 28), p.accent, 6);
        unsafe {
            if let (Some(g), Some(path)) = (Graphics::new(self.dc), Path::new()) {
                let k = self.k as f32;
                let x = |u: f32| (30. + u * 28. / 64.) * k;
                let y = |v: f32| (12. + v * 28. / 64.) * k;
                gp::GdipAddPathLine(path.raw(), x(51.), y(12.), x(43.), y(20.));
                gp::GdipAddPathArc(
                    path.raw(),
                    x(18.),
                    y(20.),
                    x(24.) - x(0.),
                    y(24.) - y(0.),
                    270.,
                    -180.,
                );
                gp::GdipAddPathLine(path.raw(), x(43.), y(44.), x(51.), y(52.));
                gp::GdipAddPathArc(
                    path.raw(),
                    x(10.),
                    y(12.),
                    x(40.) - x(0.),
                    y(40.) - y(0.),
                    90.,
                    180.,
                );
                gp::GdipClosePathFigure(path.raw());
                gp::GdipSetSolidFillColor(g.brush(), 0xff000000 | p.on_accent());
                gp::GdipFillPath(g.graphics(), g.brush(), path.raw());
                for (u, v, c) in [
                    (48., 23., 0xffc76f),
                    (30., 23., 0xf28e86),
                    (48., 41., 0x75dbcf),
                    (30., 41., 0x9ab8f8),
                ] {
                    gp::GdipResetPath(path.raw());
                    gp::GdipAddPathLine(path.raw(), x(39.), y(v), x(u), y(32.));
                    gp::GdipAddPathLine(path.raw(), x(u), y(32.), x(39.), y(32.));
                    gp::GdipClosePathFigure(path.raw());
                    gp::GdipSetSolidFillColor(g.brush(), 0xff000000 | c);
                    gp::GdipFillPath(g.graphics(), g.brush(), path.raw());
                }
            }
            if let (Some(g), Some(path)) = (Graphics::new(self.dc), Path::new()) {
                let k = self.k as f32;
                gp::GdipAddPathBezier(
                    path.raw(),
                    171. * k,
                    0.,
                    308. * k,
                    57. * k,
                    306. * k,
                    -15. * k,
                    453. * k,
                    13. * k,
                );
                gp::GdipAddPathBezier(
                    path.raw(),
                    453. * k,
                    13. * k,
                    561. * k,
                    38. * k,
                    604. * k,
                    62. * k,
                    682. * k,
                    0.,
                );
                gp::GdipAddPathLine(path.raw(), 682. * k, 0., 171. * k, 0.);
                gp::GdipSetSolidFillColor(g.brush(), 0x10000000 | p.accent);
                gp::GdipFillPath(g.graphics(), g.brush(), path.raw());
            }
        }
        self.label(B(62, 5, 106, 42), "SpaceColor", -17, p.strong);
        let x = if pinned { 696 } else { 813 };
        for (i, (a, g)) in [
            (A::Settings, "\u{e713}"),
            (A::Pin, ""),
            (A::Min, "\u{e921}"),
            (
                A::Max,
                if unsafe { IsZoomed(s.hwnd) } == 0 {
                    "\u{e922}"
                } else {
                    "\u{e923}"
                },
            ),
            (A::Close, "\u{e8bb}"),
        ]
        .iter()
        .enumerate()
        {
            if i >= 2 && !pinned {
                break;
            }
            let b = B(x + i as i32 * 39, 9, 35, 34);
            self.button(b, *a, i == 0 && t.settings);
            if *a == A::Pin {
                if self.dc != 0 {
                    if let Some(g) = unsafe { space_platform::gdiplus::Graphics::new(self.dc) } {
                        let ink = if pinned || self.hot == Some(A::Pin) {
                            p.strong
                        } else {
                            p.soft
                        };
                        g.pin(
                            ((b.0 + b.2 / 2) as f32, (b.1 + b.3 / 2) as f32),
                            self.k as f32,
                            1.,
                            pinned,
                            ink,
                        );
                    }
                }
            } else {
                self.icon(b, g, if i < 2 { 17 } else { 13 }, p.strong);
            }
        }
        for (i, (page, name, g)) in [
            (Page::Edit, "调色", "\u{e790}"),
            (Page::Library, "传统色", "\u{e8f1}"),
            (Page::Saved, "收藏", "\u{e734}"),
        ]
        .iter()
        .enumerate()
        {
            let y = 58 + 76 * i as i32;
            let selected = *page == t.visit.page;
            let a = A::Page(*page);
            let b = B(10, y, 68, 68);
            self.hit(b, a);
            if p.tactile() {
                self.finish(
                    b,
                    if self.hot == Some(a) {
                        Finish::Amber
                    } else if selected {
                        Finish::Mint
                    } else {
                        Finish::Ivory
                    },
                    16,
                );
            } else if selected || self.hot == Some(a) {
                self.tint(b, if selected { p.selected } else { p.hover }, 20, 215);
            }
            let c = if selected { p.strong } else { p.soft };
            if selected {
                self.rect(B(10, y + 23, 3, 22), p.accent, 2);
            }
            self.icon(B(10, y + 8, 68, 26), g, 20, c);
            self.label(
                B(10, y + 35, 68, 24),
                name,
                if selected { -14 } else { 14 },
                c,
            );
        }
        let val = t.hsv.rgb();
        if p.tactile() {
            self.finish(B(101, 59, 276, 54), Finish::Inset, 16);
        }
        self.rect(B(104, 62, 270, 48), val, 13);
        self.rect(B(104, 62, 78, 48), t.original, 13);
        self.rect(B(143, 62, 39, 48), t.original, 0);
        self.rect(
            B(181, 65, 1, 42),
            mix(t.original, color::ink(t.original), 0.3),
            0,
        );
        self.hit(B(104, 62, 78, 48), A::Original);
        self.label(B(104, 62, 78, 48), "原色", 13, color::ink(t.original));
        self.hit(B(182, 62, 192, 48), A::Copy(0));
        self.text(
            B(188, 62, 144, 48),
            &hex(val, t.prefix),
            -20,
            color::ink(val),
            1,
            DT_CENTER,
        );
        self.icon(B(319, 62, 35, 48), "\u{e8c8}", 14, color::ink(val));
        let saved = t.saved.contains(&hex(val, true));
        self.button(B(386, 65, 41, 42), A::Favorite, saved);
        self.icon(
            B(386, 65, 41, 42),
            if saved { "\u{e735}" } else { "\u{e734}" },
            19,
            p.strong,
        );
        let hint = if !t.hint.is_empty() {
            t.hint
        } else {
            match self.hot {
                Some(A::Settings) => "调色设置",
                Some(A::Pin) => {
                    if pinned {
                        "取消常驻"
                    } else {
                        "常驻窗口"
                    }
                }
                Some(A::Name(_)) => "右键复制色名",
                Some(A::Undo(false)) => "撤销  Ctrl + Z",
                Some(A::Undo(true)) => "重做  Ctrl + Y",
                Some(A::Copy(_)) => "复制色值",
                Some(A::Favorite) => {
                    if saved {
                        "取消收藏"
                    } else {
                        "收藏当前颜色"
                    }
                }
                Some(A::Original) => "恢复初始颜色",
                Some(A::Harmony(_)) if p.tactile() => "用这格颜料调色",
                Some(A::Tone(_)) if p.tactile() => "按色系筛选，再点一次取消",
                _ => "",
            }
        };
        self.label(B(429, 65, 240, 42), hint, 13, p.strong);
        for (i, (g, enabled)) in [
            ("\u{e7a7}", !t.past.is_empty()),
            ("\u{e7a6}", !t.future.is_empty()),
        ]
        .iter()
        .enumerate()
        {
            let b = B(677 + i as i32 * 42, 65, 41, 42);
            if *enabled {
                self.button(b, A::Undo(i == 1), false);
            }
            self.icon(
                b,
                g,
                16,
                if *enabled {
                    p.strong
                } else {
                    mix(p.soft, p.paper, 0.6)
                },
            );
        }
        let b = B(772, 65, 124, 42);
        self.hit(b, A::Sample);
        if p.tactile() && self.hot != Some(A::Sample) {
            self.finish(b, Finish::Teal, 12);
        } else {
            self.rect(
                b,
                if self.hot == Some(A::Sample) {
                    mix(p.accent, p.ink, 0.13)
                } else {
                    p.accent
                },
                12,
            );
        }
        self.icon(B(783, 65, 27, 42), "\u{ef3c}", 17, p.on_accent());
        self.label(B(806, 65, 82, 42), "屏幕取色", -14, p.on_accent());
    }
    fn options(&mut self, t: &State, pinned: bool) {
        let p = self.p;
        let x = if pinned { 609 } else { 726 };
        self.scene
            .hits
            .retain(|(_, a)| matches!(a, A::Settings | A::Pin | A::Min | A::Max | A::Close));
        self.rect(B(x, 48, 170, 94), p.line, 15);
        self.rect(B(x + 1, 49, 168, 92), p.card, 14);
        for (i, (a, text, icon)) in [
            (
                A::Prefix,
                "HEX 色值带 #",
                if t.prefix { "\u{e73e}" } else { "\u{e739}" },
            ),
            (A::Theme, "外观与字体", "\u{e790}"),
        ]
        .iter()
        .enumerate()
        {
            let y = 54 + 42 * i as i32;
            self.button(B(x + 6, y, 158, 40), *a, false);
            self.icon(B(x + 10, y, 32, 40), icon, 15, p.strong);
            self.label(B(x + 42, y, 115, 40), text, 14, p.ink);
        }
    }
    fn ring(&self, x: i32, y: i32, c: u32) {
        if self.p.tactile() {
            self.finish(B(x - 13, y - 13, 26, 26), Finish::Brass, 13);
        }
        for (r, col) in [(10, 0x102020), (8, 0xffffff), (6, c)] {
            self.rect(B(x - r, y - r, 2 * r, 2 * r), col, r);
        }
    }
    fn bitmap(&self, r: NativeRect, n: i32, pixels: &[u32]) {
        let height = (pixels.len() / n as usize) as i32;
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = n;
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            StretchDIBits(
                self.dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                0,
                0,
                n,
                height,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
    fn wheel(&mut self, hsv: Hsv) {
        let p = self.p;
        let r = B(150, 203, 256, 256).rect(self.k);
        let n = (r.right - r.left).clamp(1, 1024);
        let key = (n, (hsv.2 * 65535.).round() as u32, p.card);
        if self.scene.key != key {
            let data = &mut self.scene.wheel;
            data.clear();
            let rad = n as f64 / 2.;
            for y in 0..n {
                let dy = rad - y as f64 - 0.5;
                for x in 0..n {
                    let dx = x as f64 + 0.5 - rad;
                    let d = (dx * dx + dy * dy).sqrt();
                    let c = if d > rad + 0.5 {
                        p.card
                    } else {
                        let c = Hsv(dx.atan2(dy).to_degrees(), (d / rad).min(1.), hsv.2).rgb();
                        if d < rad - 0.5 {
                            c
                        } else {
                            mix(c, p.card, d - rad + 0.5)
                        }
                    };
                    data.push(c);
                }
            }
            self.scene.key = key;
        }
        self.bitmap(r, n, &self.scene.wheel);
        if p.tactile() {
            // Keep the hue bitmap and all sample swatches unshaded.
            for step in 0..72 {
                let a = std::f64::consts::TAU * step as f64 / 72.;
                let big = step % 6 == 0;
                let d = if big { 4 } else { 2 };
                let x = 278 + (a.sin() * 135.).round() as i32;
                let y = 331 - (a.cos() * 135.).round() as i32;
                self.rect(
                    B(x - d / 2, y - d / 2, d, d),
                    if big { 0x874822 } else { 0xcfad83 },
                    d / 2,
                );
            }
        }
        self.hit(B(150, 203, 256, 256), A::Control(0));
        let angle = hsv.0.to_radians();
        self.ring(
            278 + (128. * angle.sin() * hsv.1).round() as i32,
            331 - (128. * angle.cos() * hsv.1).round() as i32,
            hsv.rgb(),
        );
        for (i, (name, v)) in [("饱和度", hsv.1), ("明度", hsv.2)].iter().enumerate() {
            let y = 498 + 48 * i as i32;
            self.text(B(150, y - 37, 120, 22), name, 13, p.soft, 0, DT_LEFT);
            self.text(
                B(286, y - 37, 120, 22),
                &format!("{}%", color::number(*v * 100.)),
                13,
                p.ink,
                1,
                DT_RIGHT,
            );
            let r = B(150, y - 9, 256, 18).rect(self.k);
            if p.tactile() {
                self.finish(B(147, y - 12, 262, 24), Finish::Inset, 12);
            }
            unsafe {
                let old = SaveDC(self.dc);
                let size = r.bottom - r.top;
                let clip = Object::from_raw(CreateRoundRectRgn(
                    r.left,
                    r.top,
                    r.right + 1,
                    r.bottom + 1,
                    size,
                    size,
                ));
                ExtSelectClipRgn(self.dc, clip.raw(), RGN_AND);
                // A single scanline spans the slider. Stretch it vertically in one blit.
                let values: [u32; 256] = std::array::from_fn(|j| {
                    let mut c = hsv;
                    if i == 0 {
                        c.1 = j as f64 / 255.
                    } else {
                        c.2 = j as f64 / 255.
                    }
                    c.rgb()
                });
                self.bitmap(r, 256, &values);
                RestoreDC(self.dc, old);
            }
            self.hit(B(140, y - 14, 276, 28), A::Control(i + 1));
            self.ring(150 + (256. * v).round() as i32, y, hsv.rgb());
        }
    }
    fn editor(&mut self, t: &State) {
        let p = self.p;
        self.bed(B(104, 120, 792, 56), 18, 177);
        let groups: [(&str, &[i32]); 4] = [
            ("互补色", &[180]),
            ("类似色", &[-30, 30]),
            ("三角色", &[-120, 120]),
            ("四角色", &[90, 180, 270]),
        ];
        for (i, (name, angles)) in groups.iter().enumerate() {
            let x = 104 + 198 * i as i32;
            if i > 0 {
                self.rect(B(x, 132, 1, 32), p.line, 0);
            }
            self.label(B(x + 7, 121, 69, 54), name, 14, p.soft);
            let step = 102 / angles.len() as i32;
            for (j, d) in angles.iter().enumerate() {
                let mut h = t.hsv;
                h.0 += f64::from(*d);
                let b = B(x + 79 + j as i32 * step, 133, step - 5, 30);
                if p.tactile() {
                    self.finish(B(b.0 - 2, 131, b.2 + 4, 34), Finish::Inset, 9);
                }
                self.rect(b, h.rgb(), 7);
                self.hit(b, A::Harmony(h.rgb()));
            }
        }
        self.bed(B(104, 186, 348, 386), 19, 255);
        self.wheel(t.hsv);
        self.bed(B(466, 186, 430, 386), 19, 228);
        self.label(B(480, 197, 74, 31), "颜色数值", -16, p.ink);
        self.text(
            B(580, 197, 298, 31),
            "输入色值后按 Enter 确认",
            13,
            p.soft,
            0,
            DT_RIGHT,
        );
        for (i, name) in color::LABEL.iter().enumerate() {
            let y = 239 + 45 * i as i32;
            self.text(B(484, y, 78, 37), name, -14, p.ink, 0, DT_LEFT);
            let b = B(563, y, 276, 37);
            self.hit(b, A::Field(i));
            self.rect(
                b,
                if self.hot == Some(A::Field(i)) {
                    p.accent
                } else {
                    mix(p.line, p.field, 0.45)
                },
                9,
            );
            self.rect(B(564, y + 1, 274, 35), p.field, 8);
            self.text(
                B(573, y, 259, 37),
                &t.hsv.value(i, t.prefix),
                14,
                p.ink,
                1,
                DT_LEFT,
            );
            let b = B(843, y, 37, 37);
            self.button(b, A::Copy(i), false);
            self.icon(b, "\u{e8c8}", 14, p.soft);
        }
    }
    fn library(&mut self, t: &mut State) {
        let v = &mut t.visit;
        let p = self.p;
        let heritage = v.page == Page::Library;
        self.bed(B(104, 120, 792, 452), 19, 200);
        if heritage {
            for (i, name) in ["故宫 24 节气", "中国传统色", "日本传统色"]
                .iter()
                .enumerate()
            {
                let b = B(117 + i as i32 * 116, 130, 113, 34);
                self.button(b, A::Book(i), v.book == i);
                self.label(
                    b,
                    name,
                    if i == v.book { -14 } else { 14 },
                    if v.book == i { p.strong } else { p.soft },
                );
            }
        } else {
            self.label(B(116, 130, 66, 34), "收藏", -17, p.ink);
        }
        let b = B(626, 130, 252, 34);
        self.hit(b, A::Query);
        self.rect(b, p.field, 11);
        self.text(
            B(640, 130, 222, 34),
            if v.query.is_empty() {
                "搜索色名、分组或 HEX"
            } else {
                &v.query
            },
            13,
            if v.query.is_empty() { p.soft } else { p.ink },
            0,
            DT_LEFT,
        );
        for (i, c) in [
            0xd65863, 0xe28949, 0xe8bf43, 0x4d9a67, 0x40a8a7, 0x467cb9, 0x9067b4, 0xfdfdfd,
            0x949494, 0x282833,
        ]
        .iter()
        .enumerate()
        {
            let x = 122 + 35 * i as i32;
            self.hit(B(x, 168, 32, 30), A::Tone(i));
            let active = v.tone == Some(i);
            if active || self.hot == Some(A::Tone(i)) {
                self.rect(B(x + 2, 169, 28, 28), p.strong, 15);
                self.rect(B(x + 4, 171, 24, 24), p.card, 12);
            }
            self.rect(B(x + 6, 173, 20, 20), *c, 10);
            if active {
                self.label(B(x + 4, 171, 24, 24), model::TONES[i], 11, color::ink(*c));
            }
        }
        self.text(
            B(465, 167, 410, 30),
            if heritage {
                "单击复制色值，双击调色，右键复制色名"
            } else {
                "单击色块调色"
            },
            12,
            p.soft,
            0,
            DT_RIGHT,
        );
        let groups = v.groups(&t.saved);
        let rows = groups
            .iter()
            .map(|(_, g)| g.len().div_ceil(8) as i32)
            .sum::<i32>();
        let height = rows * 84
            + if heritage {
                groups.len() as i32 * 34
            } else {
                0
            };
        self.scene.limit = (height - 350).max(0);
        v.scroll = v.scroll.clamp(0, self.scene.limit);
        if groups.is_empty() {
            self.label(
                B(132, 294, 737, 58),
                if !heritage && t.saved.is_empty() {
                    "点击色值旁的星标，收藏喜欢的颜色"
                } else {
                    "没有符合条件的颜色"
                },
                15,
                p.soft,
            );
        }
        if self.scene.limit > 0 {
            let thumb = self.scene.thumb();
            self.hit(B(879, 204, 16, 350), A::Track);
            self.rect(
                B(
                    884,
                    204 + (350 - thumb) * v.scroll / self.scene.limit,
                    5,
                    thumb,
                ),
                p.line,
                3,
            );
        }
        let old = unsafe { SaveDC(self.dc) };
        let r = B(115, 204, 765, 350).rect(self.k);
        unsafe {
            IntersectClipRect(self.dc, r.left, r.top, r.right, r.bottom);
        }
        let mut y = 204 - v.scroll;
        for (group, entries) in groups {
            if heritage {
                if y + 34 >= 204 && y < 554 {
                    let b = B(121, y + 1, 87, 30);
                    self.button(b, A::Group(group), v.group == group);
                    self.label(b, group, -14, p.strong);
                    self.rect(B(214, y + 15, 655, 1), p.line, 0);
                }
                y += 34;
            }
            for row in entries.chunks(8) {
                if y >= 554 {
                    break;
                }
                if y + 84 > 204 {
                    for (i, e) in row.iter().enumerate() {
                        let x = 123 + i as i32 * 94;
                        let b = B(x, y + 3, 86, 53);
                        self.hit(b, A::Tile(*e));
                        if p.tactile() {
                            self.finish(B(x - 2, y + 1, 90, 59), Finish::Ivory, 11);
                        }
                        if self.hot == Some(A::Tile(*e)) {
                            self.rect(B(x - 2, y + 1, 90, 57), p.strong, 11);
                        }
                        self.rect(b, e.rgb, 9);
                        self.text(
                            b,
                            &hex(e.rgb, t.prefix),
                            12,
                            color::ink(e.rgb),
                            1,
                            DT_CENTER,
                        );
                        if !e.name.is_empty() {
                            let name = B(x, y + 56, 86, 26);
                            self.hit(name, A::Name(e.name));
                            self.label(name, e.name, 13, p.ink);
                        }
                    }
                }
                y += 84;
            }
            if y >= 554 {
                break;
            }
        }
        unsafe {
            RestoreDC(self.dc, old);
        }
    }
}
pub(super) unsafe fn paint(s: &Studio, external: isize) {
    let h = s.hwnd;
    let out = Paint::begin(h, external);
    let mut rect: NativeRect = zeroed();
    GetClientRect(h, &mut rect);
    let (w, hgt) = (rect.right, rect.bottom);
    if w < 1 || hgt < 1 || IsIconic(h) != 0 {
        return;
    }
    let Some(layer) = Layer::new(out.raw(), w, hgt) else {
        return;
    };
    let dc = layer.raw();
    let k = (w as f64 / 912.).min(hgt as f64 / 584.);
    let p = palette();
    let level = crate::view::appearance::resolved(space_theme::Module::Color)
        .rim()
        .level();
    let frame = (external == 0).then(|| motion::Frame::begin(h, dc, rect, level));
    if p.tactile() {
        gdi::texture(dc, rect, Finish::veneer());
    } else if let Some(mesh) = p.surface(hgt) {
        gdi::gradient(dc, rect, mesh, 0);
    } else {
        let bg = Object::solid(rgb(p.paper));
        FillRect(dc, &rect, bg.raw());
    }
    let (Ok(mut scene), Ok(mut t)) = (s.scene.try_borrow_mut(), s.state.try_borrow_mut()) else {
        return;
    };
    scene.k = k;
    scene.hits.clear();
    scene.limit = 0;
    scene.offset = (
        ((w as f64 - 912. * k) / 2.).round() as i32,
        ((hgt as f64 - 584. * k) / 2.).round() as i32,
    );
    let old = SaveDC(dc);
    SetViewportOrgEx(dc, scene.offset.0, scene.offset.1, std::ptr::null_mut());
    let mut c = Canvas {
        dc,
        k,
        scene: &mut scene,
        style: crate::view::panel::color_fonts(),
        p,
        hot: s.hot.get(),
        fonts: BTreeMap::new(),
    };
    c.header(s, &t);
    if t.visit.page == Page::Edit {
        c.editor(&t);
    } else {
        c.library(&mut t);
    }
    if t.settings {
        c.options(&t, s.pinned.get());
    }
    RestoreDC(dc, old);
    drop(frame);
    BitBlt(out.raw(), 0, 0, w, hgt, dc, 0, 0, SRCCOPY);
    if external == 0 && space_storage::isolated_station() {
        SetPropW(h, w!("SpaceTome.Color.Sample"), t.hsv.rgb() as isize + 1);
        SetPropW(h, w!("SpaceTome.Color.Page"), t.visit.page as isize + 1);
        SetPropW(h, w!("SpaceTome.Color.Surface"), p.paper as isize + 1);
        SetPropW(h, w!("SpaceTome.Color.Motion"), level as isize + 1);
        SetPropW(h, w!("SpaceTome.Color.Fonts"), c.font_probe());
        SetPropW(h, w!("SpaceTome.Test.ColorReady"), 1);
    }
}
