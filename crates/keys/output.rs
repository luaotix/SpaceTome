//! Native output only. Preview never calls this module.
use std::{io, mem::size_of};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

// A replay is text or an IME selection, never a new physical home shortcut.
pub const SPACE_REPLAY: usize = 0x5350_4320;

pub fn codes(chord: &str) -> Result<Vec<u16>, String> {
    chord
        .split('+')
        .map(|token| {
            Ok(match token {
                "Shift" => VK_SHIFT,
                "Ctrl" => VK_CONTROL,
                "Space" => VK_SPACE,
                "PageUp" => VK_PRIOR,
                "PageDown" => VK_NEXT,
                "Home" => VK_HOME,
                "End" => VK_END,
                "Insert" => VK_INSERT,
                "Left" => VK_LEFT,
                "Right" => VK_RIGHT,
                "Up" => VK_UP,
                "Down" => VK_DOWN,
                ";" => VK_OEM_1,
                "/" => VK_OEM_2,
                key if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => {
                    key.as_bytes()[0].to_ascii_uppercase() as u16
                }
                _ => return Err(format!("未识别的按键 {token}")),
            })
        })
        .collect()
}
fn key(vk: u16, up: bool) -> INPUT {
    let extended = matches!(
        vk,
        VK_LEFT
            | VK_INSERT
            | VK_RIGHT
            | VK_UP
            | VK_DOWN
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_LWIN
            | VK_RWIN
            | VK_RCONTROL
    );
    // Both space keys replay a regular Space after a tap. Electron launchers
    // such as uTools use KeyboardEvent.code, which needs the physical scan
    // code on both edges. Never replay the right key's original F13 scan.
    let (scan, mut flags) = match vk {
        VK_SPACE => (0x39, KEYEVENTF_SCANCODE),
        _ if extended => (0, KEYEVENTF_EXTENDEDKEY),
        _ => (0, 0),
    };
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: if vk == VK_SPACE { SPACE_REPLAY } else { 0 },
            },
        },
    }
}
fn send(batch: &[INPUT]) -> Result<(), String> {
    if batch.is_empty() {
        return Ok(());
    }
    unsafe {
        let n = SendInput(
            batch.len() as u32,
            batch.as_ptr(),
            size_of::<INPUT>() as i32,
        ) as usize;
        if n == batch.len() {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        // A partial batch may have pressed a synthetic modifier or lifted
        // a physical one. Return each modified side to its original state.
        for vk in [
            VK_CONTROL,
            VK_SHIFT,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LSHIFT,
            VK_RSHIFT,
        ] {
            let mut edges = batch[..n].iter().filter(|i| i.Anonymous.ki.wVk == vk);
            if let Some(first) = edges.next() {
                let last = edges.next_back().unwrap_or(first);
                let up = first.Anonymous.ki.dwFlags & KEYEVENTF_KEYUP != 0;
                if up == (last.Anonymous.ki.dwFlags & KEYEVENTF_KEYUP != 0) {
                    SendInput(1, &key(vk, !up), size_of::<INPUT>() as i32);
                }
            }
        }
        Err(format!("目标窗口未接受完整输入（{err}）"))
    }
}
fn pressed(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

// Keep press, output and restoration in one SendInput batch. The physical
// Space replay belongs to the original chord (e.g. Ctrl+Space or Shift+Space).
fn modifiers(required: &[u16], held: impl Fn(u16) -> bool) -> (Vec<u16>, Vec<u16>) {
    let mut lift = Vec::new();
    let mut reuse = Vec::new();
    if required == [VK_SPACE] {
        return (lift, reuse);
    }
    for (general, left, right) in [
        (VK_CONTROL, VK_LCONTROL, VK_RCONTROL),
        (VK_SHIFT, VK_LSHIFT, VK_RSHIFT),
    ] {
        if !held(general) {
            continue;
        }
        if required.contains(&general) {
            reuse.push(general);
            continue;
        }
        let before = lift.len();
        for vk in [left, right] {
            if held(vk) {
                lift.push(vk);
            }
        }
        if lift.len() == before {
            lift.push(general);
        }
    }
    (lift, reuse)
}
fn restore_modifiers(events: &mut Vec<INPUT>, lift: &[u16]) {
    events.extend(lift.iter().rev().map(|&vk| key(vk, false)));
}
fn chord_for(keys: &str, held: impl Fn(u16) -> bool) -> Result<Vec<INPUT>, String> {
    let mut codes = codes(keys)?;
    let (lift, reuse) = modifiers(&codes, held);
    codes.retain(|vk| !reuse.contains(vk));
    let mut events = Vec::with_capacity((lift.len() + codes.len()) * 2);
    events.extend(lift.iter().map(|&vk| key(vk, true)));
    events.extend(codes.iter().map(|&vk| key(vk, false)));
    events.extend(codes.iter().rev().map(|&vk| key(vk, true)));
    restore_modifiers(&mut events, &lift);
    Ok(events)
}
fn chord_inputs(keys: &str) -> Result<Vec<INPUT>, String> {
    chord_for(keys, pressed)
}
pub fn chord(keys: &str) -> Result<(), String> {
    send(&chord_inputs(keys)?)
}
fn text_inputs(value: &str, left: bool, held: impl Fn(u16) -> bool) -> Vec<INPUT> {
    let (lift, _) = modifiers(&[], held);
    let mut events = Vec::with_capacity(value.len() * 2 + 2 + lift.len() * 2);
    events.extend(lift.iter().map(|&vk| key(vk, true)));
    for unit in value.encode_utf16() {
        for up in [0, KEYEVENTF_KEYUP] {
            events.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0,
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | up,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }
    if left {
        events.extend([key(VK_LEFT, false), key(VK_LEFT, true)]);
    }
    restore_modifiers(&mut events, &lift);
    events
}
pub fn text(value: &str, left: bool) -> Result<(), String> {
    send(&text_inputs(value, left, pressed))
}
pub fn backspace(up: bool) -> Result<(), String> {
    send(&[key(VK_BACK, up)])
}
pub fn mask_win(vk: u16) -> Result<(), String> {
    send(&[key(232, false), key(232, true), key(vk, true)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use space_core::engine::{Action, Engine, Modes};

    #[test]
    fn extra_physical_modifiers_are_temporarily_lifted_on_the_same_side() {
        let held = |k| {
            matches!(
                k,
                VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_RCONTROL
            )
        };
        let edge = |i: &INPUT| unsafe {
            (
                i.Anonymous.ki.wVk,
                i.Anonymous.ki.dwFlags & KEYEVENTF_KEYUP != 0,
            )
        };
        let events = chord_for("Ctrl+V", held).unwrap();
        assert_eq!(
            events.iter().map(edge).collect::<Vec<_>>(),
            [
                (VK_LSHIFT, true),
                (VK_RSHIFT, true),
                (VK_V, false),
                (VK_V, true),
                (VK_RSHIFT, false),
                (VK_LSHIFT, false)
            ]
        );
        let events = text_inputs("“”", true, held);
        let keys = events
            .iter()
            .map(edge)
            .filter(|(k, _)| *k != 0)
            .collect::<Vec<_>>();
        assert_eq!(
            keys,
            [
                (VK_RCONTROL, true),
                (VK_LSHIFT, true),
                (VK_RSHIFT, true),
                (VK_LEFT, false),
                (VK_LEFT, true),
                (VK_RSHIFT, false),
                (VK_LSHIFT, false),
                (VK_RCONTROL, false)
            ]
        );
        assert_eq!(chord_for("Space", held).unwrap().len(), 2);
    }

    #[test]
    fn both_space_taps_encode_one_physical_space_pair() {
        for vk in [VK_SPACE, VK_F13] {
            let mut engine = Engine::for_split(Modes::default());
            assert_eq!(engine.edge(vk, true), Action::Consume);
            assert_eq!(engine.edge(vk, true), Action::Consume);
            let Action::Chord(chord) = engine.edge(vk, false) else {
                panic!("space tap did not generate a chord");
            };
            let events = chord_inputs(chord).unwrap();
            assert_eq!(events.len(), 2);
            for (event, up) in events.iter().zip([0, KEYEVENTF_KEYUP]) {
                assert_eq!(event.r#type, INPUT_KEYBOARD);
                let input = unsafe { event.Anonymous.ki };
                assert_eq!(input.wVk, VK_SPACE);
                assert_eq!(input.dwExtraInfo, SPACE_REPLAY);
                assert_eq!(input.wScan, 0x39);
                assert_eq!(input.dwFlags, KEYEVENTF_SCANCODE | up);
            }
        }
    }

    #[test]
    fn unicode_input_preserves_surrogate_pairs_skin_tones_and_joiners() {
        for value in ["👍🏻", "👩🏽‍💻", "🫱🏻‍🫲🏾", "❤️", "《", "≤"]
        {
            let events = text_inputs(value, false, |_| false);
            assert_eq!(events.len(), 2 * value.encode_utf16().count());
            for (pair, unit) in events.chunks_exact(2).zip(value.encode_utf16()) {
                for (event, up) in pair.iter().zip([0, KEYEVENTF_KEYUP]) {
                    let input = unsafe { event.Anonymous.ki };
                    assert_eq!(event.r#type, INPUT_KEYBOARD);
                    assert_eq!((input.wVk, input.wScan), (0, unit));
                    assert_eq!(input.dwFlags, KEYEVENTF_UNICODE | up);
                }
            }
        }
    }

    #[test]
    fn navigation_and_candidate_digit_keep_their_virtual_keys() {
        for (chord, vk, flags) in [("Left", VK_LEFT, KEYEVENTF_EXTENDEDKEY), ("3", VK_3, 0)] {
            let pair = chord_for(chord, |_| false).unwrap();
            assert_eq!(pair.len(), 2);
            for (event, up) in pair.iter().zip([0, KEYEVENTF_KEYUP]) {
                let input = unsafe { event.Anonymous.ki };
                assert_eq!((input.wVk, input.wScan, input.dwFlags), (vk, 0, flags | up));
            }
        }
    }
}
