//! Keyboard events in the practice window share an engine. Each on-screen
//! button starts a fresh gesture, so it cannot release a user's held key.
use super::{CommandSource, Host};
use crate::{
    editor, frame,
    view::{self, MODEL},
};
use space_core::engine::{Action, Binding, Engine, Modes};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

struct Example {
    action: Action,
    modes: Modes,
    label: String,
}

fn replay_button(id: u16, modes: Modes, right: bool, candidate_visible: bool) -> Option<Example> {
    if !modes.split && matches!(id, 43 | view::UPPER | view::LOWER | view::COMPOSING) {
        return None;
    }
    let right = right && modes.split;
    let mut engine = Engine::new(modes);
    engine.functions = super::FUNCTIONS.get();
    let (action, label) = if id == view::TAP {
        let vk = if right { VK_F13 } else { VK_SPACE };
        engine.edge(vk, true);
        let third = engine.edge(vk, false) == Action::Candidate && candidate_visible;
        let (action, caption) = if third {
            (
                Action::Text("3", false),
                "模拟候选窗可见。右空格发送数字 3。",
            )
        } else {
            (Action::Chord("Space"), "单按并松开，输入普通空格。")
        };
        (action, caption.into())
    } else if matches!(id, view::UPPER | view::LOWER) {
        let vk = if id == view::UPPER { VK_F14 } else { VK_F15 };
        let action = engine.edge(vk, true);
        engine.edge(vk, false);
        (action, "退格".into())
    } else {
        let binding = Binding::by_id(u8::try_from(id).ok()?)?;
        if let Some(n) = engine.functions.number(binding.id) {
            let mut toggled = modes;
            if id == 47 {
                toggled.word = !modes.word;
            }
            if id == 43 {
                toggled.third = !modes.third;
            }
            if n == 0 {
                return Some(Example {
                    action: binding.action,
                    modes: toggled,
                    label: format!(
                        "{}  {}",
                        crate::shortcuts::binding_label(binding.id),
                        binding.label
                    ),
                });
            }
        }
        let prefix = if right { VK_F13 } else { VK_SPACE };
        engine.edge(prefix, true);
        if binding.leader != 0 {
            engine.edge(binding.leader, true);
        }
        let vk = engine
            .functions
            .number(binding.id)
            .map_or(binding.vk, |n| 111 + u16::from(n));
        let action = engine.edge(vk, true);
        engine.edge(vk, false);
        if binding.leader != 0 {
            engine.edge(binding.leader, false);
        }
        engine.edge(prefix, false);
        let label = format!(
            "{} + {}　·　{}",
            if !modes.split {
                "空格"
            } else if right {
                "右空格"
            } else {
                "左空格"
            },
            engine.functions.key(binding.id),
            binding.mapped(modes).label
        );
        (action, label)
    };
    Some(Example {
        action,
        modes: engine.modes,
        label,
    })
}

impl Host {
    pub(super) fn play_button(&mut self, id: u16) {
        if self.shortcuts.disabled
            && !space_storage::daily_mode()
            && !matches!(
                id,
                frame::HELP_ACTION
                    | crate::commands::SNIPPETS
                    | frame::SPACE_NOTES_ACTION
                    | frame::SPACE_LAYOUT_ACTION
                    | frame::JILU_ACTION
            )
        {
            self.status("快捷键已禁用。点击「恢复」后再试。");
            return;
        }
        let (right, composing) = MODEL.with(|model| {
            let mut model = model.borrow_mut();
            model.chosen = id;
            (model.right, model.composing)
        });
        if let Some(example) = replay_button(id, self.settings.modes(), right, composing) {
            self.preview(example.action, example.modes, example.label);
        }
    }
    pub(super) fn handle_practice_key(&mut self, m: &MSG) -> bool {
        if self.desktop
            || !self.shortcuts.active()
            || (m.hwnd != self.frame.edit && m.hwnd != self.frame.help && m.hwnd != self.frame.main)
        {
            return false;
        }
        let down = match m.message {
            WM_KEYDOWN | WM_SYSKEYDOWN => true,
            WM_KEYUP | WM_SYSKEYUP => false,
            _ => return false,
        };
        self.practice.functions = super::FUNCTIONS.get();
        let action = self.practice.edge(m.wParam as u16, down);
        match action {
            Action::Pass => false,
            Action::Consume | Action::Backspace { up: true } => true,
            _ => {
                let (action, caption) = match action {
                    Action::Candidate if MODEL.with(|m| m.borrow().composing) => {
                        (Action::Text("3", false), "模拟第三候选，输出数字 3。")
                    }
                    Action::Candidate => (action, "练习框以普通空格演示，不调用清风。"),
                    _ => (action, "已在练习窗口执行。"),
                };
                self.preview(action, self.practice.modes, caption.into());
                true
            }
        }
    }
    fn preview(&mut self, action: Action, modes: Modes, label: String) {
        let result = match action {
            Action::Command(tool) => self.handle_tool(tool, modes, CommandSource::Window),
            _ => editor::apply(self.frame.edit, action),
        };
        self.status(result.err().unwrap_or(label));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use space_core::engine::Tool;

    #[test]
    fn menu_commands_and_simulated_candidate_use_the_physical_bindings() {
        for (button, tool) in [
            (frame::HELP_ACTION, Tool::Help),
            (frame::SPACE_NOTES_ACTION, Tool::SpaceNotes),
            (frame::SPACE_LAYOUT_ACTION, Tool::SpaceLayout),
            (frame::JILU_ACTION, Tool::Jilu),
        ] {
            let preview = replay_button(button, Modes::default(), false, false).unwrap();
            assert_eq!(preview.action, Action::Command(tool));
        }
        for right in [true, false] {
            for third in [true, false] {
                for composing in [true, false] {
                    let modes = Modes {
                        split: true,
                        third,
                        word: false,
                    };
                    let tap = replay_button(view::TAP, modes, right, composing).unwrap();
                    let expected = if right && third && composing {
                        Action::Text("3", false)
                    } else {
                        Action::Chord("Space")
                    };
                    assert_eq!(tap.action, expected);
                }
            }
        }
    }
}
