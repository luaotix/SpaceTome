//! Global and panel key definitions, overlap rules and Windows registrations.
//! Register new chords first. A failed save must leave every old chord intact.
pub(crate) mod routing;
use serde::{Deserialize, Serialize};
use space_core::function_keys::{FunctionKeys, ACTIONS};
use std::collections::BTreeMap;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Shortcut {
    pub mods: u32,
    pub key_code: u32,
}
pub(crate) const fn key(mods: u32, key_code: u32) -> Shortcut {
    Shortcut { mods, key_code }
}
// Distinct from Win32 MOD_* flags. Only the input engine handles Space+Fn.
pub(crate) const SPACE: u32 = 16;
pub(crate) const NONE: Shortcut = key(0, 0);
pub(crate) const GLOBAL: Shortcut = key(4, 32);
pub(crate) const GOOGLE: Shortcut = key(4, 13);
use space_protocol::window::DEFAULT_PIN;
pub(crate) const PIN_WINDOW: Shortcut = key(DEFAULT_PIN.0, DEFAULT_PIN.1);
pub(crate) const FILTERS: [Shortcut; 3] = [key(6, 68), key(2, 84), key(2, 82)];

impl Shortcut {
    // The same mapping owns a short space tap and its longer prefixes.
    // Such a tap remains usable through the input engine on a native
    // registration conflict. Standalone OS shortcuts keep conflict checks.
    pub(crate) fn shared_space(self, mut keys: impl Iterator<Item = Shortcut>) -> bool {
        self.key_code == 32
            && (1..=7).contains(&self.mods)
            && keys.any(|k| k.mods == (self.mods | SPACE))
    }

    pub fn label(self) -> String {
        if self == NONE {
            return "未设置".into();
        }
        let mut s = String::new();
        for (mask, name) in [
            (2, "Ctrl + "),
            (1, "Alt + "),
            (4, "Shift + "),
            (SPACE, "空格 + "),
        ] {
            if self.mods & mask != 0 {
                s.push_str(name);
            }
        }
        let main = match self.key_code {
            0 => "数字".into(),
            9 => "Tab".into(),
            188 => "逗号".into(),
            13 => "回车".into(),
            32 => "空格".into(),
            112..=123 => format!("F{}", self.key_code - 111),
            n => char::from_u32(n).unwrap_or('?').to_string(),
        };
        s + &main
    }
    pub fn valid(self, global: bool) -> bool {
        let m = self.mods;
        let k = self.key_code;
        if global && (SPACE + 1..=SPACE + 7).contains(&m) {
            return matches!(k, 48..=57 | 65..=90 | 112..=123);
        }
        if global && m == SPACE {
            return (112..=123).contains(&k);
        }
        if m > 7 || (m == 1 && k == 115) || !matches!(k,13|32|48..=57|65..=90|112..=123) {
            return false;
        }
        if global {
            return m > 0 && !(m == 4 && (48..=90).contains(&k));
        }
        (m != 0 || k >= 112)
            && !(m == 4 && (48..=90).contains(&k))
            && !(m == 1 && k == 32)
            && !(m == 2 && matches!(k, 13 | 65 | 67 | 72 | 86 | 88 | 89 | 90 | 49..=57))
    }
}

pub(crate) use crate::commands::GLOBALS;
// Only local binding identities live here. They are not input statistics IDs.
// A prefix has no terminal key until a digit is pressed (key_code == 0).
macro_rules! local_bindings {
    ($( $symbol:ident = $id:literal, $label:literal, $default:expr; )+) => {
        $(pub(crate) const $symbol:u8=$id;)+
        pub(crate) const LOCAL:[u8; [$($id),+].len()]=[$($id),+];
        pub(crate) fn name(id:u8)->&'static str {
            match id {
                0 => "唤出主面板",
                54 => "打开设置",
                55 => "屏幕取色",
                $($symbol => $label,)+
                _ => crate::commands::title(id.into())
            }
        }
        pub(crate) fn default_key(id:u8)->Shortcut {
            match id { 0=>GLOBAL, $($symbol=>$default,)+ _=>legacy(FunctionKeys::default())[&id] }
        }
    }
}

