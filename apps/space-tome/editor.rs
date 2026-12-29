//! Preview only. Direct messages go to the host's own EDIT, never SendInput.
use crate::native::{stamp, wide};
use space_core::engine::Action;
use space_keys::output;
use windows_sys::Win32::{
    Foundation::*,
    UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

unsafe fn replace(edit: HWND, text: &str, back: bool) {
    SendMessageW(edit, EM_REPLACESEL, 1, wide(text).as_ptr() as isize);
    if back {
        let i = (SendMessageW(edit, EM_GETSEL, 0, 0) as usize & 0xffff).saturating_sub(1);
        SendMessageW(edit, EM_SETSEL, i, i as isize);
    }
    SendMessageW(edit, EM_SCROLLCARET, 0, 0);
}

unsafe fn navigation(edit: HWND, keys: &str) -> Result<(), String> {
    let codes = output::codes(keys)?;
    let (&key, modifiers) = codes.split_last().ok_or("未知按键")?;
    // SetKeyboardState is per input queue. Do not manipulate physical keys.
    let mut before = [0u8; 256];
    if GetKeyboardState(before.as_mut_ptr()) == 0 {
        return Err("无法读取本窗口修饰键".into());
    }
    let mut state = before;
    for vk in [VK_CONTROL, VK_SHIFT] {
        state[vk as usize] = if modifiers.contains(&vk) { 0x80 } else { 0 };
    }
    if SetKeyboardState(state.as_ptr()) == 0 {
        return Err("无法切换本窗口修饰键".into());
    }
    SendMessageW(edit, WM_KEYDOWN, key as usize, 1);
    SendMessageW(edit, WM_KEYUP, key as usize, 0xc0000001);
    SetKeyboardState(before.as_ptr());
    Ok(())
}
pub fn apply(edit: HWND, action: Action) -> Result<(), String> {
    unsafe {
        SetFocus(edit);
        match action {
            Action::Pair(p) => space_keys::pairs::preview(edit, p)?,
            Action::Stamp => replace(edit, &stamp(), false),
            Action::Text(v, left) => replace(edit, v, left),
            Action::Candidate | Action::Chord("Space") => replace(edit, " ", false),
            Action::Backspace { up: false } => {
                SendMessageW(edit, WM_KEYDOWN, VK_BACK as usize, 1);
                SendMessageW(edit, WM_KEYUP, VK_BACK as usize, 0xc0000001);
            }
            Action::Chord(keys) => match keys {
                "Ctrl+C" | "Ctrl+X" | "Ctrl+V" | "Ctrl+Z" => {
                    SendMessageW(
                        edit,
                        match keys {
                            "Ctrl+C" => WM_COPY,
                            "Ctrl+X" => WM_CUT,
                            "Ctrl+V" => WM_PASTE,
                            _ => WM_UNDO,
                        },
                        0,
                        0,
                    );
                }
                "Shift+;" => replace(edit, "：", false),
                "Shift+/" => replace(edit, "？", false),
                "Shift+1" => replace(edit, "！", false),
                "Shift+6" => replace(edit, "……", false),
                _ => navigation(edit, keys)?,
            },
            _ => {}
        }
    }
    Ok(())
}
