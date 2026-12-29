//! Values are F-key numbers, zero means unassigned. The file and statistics
//! use stable action IDs. Only the in-memory snapshot uses positional slots.
use crate::engine::Binding;
use std::collections::BTreeMap;
pub const ACTIONS: [(u8, &str); 12] = [
    (3, "操作表"),
    (40, "便笺"),
    (50, "文匣"),
    (42, "迹录"),
    (41, "窗序"),
    (51, "混音"),
    (47, "按词移动"),
    (43, "第三候选"),
    (52, "机况"),
    (53, "应用网络"),
    (54, "SpaceTome 设置"),
    (55, "屏幕取色"),
];
// Each action stores a four-bit F-key number (0..=12). The maximum
// packed value still leaves room for the LiveKeys initialization offset.
const _: () = assert!(ACTIONS.len() * 4 <= u64::BITS as usize);
const NAMES: [&str; 13] = [
    "", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FunctionKeys(u64);
impl Default for FunctionKeys {
    fn default() -> Self {
        let mut map = Self(0);
        for (id, _) in ACTIONS {
            map.set(id, Binding::by_id(id).unwrap().vk.saturating_sub(111) as u8);
        }
        map
    }
}
impl FunctionKeys {
    pub fn from_file(values: BTreeMap<u8, u8>) -> Option<Self> {
        let mut map = Self::default();
        for (id, n) in values {
            if n > 12 || !ACTIONS.iter().any(|a| a.0 == id) {
                return None;
            }
            map.set(id, n);
        }
        for (id, _) in ACTIONS {
            let n = map.number(id)?;
            if n != 0 && map.owner(n) != Some(id) {
                return None;
            }
        }
        Some(map)
    }
    pub fn file(self) -> BTreeMap<u8, u8> {
        ACTIONS.map(|(id, _)| (id, self.number(id).unwrap())).into()
    }
    fn slot(id: u8) -> Option<usize> {
        ACTIONS.iter().position(|a| a.0 == id).map(|i| i * 4)
    }
    fn set(&mut self, id: u8, n: u8) {
        let shift = Self::slot(id).unwrap();
        self.0 = (self.0 & !(15 << shift)) | (u64::from(n) << shift)
    }
    pub fn number(self, id: u8) -> Option<u8> {
        Some(((self.0 >> Self::slot(id)?) & 15) as u8)
    }
    pub fn key(self, id: u8) -> &'static str {
        match self.number(id) {
            Some(n) => NAMES[n as usize],
            None => Binding::by_id(id).map_or("", |b| b.keys),
        }
    }
    pub fn owner(self, n: u8) -> Option<u8> {
        if n == 0 {
            return None;
        }
        ACTIONS
            .iter()
            .enumerate()
            .find(|(i, _)| (self.0 >> (4 * i)) & 15 == u64::from(n))
            .map(|(_, a)| a.0)
    }
    pub fn assign(mut self, id: u8, n: u8) -> Self {
        assert!(n <= 12);
        let old = self.number(id).unwrap();
        if let Some(other) = self.owner(n) {
            self.set(other, old);
        }
        self.set(id, n);
        self
    }
}
/// The hook reads one coherent snapshot even when the UI exchanges two keys.
#[derive(Default)]
pub struct LiveKeys(std::sync::atomic::AtomicU64);
impl LiveKeys {
    pub const fn new() -> Self {
        Self(std::sync::atomic::AtomicU64::new(0))
    }
    pub fn publish(&self, keys: FunctionKeys) {
        self.0
            .store(keys.0 + 1, std::sync::atomic::Ordering::Release)
    }
    pub fn get(&self) -> FunctionKeys {
        self.0
            .load(std::sync::atomic::Ordering::Acquire)
            .checked_sub(1)
            .map(FunctionKeys)
            .unwrap_or_default()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Action, Engine, Tool};
    #[test]
    fn remap_all_preserves_physical_key_and_logical_action() {
        let keys = FunctionKeys::default();
        assert_eq!(keys.key(50), "F3");
        assert_eq!(keys.assign(50, 2).key(40), "F3");
        assert_eq!(keys.assign(51, 2).key(40), "");
        assert!(FunctionKeys::from_file([(50, 2)].into()).is_none());
        assert!(FunctionKeys::from_file([(50, 13)].into()).is_none());
        for (id, _) in ACTIONS {
            for n in 1..=12 {
                let next = keys.assign(id, n);
                assert_eq!(FunctionKeys::from_file(next.file()), Some(next));
                for (prefix, side) in [(32, 1), (124, 2)] {
                    let mut e = Engine::for_split(Default::default());
                    e.functions = next;
                    e.edge(prefix, true);
                    let vk = 111 + u16::from(n);
                    assert_eq!(e.edge(vk, true), Binding::by_id(id).unwrap().action);
                    let g = e.gesture.unwrap();
                    assert_eq!((g.id, g.side, g.binding), (id, side, NAMES[n as usize]));
                    assert_eq!(e.edge(vk, true), Action::Consume);
                    assert!(e.gesture.is_none());
                    assert_eq!(e.edge(vk, false), Action::Consume);
                    assert_eq!(e.edge(prefix, false), Action::Consume);
                }
            }
        }
        let mut e = Engine::for_split(Default::default());
        e.edge(32, true);
        assert!(e.forward_recorded_function(114));
        assert!(e.gesture.is_none());
        assert_eq!(e.edge(114, false), Action::Pass);
        assert_eq!(e.edge(32, false), Action::Consume);
        e.functions = keys.assign(50, 0);
        e.edge(32, true);
        assert_eq!(e.edge(114, true), Action::Pass);
        assert_eq!(e.edge(113, true), Action::Command(Tool::SpaceNotes));
    }
}
