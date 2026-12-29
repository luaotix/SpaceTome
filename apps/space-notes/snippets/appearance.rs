use super::*;

use space_core::snippets::{Badge, COLORS, ICONS, STYLE};

// Preferences are separate from the snippet library and the launcher index.
// Stable tag IDs preserve custom choices when names or positions change.
fn default_sidebar() -> i32 {
    SIDEBAR
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Style {
    #[serde(default)]
    pub(super) keys: keys::Keys,
    #[serde(default = "default_sidebar")]
    pub(super) sidebar: i32,
    pub(super) labels: i32,
    pub(super) body: i32,
    pub(super) badges: BTreeMap<u32, Badge>,
}
pub(super) struct Appearance {
    pub(super) style: Style,
    path: PathBuf,
    raw: Option<Vec<u8>>,
    inferred_badges: bool,
}
impl Appearance {
    pub(super) fn load(root: &std::path::Path, lib: &Library) -> Result<Self, String> {
        let path = root.join(STYLE);
        let raw = bytes(&path).map_err(|e| e.to_string())?;
        let mut style = match raw.as_deref() {
            Some(data) => serde_json::from_slice::<Style>(json_data(data))
                .map_err(|_| "文匣外观设置无法读取，原文件已保留。")?,
            None => Style {
                keys: Default::default(),
                sidebar: SIDEBAR,
                labels: lib.size,
                body: lib.size,
                badges: BTreeMap::new(),
            },
        };
        style
            .keys
            .validate()
            .map_err(|e| format!("文匣快捷键设置无效，原文件已保留。\n{e}"))?;
        if let Ok(Some(data)) = bytes(&root.join("Config/SpaceKeys/launcher.json")) {
            style.keys.inherit_pin(json_data(&data));
        }
        style.labels = style.labels.clamp(18, 32);
        style.body = style.body.clamp(18, 36);
        style
            .badges
            .retain(|id, b| lib.tag_ids.contains(id) && b.valid());
        let inferred_badges = style.badges.len() != lib.tag_ids.len();
        for (i, (&id, name)) in lib.tag_ids.iter().zip(&lib.tags).enumerate() {
            style
                .badges
                .entry(id)
                .or_insert_with(|| Badge::automatic(i, name));
        }
        Ok(Self {
            style,
            path,
            raw,
            inferred_badges,
        })
    }
    // Legacy tags derive their initial colors from their positions. Store those
    // choices under the original IDs before the first change of order.
    pub(super) fn preserve_badges(&mut self) -> bool {
        !self.inferred_badges || self.save(self.style.clone())
    }
    fn save(&mut self, next: Style) -> bool {
        if self.style == next && self.raw.is_some() && !self.inferred_badges {
            return true;
        }
        let Ok(data) = serde_json::to_vec_pretty(&next) else {
            return false;
        };
        let Ok(Outcome::Saved(saved)) = write_checked(&self.path, &self.raw, data) else {
            return false;
        };
        self.style = next;
        self.raw = Some(saved);
        self.inferred_badges = false;
        true
    }
    #[cfg(test)]
    pub(super) fn sample(size: i32) -> Self {
        Self {
            style: Style {
                keys: Default::default(),
                sidebar: SIDEBAR,
                labels: size,
                body: size,
                badges: BTreeMap::new(),
            },
            path: PathBuf::new(),
            raw: None,
            inferred_badges: false,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct InlineTag {
    pub(super) index: usize,
    pub(super) choice: Badge,
    auto: bool,
    error: &'static str,
    previous_side: i32,
}
impl View {
    #[cfg(test)]
    pub(super) fn preview_inline_tag(&mut self, index: usize) {
        self.tag_edit = Some(InlineTag {
            index,
            choice: self.badge(index),
            auto: false,
            error: "",
            previous_side: 0,
        });
    }
    pub(super) fn badge(&self, i: usize) -> Badge {
        if let Some(t) = self.tag_edit.filter(|t| t.index == i) {
            return t.choice;
        }
        self.lib
            .tag_ids
            .get(i)
            .and_then(|id| self.look.style.badges.get(id))
            .copied()
            .unwrap_or_else(|| Badge::automatic(i, self.lib.tags.get(i).map_or("", String::as_str)))
    }
    pub(super) fn ink(&self, tab: usize) -> u32 {
        match tab {
            0 => ACCENT,
            1 => 0x925412,
            2 => 0x52657b,
            _ => self.badge(tab - 3).ink(),
        }
    }
    pub(super) unsafe fn save_style(&mut self, next: Style) {
        let resize = self.look.style.labels != next.labels || self.look.style.body != next.body;
        if !self.look.save(next) {
            self.warning("文匣外观设置未能保存，请检查文件是否被占用。");
            return;
        }
        if resize {
            self.replace_fonts();
        }
        self.update()
    }
    pub(super) unsafe fn resize_text(&mut self, labels: bool, delta: i32) {
        let mut next = self.look.style.clone();
        if labels {
            next.labels = (next.labels + delta).clamp(18, 32)
        } else {
            next.body = (next.body + delta).clamp(18, 36)
        }
        self.save_style(next)
    }

    pub(super) unsafe fn show_settings(&mut self, open: bool) {
        self.stop_recording();
        self.settings = open;
        self.flow.help = 0;
        self.zones.clear();
        self.hot = Hit::Blank;
        ShowWindow(self.search, if open { SW_HIDE } else { SW_SHOW });
        SetFocus(if open { self.h } else { self.search });
        self.update();
    }
    pub(super) unsafe fn position_name(&mut self) {
        let Some(t) = self.tag_edit else { return };
        let end = self.tag_capacity() - 1;
        self.side = self
            .side
            .clamp((t.index as i32 - end).max(0), t.index as i32);
        let y = self.first_tag_y() + (t.index as i32 - self.side) * self.s(ROW_STEP) + self.s(2);
        MoveWindow(
            self.name_box,
            self.s(52),
            y,
            self.s(self.pane() - 70),
            self.s(45),
            1,
        );
    }
    pub(super) fn first_tag_y(&self) -> i32 {
        self.s(64) + self.s(13) + 3 * self.s(ROW_STEP) + self.s(11) + self.s(14)
    }
    pub(super) unsafe fn begin_tag(&mut self, index: usize) {
        let fresh = index == self.lib.tags.len();
        self.stop_recording();
        self.settings = false;
        self.tag_edit = Some(InlineTag {
            index,
            choice: self.badge(index),
            auto: fresh,
            error: "",
            previous_side: self.side,
        });
        self.zones.clear();
        self.hot = Hit::Blank;
        self.position_name();
        ShowWindow(self.search, SW_HIDE);
        let name = self.lib.tags.get(index).map_or("", String::as_str);
        SetWindowTextW(self.name_box, wide(name).as_ptr());
        ShowWindow(self.name_box, SW_SHOW);
        SetFocus(self.name_box);
        SendMessageW(self.name_box, EM_SETSEL, 0, -1);
        self.update();
    }
    pub(super) unsafe fn name_changed(&mut self) {
        if let Some(t) = self.tag_edit.as_mut() {
            t.error = "";
            if t.auto {
                t.choice.icon = Badge::automatic(t.index, caption(self.name_box).trim()).icon;
            }
            self.update();
        }
    }
    pub(super) unsafe fn tag_dirty(&self) -> bool {
        let Some(t) = self.tag_edit else {
            return false;
        };
        let name = self.lib.tags.get(t.index).map_or("", String::as_str);
        let original = self
            .lib
            .tag_ids
            .get(t.index)
            .and_then(|id| self.look.style.badges.get(id))
            .copied()
            .unwrap_or_else(|| Badge::automatic(t.index, name));
        caption(self.name_box) != name || original != t.choice
    }
    pub(super) unsafe fn finish_tag(&mut self, save: bool) {
        let Some(t) = self.tag_edit else { return };
        let i = t.index;
        let mut target = None;
        if save {
            let name = caption(self.name_box).trim().to_owned();
            let fresh = i == self.lib.tags.len();
            let error = if name.is_empty() {
                "请输入标签名"
            } else if self.lib.resolve(&name).is_some_and(|tab| tab != i + 3) {
                "标签名称已存在"
            } else {
                ""
            };
            if !error.is_empty() {
                self.tag_edit.as_mut().unwrap().error = error;
                SetFocus(self.name_box);
                self.update();
                return;
            }
            if fresh || self.lib.tags[i] != name {
                let mut next = self.lib.clone();
                if fresh {
                    if next.add_tag(name).is_err() {
                        self.tag_edit.as_mut().unwrap().error = "无法创建标签";
                        self.update();
                        return;
                    }
                } else {
                    let old = std::mem::replace(&mut next.tags[i], name.clone());
                    for row in &mut next.rows {
                        for tag in &mut row.tags {
                            if *tag == old {
                                tag.clone_from(&name)
                            }
                        }
                    }
                }
                if !self.commit(next) {
                    return;
                }
            }
            let mut style = self.look.style.clone();
            let mut choice = t.choice;
            if t.auto {
                choice.icon = Badge::automatic(i, &self.lib.tags[i]).icon;
            }
            style.badges.insert(self.lib.tag_ids[i], choice);
            self.save_style(style);
            target = Some(i + 3);
        } else {
            self.side = t.previous_side;
        }
        self.tag_edit = None;
        ShowWindow(self.name_box, SW_HIDE);
        self.settings(false);
        if let Some(tab) = target {
            self.switch(tab)
        }
    }

    pub(super) unsafe fn edit_action(&mut self, op: Hit) {
        match op {
            Hit::Save => self.finish_tag(true),
            Hit::Cancel => self.finish_tag(false),
            Hit::Color(i) => self.tag_edit.as_mut().unwrap().choice.color = i,
            Hit::Icon(i) => {
                let t = self.tag_edit.as_mut().unwrap();
                t.auto = false;
                t.choice.icon = i;
            }
            _ => return,
        }
        if self.tag_edit.is_some() {
            SetFocus(self.name_box);
        }
        self.update()
    }
}

impl View {
    // The strip replaces the search box while editing. The list below remains
    // a live preview, with copying disabled until the user leaves this mode.
    pub(super) unsafe fn strip(&mut self, dc: HDC, v: &Vector, frame: RECT, top: i32) -> i32 {
        let w = frame.right;
        let dpi = self.dpi;
        let s = |n: i32| (n * dpi + 48) / 96;
        let u = dpi as f32 / 96.;
        let x = s(self.sidebar(w) + 14);
        let end = w - s(16);
        let font = self.fonts.label.raw();
        let hint = self.fonts.hint.raw();
        let left = |r, t: &str, c| {
            words(
                dc,
                hint,
                r,
                t,
                c,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            )
        };
        let rename = self.binding(Cmd::Rename);
        let hover = self.hot;
        let surface = skin::controls()
            .map_or_else(|| canvas::blend(self.paper(), 0xffffff, 0.63), |p| p.card);
        let edge = canvas::blend(surface, skin::controls().map_or(ACCENT, |p| p.strong), 0.19);
        let mut button = |op: Hit, r: RECT, text: &str, on: bool, f: HFONT| {
            self.zones.push((r, op));
            let primary = on && matches!(op, Hit::Settings | Hit::Save);
            let color = if primary {
                if hover == op {
                    skin::controls().map_or(0x195456, |p| p.accent)
                } else {
                    skin::controls().map_or(ACCENT, |p| p.strong)
                }
            } else if on || hover == op {
                canvas::blend(
                    surface,
                    skin::controls().map_or(ACCENT, |p| p.strong),
                    if on { 0.13 } else { 0.07 },
                )
            } else {
                surface
            };
            if !matches!(op, Hit::Icon(_)) || on || hover == op {
                let box_r = area(r.left + s(1), r.top + s(3), r.right - s(1), r.bottom - s(3));
                v.rounded(
                    box_r,
                    7. * u,
                    color,
                    Some(if on {
                        skin::controls().map_or(ACCENT, |p| p.strong)
                    } else {
                        edge
                    }),
                );
            }
            center(
                dc,
                f,
                r,
                text,
                if primary {
                    skin::ui().on
                } else if on {
                    skin::controls().map_or(ACCENT, |p| p.strong)
                } else {
                    skin::ui().ink
                },
            );
        };
        let y = top + s(12);
        let bottom = y + s(108);
        if let Some(stops) = skin::controls().and_then(|p| p.surface(frame.bottom * 96 / dpi)) {
            space_platform::gdi::gradient_region(dc, frame, area(x - s(14), top, w, bottom), stops);
            fill(dc, area(x, bottom - 1, end, bottom), edge);
        } else {
            v.rounded(area(x, y, end, bottom), 11. * u, surface, Some(edge));
        }
        let ax = x + s(16);
        let a = y + s(7);
        let b = y + s(57);
        let row = |x0, y0, x1| area(x0, y0, x1, y0 + s(43));
        if let Some(t) = self.tag_edit {
            let fresh = t.index == self.lib.tags.len();
            let msg = if !t.error.is_empty() {
                t.error
            } else if fresh {
                "新建标签"
            } else {
                "编辑标签"
            };
            words(
                dc,
                font,
                area(x, 0, w - s(188), top),
                msg,
                if t.error.is_empty() {
                    skin::ui().ink
                } else {
                    skin::controls().map_or(0xb23236, |p| p.danger(0xb23236))
                },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            button(
                Hit::Cancel,
                area(w - s(177), s(11), w - s(101), s(53)),
                "取消",
                false,
                hint,
            );
            button(
                Hit::Save,
                area(w - s(92), s(11), end, s(53)),
                "保存",
                true,
                hint,
            );
            left(row(ax, a, ax + s(53)), "颜色", skin::ui().ink);
            left(row(ax, b, ax + s(53)), "图标", skin::ui().ink);
            let start = ax + s(58);
            let gap = ((end - start - s(10)) / 10).min(s(51));
            for (i, &color) in COLORS.iter().enumerate() {
                let cx = start + i as i32 * gap + gap / 2;
                let r = area(cx - s(14), a + s(7), cx + s(14), a + s(35));
                if hover == Hit::Color(i) || i == t.choice.color {
                    v.rounded(
                        area(cx - s(17), a + s(4), cx + s(17), a + s(38)),
                        17. * u,
                        0xffffff,
                        Some(color),
                    );
                }
                v.rounded(r, 14. * u, color, None);
                if t.choice.color == i {
                    v.glyph(r, u * 0.74, Glyph::Check, 0xffffff, false)
                }
                let half = (gap / 2 - s(1)).min(s(21));
                button(
                    Hit::Icon(i),
                    row(cx - half, b, cx + half),
                    ICONS[i].0,
                    i == t.choice.icon,
                    self.fonts.icon.raw(),
                );
            }
            for i in 0..COLORS.len() {
                let xx = start + i as i32 * gap;
                self.zones.push((row(xx, a, xx + gap), Hit::Color(i)));
            }
            let detail = start + 10 * gap + s(8);
            if end - detail > s(72) {
                let i = if let Hit::Icon(i) = hover {
                    i
                } else {
                    t.choice.icon
                };
                left(row(detail, b, end), ICONS[i].1, skin::ui().muted);
            }
        } else {
            words(
                dc,
                font,
                area(x, 0, w - s(105), top),
                "文匣设置",
                skin::ui().ink,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER,
            );
            if self.tab >= 3 {
                button(
                    Hit::EditTag,
                    area(w - s(255), s(11), w - s(103), s(53)),
                    "编辑标签",
                    false,
                    hint,
                );
            } else if end - x > s(555) {
                left(
                    area(x + s(142), 0, w - s(103), top),
                    &format!("选中标签按 {} 修改名称、颜色和图标", rename),
                    skin::ui().muted,
                );
            }
            button(
                Hit::Settings,
                area(w - s(92), s(11), end, s(53)),
                "完成",
                true,
                hint,
            );
            let span = ((end - ax - s(8)) / 2).min(s(265));
            for (k, (labels, name, value)) in [
                (true, "标签", self.look.style.labels),
                (false, "正文", self.look.style.body),
            ]
            .into_iter()
            .enumerate()
            {
                let z = ax + k as i32 * span;
                let step = ((span - s(63)) / 3).min(s(47));
                left(row(z, a, z + s(56)), name, skin::ui().ink);
                let at = z + s(54);
                button(
                    Hit::Resize(labels, -1),
                    row(at, a, at + step),
                    "−",
                    false,
                    hint,
                );
                center(
                    dc,
                    hint,
                    row(at + step, a, at + 2 * step),
                    &value.to_string(),
                    skin::ui().ink,
                );
                button(
                    Hit::Resize(labels, 1),
                    row(at + 2 * step, a, at + 3 * step),
                    "+",
                    false,
                    hint,
                );
            }
            left(row(ax, b, ax + s(52)), "背景", skin::ui().ink);
            let start = ax + s(54);
            if skin::reading().is_some() {
                left(
                    row(start, b, end),
                    "整窗跟随中，原有纸张已保留",
                    skin::ui().muted,
                );
                return bottom + s(2);
            }
            let gap = ((end - start - s(9)) / 6).min(s(97));
            for (i, name) in std::iter::once("同便笺")
                .chain(
                    PAPERS
                        .iter()
                        .map(|p| if p.0 == "灰色纸纹" { "纸纹" } else { p.0 }),
                )
                .enumerate()
            {
                let z = start + gap * i as i32;
                let paper = i.checked_sub(1);
                button(
                    Hit::Paper(paper),
                    row(z, b, z + gap - s(4)),
                    name,
                    paper == self.lib.paper,
                    hint,
                );
            }
        }
        bottom + s(2)
    }
}
