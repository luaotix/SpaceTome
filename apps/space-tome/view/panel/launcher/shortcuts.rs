//! The settings editor adapts the persisted panel configuration to host keys.
mod prefix;
use super::*;
pub(super) use crate::shortcuts::{all, default_key, name, GLOBALS};
#[cfg(test)]
use crate::shortcuts::{binding_label, key};
use crate::shortcuts::{check, legacy, overlap};
pub(super) use prefix::{PrefixDraft, PrefixPlan};
use prefs::{NONE, SPACE};
use space_core::function_keys::{FunctionKeys, ACTIONS};
fn get(cfg: &Config, id: u8) -> Shortcut {
    match id {
        0 => cfg.hotkey,
        crate::shortcuts::PIN => cfg.pin_hotkey,
        61..=64 => cfg.shortcuts()[(id - 60) as usize],
        hotkey::RECENT..=hotkey::COPY_PATH => cfg
            .panel_keys
            .get(&id)
            .copied()
            .unwrap_or_else(|| default_key(id)),
        _ => cfg
            .module_keys
            .get(&id)
            .copied()
            .unwrap_or_else(|| default_key(id)),
    }
}
fn set(cfg: &mut Config, id: u8, k: Shortcut) {
    match id {
        0 => cfg.hotkey = k,
        crate::shortcuts::PIN => cfg.pin_hotkey = k,
        61 => cfg.google_hotkey = k,
        62..=64 => cfg.filters.keys[(id - 62) as usize] = k,
        hotkey::RECENT..=hotkey::COPY_PATH => {
            cfg.panel_keys.insert(id, k);
        }
        _ => {
            cfg.module_keys.insert(id, k);
        }
    }
}
fn owner(cfg: &Config, id: u8, k: Shortcut) -> Option<u8> {
    all().find(|&other| hotkey::collides(id, k, other, get(cfg, other)))
}
// Keep user bindings when the command catalog changes. A newly added
// default must not steal a key already assigned to another command.
pub(super) fn normalize(cfg: &mut Config) {
    cfg.module_keys
        .retain(|id, _| ACTIONS.iter().any(|a| a.0 == *id));
    for (id, default) in legacy(FunctionKeys::default()) {
        if !cfg.module_keys.contains_key(&id) {
            let used = cfg.shortcuts().contains(&default)
                || cfg.module_keys.values().any(|k| *k == default);
            cfg.module_keys
                .insert(id, if used { NONE } else { default });
        }
    }
}
// Defaults added in a new version may not shadow a saved user binding.
pub(super) fn normalize_panel(cfg: &mut Config) {
    cfg.panel_keys
        .retain(|id, _| (hotkey::RECENT..=hotkey::COPY_PATH).contains(id));
    for id in hotkey::RECENT..=hotkey::COPY_PATH {
        if !cfg.panel_keys.contains_key(&id) && owner(cfg, id, default_key(id)).is_some() {
            cfg.panel_keys.insert(id, NONE);
        }
    }
}
pub(super) fn valid_config(cfg: &Config) -> bool {
    all().all(|id| {
        let k = get(cfg, id);
        check(id, k).is_ok() && owner(cfg, id, k).is_none()
    })
}
pub(super) fn load(path: &Path) -> std::io::Result<(Config, Revision)> {
    let (mut cfg, revision) = Config::snapshot(path)?;
    if cfg.module_keys.is_empty() {
        let folder = path
            .parent()
            .ok_or_else(|| std::io::Error::other("快捷键目录无效"))?;
        let map = crate::host::read_functions(folder).map_err(std::io::Error::other)?;
        cfg.module_keys = legacy(map);
    }
    normalize_panel(&mut cfg);
    if !valid_config(&cfg) {
        return Err(std::io::Error::other("全局快捷键重复或无效"));
    }
    Ok((cfg, revision))
}
pub(crate) fn file_bindings(
    path: &Path,
) -> Result<std::collections::BTreeMap<u8, Shortcut>, String> {
    let (cfg, _) = load(path).map_err(|e| format!("面板快捷键读取失败。{e}"))?;
    Ok(all().map(|id| (id, get(&cfg, id))).collect())
}
pub(crate) fn refresh_bindings(split: bool) -> Result<(), String> {
    window::use_state(|s| {
        if s.modal {
            return Err("请先关闭当前菜单或对话框，再重新加载。".into());
        }
        let (mut cfg, revision) = load(&s.path).map_err(|e| {
            s.config_error();
            format!("快捷键读取失败，保留当前设置。{e}")
        })?;
        let changed = s.revision != revision;
        if changed && revision == Revision::Known(None) {
            s.config_error();
            return Err("面板配置尚未恢复，原文件不会被覆盖。".into());
        }
        // A changed file may also contain pins, aliases, sites or history.
        // Never accept its revision while keeping the older values in memory.
        if !changed {
            let mut current = s.cfg.clone();
            current.panel_keys = cfg.panel_keys;
            current.number_delay = cfg.number_delay;
            current.hotkey = cfg.hotkey;
            current.pin_hotkey = cfg.pin_hotkey;
            current.google_hotkey = cfg.google_hotkey;
            current.filters.keys = cfg.filters.keys;
            current.module_keys = cfg.module_keys;
            cfg = current;
        }
        if !s.install_for_keyboard(Some(cfg), false, split) {
            if changed {
                // Keep the registration error in the panel as well as the
                // returned result. The file still needs write protection.
                s.block_writes();
            }
            return Err(s.notice.clone());
        }
        let keyboard_changed = s
            .index
            .tools
            .iter()
            .any(|t| matches!(t.source, Source::Tool(crate::commands::THIRD)))
            != split;
        if keyboard_changed {
            s.index.tools = catalog::tools(split);
            s.index.sync(&s.cfg);
            if s.h != 0 {
                s.rebuild(0, false, false);
            }
        }
        s.revision = revision;
        if changed {
            s.form_revision = s.form_revision.wrapping_add(1);
            s.notice.clear();
            s.options = Options::new();
            s.clear_filters();
            s.index.sync(&s.cfg);
            if s.h != 0 {
                s.index.scan(&s.cfg, s.h, true);
                s.rebuild(0, false, false);
            }
            s.publish_config_state();
        }
        if s.h != 0 {
            s.invalidate();
        }
        Ok(())
    })
    .ok_or("当前无法重载面板快捷键。")?
}

