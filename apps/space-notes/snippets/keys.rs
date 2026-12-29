//! Window-local shortcuts. The settings list and dispatch use the same defaults.
use super::*;

pub(super) use space_core::snippets::shortcuts::Cmd;
use space_core::snippets::shortcuts::{ALT, CTRL, EDIT, LIST, PREFS, SHIFT, TAG, WHEEL};
use Cmd::*;

#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Keys(BTreeMap<Cmd, u16>, #[serde(skip)] Option<u16>);

impl Keys {
    // The common binding is a live default, never a persisted local override.
    pub(super) fn inherit_pin(&mut self, data: &[u8]) {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Config {
            pin_hotkey: Key,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Key {
            mods: u16,
            key_code: u16,
        }
        let Ok(Config {
            pin_hotkey: Key { mods, key_code },
        }) = serde_json::from_slice(data)
        else {
            return;
        };
        if mods > 7 || key_code > 255 {
            return;
        }
        let code = key_code | ((mods & 2) << 8) | ((mods & 1) << 10) | ((mods & 4) << 9);
        if code == 0 || self.clone().change(Pin, code).is_ok() {
            self.1 = Some(code);
        }
    }
    fn code(&self, cmd: Cmd) -> u16 {
        self.0
            .get(&cmd)
            .copied()
            .unwrap_or_else(|| self.default_code(cmd))
    }
    fn default_code(&self, cmd: Cmd) -> u16 {
        if cmd == Pin {
            self.1.unwrap_or_else(|| cmd.default_key())
        } else {
            cmd.default_key()
        }
    }
    fn find(&self, scope: u8, key: u16) -> Option<Cmd> {
        Cmd::ROWS
            .iter()
            .copied()
            .find(|c| key != 0 && c.scope() & scope != 0 && self.code(*c) == key)
    }
    pub(super) fn validate(&self) -> Result<(), String> {
        // Check the final assignment as a whole, including unchanged defaults.
        let mut checked = self.clone();
        for &cmd in Cmd::ROWS {
            checked.change(cmd, self.code(cmd))?;
        }
        Ok(())
    }
    fn change(&mut self, cmd: Cmd, key: u16) -> Result<(), String> {
        if key != 0 {
            let vk = key & 0x1ff;
            let mods = key & !0x1ff;
            if key & !0xfff != 0 || key_name(vk).is_none() {
                return Err("请换一个按键".into());
            }
            if cmd == Zoom {
                if vk != WHEEL || mods == 0 {
                    return Err("按住 Ctrl、Alt 或 Shift 并滚动滚轮".into());
                }
            } else if vk == WHEEL {
                return Err("请使用键盘组合键".into());
            }
            if mods & (CTRL | ALT) == 0 && !matches!(vk,13|27|33..=40|112..=135|WHEEL) {
                return Err("请搭配 Ctrl 或 Alt，避免影响输入".into());
            }
            if (mods == CTRL && matches!(vk, 65 | 67 | 86 | 88 | 89 | 90 | 32))
                || (mods == ALT && matches!(vk, 9 | 32 | 115))
                || (mods == SHIFT && matches!(vk, 13 | 35..=40))
                || (cmd.scope() & (LIST | TAG) != 0
                    && mods == 0
                    && matches!(vk, 33..=40)
                    && !matches!((cmd, vk), (Prev, 38) | (Next, 40)))
                || (cmd.scope() & EDIT != 0 && mods == 0 && matches!(vk, 13 | 33..=40))
            {
                return Err("这是系统或文字编辑常用键，请换一组".into());
            }
            if let Some(other) = Cmd::ROWS
                .iter()
                .copied()
                .find(|c| *c != cmd && c.scope() & cmd.scope() != 0 && self.code(*c) == key)
            {
                return Err(format!("{} 已用于「{}」", display(key), other.label()));
            }
        } else if !matches!(cmd, PinAlt | SaveAlt) {
            return Err("请选择快捷键".into());
        }
        if key == self.default_code(cmd) {
            self.0.remove(&cmd);
        } else {
            self.0.insert(cmd, key);
        }
        Ok(())
    }
}
fn key_name(vk: u16) -> Option<String> {
    Some(
        match vk {
            48..=57 | 65..=90 => return Some((vk as u8 as char).to_string()),
            112..=135 => return Some(format!("F{}", vk - 111)),
            96..=105 => return Some(format!("Num {}", vk - 96)),
            8 => "Backspace",
            9 => "Tab",
            13 => "Enter",
            27 => "Esc",
            32 => "Space",
            33 => "PgUp",
            34 => "PgDn",
            35 => "End",
            36 => "Home",
            37 => "←",
            38 => "↑",
            39 => "→",
            40 => "↓",
            45 => "Ins",
            46 => "Del",
            106 => "Num *",
            107 => "Num +",
            109 => "Num -",
            110 => "Num .",
            111 => "Num /",
            186 => ";",
            187 => "=",
            188 => ",",
            189 => "-",
            190 => ".",
            191 => "/",
            192 => "\u{60}",
            219 => "[",
            220 => "\\",
            221 => "]",
            222 => "'",
            WHEEL => "滚轮",
            _ => return None,
        }
        .into(),
    )
}
fn display(code: u16) -> String {
    if code == 0 {
        return "未设置".into();
    }
    let mut text = String::new();
    for (mask, name) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
        if code & mask != 0 {
            text.push_str(name)
        }
    }
    text.push_str(&key_name(code & 0x1ff).unwrap_or_else(|| "?".into()));
    text
}
unsafe fn modifiers() -> u16 {
    let mut code = 0;
    for (vk, flag) in [(VK_CONTROL, CTRL), (VK_MENU, ALT), (VK_SHIFT, SHIFT)] {
        if GetKeyState(vk as _) < 0 {
            code |= flag
        }
    }
    code
}
#[derive(Default)]
pub(super) struct Capture {
    pub(super) target: Option<Cmd>,
    pub(super) reset: bool,
    message: String,
}
impl View {
    pub(super) fn binding(&self, cmd: Cmd) -> String {
        display(self.look.style.keys.code(cmd))
    }
    pub(super) unsafe fn stop_recording(&mut self) {
        self.flow.capture = Capture::default();
        self.update();
    }
    unsafe fn apply_key(&mut self, cmd: Cmd, code: u16) {
        let mut next = self.look.style.clone();
        if let Err(msg) = next.keys.change(cmd, code) {
            self.flow.capture.message = msg;
            self.update();
            return;
        }
        self.save_style(next);
        self.stop_recording();
        self.zones.clear();
    }
    pub(super) unsafe fn key_click(&mut self, op: Hit) {
        let was = self.flow.capture.target;
        let reset = self.flow.capture.reset;
        self.stop_recording();
        match op {
            Hit::Bind(cmd) if was != Some(cmd) => {
                self.flow.capture.target = Some(cmd);
                SetFocus(self.h);
            }
            Hit::Reset(cmd) => self.apply_key(cmd, cmd.default_key()),
            Hit::ResetKeys if reset => {
                let mut next = self.look.style.clone();
                next.keys.0.clear();
                self.save_style(next);
                self.zones.clear();
            }
            Hit::ResetKeys if !self.look.style.keys.0.is_empty() => self.flow.capture.reset = true,
            _ => {}
        }
    }
    unsafe fn capture_key(&mut self, key: u16, repeat: bool) -> bool {
        if self.flow.capture.reset {
            self.stop_recording();
            return true;
        }
        let Some(cmd) = self.flow.capture.target else {
            return false;
        };
        if repeat || matches!(key&0x1ff,16..=18|91|92|160..=165|229) {
            return true;
        }
        if key == 27 {
            self.stop_recording()
        } else if key == 46 && matches!(cmd, PinAlt | SaveAlt) {
            self.apply_key(cmd, 0)
        } else {
            self.apply_key(cmd, key)
        }
        true
    }
    pub(super) unsafe fn wheel_key(flags: usize) -> u16 {
        let mut key = WHEEL | modifiers();
        if flags & 8 != 0 {
            key |= CTRL
        }
        if flags & 4 != 0 {
            key |= SHIFT
        }
        key
    }
    pub(super) unsafe fn wheel_binding(&mut self, key: u16, x: i32, steps: i32) -> bool {
        if self.settings && self.flow.capture.target == Some(Zoom) && key != WHEEL {
            self.capture_key(key, false);
            return true;
        }
        if self.settings && (self.flow.capture.target.is_some() || self.flow.capture.reset) {
            self.stop_recording()
        }
        if self.edit.is_none() && self.look.style.keys.code(Zoom) == key {
            self.resize_text(x < self.s(self.pane()), steps);
            return true;
        }
        false
    }
    pub(super) unsafe fn key(&mut self, k: usize, flags: isize) -> bool {
        let key = k as u16 | modifiers() | if flags & (1 << 29) != 0 { ALT } else { 0 };
        let repeat = flags & (1 << 30) != 0;
        if self.flow.split.is_some() || self.flow.bars.drag.is_some() || self.flow.reorder.is_some()
        {
            if k == 27 {
                self.end_drag(false)
            }
            return true;
        }
        if self.settings && self.capture_key(key, repeat) {
            return true;
        }
        let scope = if self.tag_edit.is_some() {
            TAG
        } else if self.settings {
            PREFS
        } else if self.edit.is_some() {
            EDIT
        } else {
            LIST
        };
        let cmd = self.look.style.keys.find(scope, key);
        if repeat && !matches!(cmd, Some(Prev | Next) | None) {
            return true;
        }
        match cmd {
            Some(Pin | PinAlt) => self.toggle_pin(),
            Some(Cancel) => match scope {
                TAG => self.finish_tag(false),
                PREFS => self.settings(false),
                EDIT => self.action(Hit::Cancel),
                _ => self.action(if self.query.is_empty() {
                    Hit::Close
                } else {
                    Hit::Clear
                }),
            },
            Some(SaveTag) => self.finish_tag(true),
            Some(Save | SaveAlt) => self.action(Hit::Save),
            Some(Prefs) => self.settings(!self.settings),
            Some(Rename)
                if self.tab >= 3
                    && (self.settings || (self.selected == NONE && self.query.is_empty())) =>
            {
                self.begin_tag(self.tab - 3)
            }
            _ if self.settings => match key {
                13 => self.settings(false),
                38 | 40 | 33 | 34 => {
                    let d = if key == 38 || key == 33 { -1 } else { 1 };
                    self.flow.help = (self.flow.help + d * self.s(if key < 35 { 168 } else { 42 }))
                        .clamp(0, self.flow.help_max);
                    self.pulse_bar(1);
                }
                _ => return false,
            },
            Some(New) => self.action(Hit::New),
            Some(AddTag) => self.begin_tag(self.lib.tags.len()),
            Some(Find) => {
                SetFocus(self.search);
                SendMessageW(self.search, EM_SETSEL, 0, -1);
            }
            Some(Prev | Next | Copy | Edit | Rename) => {
                let rows = self.visible();
                let len = rows.len();
                if len == 0 {
                    return true;
                }
                if matches!(cmd, Some(Prev | Next)) {
                    self.pulse_bar(1);
                    self.hot = Hit::Blank;
                    self.selected = match (self.selected, cmd) {
                        (NONE, Some(Next)) => 0,
                        (NONE, _) => len - 1,
                        (i, Some(Prev)) => i.saturating_sub(1),
                        (i, _) => (i + 1).min(len - 1),
                    };
                } else {
                    let id = rows.get(self.selected).copied().unwrap_or(rows[0]);
                    if cmd == Some(Copy) {
                        self.copy(id)
                    } else {
                        self.start_edit(id)
                    }
                }
            }
            _ => return false,
        }
        self.update();
        true
    }
}

