//! SpaceTome owns the command and clipboard. JFLib owns the picker.
use space_platform::{
    clipboard::{Data, Opened, Owner},
    picker::value,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SendMessageW, WM_CLOSE};

// Only remember a successful sample for this session. Never read the user's clipboard.
thread_local! {
    static LAST: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn studio(sample: Option<u32>) -> Result<(), &'static str> {
    editor::open(sample.or_else(|| LAST.get()).unwrap_or(0x00f2b1), sample)
}

pub(crate) mod editor;
mod favorites;
pub(crate) use editor::{refresh_fonts, refresh_shortcut, shutdown};
fn readout() -> space_platform::picker::Readout {
    let p = super::appearance::colors(space_theme::Module::Color);
    space_platform::picker::Readout {
        surface: super::rgb(p.bar),
        wash: p.surface(0),
        motion: super::appearance::resolved(space_theme::Module::Color)
            .rim()
            .level(),
        text: super::rgb(p.ink),
        muted: super::rgb(p.soft),
    }
}
pub(crate) fn refresh_theme() {
    space_platform::picker::set_readout(readout());
    editor::refresh_theme();
}

fn copy(color: u32, format: usize) -> bool {
    let ok = copy_text(&value(color, format));
    if ok {
        LAST.set(Some(color));
    }
    ok
}

fn copy_text(text: &str) -> bool {
    let Some(data) = Data::text(text) else {
        return false;
    };
    let Some(owner) = Owner::new() else {
        return false;
    };
    // Retry only opening the clipboard. Never empty it twice.
    let Some(clip) = (0..4).find_map(|attempt| {
        if attempt != 0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Opened::new(owner.hwnd())
    }) else {
        return false;
    };
    clip.empty() && clip.put(data)
}

pub(crate) fn show() -> Result<(), String> {
    let panel = super::panel::launcher::hwnd();
    unsafe {
        if panel != 0 && IsWindowVisible(panel) != 0 {
            SendMessageW(panel, WM_CLOSE, 0, 0);
            if IsWindowVisible(panel) != 0 {
                return Err("请先完成面板中的编辑。".into());
            }
        }
    }
    let origin = crate::activation::Stamp::at(space_platform::activation::foreground());
    let was_active = space_platform::picker::active();
    let result = space_platform::picker::pick_start(
        space_storage::isolated_station(),
        super::panel::color_fonts(),
        readout(),
        space_platform::picker::Target::Quick {
            copy,
            edit: |rgb| {
                if let Err(error) = studio(Some(rgb)) {
                    crate::native::notify(0, error);
                }
            },
        },
        || origin.current(),
    );
    crate::activation::finish(if result.is_err() {
        "取色启动失败"
    } else if was_active {
        "再次按键收起"
    } else if !space_platform::picker::active() {
        "前台已变化"
    } else if space_storage::isolated_station() {
        "隔离预览"
    } else {
        "已置前并聚焦"
    });
    result
}

#[test]
fn color_values_preserve_zeroes_and_channel_order() {
    let color = 0x00f2b1;
    assert_eq!(value(color, 0), "#00F2B1");
    assert_eq!(value(color, 1), "00F2B1");
    assert_eq!(value(color, 2), "rgb(0, 242, 177)");
    assert_eq!(value(0, 0), "#000000");
    assert_eq!(value(0xffffff, 0), "#FFFFFF");
}
