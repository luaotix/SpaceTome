use crate::{
    frame::Frame,
    native::wide,
    view::{self, MODEL},
};
use std::{
    mem::{size_of, zeroed},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::StationsAndDesktops::*,
    UI::{
        HiDpi::*,
        Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow},
        WindowsAndMessaging::*,
    },
};

pub(crate) mod motion;

/// Render the same client-area paint handlers into a process-owned DIB. This
/// never reads the screen. Cross-process DC handles are deliberately avoided.
unsafe fn render(hwnd: HWND, name: &str) {
    let mut r = zeroed();
    GetClientRect(hwnd, &mut r);
    let (w, h) = (r.right, r.bottom);
    capture(name, w, h, &|dc| {
        let _state = SaveDC(dc);
        if name.starts_with("launch-") {
            // Composite against a known contrasting surface using the actual
            // window mask. No desktop pixels or synthetic image edits.
            let shape = space_platform::gdi::Object::from_raw(CreateRectRgn(0, 0, 0, 0));
            assert_ne!(GetWindowRgn(hwnd, shape.raw()), 0);
            assert_eq!(GetClassLongW(hwnd, GCL_STYLE) & CS_DROPSHADOW, 0);
            for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                assert_eq!(PtInRegion(shape.raw(), x, y), 0, "{name}: {x},{y}");
                for delta in 0..40.min(w / 2).min(h / 2) {
                    let (a, b) = (
                        if x == 0 { delta } else { x - delta },
                        if y == 0 { delta } else { y - delta },
                    );
                    assert_eq!(
                        PtInRegion(shape.raw(), a, b),
                        PtInRegion(shape.raw(), delta, delta)
                    );
                }
            }
            for (x, y) in [(0, h / 2), (w - 1, h / 2), (w / 2, 0), (w / 2, h - 1)] {
                assert_ne!(PtInRegion(shape.raw(), x, y), 0, "{name}: {x},{y}");
            }
            let brush = space_platform::gdi::Object::solid(0x423128);
            FillRect(dc, &r, brush.raw());
            assert_ne!(SelectClipRgn(dc, shape.raw()), 0);
        }
        SendMessageW(hwnd, WM_PRINTCLIENT, dc as usize, 0);
        let edit = FindWindowExW(hwnd, 0, wide("EDIT").as_ptr(), null());
        if edit != 0 && IsWindowVisible(edit) != 0 {
            let mut area: RECT = zeroed();
            GetWindowRect(edit, &mut area);
            MapWindowPoints(0, hwnd, &mut area as *mut RECT as *mut POINT, 2);
            let saved = SaveDC(dc);
            SetViewportOrgEx(dc, area.left, area.top, std::ptr::null_mut());
            IntersectClipRect(dc, 0, 0, area.right - area.left, area.bottom - area.top);
            SendMessageW(edit, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
            RestoreDC(dc, saved);
        }
        RestoreDC(dc, _state);
    });
}

pub(crate) unsafe fn capture(name: &str, w: i32, h: i32, paint: &dyn Fn(HDC)) {
    let memory = space_platform::gdi::MemoryDc::new(0);
    let dc = memory.raw();
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut data = std::ptr::null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, 0, 0);
    assert_ne!(bmp, 0);
    let owner = space_platform::gdi::Object::from_raw(bmp);
    let selected = space_platform::gdi::Selection::select(dc, owner.raw());
    assert!(selected.valid());
    paint(dc);
    GdiFlush();
    let pixels = std::slice::from_raw_parts(data.cast::<u8>(), (w * h * 4) as usize);
    assert!(
        pixels.iter().filter(|&&b| b > 0).count() > pixels.len() / 2,
        "empty capture: {name} ({w}x{h})"
    );
    let mut buf = b"BM".to_vec();
    buf.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
    buf.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0]);
    buf.extend_from_slice(std::slice::from_raw_parts(
        (&info.bmiHeader as *const BITMAPINFOHEADER).cast(),
        40,
    ));
    buf.extend_from_slice(pixels);
    let out = crate::test_output::root().join("screens");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join(format!("{name}.bmp")), buf).unwrap();
}