#[derive(Clone)]
pub(super) struct Prompt {
    pub text: String,
    pub confirm: &'static str,
    pub reset_delay: bool,
    pub next: Vec<(u8, Shortcut)>,
}

pub(super) const KEY_ROWS: usize = 7;
impl State {
    pub(super) fn key_lines(&self) -> Vec<KeyLine> {
        let mut rows = Vec::new();
        for &id in self.options.key_group.ids() {
            if !self.command_visible(id) {
                continue;
            }
            let k = self.key_for(id);
            let modified = k != default_key(id);
            let show = match self.options.key_filter {
                KeyFilter::All => true,
                KeyFilter::Modified => modified,
                KeyFilter::Empty => k == NONE,
                KeyFilter::Conflict => {
                    self.bindings.unavailable.contains(&id) || owner(&self.cfg, id, k).is_some()
                }
            };
            if show {
                rows.push(KeyLine::Action(id));
            }
            if id == hotkey::RESULTS
                && (self.options.key_filter == KeyFilter::All
                    || self.options.key_filter == KeyFilter::Modified
                        && self.cfg.number_delay != 180)
            {
                rows.push(KeyLine::Delay);
            }
        }
        rows
    }
    pub(super) fn show_key(&mut self, group: KeyGroup, line: Option<KeyLine>) {
        if self.finding()
            || self.options.section != Section::Keys
            || self.options.editor != Editor::None
        {
            self.enter_settings(Section::Keys, 0);
        }
        self.options.key_group = group;
        self.options.key_filter = KeyFilter::All;
        self.options.highlight = line;
        let lines = self.key_lines();
        self.options.key_offset = line
            .and_then(|l| lines.iter().position(|row| *row == l))
            .unwrap_or(0)
            .saturating_sub(2)
            .min(lines.len().saturating_sub(KEY_ROWS));
        self.focus();
    }

    pub(super) fn command_visible(&self, id: u8) -> bool {
        id as u16 != crate::commands::THIRD
            || self
                .index
                .tools
                .iter()
                .any(|t| matches!(t.source, Source::Tool(crate::commands::THIRD)))
    }
    pub(super) fn key_for(&self, id: u8) -> Shortcut {
        if !self.command_visible(id) {
            return NONE;
        }
        get(&self.cfg, id)
    }
    fn config_error(&mut self) {
        self.notice = RELOAD_CONFIG.into();
        self.block_writes();
    }

    fn block_writes(&mut self) {
        self.revision = Revision::Blocked(self.notice.clone());
        self.publish_config_state();
        if self.h != 0 {
            // A newly visible notice needs its own footer space.
            self.arrange(false);
        }
    }