impl View {
    pub(super) unsafe fn help_list(&mut self, dc: HDC, v: &Vector, w: i32, h: i32, top: i32) {
        let dpi = self.dpi;
        let s = |n: i32| (n * dpi + 48) / 96;
        let x = s(self.sidebar(w) + 28);
        let right = w - s(29);
        let font = self.fonts.hint.raw();
        let keyfont = self.fonts.small.raw();
        let cap = &self.flow.capture;
        let title = if !cap.message.is_empty() {
            cap.message.as_str()
        } else if cap.reset {
            "恢复全部快捷键？"
        } else {
            match cap.target {
                Some(Zoom) => "按住修饰键并滚动滚轮",
                Some(PinAlt | SaveAlt) => "请按新键 · Del 清除 · Esc 取消",
                Some(_) => "请按新键 · Esc 取消",
                None => "快捷键",
            }
        };
        let line = |r, t: &str, f, c, align| {
            words(
                dc,
                f,
                r,
                t,
                c,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | align,
            )
        };
        let enabled = !self.look.style.keys.0.is_empty();
        let reset = area(right - s(93), top, right, top + s(52));
        let title_end = if cap.reset {
            right - s(180)
        } else if cap.target.is_some() {
            right
        } else {
            reset.left - s(6)
        };
        line(
            area(x, top, title_end, reset.bottom),
            title,
            font,
            if cap.message.is_empty() {
                skin::controls().map_or(ACCENT, |p| p.strong)
            } else {
                chrome::DANGER
            },
            DT_LEFT,
        );
        if cap.target.is_none() {
            if cap.reset {
                let cancel = area(reset.left - s(70), top, reset.left, reset.bottom);
                line(cancel, "取消", font, skin::ui().ink, DT_CENTER);
                self.zones.push((cancel, Hit::CancelReset));
            } else if right - x > s(510) && cap.message.is_empty() {
                line(
                    area(x + s(80), top, reset.left, reset.bottom),
                    "点击按键修改",
                    keyfont,
                    skin::ui().muted,
                    DT_LEFT,
                );
            }
            line(
                reset,
                if cap.reset {
                    "确认恢复"
                } else {
                    "恢复默认"
                },
                font,
                if !enabled {
                    skin::ui().muted
                } else if cap.reset {
                    chrome::DANGER
                } else {
                    skin::controls().map_or(ACCENT, |p| p.strong)
                },
                DT_RIGHT,
            );
            if enabled {
                self.zones.push((reset, Hit::ResetKeys));
            }
        }
        let u = dpi as f32 / 96.;
        let keyface = self.fonts.keycap.raw();
        let width = |name: &str| {
            let base = match name {
                "空格" => 60,
                "Shift" => 52,
                "Ctrl" | "回车" | "滚轮" => 46,
                "Alt" => 38,
                _ if name.chars().count() >= 3 => 42,
                _ => 32,
            };
            s(base).max(chrome::measure(dc, keyface, name).cx + s(10))
        };
        let key_parts = |cmd| {
            let code = self.look.style.keys.code(cmd);
            let main = match code & 0x1ff {
                13 => "回车".to_owned(),
                32 => "空格".to_owned(),
                vk => key_name(vk).unwrap_or_default(),
            };
            let mut parts = Vec::with_capacity(4);
            if code != 0 {
                for (mask, label) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")] {
                    if code & mask != 0 {
                        parts.push(label.to_owned());
                    }
                }
                parts.push(main);
            }
            parts
        };
        // A custom four-key chord and its reset button must fit even at minimum width.
        let mut column = s(326);
        let lines: Vec<_> = Cmd::ROWS
            .iter()
            .map(|&cmd| {
                let parts = key_parts(cmd);
                let group = parts
                    .iter()
                    .map(|p| width(p) + s(5))
                    .sum::<i32>()
                    .max(s(84));
                let extra = if self.look.style.keys.0.contains_key(&cmd) {
                    s(48)
                } else {
                    0
                };
                column =
                    column.max(chrome::measure(dc, font, cmd.label()).cx + group + extra + s(8));
                (cmd, parts)
            })
            .collect();
        let cols = if right - x >= column * 2 + s(38) {
            2
        } else {
            1
        };
        let step = s(48);
        let start = reset.bottom;
        let page = (h - start).max(1);
        let count = (Cmd::ROWS.len() as i32 + cols - 1) / cols;
        self.flow.help_max = (s(12) + count * step - page).max(0);
        self.flow.help = self.flow.help.clamp(0, self.flow.help_max);
        let save = SaveDC(dc);
        IntersectClipRect(dc, x, start, right, h);
        for (i, (cmd, parts)) in lines.into_iter().enumerate() {
            let col = i as i32 % cols;
            let span = (right - x + s(38)) / cols;
            let left = x + col * span;
            let mut end = left + span - s(38);
            let pos = start - self.flow.help + (i as i32 / cols) * step;
            if pos >= h || pos + step <= start {
                continue;
            }
            let clip = |a, b| area(a, pos.max(start), b, (pos + step).min(h));
            let active = cap.target == Some(cmd);
            let changed = self.look.style.keys.0.contains_key(&cmd);
            if changed {
                let button = area(end - s(48), pos, end, pos + step);
                self.zones.push((clip(button.left, end), Hit::Reset(cmd)));
                line(
                    button,
                    "恢复",
                    font,
                    if self.hot == Hit::Reset(cmd) {
                        skin::controls().map_or(ACCENT, |p| p.strong)
                    } else {
                        skin::ui().muted
                    },
                    DT_RIGHT,
                );
                end = button.left;
            }
            let hit = Hit::Bind(cmd);
            self.zones.push((clip(left, end), hit));
            let hot = self.hot == hit;
            let mid = pos + step / 2;
            let edge = if active || hot {
                skin::controls().map_or(ACCENT, |p| p.strong)
            } else {
                skin::controls().map_or_else(|| canvas::blend(0x9abeb5, 0x4c6b69, 0.12), |p| p.rim)
            };
            if active || parts.is_empty() {
                let r = area(end - s(84), mid - s(15), end, mid + s(15));
                if active {
                    v.rounded(
                        r,
                        5. * u,
                        skin::controls().map_or(0xe2f2ed, |p| p.selected),
                        Some(edge),
                    );
                }
                center(
                    dc,
                    keyface,
                    r,
                    if active { "按下新键" } else { "未设置" },
                    if active {
                        skin::controls().map_or(ACCENT, |p| p.strong)
                    } else {
                        skin::ui().muted
                    },
                );
                end = r.left - s(5);
            } else {
                for part in parts.iter().rev() {
                    let a = end - width(part);
                    let r = area(a, mid - s(15), end, mid + s(15));
                    v.rounded(
                        area(a, r.top + s(1), end, r.bottom + s(1)),
                        5. * u,
                        edge,
                        None,
                    );
                    v.rounded(
                        r,
                        5. * u,
                        skin::controls().map_or_else(
                            || if hot { 0xffffff } else { 0xf9fcfa },
                            |p| if hot { p.hover } else { p.field },
                        ),
                        Some(edge),
                    );
                    center(
                        dc,
                        keyface,
                        r,
                        part,
                        if changed || hot {
                            skin::controls().map_or(ACCENT, |p| p.strong)
                        } else {
                            skin::controls().map_or(0x20332f, |p| p.ink)
                        },
                    );
                    end = a - s(5);
                }
            }
            line(
                area(left, pos, end - s(3), pos + step),
                cmd.label(),
                font,
                if active || hot {
                    skin::controls().map_or(ACCENT, |p| p.strong)
                } else {
                    skin::ui().text
                },
                DT_LEFT,
            );
        }
        RestoreDC(dc, save);
        self.paint_bar(
            v,
            1,
            area(w - s(14), start + s(4), w - s(2), h - s(7)),
            page,
            self.flow.help_max,
            self.flow.help,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_defaults_conflicts_and_reset() {
        let mut common = Keys::default();
        common.inherit_pin(br#"{"PinHotkey":{"Mods":6,"KeyCode":68}}"#);
        assert_eq!(common.code(Pin), CTRL | SHIFT | 68);
        assert_eq!(serde_json::to_string(&common).unwrap(), "{}");
        common.change(Pin, CTRL | 68).unwrap();
        assert_eq!(common.code(Pin), CTRL | 68);
        let mut keys = Keys::default();
        for &cmd in Cmd::ROWS {
            let key = cmd.default_key();
            assert_eq!(keys.find(cmd.scope(), key), Some(cmd));
            keys.change(cmd, key).unwrap();
        }
        assert_eq!(keys.find(LIST, CTRL | 68), Some(Pin));
        assert_eq!(keys.find(EDIT, CTRL | 68), Some(Pin));
        assert_eq!(keys.find(TAG, 13), Some(SaveTag));
        assert_eq!(keys.find(LIST, 13), Some(Copy));
        assert!(keys.change(Pin, CTRL | 78).is_err());
        assert!(keys.change(Pin, CTRL | 67).is_err());
        assert!(keys.change(Pin, 68).is_err());
        assert!(keys.change(Save, 13).is_err());
        assert!(keys.change(SaveTag, 37).is_err());
        assert!(keys.change(Edit, 39).is_err());
        assert!(keys.change(Next, 35).is_err());
        assert!(keys.validate().is_ok());
        let mut invalid = keys.clone();
        invalid.0.insert(New, CTRL | 68);
        assert!(invalid.validate().is_err());
        invalid.0.insert(New, 37);
        assert!(invalid.validate().is_err());
        assert!(keys.change(Zoom, CTRL | 69).is_err());
        keys.change(Zoom, SHIFT | WHEEL).unwrap();
        keys.change(PinAlt, 0).unwrap();
        keys.change(Pin, CTRL | SHIFT | 68).unwrap();
        let mut keys: Keys = serde_json::from_slice(&serde_json::to_vec(&keys).unwrap()).unwrap();
        assert_eq!(keys.find(LIST, CTRL | 68), None);
        assert_eq!(keys.find(LIST, CTRL | 84), None);
        assert_eq!(keys.find(LIST, CTRL | SHIFT | 68), Some(Pin));
        keys.change(Pin, Pin.default_key()).unwrap();
        assert_eq!(keys.find(LIST, CTRL | 68), Some(Pin));
        assert_eq!(keys.find(LIST, SHIFT | WHEEL), Some(Zoom));
    }
}
