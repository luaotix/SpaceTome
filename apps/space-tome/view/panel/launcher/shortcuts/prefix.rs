//! In-place number selection. Intermediate key combinations live only in
//! this row. The input engine sees the old configuration until Apply.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrefixDraft {
    pub id: u8,
    pub enabled: bool,
    pub mods: u32,
    pub space_down: bool,
}
impl PrefixDraft {
    fn new(id: u8, k: Shortcut) -> Self {
        Self {
            id,
            enabled: k != NONE,
            mods: if k == NONE {
                default_key(id).mods
            } else {
                k.mods
            },
            space_down: false,
        }
    }
    pub fn binding(self) -> Shortcut {
        if self.enabled {
            prefs::key(self.mods, 0)
        } else {
            NONE
        }
    }
    fn plan(self, cfg: &Config) -> PrefixPlan {
        // An empty selection is not an implicit request to turn off the row.
        if self.enabled && self.mods == 0 {
            return PrefixPlan::Empty;
        }
        let key = self.binding();
        if check(self.id, key).is_err() {
            return PrefixPlan::Invalid;
        }
        if let Some(label) = crate::clip::key_overlap(self.id, key) {
            return PrefixPlan::Clip(label);
        }
        let Some(other) = owner(cfg, self.id, key) else {
            return PrefixPlan::Ready;
        };
        if hotkey::is_prefix(other) {
            PrefixPlan::Swap(other)
        } else {
            PrefixPlan::Taken(other)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrefixPlan {
    Ready,
    Empty,
    Invalid,
    Taken(u8),
    Clip(&'static str),
    Swap(u8),
}
impl PrefixPlan {
    pub fn available(self) -> bool {
        matches!(self, Self::Ready | Self::Swap(_))
    }
}

impl State {
    pub(in super::super) fn begin_prefix(&mut self, id: u8, k: Shortcut) {
        debug_assert!(hotkey::is_prefix(id));
        self.options.highlight = None;
        self.hover = None;
        self.options.prefix = Some(PrefixDraft::new(id, k));
        self.change_generation();
        self.focus();
    }
    pub(in super::super) fn prefix_plan(&self) -> Option<PrefixPlan> {
        self.options.prefix.map(|draft| draft.plan(&self.cfg))
    }
    pub(in super::super) fn edit_prefix(&mut self, op: Op) {
        let Some(mut draft) = self.options.prefix else {
            return;
        };
        self.notice.clear();
        match op {
            Op::PrefixPart(part) if draft.enabled && matches!(part, 1 | 2 | 4 | SPACE) => {
                draft.mods ^= part;
            }
            Op::TogglePrefix => draft.enabled = !draft.enabled,
            Op::ApplyPrefix => {
                let plan = draft.plan(&self.cfg);
                if !plan.available() {
                    return;
                }
                let old = self.key_for(draft.id);
                let new = draft.binding();
                if old == new {
                    return self.perform(Op::CancelFunction);
                }
                let mut next = vec![(draft.id, new)];
                if let PrefixPlan::Swap(other) = plan {
                    next.push((other, old));
                }
                self.options.prefix = None;
                self.hover = None;
                self.commit_keys(next, false);
                if self.key_for(draft.id) != new {
                    // Retain the draft and the save error if installing failed.
                    self.options.prefix = Some(draft);
                    self.change_generation();
                    self.focus();
                    self.arrange(false);
                }
                return;
            }
            _ => return,
        }
        self.options.prefix = Some(draft);
        self.redraw_prefix();
    }
    // The window and its native edit controls stay put while a key changes.
    // Rebuild hit areas before the next click, even if paint is still queued.
    fn redraw_prefix(&mut self) {
        self.hits = self.render(0);
        self.invalidate();
    }
    pub(in super::super) fn sample_prefix(&mut self, mods: u32) {
        if mods == 0 || mods & !(SPACE | 7) != 0 {
            return;
        }
        if let Some(draft) = &mut self.options.prefix {
            if draft.enabled && draft.mods == mods {
                return;
            }
            draft.enabled = true;
            draft.mods = mods;
            self.notice.clear();
            self.redraw_prefix();
        }
    }
    pub(in super::super) fn prefix_space(&mut self, mods: u32) {
        if let Some(draft) = &mut self.options.prefix {
            draft.space_down = mods & SPACE != 0;
            if draft.space_down {
                self.sample_prefix(mods);
            }
        }
    }
    pub(in super::super) fn prefix_key(
        &mut self,
        vk: u16,
        mods: u32,
        down: bool,
        repeat: bool,
    ) -> bool {
        if vk == VK_F13 && !crate::view::MODEL.with(|m| m.borrow().modes.split) {
            return false;
        }
        if !down {
            if matches!(vk, VK_SPACE | VK_F13) {
                self.prefix_space(0);
            }
            return matches!(vk, VK_SPACE | VK_F13 | VK_MENU | VK_LMENU | VK_RMENU);
        }
        if repeat {
            return true;
        }
        let Some(draft) = self.options.prefix else {
            return false;
        };
        if mods & 8 != 0 {
            return false;
        }
        let held = if draft.space_down { SPACE } else { 0 };
        match vk {
            VK_ESCAPE => self.perform(Op::CancelFunction),
            VK_RETURN => self.edit_prefix(Op::ApplyPrefix),
            VK_DELETE if draft.enabled => self.edit_prefix(Op::TogglePrefix),
            VK_SPACE | VK_F13 => self.prefix_space(mods | SPACE),
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => self.sample_prefix(mods | held | 2),
            VK_MENU | VK_LMENU | VK_RMENU => self.sample_prefix(mods | held | 1),
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => self.sample_prefix(mods | held | 4),
            VK_F4 if mods == 1 => return false,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hotkey::{FIXED, RECENT, RESULTS};
    use PrefixPlan::*;

    #[test]
    fn selectable_masks_and_disabling_are_distinct() {
        let cfg = Config::default();
        let mut draft = PrefixDraft::new(RESULTS, NONE);
        assert!(!draft.enabled);
        assert_eq!(draft.binding(), NONE);
        assert_eq!(draft.plan(&cfg), Ready);
        draft.enabled = true;
        assert_eq!(draft.binding(), default_key(RESULTS));
        for mask in 0..=31 {
            draft.mods = mask;
            assert_eq!(
                draft.plan(&cfg),
                match mask {
                    0 => Empty,
                    2 | 6 | 16..=23 => Ready,
                    _ => Invalid,
                },
                "mask {mask}"
            );
        }
        draft.mods = 0;
        draft.enabled = false;
        assert_eq!(draft.plan(&cfg), Ready);
    }

    #[test]
    fn swaps_only_offer_the_other_home_row_and_never_take_an_action() {
        let mut cfg = Config::default();
        let mut d = PrefixDraft::new(RECENT, key(18, 0));
        assert_eq!(d.plan(&cfg), Swap(FIXED));
        d.id = RESULTS;
        assert_eq!(d.plan(&cfg), Ready);
        d.id = FIXED;
        d.mods = 16;
        assert_eq!(d.plan(&cfg), Swap(RECENT));
        set(&mut cfg, RECENT, NONE);
        assert_eq!(d.plan(&cfg), Ready);
        set(&mut cfg, 54, key(19, 53));
        d.mods = 19;
        for id in [FIXED, RECENT, RESULTS] {
            d.id = id;
            assert_eq!(d.plan(&cfg), Taken(54));
            assert!(!d.plan(&cfg).available());
            d.enabled = false;
            assert_eq!(d.plan(&cfg), Ready);
            d.enabled = true;
        }
    }
}