    pub(super) fn install_bindings(&mut self, next: Option<Config>, save: bool) -> bool {
        self.install_for_keyboard(
            next,
            save,
            self.command_visible(crate::commands::THIRD as u8),
        )
    }
    fn install_for_keyboard(&mut self, next: Option<Config>, save: bool, split: bool) -> bool {
        let cfg = next.as_ref().unwrap_or(&self.cfg);
        let keys = hotkey::for_keyboard(all().map(|id| (id, get(cfg, id))).collect(), split);
        match self.bindings.install(self.h, keys, save, || {
            self.revision.save(&self.path, cfg).is_ok()
        }) {
            Ok(token) => self.hotkey = token,
            Err(message) => {
                if let Some(reason) = self.revision.block_reason().filter(|_| save) {
                    self.notice = reason.to_owned();
                    self.block_writes();
                } else {
                    self.notice = message;
                }
                return false;
            }
        }
        if let Some(cfg) = next {
            self.cfg = cfg;
        }
        self.announce();
        true
    }
    pub(super) fn registered_key(&mut self, token: i32, lp: isize) {
        let id = if let Some(r) = self.bindings.registered.iter().find(|r| r.token == token) {
            r.action
        } else if space_storage::isolated_station() && token != 0 && token == self.hotkey {
            // The synthetic station has no keyboard hook or OS registration.
            0
        } else {
            return;
        };
        let k = get(&self.cfg, id);
        if !space_storage::isolated_station()
            && ((lp as u32 & 15) != k.mods || (lp as u32 >> 16) != k.key_code)
        {
            return;
        }
        if let Some(view) = crate::activation::View::command(id.into()) {
            if let Some(request) = crate::activation::Request::from_message(view) {
                request.toggle().deliver(|| self.dispatch_shortcut(k));
            }
        } else {
            self.dispatch_shortcut(k);
        }
    }
    pub(super) fn dispatch_shortcut(&mut self, k: Shortcut) {
        if crate::clip::record_registered(k) {
            return;
        }
        if self.visible && self.options.prefix.is_some() && unsafe { GetFocus() } == self.h {
            if k.key_code == 32 || (48..=57).contains(&k.key_code) {
                self.sample_prefix(k.mods | if k.key_code == 32 { SPACE } else { 0 });
            }
            return;
        }
        let Some(id) = GLOBALS
            .into_iter()
            .find(|&id| self.key_for(id) == k && k != NONE)
        else {
            return;
        };
        if self.visible && self.options.recording.is_some() && unsafe { GetFocus() } == self.h {
            self.assign_function(self.options.recording.unwrap(), k);
        } else if !hotkey::routing::allowed(
            crate::activation::current_target(),
            Some(self.interaction_busy()),
        ) {
            crate::activation::finish("当前操作占用");
        } else if id == 0 {
            crate::activation::scoped(crate::activation::PANEL, || self.invoke())
        } else {
            unsafe {
                frame::queue(id.into());
            }
        }
    }
    pub(super) fn assign_function(&mut self, id: u8, k: Shortcut) {
        self.options.held_space = None;
        self.notice.clear();
        self.options.exchange = None;
        let old = get(&self.cfg, id);
        if hotkey::is_prefix(id) {
            // Resetting a prefix can also require an exchange. Keep that
            // decision inside the same editor as a manual change.
            self.begin_prefix(id, k);
            if matches!(self.prefix_plan(), Some(PrefixPlan::Ready)) {
                self.edit_prefix(Op::ApplyPrefix);
            } else {
                self.arrange(false);
            }
            return;
        }
        if let Err(msg) = check(id, k) {
            self.error(&msg);
            self.arrange(false);
            return;
        }
        let mut next = vec![(id, k)];
        if k != old {
            if let Some(label) = crate::clip::key_overlap(id, k) {
                self.error(&format!(
                    "{} 已用于剪藏「{label}」，请先修改该项",
                    k.label()
                ));
                self.arrange(false);
                return;
            }
        }
        if let Some(other) = owner(&self.cfg, id, k) {
            if KeyGroup::for_action(id) != KeyGroup::for_action(other)
                || hotkey::is_prefix(id) != hotkey::is_prefix(other)
                || check(other, old).is_err()
            {
                self.error(&format!(
                    "{} 已用于「{}」，请先修改该项",
                    k.label(),
                    name(other)
                ));
                self.arrange(false);
                return;
            }
            next.push((other, old));
            let text = if old == NONE {
                format!("{} 已用于「{}」，将解除原绑定", k.label(), name(other))
            } else {
                format!("{} 已用于「{}」，交换键位？", k.label(), name(other))
            };
            self.options.exchange = Some(Prompt {
                reset_delay: false,
                text,
                confirm: if old == NONE {
                    "改用此键"
                } else {
                    "交换键位"
                },
                next,
            });
        } else if let Some(scope) = overlap(k).filter(|_| id < 60 && k != old) {
            self.options.exchange = Some(Prompt {
                reset_delay: false,
                text: format!("{} 会覆盖{}内的操作", k.label(), scope),
                confirm: "仍然使用",
                next,
            });
        } else {
            return self.commit_keys(next, false);
        }
        self.options.recording = Some(id);
        self.focus();
        self.arrange(false);
    }
    pub(super) fn commit_keys(&mut self, next: Vec<(u8, Shortcut)>, reset_delay: bool) {
        self.options.recording = None;
        self.options.exchange = None;
        let mut cfg = self.cfg.clone();
        if cfg.module_keys.is_empty() {
            cfg.module_keys = legacy(FunctionKeys::default());
        }
        if reset_delay {
            cfg.number_delay = Config::default().number_delay;
        }
        for (id, k) in next {
            if k != get(&self.cfg, id) {
                if let Some(label) = crate::clip::key_overlap(id, k) {
                    self.error(&format!(
                        "{} 已用于剪藏「{label}」，原设置已保留",
                        k.label()
                    ));
                    return;
                }
            }
            set(&mut cfg, id, k)
        }
        if valid_config(&cfg) {
            if self.install_bindings(Some(cfg), true) {
                self.change_generation();
            }
        } else {
            self.error("键位有冲突，原设置已保留");
        }
        self.focus();
        self.arrange(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_cover_every_binding_once_and_search_finds_pin() {
        let mut listed: Vec<_> = KeyGroup::ALL
            .into_iter()
            .flat_map(|g| g.ids().iter().copied())
            .collect();
        listed.sort_unstable();
        let mut registered = all().collect::<Vec<_>>();
        registered.sort_unstable();
        assert_eq!(registered, listed);
        let mut s = State::new(0, [0; 5], None);
        s.cfg = Config::default();
        for q in ["暂停自动收起", "固定窗口", "ctrl+d", "Ctrl + D"] {
            s.options.find = q.into();
            assert!(s
                .setting_matches()
                .contains(&("暂停自动收起", Op::GoKey(KeyLine::Action(hotkey::PIN)))));
        }
    }
    #[test]
    fn module_search_preserves_settings_order_and_finds_the_binding() {
        let mut s = State::new(0, [0; 5], None);
        s.cfg = Config::default();
        s.options.find = "机况".into();
        let matches = s.setting_matches();
        assert_eq!(matches[0].1, Op::MonitorSettings(0));
        assert_eq!(matches[1].1, Op::MonitorSettings(1));
        let binding = Op::GoKey(KeyLine::Action(crate::commands::MACHINE as u8));
        assert!(matches.iter().any(|(_, op)| *op == binding));
        s.options.find = "机况快捷键".into();
        assert_eq!(s.setting_matches()[0].1, binding);
        s.options.find = "文匣快捷键".into();
        assert_eq!(s.setting_matches()[0].1, Op::Command(catalog::CLIP_KEYS));
        assert!(s
            .setting_matches()
            .iter()
            .any(|(_, op)| *op == Op::GoKey(KeyLine::Action(50))));
        s.options.find = "文匣唤出键".into();
        assert_eq!(s.setting_matches()[0].1, Op::GoKey(KeyLine::Action(50)));
    }

    #[test]
    fn prefixes_and_key_filters_respect_scope_and_custom_labels() {
        use hotkey::{FILES, FIXED, OVERVIEW, RECENT, RESULTS};
        let mut s = State::new(0, [0; 5], None);
        s.cfg = Config::default();
        assert_eq!(owner(&s.cfg, RECENT, key(SPACE, 0)), None);
        assert_eq!(owner(&s.cfg, FIXED, key(SPACE, 0)), Some(RECENT));
        assert_eq!(owner(&s.cfg, RESULTS, key(18, 0)), None);
        assert_eq!(owner(&s.cfg, 54, key(18, 53)), Some(FIXED));
        set(&mut s.cfg, FIXED, key(17, 0));
        set(&mut s.cfg, RESULTS, NONE);
        set(&mut s.cfg, OVERVIEW, key(0, 119));
        assert!(valid_config(&s.cfg));
        for (q, id) in [
            ("最近使用", RECENT),
            ("打开设置", 54),
            ("唤出主面板", 0),
            ("Ctrl + 逗号", hotkey::OPTIONS),
            ("Alt+空格+5", FIXED),
            ("alt + space + 0", FIXED),
            ("Ctrl + E", FILES),
            ("F8", OVERVIEW),
        ] {
            s.options.find = q.into();
            assert_eq!(s.setting_matches()[0].1, Op::GoKey(KeyLine::Action(id)));
        }
        s.options.key_filter = KeyFilter::Modified;
        assert_eq!(
            s.key_lines(),
            [FIXED, RESULTS, OVERVIEW].map(KeyLine::Action)
        );
        s.options.key_filter = KeyFilter::Empty;
        assert_eq!(s.key_lines(), [KeyLine::Action(RESULTS)]);
        s.options.key_filter = KeyFilter::Conflict;
        assert!(s.key_lines().is_empty());
        s.options.key_group = KeyGroup::Global;
        s.bindings.unavailable.push(40);
        assert_eq!(s.key_lines(), [KeyLine::Action(40)]);
        assert_eq!(s.tip_for(Op::ToggleExpand).unwrap().keys, "F8");
        s.scope = Scope::Files;
        s.picker = Some(Picker::Location);
        s.choices = (0..12)
            .map(|i| Rule::new(&format!("位置 {i}"), ""))
            .collect();
        s.results.start = 10;
        let tip = s.tip_for(Op::Filter(1)).unwrap();
        assert_eq!(tip.title, "位置 11");
        assert!(tip.keys.is_empty());
        assert!(s.tip_for(Op::Filter(2)).is_none());
    }

    #[test]
    fn modifier_combinations_and_scope_collisions() {
        let mut cfg = Config {
            module_keys: legacy(FunctionKeys::default()),
            ..Default::default()
        };
        assert!(valid_config(&cfg));
        for mods in 1..=7 {
            assert!(check(50, key(mods, 116)).is_ok());
        }
        assert!(check(51, key(4, 65)).is_err());
        assert!(check(51, key(2, 67)).is_err());
        assert!(check(51, key(1, 115)).is_err());
        for vk in [119, 120, 121, 123] {
            assert!(check(50, key(3, vk)).is_ok());
        }
        assert!(check(61, key(0, 115)).is_ok());
        assert_eq!(owner(&cfg, 61, key(0, 115)), Some(hotkey::OVERVIEW));
        assert!(check(0, NONE).is_err());
        assert_eq!(owner(&cfg, 51, key(6, 68)), Some(62));
        assert_eq!(owner(&cfg, 51, key(2, 68)), Some(65));
        assert_eq!(check(0, key(2, 32)), Ok(()));
        assert_eq!(check(50, key(17, 75)), Ok(()));
        assert_eq!(key(17, 75).label(), "Alt + 空格 + K");
        assert!(check(50, key(16, 75)).is_err());
        assert!(check(50, key(17, 32)).is_err());
        assert_eq!(owner(&cfg, 51, key(SPACE, 114)), Some(50));
        assert_eq!(owner(&cfg, 51, NONE), None);
        set(&mut cfg, 51, key(7, 75));
        assert!(valid_config(&cfg));
        assert_eq!(get(&cfg, 51).label(), "Ctrl + Alt + Shift + K");
        set(&mut cfg, 50, key(7, 75));
        assert!(!valid_config(&cfg));
        set(&mut cfg, 50, NONE);
        set(&mut cfg, 62, key(7, 75));
        assert!(!valid_config(&cfg));
        set(&mut cfg, 62, NONE);
        assert!(valid_config(&cfg));
        assert!(binding_label(255).is_empty());
    }

    #[test]
    fn registration_transfer_and_failed_write_keep_old_mapping() {
        let mut s = State::new(0, [0; 5], None);
        s.cfg.module_keys = legacy(FunctionKeys::default());
        set(&mut s.cfg, 51, key(3, 75));
        assert!(s.install_bindings(None, false));
        let token = s
            .bindings
            .registered
            .iter()
            .find(|r| r.action == 51)
            .unwrap()
            .token;
        let mut swap = s.cfg.clone();
        set(&mut swap, 51, default_key(50));
        set(&mut swap, 50, key(3, 75));
        assert!(s.install_bindings(Some(swap), false));
        assert!(s
            .bindings
            .registered
            .iter()
            .any(|r| r.action == 50 && r.token == token));
        s.revision = Revision::Blocked(RELOAD_CONFIG.into());
        let mut rejected = s.cfg.clone();
        set(&mut rejected, 50, key(7, 77));
        assert!(!s.install_bindings(Some(rejected), true));
        assert_eq!(s.key_for(50), key(3, 75));
        assert!(s
            .bindings
            .registered
            .iter()
            .any(|r| r.action == 50 && r.token == token));
        s.cfg = Config::default();
        assert!(s.install_bindings(None, false));
    }
}
