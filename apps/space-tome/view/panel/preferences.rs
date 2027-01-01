//! Panel typography is local to the host and independent of taskbar preferences.
use super::*;
use space_storage::config;
use std::{fs, io::Write, path::Path};
#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Style {
    pub font: String,
    pub digits: String,
    pub body: i32,
    pub secondary: i32,
    pub numbers: i32,
    pub bold: bool,
    pub zoom: i32,
    // Unmarked profiles store a percentage of the original 396 x 568 panel.
    #[serde(default)]
    zoom_base: i32,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            font: "文渊黑体".into(),
            digits: "Segoe UI".into(),
            body: 20,
            secondary: 17,
            numbers: 20,
            bold: false,
            zoom: BASE,
            zoom_base: BASE,
        }
    }
}
thread_local! {static STYLE:RefCell<Style>=RefCell::new(Style::default());}
pub(super) fn style() -> Style {
    STYLE.with(|s| s.borrow().clone())
}
pub(super) fn apply(value: Style) {
    STYLE.with(|v| *v.borrow_mut() = value);
    crate::view::picker::refresh_fonts();
    crate::clip::refresh_fonts();
}
pub(super) const BASE: i32 = 130;
// Keep the editor and the settings decoder on the same limits. The last
// range is expressed in displayed percent, not the legacy zoom multiplier.
pub(super) const SIZES: [(i32, i32); 4] = [(13, 30), (11, 26), (18, 32), (50, 112)];

