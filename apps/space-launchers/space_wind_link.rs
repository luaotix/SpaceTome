#![windows_subsystem = "windows"]

use anyhow::{ensure, Context, Result};
use std::{mem::zeroed, ptr::null};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::EM_SETMARGINS,
        HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem},
        Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN},
        WindowsAndMessaging::*,
    },
};

#[path = "space_wind_link/config.rs"]
mod config;
use space_core::strict;

const TITLE: &str = "清风关联 · SpaceWindLink";
const USER: i32 = 101;
const INSTALL: i32 = 102;
const BROWSE_USER: i32 = 201;
const BROWSE_INSTALL: i32 = 202;
const CHECK: i32 = 203;
const STATUS: i32 = 301;
const HEADING: i32 = 302;
const RESCALE: u32 = WM_APP + 2;
const BUTTON_CLICK: u32 = WM_APP + 1;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

use space_platform::folder;
unsafe fn browse(window: HWND, edit: i32) {
    let title = if edit == USER {
        "选择清风用户资料目录，其中应有 data\\stats"
    } else {
        "选择清风程序所在的文件夹"
    };
    folder::browse_dir(window, edit, title);
}

unsafe fn get(window: HWND, id: i32) -> String {
    let edit = GetDlgItem(window, id);
    let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
    let len = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn status(window: HWND, text: &str, error: bool) {
    SetWindowLongPtrW(window, GWLP_USERDATA, error as isize);
    SetWindowTextW(GetDlgItem(window, STATUS), wide(text).as_ptr());
}

unsafe fn show_paths(window: HWND, settings: &config::Settings) {
    let (user, install) = settings.paths();
    SetWindowTextW(GetDlgItem(window, USER), wide(user).as_ptr());
    SetWindowTextW(GetDlgItem(window, INSTALL), wide(install).as_ptr());
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use space_platform::form::{self, Label};
    if msg == space_storage::fixture::FRAME {
        return space_storage::fixture::paint(window, space_theme::Module::Tools, wp);
    }
    if let Some(result) = form::handle(window, msg, wp, lp, |id| match id {
        STATUS if GetWindowLongPtrW(window, GWLP_USERDATA) != 0 => Label::Error,
        STATUS => Label::Muted,
        HEADING => Label::Heading,
        _ => Label::Normal,
    }) {
        return result;
    }
    match msg {
        WM_DPICHANGED if lp != 0 => {
            let r = &*(lp as *const RECT);
            SetWindowPos(
                window,
                0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            PostMessageW(window, RESCALE, wp, 0);
            0
        }
        WM_COMMAND if wp >> 16 == 0 => {
            // The main loop owns configuration and runs the modal folder picker.
            PostMessageW(window, BUTTON_CLICK, wp, 0);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(window, msg, wp, lp),
    }
}

fn inspect(root: &std::path::Path, user: &str) -> Result<String> {
    use std::os::windows::process::CommandExt;
    let input = config::user_root(user)?;
    let service = space_storage::install::Module::SpaceData.checked(root)?;
    let result = std::process::Command::new(&service)
        .args(["--daily", "--inspect-wind"])
        .arg(input)
        .current_dir(service.parent().unwrap())
        .creation_flags(0x08000000)
        .output()?;
    if !result.status.success() {
        let why = String::from_utf8_lossy(&result.stderr);
        anyhow::bail!(
            "无法读取历史。{}",
            why.trim().chars().take(90).collect::<String>()
        );
    }
    Ok(String::from_utf8(result.stdout)?.trim().into())
}
unsafe fn run() -> Result<()> {
    let exe = std::env::current_exe()?;
    let base = exe.parent().context("无法定位工具目录。")?;
    let mut settings = config::Settings::open(base)?;
    let _com = space_platform::com::Apartment::new();
    let instance = GetModuleHandleW(null());
    let class = wide("SpaceWindLink.Window");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(0, IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    let _class = space_platform::window::WindowClass::register(&wc).context("无法注册设置窗口")?;
    // Clamp the initial size to
    // the usable desktop on compact, highly scaled laptop screens.
    let mut work: RECT = zeroed();
    ensure!(
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0,
        "无法读取桌面尺寸。"
    );
    let dpi = (GetDpiForSystem() as i32)
        .min((work.right - work.left - 20) * 96 / 640)
        .min((work.bottom - work.top - 64) * 96 / 422)
        .max(64);
    let scale = |v: i32| (v * dpi + 48) / 96;
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: scale(620),
        bottom: scale(422),
    };
    AdjustWindowRectExForDpi(&mut rect, style, 0, 0, GetDpiForSystem());
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let window = CreateWindowExW(
        0,
        class.as_ptr(),
        wide(TITLE).as_ptr(),
        style,
        (work.left + work.right - width) / 2,
        (work.top + work.bottom - height) / 2,
        width,
        height,
        0,
        0,
        instance,
        null(),
    );
    ensure!(window != 0, "无法创建设置窗口。");

    let make_fonts = |dpi: i32| {
        let font = |size: i32, weight| {
            CreateFontW(
                -((size * dpi + 48) / 96),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            )
        };
        [font(15, 400), font(16, 600), font(23, 600)]
            .map(|f| space_platform::gdi::Object::from_raw(f))
    };
    let mut fonts = make_fonts(dpi);
    let _window = space_platform::window::Window::from_raw(window);
    let _appearance = space_storage::theme::form(
        &space_storage::installed_profile(base)?,
        window,
        space_theme::Module::Tools,
    );
    let [normal, strong, heading] = fonts.each_ref().map(|font| font.raw());
    ensure!(fonts.iter().all(|font| font.raw() != 0), "无法创建窗口字体");
    let mut controls = vec![];
    let mut add = |class: &str, label: &str, id: i32, face: HFONT, x, y, w, h| -> Result<HWND> {
        let (ext, style) = match class {
            "EDIT" => (WS_EX_CLIENTEDGE, WS_TABSTOP | ES_AUTOHSCROLL as u32),
            "BUTTON" => (0, WS_TABSTOP | BS_OWNERDRAW as u32),
            _ => (0, 0),
        };
        let child = CreateWindowExW(
            ext,
            wide(class).as_ptr(),
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            scale(x),
            scale(y),
            scale(w),
            scale(h),
            window,
            id as HMENU,
            instance,
            null(),
        );
        ensure!(child != 0, "无法创建设置控件。");
        SendMessageW(child, WM_SETFONT, face as usize, 0);
        if class == "EDIT" {
            SendMessageW(
                child,
                EM_SETMARGINS,
                EC_LEFTMARGIN as usize,
                scale(6) as isize,
            );
        }
        let index = if face == normal {
            0
        } else if face == strong {
            1
        } else {
            2
        };
        controls.push((child, index, x, y, w, h, class == "EDIT"));
        Ok(child)
    };
    add("STATIC", "清风输入法", HEADING, heading, 24, 17, 570, 34)?;
    add(
        "STATIC",
        "请选可信的清风目录。刷新和导出时会调用「每日词云」扩展。",
        303,
        normal,
        25,
        56,
        570,
        24,
    )?;
    add("STATIC", "用户资料目录", 304, strong, 24, 96, 130, 24)?;
    add(
        "STATIC",
        "选择包含 data\\stats 的目录，也可以直接选择 stats。",
        305,
        normal,
        162,
        97,
        438,
        24,
    )?;
    let user = add("EDIT", "", USER, normal, 24, 126, 474, 36)?;
    add("BUTTON", "浏览…", BROWSE_USER, normal, 508, 125, 88, 38)?;
    add("STATIC", "安装目录（选填）", 306, strong, 24, 177, 138, 24)?;
    add(
        "STATIC",
        "选择程序所在目录，用于读取方案名称和速度设置。",
        307,
        normal,
        162,
        178,
        438,
        24,
    )?;
    add("EDIT", "", INSTALL, normal, 24, 207, 474, 36)?;
    add("BUTTON", "浏览…", BROWSE_INSTALL, normal, 508, 206, 88, 38)?;
    add("STATIC", "", STATUS, normal, 24, 260, 572, 97)?;
    add("BUTTON", "检查重复数据", CHECK, normal, 24, 365, 168, 40)?;
    add("BUTTON", "保存", IDOK, strong, 396, 365, 94, 40)?;
    add("BUTTON", "关闭", IDCANCEL, normal, 502, 365, 94, 40)?;
    show_paths(window, &settings);
    status(
        window,
        "检查重复数据可查看月报日期和词频库状态。\r\n尚未安装清风可以直接关闭。两栏均留空后保存可解除关联，保留历史。",
        false,
    );
    space_platform::activation::present(
        window,
        space_platform::activation::Focus::Control(user),
        space_platform::noninteractive_station(),
        || true,
    );
    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
        if msg.message == RESCALE && msg.hwnd == window {
            let mut client: RECT = zeroed();
            GetClientRect(window, &mut client);
            let dpi = ((msg.wParam & 0xffff) as i32)
                .min(client.right * 96 / 620)
                .min(client.bottom * 96 / 422)
                .max(64);
            let next = make_fonts(dpi);
            if next.iter().all(|font| font.raw() != 0) {
                let unit = |v: i32| (v * dpi + 48) / 96;
                for &(child, index, x, y, w, h, edit) in &controls {
                    MoveWindow(child, unit(x), unit(y), unit(w), unit(h), 1);
                    SendMessageW(child, WM_SETFONT, next[index].raw() as usize, 1);
                    if edit {
                        SendMessageW(
                            child,
                            EM_SETMARGINS,
                            EC_LEFTMARGIN as usize,
                            unit(6) as isize,
                        );
                    }
                }
                fonts = next;
                debug_assert!(fonts.iter().all(|f| f.raw() != 0));
            }
        } else if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
            DestroyWindow(window);
        } else if msg.message == BUTTON_CLICK && msg.hwnd == window {
            match msg.wParam as i32 {
                IDOK => match settings.save(&get(window, USER), &get(window, INSTALL)) {
                    Ok(text) => {
                        show_paths(window, &settings);
                        status(window, text, false);
                    }
                    Err(error) => status(window, &format!("未保存。{error}"), true),
                },
                IDCANCEL => {
                    DestroyWindow(window);
                }
                CHECK => {
                    status(window, "正在核对清风月报和词频，请稍候…", false);
                    UpdateWindow(GetDlgItem(window, STATUS));
                    match inspect(exe.parent().unwrap(), &get(window, USER)) {
                        Ok(info) => status(window, &info, false),
                        Err(e) => status(window, &format!("未完成检查。{e}"), true),
                    }
                }
                BROWSE_USER => browse(window, USER),
                BROWSE_INSTALL => browse(window, INSTALL),
                _ => {}
            }
        } else if msg.message == WM_KEYDOWN
            && msg.wParam == VK_RETURN as usize
            && matches!(GetDlgCtrlID(msg.hwnd), USER | INSTALL)
        {
            PostMessageW(window, BUTTON_CLICK, IDOK as usize, 0);
        } else if IsDialogMessageW(window, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = unsafe { run() } {
        unsafe {
            MessageBoxW(
                0,
                wide(&format!("{error}")).as_ptr(),
                wide(TITLE).as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        }
        std::process::exit(1);
    }
}

space_core::mark_edition!();

#[cfg(test)]
#[path = "../../tests/output.rs"]
mod test_output;