unsafe fn render_pair(hwnd: HWND, surface: &str) {
    for sample in space_theme::available() {
        view::appearance::install(&space_theme::Settings {
            theme: sample.id.into(),
            ..Default::default()
        });
        render(hwnd, &format!("suite-{}-{surface}", sample.id));
        if sample.palette.art == space_theme::Art::Lake && matches!(surface, "sound" | "network") {
            motion::check(hwnd, &format!("mist-{surface}"), 1);
        }
    }
    view::appearance::install(&space_theme::Settings::default());
}
#[test]
fn visual_check_in_separate_desktop() {
    unsafe {
        let name = wide(&format!(
            "SpaceTomeWindows{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        let desktop = CreateDesktopW(
            name.as_ptr(),
            null(),
            null(),
            0,
            DESKTOP_CREATEMENU
                | DESKTOP_CREATEWINDOW
                | DESKTOP_ENUMERATE
                | DESKTOP_READOBJECTS
                | DESKTOP_WRITEOBJECTS,
            null(),
        );
        assert_ne!(desktop, 0, "{}", std::io::Error::last_os_error());
        assert_ne!(SetThreadDesktop(desktop), 0);
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let frame = Frame::new().unwrap();
        assert_eq!(IsWindowVisible(frame.main), 0);
        assert_eq!(GetWindow(frame.main, GW_CHILD), 0);
        let _panel = view::panel::create(None).unwrap();
        use view::panel::launcher;
        launcher::prepare_fixture();
        // Enter the real modal menu loop with a fresh queue. The long
        // benchmark below intentionally dispatches only timer messages.
        let rounds = if std::env::var_os("SPACE_MOTION_TIMING").is_some() {
            3
        } else {
            1
        };
        for _ in 0..rounds {
            verify_side_popup(&frame, desktop);
        }
        launcher::open();
        let h = view::panel::hwnd();
        assert_eq!(FindWindowW(wide("SpaceTome.TrayPanel").as_ptr(), null()), 0);
        assert_eq!(GetParent(view::panel::settings_hwnd()), h);
        assert!(IsWindowVisible(h) != 0);
        view::typeface::verify(space_platform::gdi::WindowDc::get(h).raw());
        view::panel::example();
        render(h, "panel");
        view::panel::launcher::exercise(|popup, name| render(popup, name));
        assert_eq!(IsWindowVisible(h), 0);
        crate::clip::exercise_registrations(frame.main, h);
        crate::clip::exercise_popup(h);
        view::panel::space_sound::tray();
        let space_sound = FindWindowW(wide("SpaceSound.Panel").as_ptr(), null());
        assert_ne!(space_sound, 0);
        assert_ne!(IsWindowVisible(space_sound), 0);
        assert_eq!(IsWindowVisible(h), 0);
        render_pair(space_sound, "sound");
        motion::check(space_sound, "mixer", 1);
        render(space_sound, "space_sound");
        view::panel::space_sound::exercise(space_sound, |h| {
            render_pair(h, "devices");
            render(h, "space_sound-device")
        });
        println!("PASS mixer side buttons and settings round trip");
        let toggle_popup = |view, show: &dyn Fn()| {
            crate::activation::Request::new(view, GetForegroundWindow())
                .toggle()
                .deliver(show)
                .unwrap();
        };
        let mixer = || view::panel::space_sound::show();
        toggle_popup(crate::activation::View::Mixer, &mixer);
        assert!(space_platform::activation::visible(space_sound));
        mixer();
        assert!(space_platform::activation::visible(space_sound));
        toggle_popup(crate::activation::View::Mixer, &mixer);
        assert!(!space_platform::activation::visible(space_sound));
        view::panel::network::exercise(|hwnd, name| {
            match name {
                "app-network" => {
                    render_pair(hwnd, "network");
                    motion::check(hwnd, "network", 1);
                }
                "app-network-today" => render_pair(hwnd, "traffic"),
                "app-network-proxy" => render_pair(hwnd, "proxy"),
                _ => {}
            }
            render(hwnd, name)
        });
        println!("PASS network popup side buttons and settings round trip");
        let network = || view::panel::network::show(None).unwrap();
        let net = FindWindowW(wide("SpaceMonitor.Network").as_ptr(), null());
        network();
        network();
        assert!(space_platform::activation::visible(net));
        toggle_popup(crate::activation::View::Network, &network);
        assert!(!space_platform::activation::visible(net));
        println!("PASS mixer and network distinguish explicit navigation from shortcut toggles");
        launcher::open();
        view::panel::menu::samples(capture);
        view::panel::with_missing_fonts(|| render(h, "panel-fallback"));
        for (tm, name) in [
            (0, "panel-midnight"),
            (480, "panel-am"),
            (930, "panel-pm"),
            (1180, "panel-dusk"),
            (1260, "panel-night"),
            (1439, "panel-late"),
        ] {
            view::panel::example_at(tm);
            render(h, name);
        }
        view::panel::example();
        let root = h;
        let at = |x: i32, y: i32| {
            let mut r: RECT = zeroed();
            GetClientRect(root, &mut r);
            ((x * r.right / 828) | ((y * r.bottom / 640) << 16)) as isize
        };
        let tap_root = |x, y| {
            SendMessageW(root, WM_LBUTTONDOWN, 1, at(x, y));
            SendMessageW(root, WM_LBUTTONUP, 0, at(x, y));
        };
        for (x, y, name) in [
            (572, 230, "panel-hour"),
            (277, 236, "panel-morning"),
            (154, 389, "panel-focus"),
        ] {
            SendMessageW(root, WM_MOUSEMOVE, 0, at(x, y));
            render(root, name);
        }
        tap_root(60, 437);
        SendMessageW(root, 0x02a3, 0, 0);
        render(root, "panel-history");
        view::panel::settings(true, false);
        render(root, "panel-appearance-home");
        let mut bounds = zeroed();
        GetClientRect(root, &mut bounds);
        let typography =
            ((617 * bounds.right / 896) | ((647 * bounds.bottom / 724) << 16)) as isize;
        SendMessageW(root, WM_LBUTTONDOWN, 1, typography);
        SendMessageW(root, WM_LBUTTONUP, 0, typography);
        let h = view::panel::settings_hwnd();
        assert_ne!(IsWindowVisible(h), 0, "typography entrance");
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        let point = |x: i32, y: i32| ((x * r.right / 396) | ((y * r.bottom / 568) << 16)) as isize;
        let tap = |pt| {
            SendMessageW(h, WM_LBUTTONDOWN, 1, pt);
            SendMessageW(h, WM_LBUTTONUP, 0, pt);
        };
        let back = || {
            SendMessageW(h, WM_KEYDOWN, 27, 0);
            assert_ne!(IsWindowVisible(h), 0);
        };
        render(root, "panel-style");
        tap(point(345, 270));
        render(h, "panel-body");
        tap(point(216, 185));
        render(h, "panel-font");
        back();
        tap(point(215, 225));
        render(h, "panel-digits");
        back();
        view::panel::settings(false, false);
        view::panel::fixture();
        render(h, "panel-items");
        SendMessageW(h, WM_LBUTTONDOWN, 1, point(68, 173));
        SendMessageW(h, WM_MOUSEMOVE, 1, point(262, 212));
        render(h, "panel-items-drag");
        SendMessageW(h, WM_LBUTTONUP, 0, point(262, 212));
        assert_eq!(FindWindowExW(h, 0, wide("EDIT").as_ptr(), null()), 0);
        tap(point(333, 212));
        let field = FindWindowExW(h, 0, wide("EDIT").as_ptr(), null());
        assert_ne!(field, 0);
        let mut text = [0u16; 16];
        let len = GetWindowTextW(field, text.as_mut_ptr(), text.len() as i32);
        assert_eq!(String::from_utf16_lossy(&text[..len as usize]), "↑");
        SetWindowTextW(field, wide("上传").as_ptr());
        render(h, "panel-inline-tag");
        tap(point(70, 124));
        assert_eq!(IsWindow(field), 0);
        render(h, "panel-items-edited");
        tap(point(65, 533));
        tap(point(68, 173));
        let field = FindWindowExW(h, 0, wide("EDIT").as_ptr(), null());
        assert_ne!(field, 0);
        let len = GetWindowTextW(field, text.as_mut_ptr(), text.len() as i32);
        assert_eq!(String::from_utf16_lossy(&text[..len as usize]), "↑");
        back();
        for (x, name) in [
            (92, "panel-layout"),
            (140, "panel-appearance"),
            (188, "panel-network"),
            (246, "panel-applications"),
            (352, "panel-hardware"),
            (304, "panel-alerts"),
        ] {
            tap(point(x, 86));
            render(h, name);
        }
        tap(point(239, 145));
        assert_ne!(FindWindowExW(h, 0, wide("EDIT").as_ptr(), null()), 0);
        back();
        launcher::open();
        let tap_setting = |x, y| {
            let mut r: RECT = zeroed();
            GetClientRect(root, &mut r);
            let lp = ((x * r.right / 896) | ((y * r.bottom / 724) << 16)) as isize;
            SendMessageW(root, WM_LBUTTONDOWN, 1, lp);
            SendMessageW(root, WM_LBUTTONUP, 0, lp);
        };
        launcher::fixture_controls(114);
        render(root, "panel-controls");
        for paused_keys in [false, true] {
            MODEL.with(|m| m.borrow_mut().disabled = !paused_keys);
            if paused_keys {
                crate::space_input::toggle();
            }
            render(
                root,
                if paused_keys {
                    "panel-save-keys-paused"
                } else {
                    "panel-save-paused"
                },
            );
            tap_setting(622, 235);
            let mut cmd = zeroed();
            assert_eq!(
                PeekMessageW(
                    &mut cmd,
                    frame.main,
                    crate::frame::CMD,
                    crate::frame::CMD,
                    PM_REMOVE
                ),
                i32::from(!paused_keys)
            );
            if !paused_keys {
                assert_eq!(cmd.wParam as u16, crate::view::SAVE_STATS);
            }
        }
        crate::space_input::toggle();
        for (x, y, id) in [
            (105, 518, 40),
            (298, 518, 41),
            (487, 520, 42),
            (701, 520, 3),
            (762, 341, 47),
            (762, 443, 43),
            (762, 188, 103),
            (624, 235, 114),
        ] {
            launcher::open();
            if matches!(id, 47 | 43 | 103 | 114) {
                MODEL.with(|m| m.borrow_mut().modes.split = id == crate::commands::THIRD);
                launcher::fixture_controls(id);
                if id == crate::commands::WORD || id == crate::commands::THIRD {
                    render(
                        root,
                        if id == crate::commands::WORD {
                            "keyboard-standard"
                        } else {
                            "keyboard-imported"
                        },
                    );
                }
                tap_setting(x, y);
            } else {
                tap_root(x, y);
            }
            let mut m = zeroed();
            assert_ne!(
                PeekMessageW(
                    &mut m,
                    frame.main,
                    crate::frame::CMD,
                    crate::frame::CMD,
                    PM_REMOVE
                ),
                0
            );
            assert_eq!(m.wParam, usize::from(id));
        }
        MODEL.with(|m| m.borrow_mut().modes.word = true);
        let h = root;
        launcher::open();
        render(h, "panel-on");
        for (scale, label) in [
            (0.8, "panel-small"),
            (1., "panel-100"),
            (1.25, "panel-125"),
            (1.5, "panel-150"),
        ] {
            launcher::fixture_scale(scale);
            render(h, label);
        }
        launcher::open();
        MODEL.with(|m| m.borrow_mut().disabled = true);
        render(h, "panel-paused");
        MODEL.with(|m| {
            m.borrow_mut().modes.word = false;
            m.borrow_mut().disabled = false;
        });
        SendMessageW(h, WM_CLOSE, 0, 0);
        assert_eq!(IsWindowVisible(h), 0);
        launcher::open();
        launcher::fixture_escape();
        assert_ne!(IsWindowVisible(h), 0);
        launcher::fixture_escape();
        assert_eq!(IsWindowVisible(h), 0);
        for paused in [true, false] {
            MODEL.with(|m| m.borrow_mut().disabled = paused);
            let owner = frame.create_menu();
            let menu = owner.raw();
            assert_ne!(menu, 0);
            let title = |command: u16| {
                let mut buf = [0; 96];
                let n = GetMenuStringW(menu, command as u32, buf.as_mut_ptr(), 96, MF_BYCOMMAND);
                String::from_utf16_lossy(&buf[..n as usize])
            };
            assert_eq!(
                title(view::PAUSE),
                if paused {
                    "恢复键控"
                } else {
                    "暂停键控"
                }
            );
            assert_eq!(title(view::RELOAD), "重载快捷键和设置");
            assert_eq!(title(view::EXIT), "退出 SpaceTome");
            assert!(title(111).is_empty() && title(107).is_empty());
            assert_eq!(title(42), "迹录　空格＋F6");
            assert!(!title(crate::commands::SNIPPETS).is_empty());
            assert!(!title(crate::commands::CLIP).is_empty());
        }
        let help_key = || {
            crate::activation::Request::new(crate::activation::View::Guide, GetForegroundWindow())
                .toggle()
                .deliver(|| frame.open_help())
                .unwrap();
        };
        help_key();
        let icon = GetClassLongPtrW(frame.help, GCLP_HICON);
        assert_ne!(icon, 0);
        assert_ne!(icon, GetClassLongPtrW(frame.main, GCLP_HICON));
        assert_ne!(GetClassLongPtrW(frame.main, GCLP_HICON), 0);
        assert_ne!(icon, LoadIconW(0, IDI_APPLICATION) as usize);
        render_pair(frame.help, "keys");
        render(frame.help, "help");
        let scale = view::scale(frame.help).max(0.8);
        let x = (416. * scale) as isize;
        let y = (32. * scale) as isize;
        SendMessageW(frame.help, WM_LBUTTONDOWN, 1, x | (y << 16));
        MODEL.with(|m| assert_eq!(m.borrow().guide, 1));
        render_pair(frame.help, "media");
        render(frame.help, "guide-space_sound");
        SendMessageW(frame.help, WM_KEYDOWN, 0x27, 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, 2));
        render_pair(frame.help, "tools");
        render(frame.help, "guide-tools");
        let map = view::guide::pages().len() - 1;
        SendMessageW(frame.help, WM_KEYDOWN, 9, 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, map));
        render_pair(frame.help, "guide");
        render(frame.help, "guide-map");
        SendMessageW(frame.help, WM_KEYDOWN, 0x27, 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, 0));
        let scale = view::scale(frame.help).max(0.8);
        let x = ((292 + 123 * map) as f64 * scale) as isize;
        let y = (32. * scale) as isize;
        SendMessageW(frame.help, WM_LBUTTONDOWN, 1, x | (y << 16));
        MODEL.with(|m| assert_eq!(m.borrow().guide, map));
        SendMessageW(frame.help, WM_KEYDOWN, 9, 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, 0));
        MODEL.with(|m| {
            m.borrow_mut().modes.word = true;
            m.borrow_mut().modes.third = true;
        });
        render(frame.help, "help-on");
        MODEL.with(|m| m.borrow_mut().modes.third = false);
        render(frame.help, "help-word");
        // With limited room the original 80% minimum keeps captions readable.
        SetWindowPos(frame.help, 0, 0, 0, 620, 450, SWP_NOZORDER | SWP_NOACTIVATE);
        crate::frame::set_card_scrollbars(frame.help);
        SendMessageW(frame.help, WM_VSCROLL, SB_BOTTOM as usize, 0);
        SendMessageW(frame.help, WM_HSCROLL, SB_BOTTOM as usize, 0);
        assert!(GetScrollPos(frame.help, SB_VERT) > 0 && GetScrollPos(frame.help, SB_HORZ) > 0);
        render(frame.help, "help-narrow");
        SendMessageW(frame.help, WM_KEYDOWN, 0x25, 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, map));
        assert_eq!(GetScrollPos(frame.help, SB_VERT), 0);
        assert_eq!(GetScrollPos(frame.help, SB_HORZ), 0);
        render(frame.help, "guide-map-narrow");
        SendMessageW(frame.help, WM_VSCROLL, SB_BOTTOM as usize, 0);
        SendMessageW(frame.help, WM_HSCROLL, SB_BOTTOM as usize, 0);
        render(frame.help, "guide-map-bottom");
        let scroll = GetScrollPos(frame.help, SB_VERT);
        SendMessageW(frame.help, WM_XBUTTONDOWN, 1 << 16, 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, map));
        SendMessageW(frame.help, WM_XBUTTONUP, 1 << 16, 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, 0));
        assert!(GetScrollPos(frame.help, SB_VERT) > 0);
        SendMessageW(frame.help, WM_APPCOMMAND, 0, 2 << 16);
        MODEL.with(|m| assert_eq!(m.borrow().guide, map));
        assert_eq!(GetScrollPos(frame.help, SB_VERT), scroll);
        println!("PASS guide side buttons restore tabs and scroll positions");
        SetActiveWindow(frame.main);
        assert_ne!(GetActiveWindow(), frame.help);
        help_key();
        assert!(space_platform::activation::visible(frame.help));
        MODEL.with(|m| assert_eq!(m.borrow().guide, map));
        assert_eq!(GetScrollPos(frame.help, SB_VERT), scroll);
        println!("PASS background guide recalled with tab and scroll position intact");
        help_key();
        assert!(!space_platform::activation::visible(frame.help));
        help_key();
        assert_eq!(GetScrollPos(frame.help, SB_VERT), 0);
        assert_eq!(GetScrollPos(frame.help, SB_HORZ), 0);
        MODEL.with(|m| assert_eq!(m.borrow().guide, 0));
        // The new notice must be visible synchronously, including without Explorer.
        let focused = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
        let fg = GetForegroundWindow();
        let popup = FindWindowW(wide(view::notice::CLASS).as_ptr(), null());
        assert_ne!(popup, 0);
        let flags =
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        assert_eq!(GetWindowLongW(popup, GWL_EXSTYLE) as u32 & flags, flags);
        assert_eq!(
            SendMessageW(popup, WM_NCHITTEST, 0, 0),
            HTTRANSPARENT as isize
        );
        assert_eq!(
            SendMessageW(popup, WM_MOUSEACTIVATE, 0, 0),
            MA_NOACTIVATE as isize
        );
        let rect = || {
            let mut r: RECT = zeroed();
            assert_ne!(GetWindowRect(popup, &mut r), 0);
            r
        };
        frame.notices.toggle("F10", "右空格第三候选", true);
        assert_ne!(IsWindowVisible(popup), 0);
        let one = rect();
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        assert_ne!(
            GetMonitorInfoW(
                MonitorFromWindow(popup, MONITOR_DEFAULTTONEAREST),
                &mut monitor
            ),
            0
        );
        let work = monitor.rcWork;
        let gap = work.right - one.right;
        assert_eq!(gap, work.bottom - one.bottom);
        assert!(gap > 0 && gap < one.right - one.left);
        render(popup, "notice-one");
        frame.notices.toggle("F10", "右空格第三候选", false);
        let two = rect();
        assert_eq!(
            (one.bottom, one.left, one.right),
            (two.bottom, two.left, two.right)
        );
        assert!(two.top < one.top - (one.bottom - one.top));
        render(popup, "notice-two");
        frame.notices.toggle("F9", "默认按词移动", true);
        let three = rect();
        assert!(three.top < two.top && three.top >= work.top);
        frame.notices.toggle("F10", "右空格第三候选", true);
        assert_eq!(three.top, rect().top);
        render_pair(popup, "notice");
        render(popup, "notice-stack");
        frame.alert("迹录暂未确认，汇总已保存在本机，稍后会自动补交。", true);
        frame.alert("快捷键和设置已重载。", false);
        render_pair(popup, "status");
        render(popup, "notice-message");
        assert_eq!(GetForegroundWindow(), fg);
        assert_eq!(
            windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus(),
            focused
        );
        SendMessageW(popup, WM_CLOSE, 0, 0);
        assert_eq!(IsWindowVisible(popup), 0);
        frame.notices.toggle("F9", "默认按词移动", false);
        assert_ne!(IsWindowVisible(popup), 0);
        assert_eq!(rect().top, one.top);
        frame.notices.clear();
        assert_eq!(IsWindowVisible(popup), 0);
        drop(frame);
        assert_eq!(IsWindow(popup), 0);
    }
}