/// Height added to each row above the original 20/17 layout. Hit testing,
/// native edits and drawing must all use the same logical measurements.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Leading {
    pub body: i32,
    pub secondary: i32,
}
pub(super) fn leading() -> Leading {
    STYLE.with_borrow(Style::leading)
}
impl Leading {
    pub fn single(self) -> i32 {
        self.body.max(self.secondary)
    }
    pub fn result(self, file: bool) -> i32 {
        if file {
            54 + self.body + self.secondary + self.single() / 2
        } else {
            48 + self.single()
        }
    }
    pub fn history(self) -> i32 {
        46 + self.single()
    }
}
impl Style {
    pub fn leading(&self) -> Leading {
        Leading {
            body: (self.body - 20).max(0),
            secondary: (self.secondary - 17).max(0),
        }
    }
    // The existing layout sizes describe roles. 14 is an ordinary secondary
    // line, 17 is body copy. Keep the hierarchy when either setting changes.
    pub fn text_size(&self, role: i32) -> i32 {
        match role {
            11..=14 => (self.secondary * role + 7) / 14,
            15..=17 => (self.body * role + 8) / 17,
            18..=26 => self.body + role - 17,
            _ => role,
        }
        .max(11)
    }
    // Keep the saved multiplier untouched. The launcher's former 130%
    // is now the 100% mark, including for a freshly reset appearance.
    pub fn percent(&self) -> i32 {
        (self.zoom * 100 + BASE / 2) / BASE
    }
    pub fn adjust_zoom(&mut self, delta: i32) {
        let (min, max) = SIZES[3];
        let next = (self.percent() + delta * 5).clamp(min, max);
        self.zoom = ((next * BASE + 50) / 100).clamp(65, 145);
    }
    pub fn scale(&self) -> f64 {
        self.zoom as f64 * self.zoom_base as f64 / 10_000.
    }
    fn valid(&self) -> bool {
        [self.body, self.secondary, self.numbers]
            .into_iter()
            .zip(SIZES)
            .all(|(value, (lo, hi))| (lo..=hi).contains(&value))
            && (65..=145).contains(&self.zoom)
            && self.zoom_base == BASE
            && !self.digits.is_empty()
            && self.digits.encode_utf16().count() < 32
            && !self.font.is_empty()
            && self.font.encode_utf16().count() < 32
    }
    pub fn load(root: &Path) -> std::io::Result<Self> {
        let path = root.join("Config/SpaceKeys/panel.json");
        config::read(&path)?
            .as_deref()
            .map(Self::decode)
            .unwrap_or_else(|| Ok(Self::default()))
    }
    fn decode(data: &[u8]) -> std::io::Result<Self> {
        let mut v: Self = serde_json::from_slice(config::json_bytes(data))?;
        if v.zoom_base == 0 && (90..=145).contains(&v.zoom) {
            v.zoom = (v.zoom * 100 + BASE / 2) / BASE;
            v.zoom_base = BASE;
        }
        if !v.valid() {
            return Err(std::io::Error::other("面板参数超出范围"));
        }
        Ok(v)
    }
    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        if !self.valid() {
            return Err(std::io::Error::other("面板参数超出范围"));
        }
        let folder = root.join("Config/SpaceKeys");
        let path = folder.join("panel.json");
        // Only recover parse/range errors on an explicitly saved regular file.
        // Permission, redirection and I/O failures must still abort the save.
        let original = config::read(&path)?;
        if let Some(bytes) = original
            .as_deref()
            .filter(|bytes| Self::decode(bytes).is_err())
        {
            let backup = folder.join(format!(
                "panel-invalid-{}.bak",
                space_platform::random_id()?
            ));
            if space_storage::bundle::contains_path(&backup)? {
                config::write_checked(&backup, bytes, None)?;
            } else {
                let mut f = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&backup)?;
                f.write_all(bytes)?;
                f.sync_all()?;
                drop(f);
            }
            if config::read(&backup)?.as_deref() != Some(bytes) {
                return Err(std::io::Error::other("面板配置备份校验失败"));
            }
        }
        config::write_checked(
            &path,
            &serde_json::to_vec_pretty(self)?,
            original.as_deref(),
        )
    }
}
pub(super) fn label(c: &Canvas, a: Box2, s: &str, px: i32, color: u32, align: u32, bold: bool) {
    STYLE.with(|st| {
        let st = st.borrow();
        let size = match px {
            11 | 12 => st.secondary,
            13 => st.body - 1,
            14 => st.body,
            15 => st.secondary + 2,
            20 => st.body + 6,
            21 => st.numbers,
            _ => px,
        };
        let face = if matches!(px, 21 | 15) && s != "/" {
            &st.digits
        } else if s == "SpaceTome" || s == "›" || s == "‹" {
            "Segoe UI"
        } else {
            &st.font
        };
        ink(c, a, s, size, color, align, bold || st.bold, face)
    });
}
// Only single-direction, unshaped labels qualify. Keep font linking, emoji,
// variation selectors and complex scripts on the native DrawText path.
fn simple(text: &[u16]) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.iter().all(|v| {
            matches!(*v,
                0x20..=0x7e | 0xb0 | 0xb7 | 0xd7 | 0x2010..=0x2022 | 0x2026 | 0x2039..=0x203a |
                0x2190..=0x2193 | 0x3000..=0x3002 | 0x3008..=0x3011 | 0x3400..=0x9fff |
                0xff01..=0xff5e
            )
        })
}