local_bindings! {
    WEB = 61, "Google 搜索", GOOGLE;
    LOCATION = 62, "选择位置", FILTERS[0];
    KIND = 63, "选择类型", FILTERS[1];
    RESET_FILTER = 64, "重置筛选", FILTERS[2];
    PIN = 65, "暂停自动收起", PIN_WINDOW;
    RECENT = 66, "最近使用", key(SPACE,0);
    FIXED = 67, "已固定", key(SPACE|2,0);
    RESULTS = 68, "搜索结果", key(SPACE,0);
    NEXT = 69, "下一项", key(0,9);
    PREV = 70, "上一项", key(4,9);
    OPEN = 71, "打开选中项", key(0,13);
    OVERVIEW = 72, "切换概览", key(0,115);
    FILES = 73, "切换 Everything", key(2,69);
    HISTORY = 74, "搜索历史", key(2,72);
    OPTIONS = 75, "面板内打开设置", key(2,188);
    LOCATE = 76, "定位文件", key(2,13);
    COPY_PATH = 77, "复制文件路径", key(2,67);
}

pub(crate) fn is_prefix(id: u8) -> bool {
    matches!(id, RECENT | FIXED | RESULTS)
}

pub(crate) fn collides(id: u8, k: Shortcut, other: u8, b: Shortcut) -> bool {
    if k == NONE || b == NONE || id == other || k.mods != b.mods {
        return false;
    }
    match (is_prefix(id), is_prefix(other)) {
        (true, true) => id != RESULTS && other != RESULTS,
        (true, false) => matches!(b.key_code, 48..=57),
        (false, true) => matches!(k.key_code, 48..=57),
        _ => k == b,
    }
}
pub(crate) fn legacy(map: FunctionKeys) -> BTreeMap<u8, Shortcut> {
    map.file()
        .into_iter()
        .map(|(id, n)| {
            (
                id,
                if n == 0 {
                    NONE
                } else {
                    key(SPACE, 111 + n as u32)
                },
            )
        })
        .collect()
}
pub(crate) fn all() -> impl Iterator<Item = u8> {
    GLOBALS.into_iter().chain(LOCAL)
}
thread_local! {static LABELS:std::cell::RefCell<BTreeMap<u8,Shortcut>>=Default::default();}
pub(crate) fn pin_binding() -> Shortcut {
    LABELS.with(|labels| labels.borrow().get(&PIN).copied().unwrap_or(PIN_WINDOW))
}
pub(crate) fn binding_label(id: u8) -> String {
    if !GLOBALS.contains(&id) && !LOCAL.contains(&id) {
        return String::new();
    }
    let k = LABELS
        .with(|labels| labels.borrow().get(&id).copied())
        .unwrap_or_else(|| default_key(id));
    if k == NONE {
        String::new()
    } else {
        k.label()
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Registered {
    pub action: u8,
    pub key: Shortcut,
    pub token: i32,
}
fn native() -> bool {
    !cfg!(test) && space_storage::daily_mode() && !space_storage::isolated_station()
}
impl Registered {
    pub(crate) fn release(self, h: HWND) {
        if native() {
            unsafe {
                UnregisterHotKey(h, self.token);
            }
        }
    }
    fn acquire(self, h: HWND) -> bool {
        !native()
            || unsafe {
                RegisterHotKey(
                    h,
                    self.token,
                    self.key.mods | MOD_NOREPEAT,
                    self.key.key_code,
                ) != 0
            }
    }
}
pub(crate) fn check(id: u8, k: Shortcut) -> Result<(), String> {
    if k == NONE {
        return if id == 0 {
            Err("请为主面板保留一个唤出键".into())
        } else {
            Ok(())
        };
    }
    if id == PIN && (k == key(2, 70) || k.key_code == 32 || (k.mods & 3 == 0 && k.key_code < 112)) {
        return Err(
            "暂停自动收起请用 Ctrl 或 Alt 搭配字母、数字或功能键，避开搜索键 Ctrl + F".into(),
        );
    }
    if is_prefix(id) {
        return if k.key_code == 0 && matches!(k.mods, 2 | 6 | 16..=23) {
            Ok(())
        } else {
            Err("请为整组数字选择前缀".into())
        };
    }
    if LOCAL.contains(&id) && id != PIN {
        let allowed = match k.key_code {
            9 => matches!(k.mods, 0 | 4),
            13 => k.mods <= 7,
            188 => k.mods <= 7 && k.mods & 3 != 0,
            67 if k.mods == 2 => id == COPY_PATH,
            72 if k.mods == 2 => true,
            _ => k.valid(false),
        };
        if allowed && !(k.mods == 2 && matches!(k.key_code, 65 | 86 | 88 | 89 | 90)) {
            return Ok(());
        }
        return Err("请使用 Tab、回车、功能键或组合键，避开普通输入和系统编辑键".into());
    }
    if !k.valid(id < 60)
        || matches!(
            (k.mods, k.key_code),
            (1, 32) | (2, 65 | 67 | 86 | 88 | 89 | 90)
        )
    {
        return Err("请避开普通输入和系统编辑键，使用修饰键搭配字母、数字或功能键".into());
    }
    Ok(())
}
pub(crate) fn global_overlap(matches: impl Fn(u32, u32) -> bool) -> Option<&'static str> {
    LABELS.with(|labels| {
        let keys = labels.borrow();
        GLOBALS
            .into_iter()
            .find(|&id| {
                let key = keys.get(&id).copied().unwrap_or_else(|| default_key(id));
                matches(key.mods, key.key_code)
            })
            .map(name)
    })
}
// Both settings editors compare the same normalized Win32 chord, including
// number groups. A clipboard input action cannot run inside a host window.
pub(crate) fn host_conflict(clip: usize, chord: Shortcut) -> Option<&'static str> {
    LABELS.with_borrow(|keys| {
        all()
            .find(|&id| {
                let other = keys.get(&id).copied().unwrap_or_else(|| default_key(id));
                routing::conflict(id, other, clip, chord)
            })
            .map(name)
    })
}
pub(crate) fn overlap(k: Shortcut) -> Option<String> {
    if matches!(k, NONE) || k.mods & SPACE != 0 {
        return None;
    }
    if matches!(
        (k.mods, k.key_code),
        (2, 70 | 78 | 83 | 84 | 72 | 49..=57) | (4, 13)
    ) {
        return Some("便笺或主面板".into());
    }
    None
}