#[test]
fn tray_alignment_uses_the_clicked_monitors_work_area() {
    let mut info: MONITORINFO = unsafe { zeroed() };
    info.rcMonitor = RECT {
        left: -3840,
        top: -100,
        right: 0,
        bottom: 2060,
    };
    info.rcWork = RECT {
        right: -72,
        ..info.rcMonitor
    };
    let anchor = |x, y, monitor: &MONITORINFO| {
        let (p, flags) = crate::frame::tray_anchor(POINT { x, y }, monitor);
        (p.x, p.y, flags)
    };
    assert_eq!(
        anchor(-36, 1538, &info),
        (-72, 1538, TPM_RIGHTALIGN | TPM_BOTTOMALIGN)
    );
    assert_eq!(anchor(-72, -60, &info), (-72, -60, TPM_RIGHTALIGN));
    assert_eq!(anchor(-73, 1538, &info), (-73, 1538, 0));
    info.rcWork = RECT {
        left: -3720,
        ..info.rcMonitor
    };
    assert_eq!(
        anchor(-3790, 2010, &info),
        (-3720, 2010, TPM_LEFTALIGN | TPM_BOTTOMALIGN)
    );
    info.rcWork = RECT {
        bottom: 2000,
        ..info.rcMonitor
    };
    assert_eq!(anchor(-40, 2040, &info), (-40, 2040, 0));
}