struct Label {
    ids: [u16; 128],
    n: usize,
    size: SIZE,
}
impl Label {
    // Measure the same glyphs that will be painted. GetTextExtentPoint32W
    // may perform font substitution for every new Han character and size.
    unsafe fn measure(dc: HDC, text: &[u16]) -> Option<Self> {
        if !simple(text) {
            return None;
        }
        let mut line = Self {
            ids: [0; 128],
            n: text.len(),
            size: zeroed(),
        };
        let n = GetGlyphIndicesW(
            dc,
            text.as_ptr(),
            line.n as _,
            line.ids.as_mut_ptr(),
            GGI_MARK_NONEXISTING_GLYPHS,
        );
        if n as usize != line.n
            || line.ids[..line.n].iter().any(|id| matches!(id, 0 | 0xffff))
            || GetTextExtentPointI(dc, line.ids.as_ptr(), line.n as _, &mut line.size) == 0
        {
            return None;
        }
        Some(line)
    }
    unsafe fn draw(&self, dc: HDC, r: &RECT, align: u32) -> bool {
        let dx = r.right - r.left - self.size.cx;
        if dx < 0 {
            return false;
        }
        let x = r.left
            + if align & DT_RIGHT != 0 {
                dx
            } else if align & DT_CENTER != 0 {
                dx / 2
            } else {
                0
            };
        let y = r.top + (r.bottom - r.top - self.size.cy) / 2;
        ExtTextOutW(
            dc,
            x,
            y,
            ETO_CLIPPED | ETO_GLYPH_INDEX,
            r,
            self.ids.as_ptr(),
            self.n as _,
            null(),
        ) != 0
    }
}
pub(super) unsafe fn single(dc: HDC, text: &str, mut r: RECT, flags: u32) {
    let text = wide(text);
    if Label::measure(dc, &text[..text.len() - 1]).is_some_and(|v| v.draw(dc, &r, flags)) {
        return;
    }
    DrawTextW(
        dc,
        text.as_ptr(),
        -1,
        &mut r,
        flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );
}
/// Wrapped excerpts in settings share the active typeface and system DPI.
pub(super) fn paragraph(
    c: &Canvas,
    a: Box2,
    s: &str,
    size: i32,
    color: u32,
    bold: bool,
    face: &str,
) {
    if c.dc == 0 || s.is_empty() || !c.visible(a) {
        return;
    }
    unsafe {
        let mut r = a.rect(c.s);
        let pixels = (size as f64 * c.s).round() as i32;
        let font = typeface::for_label(face, pixels, if bold { 600 } else { 400 });
        let _sel = Selection::select(c.dc, font.raw());
        SetTextColor(c.dc, rgb(color));
        SetBkMode(c.dc, TRANSPARENT as i32);
        DrawTextW(
            c.dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS | DT_EDITCONTROL,
        );
    }
}
pub(super) fn ink(
    c: &Canvas,
    a: Box2,
    s: &str,
    size: i32,
    color: u32,
    align: u32,
    bold: bool,
    face: &str,
) {
    fit(c, a, s, size, size.min(11), color, align, bold, face)
}
pub(super) fn fit(
    c: &Canvas,
    a: Box2,
    s: &str,
    size: i32,
    minimum_width_size: i32,
    color: u32,
    align: u32,
    bold: bool,
    face: &str,
) {
    unsafe {
        if s.is_empty() || !c.visible(a) {
            return;
        }
        let mut r = a.rect(c.s);
        let text = wide(s);
        let mut pixels = (size as f64 * c.s).round() as i32;
        let floor = ((minimum_width_size as f64 * c.s).round() as i32).max(1);
        let min = ((size.min(11) as f64 * c.s).round() as i32).max(1);
        loop {
            let font = typeface::for_label(face, pixels, if bold { 600 } else { 400 });
            let _sel = Selection::select(c.dc, font.raw());
            let label = Label::measure(c.dc, &text[..text.len() - 1]);
            let span = label.as_ref().map(|v| v.size).unwrap_or_else(|| {
                let mut span: SIZE = zeroed();
                GetTextExtentPoint32W(c.dc, text.as_ptr(), text.len() as i32 - 1, &mut span);
                span
            });
            if pixels > min && span.cy > r.bottom - r.top + 1 {
                pixels = (pixels - 1)
                    .min(pixels * (r.bottom - r.top + 1) / span.cy.max(1))
                    .max(min);
                continue;
            }
            if pixels > floor && span.cx > r.right - r.left {
                pixels = (pixels - 1)
                    .min(pixels * (r.right - r.left) / span.cx.max(1))
                    .max(floor);
                continue;
            }
            SetTextColor(c.dc, rgb(color));
            SetBkMode(c.dc, TRANSPARENT as i32);
            if !label.is_some_and(|v| v.draw(c.dc, &r, align)) {
                DrawTextW(
                    c.dc,
                    text.as_ptr(),
                    -1,
                    &mut r,
                    DT_SINGLELINE
                        | DT_VCENTER
                        | DT_NOPREFIX
                        | align
                        | if align & DT_PATH_ELLIPSIS != 0 {
                            0
                        } else {
                            DT_END_ELLIPSIS
                        },
                );
            }
            break;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simple_labels_only_accept_direct_independent_glyphs() {
        let accepts = |s: &str| simple(&s.encode_utf16().collect::<Vec<_>>());
        assert!(accepts("今日按键 12,345 · Google"));
        for text in ["", "A\u{301}", "中文🗂", "مرحبا", "測試\u{fe0f}", "a\tb"] {
            assert!(!accepts(text), "{text}");
        }
        assert!(!accepts(&"字".repeat(129)));
    }
    #[test]
    fn large_text_round_trips_and_line_boxes_grow_with_each_role() {
        let mut s = Style::default();
        for (body, secondary) in [
            (13, 11),
            (20, 17),
            (22, 19),
            (26, 22),
            (30, 26),
            (13, 26),
            (30, 11),
        ] {
            s.body = body;
            s.secondary = secondary;
            let saved = Style::decode(&serde_json::to_vec(&s).unwrap()).unwrap();
            assert!(saved == s);
            assert_eq!(s.text_size(17), body);
            assert_eq!(s.text_size(14), secondary);
            assert!(s.leading().result(true) >= body + secondary + 17);
            assert!(s.leading().result(false) >= body + 28);
            assert_eq!(saved.percent(), 100);
        }
        for (body, secondary) in [(12, 17), (31, 17), (20, 10), (20, 27)] {
            s.body = body;
            s.secondary = secondary;
            assert!(Style::decode(&serde_json::to_vec(&s).unwrap()).is_err());
        }
    }
    #[test]
    fn displayed_zoom_preserves_all_existing_window_scales() {
        let mut s = Style::default();
        assert_eq!((s.percent(), s.zoom, s.scale()), (100, 130, 1.69));
        for n in 65..=145 {
            s.zoom = n;
            let decoded = Style::decode(&serde_json::to_vec(&s).unwrap()).unwrap();
            assert_eq!(decoded.zoom, n);
            assert_eq!(decoded.scale(), s.scale());
        }
        s.zoom = 130;
        s.adjust_zoom(-1);
        assert_eq!(s.percent(), 95);
        s.adjust_zoom(1);
        assert_eq!(s.zoom, 130);
    }
    #[test]
    fn legacy_scale_is_rebased_once_and_not_written_until_saved() {
        let root = std::env::temp_dir().join(format!(
            "space-panel-{}",
            space_platform::random_id().unwrap()
        ));
        let directory = root.join("Config/SpaceKeys");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("panel.json");
        let old=br#"{"font":"Example","digits":"Consolas","zoom":130,"body":20,"secondary":17,"numbers":20}"#;
        fs::write(&path, old).unwrap();
        let mut s = Style::load(&root).unwrap();
        assert_eq!(
            (s.zoom, s.scale(), s.font.as_str(), s.digits.as_str()),
            (100, 1.3, "Example", "Consolas")
        );
        assert_eq!(fs::read(&path).unwrap(), old);
        s.zoom = 130;
        s.save(&root).unwrap();
        let newer = Style::load(&root).unwrap();
        assert_eq!((newer.zoom, newer.scale()), (130, 1.69));
        let broken = br#"{"zoom":900}"#;
        fs::write(&path, broken).unwrap();
        assert!(Style::load(&root).is_err());
        s.save(&root).unwrap();
        assert_eq!(Style::load(&root).unwrap().zoom, 130);
        let backup = fs::read_dir(&directory)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .find(|e| e.path().extension().is_some_and(|s| s == "bak"))
            .unwrap()
            .path();
        assert_eq!(fs::read(&backup).unwrap(), broken);
        fs::remove_file(backup).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
        fs::remove_dir(root.join("Config")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