fn validate(keys: &BTreeMap<u8, Shortcut>) -> Result<FunctionKeys, String> {
    let mut seen = Vec::new();
    for id in all() {
        let k = *keys
            .get(&id)
            .ok_or_else(|| format!("缺少「{}」的快捷键配置", name(id)))?;
        check(id, k)?;
        if k != NONE {
            if seen.iter().any(|&(other, b)| collides(id, k, other, b)) {
                return Err(format!("快捷键 {} 重复", k.label()));
            }
            seen.push((id, k));
        }
    }
    let mut spaces = BTreeMap::new();
    for (id, _) in ACTIONS {
        let k = keys.get(&id).ok_or("缺少模块动作")?;
        let n = if k.mods == SPACE {
            k.key_code
                .checked_sub(111)
                .filter(|n| (1..=12).contains(n))
                .ok_or("空格组合无效")? as u8
        } else {
            0
        };
        spaces.insert(id, n);
    }
    FunctionKeys::from_file(spaces).ok_or_else(|| "空格组合无效或重复".into())
}

fn publish(functions: FunctionKeys, keys: BTreeMap<u8, Shortcut>) {
    crate::host::FUNCTIONS.publish(functions);
    crate::frame::publish_pin(keys[&PIN]);
    LABELS.with(|slot| *slot.borrow_mut() = keys);
    crate::clip::bindings_changed();
    crate::view::picker::refresh_shortcut();
}
// Keep saved assignments so importing the board again restores them.
// A standard keyboard must not register the split-only command globally.
pub(crate) fn for_keyboard(
    mut keys: BTreeMap<u8, Shortcut>,
    split: bool,
) -> BTreeMap<u8, Shortcut> {
    if !split {
        if let Some(key) = keys.get_mut(&(crate::commands::THIRD as u8)) {
            *key = NONE;
        }
    }
    keys
}
#[test]
fn standard_layout_never_registers_saved_split_shortcuts() {
    let id = crate::commands::THIRD as u8;
    let k = key(2, 119);
    let saved = BTreeMap::from([(id, k), (47, default_key(47))]);
    assert_eq!(for_keyboard(saved.clone(), false)[&id], NONE);
    assert_eq!(for_keyboard(saved.clone(), true), saved);
    assert_eq!(for_keyboard(saved, false)[&47], default_key(47));
}
pub(crate) fn publish_without_window(keys: BTreeMap<u8, Shortcut>) -> Result<(), String> {
    let map = validate(&keys)?;
    publish(map, keys);
    Ok(())
}