unsafe fn verify_side_popup(frame: &Frame, desktop: isize) {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as _;
    assert_ne!(
        GetMonitorInfoW(
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
            &mut info
        ),
        0
    );
    // Simulate a vertical taskbar, without changing the shell or moving the cursor.
    let screen = info.rcMonitor;
    let edge = screen.right - 72;
    info.rcWork = RECT {
        right: edge,
        ..screen
    };
    let click = POINT {
        x: edge + 36,
        y: screen.bottom - 48,
    };
    let (point, align) = crate::frame::tray_anchor(click, &info);
    let host = frame.main;
    view::appearance::install(&space_theme::Settings::default());
    let animate = space_platform::gdi::motion::allowed();
    let observer = std::thread::spawn(move || {
        let mut bounds: RECT = zeroed();
        let mut frames = 0;
        let mut interval = 0;
        if SetThreadDesktop(desktop) != 0 {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            for _ in 0..150 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                let popup = FindWindowW(wide("#32768").as_ptr(), null());
                let mut owner = 0;
                if popup != 0
                    && GetWindowThreadProcessId(popup, &mut owner) != 0
                    && owner == std::process::id()
                    && IsWindowVisible(popup) != 0
                    && GetWindowRect(popup, &mut bounds) != 0
                    && bounds.right > bounds.left + 100
                {
                    // The private desktop may not issue an initial paint.
                    // Leave both the timer queue and the pointer alone.
                    if GetPropW(popup, wide("SpaceTome.Motion.Interval").as_ptr()) <= 1 {
                        RedrawWindow(popup, std::ptr::null(), 0, RDW_INVALIDATE | RDW_UPDATENOW);
                    }
                    if animate {
                        for _ in 0..60 {
                            std::thread::sleep(std::time::Duration::from_millis(20));
                            interval =
                                GetPropW(popup, wide("SpaceTome.Motion.Interval").as_ptr()) - 1;
                            frames = GetPropW(popup, wide("SpaceTome.Motion.Presented").as_ptr());
                            if frames >= 3 {
                                break;
                            }
                        }
                    }
                    // The system menu can become visible at (0, 0) before
                    // Windows has placed it. Check the displayed rectangle
                    // after painting, before cancelling the menu.
                    let initial = bounds;
                    for _ in 0..25 {
                        if GetWindowRect(popup, &mut bounds) == 0 {
                            break;
                        }
                        if bounds.right == edge && bounds.bottom == click.y {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    println!(
                        "Tray popup first position ({}, {})",
                        initial.left, initial.top
                    );
                    for _ in 0..10 {
                        if IsWindowVisible(popup) == 0 {
                            break;
                        }
                        // TrackPopupMenu can filter posted WM_CANCELMODE.
                        // Send it directly to the owning thread, bounded.
                        SendMessageTimeoutW(
                            host,
                            WM_CANCELMODE,
                            0,
                            0,
                            SMTO_ABORTIFHUNG,
                            400,
                            std::ptr::null_mut(),
                        );
                        if IsWindowVisible(popup) != 0 {
                            SendMessageTimeoutW(
                                popup,
                                WM_CANCELMODE,
                                0,
                                0,
                                SMTO_ABORTIFHUNG,
                                400,
                                std::ptr::null_mut(),
                            );
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    break;
                }
            }
        }
        if bounds.right == 0 {
            SendMessageTimeoutW(
                host,
                WM_CANCELMODE,
                0,
                0,
                SMTO_ABORTIFHUNG,
                400,
                std::ptr::null_mut(),
            );
        }
        (bounds, interval, frames)
    });
    view::panel::menu::show(point, |menu| frame.track(menu, point, align));
    let (rect, interval, frames) = observer.join().unwrap();
    println!("MOTION menu interval={interval} frames={frames}");
    if animate {
        assert!(interval >= 100 && frames > 0, "idle owner-drawn menu");
    }
    println!(
        "Tray popup bounds ({}, {})..({}, {}), taskbar starts at {}, click y {}",
        rect.left, rect.top, rect.right, rect.bottom, edge, click.y
    );
    assert_eq!(rect.right, edge);
    assert_eq!(rect.bottom, click.y);
    assert!(rect.top >= screen.top && rect.left >= screen.left);
}