#[derive(Default)]
pub(crate) struct Bindings {
    pub registered: Vec<Registered>,
    pub unavailable: Vec<u8>,
    active: BTreeMap<u8, Shortcut>,
}
impl Bindings {
    pub(crate) fn install(
        &mut self,
        h: HWND,
        keys: BTreeMap<u8, Shortcut>,
        saving: bool,
        persist: impl FnOnce() -> bool,
    ) -> Result<i32, String> {
        // Validate all entries before acquiring the first OS token.
        let functions = validate(&keys)?;
        let launch = keys.get(&0).ok_or("缺少主面板唤出键")?;
        let mut regs: Vec<Registered> = vec![];
        let mut failed = vec![];
        for id in GLOBALS {
            let Some(&k) = keys.get(&id) else {
                continue;
            };
            if k == NONE || k.mods & SPACE != 0 {
                continue;
            }
            if let Some(old) = self.registered.iter().find(|r| r.key == k) {
                regs.push(Registered { action: id, ..*old });
                continue;
            }
            // 33 belongs to the Space+Fn launcher. Roll back only new tokens.
            let Some(token) =
                (1..=32).find(|n| !self.registered.iter().chain(&regs).any(|r| r.token == *n))
            else {
                for r in regs
                    .iter()
                    .filter(|r| !self.registered.iter().any(|old| old.token == r.token))
                {
                    r.release(h);
                }
                return Err("系统快捷键注册位置不足，已保留原有键位".into());
            };
            let r = Registered {
                action: id,
                key: k,
                token,
            };
            if r.acquire(h) {
                regs.push(r)
            } else if !k.shared_space(keys.values().copied()) {
                failed.push(id)
            }
        }
        let owned = |r: &Registered| self.registered.iter().any(|a| a.token == r.token);
        // An unrelated unavailable key should not prevent repairing another one.
        let blocked = failed
            .iter()
            .copied()
            .find(|&id| !self.unavailable.contains(&id) || self.active.get(&id) != keys.get(&id));
        if saving && (blocked.is_some() || !persist()) {
            for r in regs.iter().filter(|r| !owned(r)) {
                r.release(h)
            }
            return Err(if let Some(id) = blocked {
                format!(
                    "{} 已被系统或其他应用占用，未改动「{}」",
                    keys.get(&id).copied().unwrap_or(NONE).label(),
                    name(id)
                )
            } else {
                "无法保存，已保留原有键位".into()
            });
        }
        for r in &self.registered {
            if !regs.iter().any(|a| r.token == a.token) {
                r.release(h)
            }
        }
        self.registered = regs;
        self.unavailable = failed;
        let token = if launch.mods & SPACE != 0
            || (launch.shared_space(keys.values().copied())
                && !self.registered.iter().any(|r| r.action == 0))
        {
            33
        } else {
            self.registered
                .iter()
                .find(|r| r.action == 0)
                .map_or(0, |r| r.token)
        };
        publish(functions, keys.clone());
        self.active = keys;
        Ok(token)
    }
}

#[test]
fn space_ownership_follows_the_current_mapping() {
    for mask in 1..=7 {
        let short = key(mask, 32);
        for terminal in [0, 53, 75, 118] {
            let prefix = key(SPACE | mask, terminal);
            assert!(short.shared_space([prefix].into_iter()));
            assert!(!key(mask, 75).shared_space([prefix].into_iter()));
            assert!(!short.shared_space([key(SPACE | (mask ^ 1), terminal)].into_iter()));
        }
        assert!(!short.shared_space([short, key(SPACE, 114)].into_iter()));
    }
}

#[test]
fn invalid_or_exhausted_bindings_keep_previous_registrations() {
    let mut bindings = Bindings::default();
    let keys: BTreeMap<_, _> = all().map(|id| (id, default_key(id))).collect();
    assert!(validate(&keys).is_ok());
    let persist = || panic!("invalid config must not reach disk");
    let mut partial = keys.clone();
    partial.remove(&0);
    assert!(bindings.install(0, partial, true, persist).is_err());
    let mut forbidden = keys.clone();
    forbidden.insert(50, key(2, 67));
    assert!(bindings.install(0, forbidden, true, persist).is_err());
    bindings.registered = (1..=32)
        .map(|token| Registered {
            action: 50,
            key: key(3, 65),
            token,
        })
        .collect();
    assert!(bindings.install(0, keys, true, persist).is_err());
    assert_eq!(bindings.registered.len(), 32);
    assert!(bindings.active.is_empty());
}
