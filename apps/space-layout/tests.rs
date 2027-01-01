//! Synthetic fixtures on a private desktop. No real windows or libraries.
use super::*;
use std::{
    fs,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::*};

unsafe fn drain(app: &mut App) {
    let mut msg: MSG = zeroed();
    let start = Instant::now();
    while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
        app.event(&msg).unwrap();
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}

unsafe fn wait_for(app: &mut App, what: &str, ready: impl Fn(&App) -> bool) {
    let start = Instant::now();
    loop {
        drain(app);
        if ready(app) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(3), "{what}");
        MsgWaitForMultipleObjectsEx(0, null(), 50, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

pub(crate) unsafe fn snapshot(hwnd: HWND, name: &str) {
    snapshot_with_hint(hwnd, name, None);
}
unsafe fn snapshot_with_hint(hwnd: HWND, name: &str, hint: Option<&space_platform::hint::Popup>) {
    use std::mem::size_of;
    use windows_sys::Win32::Graphics::Gdi::*;
    let mut r = zeroed();
    GetClientRect(hwnd, &mut r);
    let (w, h) = (r.right, r.bottom);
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
    SendMessageW(hwnd, WM_ERASEBKGND, dc as usize, 0);
    let mut frame = zeroed();
    GetWindowRect(hwnd, &mut frame);
    let mut origin = POINT { x: 0, y: 0 };
    ClientToScreen(hwnd, &mut origin);
    SetViewportOrgEx(
        dc,
        frame.left - origin.x,
        frame.top - origin.y,
        std::ptr::null_mut(),
    );
    SendMessageW(
        hwnd,
        WM_PRINT,
        dc as usize,
        (PRF_CLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as isize,
    );
    if let Some(popup) = hint {
        popup.print(hwnd, dc).unwrap();
    }
    GdiFlush();
    let pixels = std::slice::from_raw_parts(data.cast::<u8>(), (w * h * 4) as usize);
    // A large monitor produces several hundred MiB across the theme gallery.
    // Stop as soon as the original majority-of-bytes test is satisfied.
    let mut nonzero = 0usize;
    for &byte in pixels {
        nonzero += usize::from(byte != 0);
        if nonzero > pixels.len() / 2 {
            break;
        }
    }
    assert!(nonzero > pixels.len() / 2);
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

unsafe fn mouse(app: &mut App, message: u32, x: i32, y: i32) {
    let mut m: MSG = zeroed();
    m.hwnd = app.ui.h;
    m.message = message;
    m.lParam = ((y << 16) | (x & 0xffff)) as isize;
    app.event(&m).unwrap();
}

unsafe fn verify_layout(app: &mut App) {
    let painted = app.state.layout.clone();
    let focus = GetFocus();
    let h = app.ui.h;
    let dc = GetWindowLongPtrW(h, GWLP_USERDATA);
    app.state.layout.hits.clear();
    app.state.layout.fields.clear();
    app.rebuild_hits(None);
    assert_eq!(app.state.layout, painted);
    assert_eq!(GetWindowLongPtrW(h, GWLP_USERDATA), dc);
    assert_eq!(GetFocus(), focus);
    for (id, b) in painted.fields {
        let child = GetDlgItem(h, id as i32);
        use windows_sys::Win32::Graphics::Gdi::{GetObjectW, LOGFONTW};
        let mut font: LOGFONTW = zeroed();
        assert_ne!(
            GetObjectW(
                SendMessageW(child, WM_GETFONT, 0, 0),
                std::mem::size_of::<LOGFONTW>() as i32,
                (&mut font as *mut LOGFONTW).cast()
            ),
            0
        );
        assert_eq!(-font.lfHeight, Viewport::pixel(painted.viewport.dpi, 15));
        assert_ne!(GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE, 0);
        let mut actual: RECT = zeroed();
        assert_ne!(GetWindowRect(child, &mut actual), 0);
        let mut offset = POINT { x: 0, y: 0 };
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(h, &mut offset);
        let expected = b.dip(painted.viewport.dpi);
        assert_eq!(
            (
                actual.left - offset.x,
                actual.top - offset.y,
                actual.right - offset.x,
                actual.bottom - offset.y
            ),
            (expected.left, expected.top, expected.right, expected.bottom),
            "field {id}"
        );
    }
}

unsafe fn click(app: &mut App, act: Act, double: bool) {
    app.refresh_ui();
    verify_layout(app);
    let b = app
        .state
        .layout
        .hits
        .iter()
        .rev()
        .find(|(_, a)| *a == act)
        .unwrap_or_else(|| panic!("missing {act:?}"))
        .0;
    let point = (((b.y + b.h / 2) * app.state.layout.viewport.dpi / 96) << 16)
        | ((b.x + b.w / 2) * app.state.layout.viewport.dpi / 96);
    PostMessageW(
        app.ui.h,
        if double {
            WM_LBUTTONDBLCLK
        } else {
            WM_LBUTTONDOWN
        },
        1,
        point as isize,
    );
    PostMessageW(app.ui.h, WM_LBUTTONUP, 0, point as isize);
    drain(app);
}
unsafe fn gallery_sample(app: &mut App, name: &str) {
    let previous = app.state.theme;
    for sample in space_theme::available().filter(|s| s.palette.continuous() || s.palette.tactile())
    {
        app.state.theme = space_theme::index(sample.id);
        app.refresh_ui();
        snapshot(app.ui.h, &format!("suite-{}-layout-{name}", sample.id));
    }
    app.state.theme = previous;
    app.refresh_ui();
}
unsafe fn keypress(app: &mut App, vk: u16) {
    assert_ne!(PostMessageW(GetFocus(), WM_KEYDOWN, vk as usize, 0), 0);
    drain(app);
}

unsafe fn check_maximize(app: &mut App) {
    let h = app.ui.h;
    assert_eq!(IsZoomed(h), 0);
    assert!(app.state.layout.bounds(Act::Maximize).is_none());
    click(app, Act::Pin, false);
    assert_eq!(
        GetWindowLongW(h, GWL_EXSTYLE) as u32
            & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW | WS_EX_TOPMOST),
        WS_EX_APPWINDOW
    );
    click(app, Act::Maximize, false);
    assert_ne!(IsZoomed(h), 0);
    assert!(app.state.naming().is_some() || app.state.prompt().is_some());
    let d = app.state.layout.viewport.dpi;
    mouse(
        app,
        WM_LBUTTONDBLCLK,
        Viewport::pixel(d, 40),
        Viewport::pixel(d, 22),
    );
    drain(app);
    assert_eq!(IsZoomed(h), 0);
    click(app, Act::Pin, false);
    assert_eq!(
        GetWindowLongW(h, GWL_EXSTYLE) as u32
            & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW | WS_EX_TOPMOST),
        WS_EX_TOOLWINDOW
    );
    assert!(app.state.naming().is_some() || app.state.prompt().is_some());
}

unsafe fn menu_lifetime(app: &mut App) {
    let h = app.ui.h;
    for msg in [WM_ACTIVATE, WM_CANCELMODE, WM_ENTERSIZEMOVE] {
        click(app, Act::Menu(Menu::Themes), false);
        assert!(app.state.menu().is_some());
        let b = app.state.layout.bounds(Act::Theme(None)).unwrap();
        let d = app.state.layout.viewport.dpi;
        let (x, y) = b.center();
        mouse(
            app,
            WM_LBUTTONDOWN,
            Viewport::pixel(d, x),
            Viewport::pixel(d, y),
        );
        assert_eq!(GetCapture(), h);
        SendMessageW(h, msg, WA_INACTIVE as usize, 0);
        assert_ne!(GetCapture(), h);
        drain(app);
        assert!(app.state.menu().is_none() && app.state.press.is_none());
        assert_eq!(app.state.layout.bounds(Act::Theme(None)), None);
    }
    for hide in [SW_HIDE, SW_MINIMIZE] {
        click(app, Act::Menu(Menu::Themes), false);
        assert!(app.state.menu().is_some());
        app.state.layout.scroll[2].show = true;
        assert_ne!(SetTimer(h, IDLE, 1200, None), 0);
        assert!(app.ui.start_icon_timer());
        ShowWindow(h, hide);
        drain(app);
        assert!(!app.ui.visible());
        assert!(app.state.menu().is_none() && app.state.press.is_none());
        assert!(app.state.layout.scroll.iter().all(|s| !s.show));
        assert_eq!(KillTimer(h, IDLE), 0);
        assert_eq!(KillTimer(h, ICON_READY), 0);
        ShowWindow(h, SW_RESTORE);
        drain(app);
        assert!(app.ui.visible());
        verify_layout(app);
    }
    println!("PASS menu cancellation, release, hide/minimize timers and re-show");
}

unsafe fn gallery(app: &mut App) {
    let h = app.ui.h;
    assert_ne!(GetClassLongPtrW(h, GCLP_HICON), 0);
    assert_ne!(
        GetClassLongPtrW(h, GCLP_HICON),
        LoadIconW(0, IDI_APPLICATION) as usize
    );
    drain(app);
    snapshot(h, "layouts-empty");
    gallery_sample(app, "empty");
    let mut p = Scheme {
        id: id(),
        name: "专注写作".into(),
        group: "写作".into(),
        screen: "Demo:0,0,1920,1080,0,0,1920,1040;".into(),
        ..Default::default()
    };
    for (exe, title, x, y, w, h, edges) in [
        ("Obsidian", "写作笔记", 0, 0, 1200, 1040, 13),
        ("浏览器", "参考资料", 1200, 0, 720, 600, 6),
        ("便笺", "灵感摘录", 1200, 600, 720, 440, 10),
    ] {
        p.entries.push(Entry {
            launch: Launch::default(),
            id: id(),
            placement: Placement {
                precise: true,
                edges,
                auto: true,
            },
            exe: exe.into(),
            class: "Demo".into(),
            path: exe.into(),
            title: title.into(),
            bounds: Bounds { x, y, w, h },
        });
    }
    p.front = p.entries[0].id.clone();
    app.lib.groups = ["写作", "日常", "工作"]
        .into_iter()
        .map(|g| Group {
            name: g.into(),
            folded: g == "工作",
        })
        .collect();
    for (j, t) in [
        "专注写作",
        "查阅资料",
        "修改校对",
        "双窗阅读",
        "文件整理",
        "临时布局",
    ]
    .iter()
    .enumerate()
    {
        p.id = id();
        p.name = t.to_string();
        if j == 1 {
            p.entries.pop();
            for e in &mut p.entries {
                e.placement.auto = false
            }
        }
        if j == 3 {
            p.group = "日常".into()
        }
        if j == 5 {
            p.group.clear()
        }
        app.lib.items.push(p.clone())
    }
    app.refresh_ui();
    snapshot(h, "layouts");
    let original = app.lib.items[0].clone();
    let mut preview = original.clone();
    preview.screen = "Demo:0,0,3840,2160,0,0,3768,2160;".into();
    preview.name = "四窗协作".into();
    preview.entries.clear();
    for (exe, x, y, w, h, edges, show) in [
        ("msedge.exe", 0, 0, 2910, 2160, 13, Show::Normal),
        ("chrome.exe", 1026, 0, 2742, 2160, 14, Show::Normal),
        ("Obsidian", 1143, 0, 2625, 2160, 14, Show::Minimized),
        ("OneCommander", 120, 270, 3240, 1770, 0, Show::Minimized),
    ] {
        let mut e = original.entries[0].clone();
        e.id = id();
        e.exe = exe.into();
        // Optional local executable icons for the gallery only. Never launch these files.
        e.path = std::env::var(format!("SPACE_LAYOUT_ICON_{}", preview.entries.len()))
            .unwrap_or_else(|_| exe.into());
        e.placement.auto = false;
        e.placement.edges = edges;
        e.bounds = Bounds { x, y, w, h };
        e.launch.show = show;
        preview.entries.push(e);
    }
    preview.front.clear();
    app.lib.items[0] = preview;
    click(app, Act::Row(1), false);
    snapshot(h, "layouts-four");
    gallery_sample(app, "four");
    let header_check = |app: &App| {
        let b = app
            .state
            .layout
            .hits
            .iter()
            .find(|(_, a)| *a == Act::Rules)
            .unwrap()
            .0;
        assert!(b.y >= 0 && b.y + b.h <= 53);
        assert_eq!(
            app.state.layout.hit(b.x + b.w / 2, b.y + b.h / 2),
            Some(Act::Rules)
        );
    };
    header_check(app);
    let theme = app.state.theme;
    app.state.theme = 2;
    app.lib.items[0].login = true;
    app.refresh_ui();
    snapshot(h, "layouts-header");
    for (single, name) in [(false, "layouts-layers-tip"), (true, "layouts-single-tip")] {
        let act = Act::Solo(single);
        let b = app
            .state
            .layout
            .hits
            .iter()
            .find(|(_, a)| *a == act)
            .unwrap()
            .0;
        let x = (b.x + b.w / 2) * app.state.layout.viewport.dpi / 96;
        let y = (b.y + b.h / 2) * app.state.layout.viewport.dpi / 96;
        // The private desktop has no physical pointer. Inspect the rendered
        // frame before dispatching any mouse-leave message from Windows.
        let mut motion: MSG = zeroed();
        motion.hwnd = h;
        motion.message = WM_MOUSEMOVE;
        motion.lParam = ((y << 16) | x) as isize;
        app.event(&motion).unwrap();
        assert_eq!(app.state.hover, Some(act));
        assert!(!app.state.solo);
        assert!(!app.ui.hint.visible());
        let focus = GetFocus();
        std::thread::sleep(std::time::Duration::from_millis(365));
        assert!(app.ui.hint.ready(h, HOVER_TIMER));
        app.show_hint(POINT { x, y });
        assert!(app.ui.hint.visible());
        assert_eq!(GetFocus(), focus);
        snapshot_with_hint(h, name, Some(&app.ui.hint));
    }
    PostMessageW(h, 0x02A3, 0, 0);
    drain(app);
    assert!(app.state.hover.is_none());
    assert!(!app.ui.hint.visible());
    app.state.theme = theme;
    app.lib.items[0].login = false;
    menu_lifetime(app);
    click(app, Act::Solo(true), false);
    assert!(app.state.solo);
    click(app, Act::Solo(false), false);
    click(app, Act::Menu(Menu::Themes), false);
    click(app, Act::Theme(Some(2)), false);
    assert_eq!(app.state.theme, 2);
    snapshot(h, "layouts-glass");
    for sample in space_theme::available().filter(|s| s.palette.continuous() || s.palette.tactile())
    {
        let index = space_theme::index(sample.id);
        click(app, Act::Menu(Menu::Themes), false);
        click(app, Act::Theme(Some(index)), false);
        assert_eq!((app.state.inherit, app.state.theme), (false, index));
        click(app, Act::Menu(Menu::Themes), false);
        snapshot(h, &format!("suite-{}-layout-themes", sample.id));
        PostMessageW(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        drain(app);
    }
    click(app, Act::Menu(Menu::Themes), false);
    click(app, Act::Theme(None), false);
    assert_eq!((app.state.inherit, app.state.theme), (true, 0));
    click(app, Act::Edit(1), false);
    let ed = app.edit.as_mut().unwrap();
    ed.screen = "Demo:0,0,3840,2160,0,0,3768,2160;".into();
    ed.work = Bounds {
        x: 0,
        y: 0,
        w: 3768,
        h: 2160,
    };
    ed.areas = vec![ed.work];
    app.update_fields();
    drain(app);
    app.refresh_ui();
    snapshot(h, "layouts-four-edit");
    gallery_sample(app, "four-edit");
    let handle = app
        .state
        .layout
        .hits
        .iter()
        .find(|(_, a)| *a == Act::Handle(1))
        .unwrap()
        .0;
    let d = app.state.layout.viewport.dpi;
    let x = (handle.x + handle.w / 2) * d / 96;
    let y = (handle.y + handle.h / 2) * d / 96;
    // A real child takes capture. Send the stale release *before* the
    // queued WM_CAPTURECHANGED notification gets back to the owner.
    let start = app.edit.as_ref().unwrap().entry.bounds;
    mouse(app, WM_LBUTTONDOWN, x, y);
    assert!(matches!(app.state.press, Some(Press::Handle { .. })));
    let child = GetDlgItem(h, WIDTH as i32);
    SetCapture(child);
    mouse(app, WM_LBUTTONUP, x + 30, y);
    assert_eq!(GetCapture(), child);
    assert!(app.state.press.is_none());
    assert_eq!(app.edit.as_ref().unwrap().entry.bounds, start);
    ReleaseCapture();
    mouse(app, WM_LBUTTONDOWN, x, y);
    drain(app);
    assert!(matches!(app.state.press, Some(Press::Handle { .. })));
    SendMessageW(h, WM_CANCELMODE, 0, 0);
    drain(app);
    assert_ne!(GetCapture(), h);
    assert!(app.state.press.is_none());
    mouse(app, WM_LBUTTONUP, x + 30, y);
    assert_eq!(app.edit.as_ref().unwrap().entry.bounds, start);

    mouse(app, WM_LBUTTONDOWN, x, y);
    let frames = app.ui.frames;
    mouse(app, WM_MOUSEMOVE, x + 10, y);
    assert_eq!(app.ui.frames, frames + 1);
    let mut queued = zeroed();
    assert_eq!(
        PeekMessageW(&mut queued, h, ACTION, ACTION, PM_NOREMOVE),
        0,
        "programmatic values must not enqueue EN_CHANGE actions"
    );
    mouse(app, WM_LBUTTONUP, x + 10, y);
    drain(app);
    let b = app.edit.as_ref().unwrap().entry.bounds;
    assert!(b.w < 2742);
    assert_eq!(b.x + b.w, 3768);
    click(app, Act::Cancel, false);
    assert_eq!(app.lib.items[0].entries[1].bounds.w, 2742);
    app.lib.items[0] = original;
    app.select(0, None);
    click(app, Act::Row(0), true);
    assert_eq!(app.state.page, Page::Edit);
    assert_ne!(IsWindowVisible(GetDlgItem(h, WIDTH as i32)), 0);
    snapshot(h, "layouts-adjust");
    let before = app.lib.clone();
    app.ui.value(ARGS, "--example-unsaved");
    assert_eq!(GetFocus(), GetDlgItem(h, WIDTH as i32));
    click(app, Act::Edge(SNAP_RIGHT), false);
    assert_eq!(
        GetFocus(),
        GetDlgItem(h, ARGS as i32),
        "all numeric fields locked"
    );
    click(app, Act::Edge(SNAP_BOTTOM), false);
    let field = GetDlgItem(h, ARGS as i32);
    PostMessageW(field, WM_XBUTTONDOWN, 1 << 16, 0);
    PostMessageW(field, WM_XBUTTONUP, 1 << 16, 0);
    drain(app);
    assert_eq!(app.state.page, Page::Home);
    assert!(!app.quitting && app.pending.is_none());
    let frames = app.ui.frames;
    SendMessageW(h, WM_APPCOMMAND, 0, 2 << 16);
    drain(app);
    assert_eq!(app.ui.frames, frames + 1, "travel should publish one frame");
    assert_eq!(app.state.page, Page::Edit);
    assert_eq!(IsWindowEnabled(GetDlgItem(h, WIDTH as i32)), 0);
    assert_eq!(GetFocus(), GetDlgItem(h, (WIDTH + 1) as i32));
    println!("PASS draft locks, enabled focus, single travel and drag frames");
    assert_eq!(title(GetDlgItem(h, ARGS as i32)), "--example-unsaved");
    assert_eq!(app.lib, before);
    click(app, Act::Cancel, false);
    click(app, Act::Plan(1), false);
    click(app, Act::Toggle(1), false);
    assert!(app.state.prompt().is_some());
    assert_eq!(app.lib.auto().count(), 3);
    snapshot(h, "layouts-conflict");
    let warm = app.ui.font_work();
    assert!(warm.0 > 0 && warm.1 > 0);
    for _ in 0..8 {
        app.rebuild_hits(None);
        app.refresh_ui();
    }
    assert_eq!(
        app.ui.font_work(),
        warm,
        "warm prompt font or metric was rebuilt"
    );
    gallery_sample(app, "conflict");
    PostMessageW(h, WM_XBUTTONUP, 1 << 16, 0);
    drain(app);
    assert!(app.state.prompt().is_some());
    assert_eq!(app.state.index, 1);
    assert!(!app.quitting && app.pending.is_none());
    check_maximize(app);
    let yes = app.state.prompt().unwrap().yes.unwrap();
    assert_eq!(app.state.tab_order(), [Act::Dismiss, yes]);
    for expect in [Act::Dismiss, yes, Act::Dismiss] {
        keypress(app, VK_TAB);
        assert_eq!(app.state.focus, Some(expect));
    }
    keypress(app, VK_SPACE);
    assert!(app.state.prompt().is_none());
    assert_eq!(app.state.index, 1);
    click(app, Act::Rules, false);
    snapshot(h, "layouts-auto");
    gallery_sample(app, "auto");
    for (button, page, index) in [
        (1, Page::Home, 1),
        (1, Page::Home, 0),
        (2, Page::Home, 1),
        (2, Page::Rules, 1),
    ] {
        PostMessageW(h, WM_XBUTTONUP, button << 16, 0);
        drain(app);
        assert_eq!((app.state.page, app.state.index), (page, index));
        assert!(!app.quitting && app.pending.is_none());
    }
    click(app, Act::Cancel, false);
    click(app, Act::Plan(0), false);
    let before = frame(h).unwrap();
    MoveWindow(h, before.x, before.y, scale(h, 684), scale(h, 540), 1);
    drain(app);
    verify_layout(app);
    header_check(app);
    snapshot(h, "layouts-compact");
    gallery_sample(app, "compact");
    MoveWindow(h, before.x, before.y, before.w, before.h, 1);
    // No drain or new bitmap. A press sees the actual window size immediately.
    assert!(app.geometry_changed());
    let width = before.w;
    mouse(app, WM_LBUTTONDOWN, width - scale(h, 18), scale(h, 25));
    assert!(matches!(
        app.state.press,
        Some(Press::Item {
            action: Act::Pin,
            ..
        })
    ));
    SendMessageW(h, WM_CANCELMODE, 0, 0);
    drain(app);
    assert!(!app.quitting);
    verify_layout(app);
    for j in 1..=19 {
        let mut extra = app.lib.items[1].clone();
        extra.name = format!("资料 {j}");
        extra.id = id();
        app.lib.items.push(extra);
    }
    app.refresh_ui();
    let s = app.state.layout.scroll[0];
    assert!(s.max > 0);
    let mut cursor = POINT {
        x: scale(h, 42),
        y: scale(h, 200),
    };
    windows_sys::Win32::Graphics::Gdi::ClientToScreen(h, &mut cursor);
    let lp = ((cursor.y << 16) | (cursor.x & 0xffff)) as isize;
    PostMessageW(h, WM_MOUSEWHEEL, ((-120_i32) << 16) as usize, lp);
    drain(app);
    assert!(app.state.layout.scroll[0].show && app.state.layout.scroll[0].at > 0);
    snapshot(h, "layouts-scroll");
    PostMessageW(h, WM_TIMER, IDLE, 0);
    drain(app);
    assert!(!app.state.layout.scroll[0].show);
    let d = app.state.layout.viewport.dpi;
    let thumb = app.state.layout.scroll[0].thumb;
    let x = (thumb.x + thumb.w / 2) * d / 96;
    let y = (thumb.y + thumb.h / 2) * d / 96;
    mouse(app, WM_LBUTTONDOWN, x, y);
    assert!(matches!(
        app.state.press,
        Some(Press::Scroll { index: 0, .. })
    ));
    let at = app.state.layout.scroll[0].at;
    ReleaseCapture();
    mouse(app, WM_MOUSEMOVE, x, y + 80);
    assert!(app.state.press.is_none());
    assert_eq!(app.state.layout.scroll[0].at, at);
    mouse(app, WM_LBUTTONUP, x, y + 80);
    let mut plans = app
        .state
        .layout
        .hits
        .iter()
        .filter(|(_, a)| matches!(a, Act::Plan(_)));
    let start = plans.next().unwrap().0;
    let end = plans.next().unwrap().0;
    let center = |b: R| ((b.x + b.w / 2) * d / 96, (b.y + b.h / 2) * d / 96);
    let (x, y) = center(start);
    let (x2, y2) = center(end);
    let before = app.lib.clone();
    mouse(app, WM_LBUTTONDOWN, x, y);
    assert!(matches!(
        app.state.press,
        Some(Press::Item {
            action: Act::Plan(_),
            ..
        })
    ));
    SendMessageW(h, WM_CANCELMODE, 0, 0);
    mouse(app, WM_LBUTTONUP, x2, y2);
    assert!(app.state.press.is_none());
    assert_eq!(before, app.lib);
    drain(app);
    println!("PASS capture loss, cancellation, stale release and immediate re-grab");
    app.lib = Library::default();
    app.select(0, None);
}

unsafe fn exercise(root: &Path) {
    let prefs = root.join("Config/SpaceKeys/launcher.json");
    fs::create_dir_all(prefs.parent().unwrap()).unwrap();
    let save = |bytes: &[u8]| space_storage::config::write(&prefs, bytes).unwrap();
    save(br#"{"Theme":"Glass"}"#);
    let mut app = App::open(root, false).unwrap();
    assert_eq!((app.state.inherit, app.state.theme), (true, 2));
    let h = app.ui.h;
    drain(&mut app);
    assert_eq!(app.scope.inventory().len(), 2);
    assert!(app.scope.read(h).is_none());
    assert_ne!(IsWindowVisible(h), 0);
    assert_eq!(app.state.index, 0);
    assert_eq!(app.lib.items[0].entries.len(), 2);
    let original = app.scope.inventory();
    let prior = app.lib.clone();
    click(&mut app, Act::Row(0), true);
    let e = &prior.items[0].entries[0];
    // Model an unguarded edit notification from the native control.
    let edit = GetDlgItem(h, WIDTH as i32);
    assert_ne!(
        SetWindowTextW(edit, wide(&(e.bounds.w + 30).to_string()).as_ptr()),
        0
    );
    let mut change = zeroed();
    assert_ne!(PeekMessageW(&mut change, h, ACTION, ACTION, PM_NOREMOVE), 0);
    assert_eq!(change.wParam, WIDTH);
    drain(&mut app);
    assert_eq!(app.edit.as_ref().unwrap().entry.bounds.w, e.bounds.w + 30);
    let draft = title(GetDlgItem(h, WIDTH as i32));
    let focus = GetFocus();
    verify_layout(&mut app);
    let mut key: MSG = zeroed();
    key.hwnd = focus;
    key.message = WM_KEYDOWN;
    for vk in [VK_RETURN, VK_ESCAPE, VK_UP, VK_TAB] {
        key.wParam = vk as usize;
        assert!(!app.key(&key, true).unwrap());
    }
    key.wParam = VK_PROCESSKEY as usize;
    assert!(!app.key(&key, false).unwrap());
    assert_eq!(app.state.page, Page::Edit);
    assert_eq!(GetFocus(), focus);
    assert_eq!(app.lib, prior);
    assert_eq!(title(focus), draft);

    // The worker reads only a system icon. The fixture never launches
    // this executable, and the altered path lives only in the editor copy.
    let icon = Path::new(&std::env::var_os("SystemRoot").unwrap())
        .join("System32/cmd.exe")
        .to_string_lossy()
        .into_owned();
    let old = std::mem::replace(&mut app.edit.as_mut().unwrap().entry.path, icon.clone());
    let selection = || SendMessageW(focus, windows_sys::Win32::UI::Controls::EM_GETSEL, 0, 0);
    let initial_selection = selection();
    SendMessageW(focus, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, 1);
    let selected = selection();
    app.refresh_ui();
    assert!(app.state.layout.icons.contains(&icon));
    // Hide before the first collection. Replies stay queued until re-show.
    ShowWindow(h, SW_HIDE);
    drain(&mut app);
    assert!(!app.ui.icon_loaded(&icon));
    assert_eq!(KillTimer(h, ICON_READY), 0);
    ShowWindow(h, SW_RESTORE);
    SetFocus(focus);
    let start = Instant::now();
    while !app.ui.icon_loaded(&icon) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "missing system icon"
        );
        drain(&mut app);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.lib, prior);
    assert_eq!(title(focus), draft);
    assert_eq!(GetFocus(), focus);
    assert_eq!(selection(), selected);
    SendMessageW(
        focus,
        windows_sys::Win32::UI::Controls::EM_SETSEL,
        initial_selection as usize & 0xffff,
        (initial_selection >> 16) & 0xffff,
    );
    assert_eq!(selection(), initial_selection);
    verify_layout(&mut app);
    app.edit.as_mut().unwrap().entry.path = old;
    app.refresh_ui();
    println!("PASS system icon arrived with draft, selection, geometry and focus preserved");
    // Exercise real message waiting, atomic file replacement and an in-progress edit.
    let check_theme = |app: &mut App, expected: usize| {
        wait_for(app, "theme did not converge", |a| a.state.theme == expected);
        assert_eq!(
            GetPropW(h, wide("SpaceLayout.Theme").as_ptr()),
            (expected + 1) as isize
        );
        assert_eq!(title(GetDlgItem(h, WIDTH as i32)), draft);
        assert_eq!(GetFocus(), focus);
        assert_eq!(app.state.page, Page::Edit);
        verify_layout(app);
    };
    let save_theme = |id: &str| {
        let mut source = space_storage::theme::Source::open(root, 0);
        source.update(|s| s.theme = id.into()).unwrap();
    };
    for sample in space_theme::available() {
        save_theme(sample.id);
        check_theme(&mut app, space_theme::index(sample.id));
        if space_platform::gdi::motion::allowed() {
            use space_platform::gdi::motion::activity;
            let initial = activity(h);
            if sample.effects.rim {
                let frames = initial.expect("retained layout decoration").0;
                wait_for(&mut app, "layout decoration did not advance", |_| {
                    activity(h).is_some_and(|a| a.0 != frames)
                });
                check_theme(&mut app, space_theme::index(sample.id));
                println!("PASS layout timer with draft and focus preserved");
            } else {
                assert!(initial.is_none());
            }
        }
        snapshot(h, &format!("suite-{}-layout", sample.id));
    }
    save_theme("White");
    check_theme(&mut app, 3);
    snapshot(h, "layouts-follow-light");
    app.act(Act::Theme(Some(2)), false).unwrap();
    app.refresh_ui();
    save_theme("Nord");
    check_theme(&mut app, 2);
    app.act(Act::Theme(None), false).unwrap();
    app.refresh_ui();
    check_theme(&mut app, 0);
    snapshot(h, "layouts-follow-dark");
    click(&mut app, Act::Edge(2), false);
    let b = app.edit.as_ref().unwrap().entry.bounds;
    let work = area(h);
    assert_eq!(b.x + b.w, work.x + work.w);
    click(&mut app, Act::Trial, false);
    drain(&mut app);
    assert_ne!(app.scope.inventory(), original);
    PostMessageW(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    drain(&mut app);
    assert_eq!(app.lib, prior);
    assert_eq!(app.scope.inventory(), original);
    click(&mut app, Act::Mix, false);
    assert!(app
        .scope
        .inventory()
        .iter()
        .zip(&original)
        .all(|(a, b)| !a.bounds.near(b.bounds)));
    let before = app.scope.inventory();
    click(&mut app, Act::Name(Name::New(None)), false);
    PostMessageW(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    drain(&mut app);
    assert_eq!(app.lib.items.len(), 1);
    assert_eq!(before, app.scope.inventory());
    app.act(Act::Front(0), false).unwrap();
    assert!(!app.lib.items[0].front.is_empty());
    app.act(Act::Run, false).unwrap();
    app.event(&MSG {
        hwnd: h,
        message: TOGGLE,
        ..zeroed()
    })
    .unwrap();
    assert!(!activation::visible(h) && app.pending.is_some() && !app.quitting);
    let state = app.pending.as_mut().unwrap();
    assert!(state.poll(&app.scope, &mut app.cache));
    assert_eq!(state.errors(), &[] as &[String]);
    assert_eq!(state.done, 2);
    app.poll();
    assert_eq!(app.scope.inventory(), original);
    assert_eq!(Store::open(root, false).unwrap().1, app.lib);
    assert_eq!(Store::open(root, true).unwrap().1, Library::default());
    assert!(
        app.state.exit && app.quitting,
        "exit after a successful restore"
    );
    drop(app);
    assert_eq!(IsWindow(h), 0);
    assert!(original.iter().all(|w| IsWindow(w.hwnd) == 0));

    // Use a fresh, active controller. An already-quitting restore cannot
    // demonstrate that the sent toggle actually requested a close.
    let mut app = App::open(root, true).unwrap();
    let h = app.ui.h;
    assert!(!app.quitting && activation::visible(h));
    PostMessageW(h, REVEAL_ONLY, 0, 0);
    drain(&mut app);
    assert!(!app.quitting && activation::visible(h));
    SendMessageW(h, TOGGLE, 0, 0);
    drain(&mut app);
    assert!(app.quitting && !activation::visible(h));
    drop(app);
    println!("PASS pending layout, exit after restore, explicit reveal and active toggle");
    residency(root);
    list_editor(root)
}
thread_local! { pub(super) static VISIBILITY:std::cell::RefCell<Vec<(bool,u32)>>=Default::default(); }
unsafe fn residency(root: &Path) {
    let mut app = App::open(root, false).unwrap();
    let h = app.ui.h;
    let Scope::Examples(pair) = &app.scope else {
        panic!()
    };
    let other = pair[0];
    drain(&mut app);
    let ex = || {
        GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW | WS_EX_TOPMOST)
    };
    assert_eq!(ex(), WS_EX_TOOLWINDOW);
    // Force the failed-activation Z order on the private desktop. The
    // companion must move above the ordinary window without taking its focus.
    let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
    SetActiveWindow(other);
    SetFocus(other);
    assert_ne!(SetWindowPos(h, HWND_BOTTOM, 0, 0, 0, 0, flags), 0);
    let above = |first, second| {
        let mut next = GetWindow(first, GW_HWNDNEXT);
        while next != 0 && next != second {
            next = GetWindow(next, GW_HWNDNEXT);
        }
        next == second
    };
    assert!(above(other, h));
    assert!(activation::raise_once(h));
    assert!(above(h, other));
    assert_eq!(ex(), WS_EX_TOOLWINDOW);
    assert_eq!(GetFocus(), other);
    // Notes defaults to topmost. Use two pinned windows to check that the
    // same operation works in this band without unpinning the target.
    for window in [h, other] {
        assert_ne!(SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, flags), 0);
    }
    assert!(above(other, h));
    assert!(activation::raise_once(h));
    assert!(above(h, other));
    assert_eq!(ex(), WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
    assert_eq!(GetFocus(), other);
    for window in [other, h] {
        assert_ne!(SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, flags), 0);
    }
    SetActiveWindow(h);
    SetFocus(h);
    drain(&mut app);
    assert!(!app.quitting);
    let mut saved = [0u8; 256];
    assert_ne!(GetKeyboardState(saved.as_mut_ptr()), 0);
    let mut ctrl = [0u8; 256];
    ctrl[VK_CONTROL as usize] = 0x80;
    assert_ne!(SetKeyboardState(ctrl.as_ptr()), 0);
    VISIBILITY.with_borrow_mut(|v| v.clear());
    for repeat in [0, 1 << 30] {
        app.event(&MSG {
            hwnd: h,
            message: WM_KEYDOWN,
            wParam: VK_D as usize,
            lParam: repeat,
            ..zeroed()
        })
        .unwrap();
    }
    assert_ne!(SetKeyboardState(saved.as_ptr()), 0);
    drain(&mut app);
    assert_eq!(ex(), WS_EX_APPWINDOW);
    assert_eq!(GetFocus(), h);
    VISIBILITY.with_borrow(|v| {
        assert_eq!(
            v.as_slice(),
            [(false, WS_EX_TOOLWINDOW), (true, WS_EX_APPWINDOW)]
        )
    });
    snapshot(h, "layouts-resident");
    SetActiveWindow(other);
    drain(&mut app);
    assert!(app.state.pin && !app.quitting);
    SetActiveWindow(h);
    drain(&mut app);
    VISIBILITY.with_borrow_mut(|v| v.clear());
    click(&mut app, Act::Pin, false);
    assert_eq!(ex(), WS_EX_TOOLWINDOW);
    VISIBILITY.with_borrow(|v| {
        assert_eq!(
            v.as_slice(),
            [(false, WS_EX_APPWINDOW), (true, WS_EX_TOOLWINDOW)]
        )
    });
    assert!(app.ui.visible() && !app.quitting);
    SetActiveWindow(other);
    drain(&mut app);
    assert!(app.quitting);
}
unsafe fn list_editor(root: &Path) {
    let mut app = App::open(root, true).unwrap();
    let h = app.ui.h;
    gallery(&mut app);
    let pair = examples(&mut app.ui).unwrap();
    app.scope = Scope::Examples(pair);
    click(&mut app, Act::Name(Name::NewGroup), false);
    app.ui.value(INPUT, "写作");
    check_maximize(&mut app);
    assert_eq!(title(GetDlgItem(h, INPUT as i32)), "写作");
    use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_SETSEL};
    let name = GetDlgItem(h, INPUT as i32);
    SetFocus(name);
    SendMessageW(name, EM_SETSEL, 1, 2);
    ShowWindow(h, SW_MINIMIZE);
    drain(&mut app);
    assert_ne!(IsIconic(h), 0);
    PostMessageW(h, TOGGLE, 0, 0);
    drain(&mut app);
    assert_eq!(IsIconic(h), 0);
    assert!(!app.quitting && GetFocus() == name);
    for sent in [false, true] {
        if sent {
            SendMessageW(h, TOGGLE, 0, 0);
        } else {
            PostMessageW(h, TOGGLE, 0, 0);
        }
        drain(&mut app);
        assert!(!app.quitting && GetFocus() == name && app.state.naming().is_some());
    }
    assert_eq!(title(name), "写作");
    assert_eq!(SendMessageW(name, EM_GETSEL, 0, 0), 0x00020001);
    keypress(&mut app, VK_TAB);
    assert_eq!(app.state.focus, Some(Act::Ok));
    keypress(&mut app, VK_TAB);
    assert_eq!(GetFocus(), GetDlgItem(h, INPUT as i32));
    PostMessageW(h, WM_KEYDOWN, VK_RETURN as usize, 0);
    drain(&mut app);
    assert_eq!(app.lib.groups.len(), 1);
    app.act(Act::Name(Name::New(Some(0))), false).unwrap();
    app.ui.value(INPUT, "示例");
    PostMessageW(h, WM_KEYDOWN, VK_RETURN as usize, 0);
    drain(&mut app);
    assert_eq!(app.lib.items[0].group, "写作");
    assert!(app.lib.items[0].entries.is_empty());
    assert!(app.state.exit);
    click(&mut app, Act::Add(None), false);
    click(&mut app, Act::Check(0), false);
    click(&mut app, Act::Check(1), false);
    click(&mut app, Act::Refresh, false);
    assert_eq!(app.list.picked, vec![0, 1]);
    for (button, page) in [(1, Page::Home), (2, Page::Add)] {
        PostMessageW(h, WM_XBUTTONUP, button << 16, 0);
        drain(&mut app);
        assert_eq!(app.state.page, page);
        assert!(!app.quitting && app.pending.is_none() && app.lib.items[0].entries.is_empty());
    }
    assert_eq!(app.list.picked, vec![0, 1]);
    click(&mut app, Act::Ok, false);
    let first = app.lib.items[0].entries[0].clone();
    assert_eq!(app.lib.items[0].front, first.id);
    assert_eq!(app.lib.items[0].entries.len(), 2);
    // A new editor has no HWND cache. Both entries must still be marked.
    app.cache.clear();
    click(&mut app, Act::Add(None), false);
    click(&mut app, Act::Check(0), false);
    assert!(app.list.picked.is_empty());
    click(&mut app, Act::Cancel, false);
    app.act(Act::Front(0), false).unwrap();
    let mut preset = app.lib.clone();
    let entry = &mut preset.items[0].entries[0];
    entry.placement.edges = SNAP_RIGHT | SNAP_TOP | SNAP_BOTTOM;
    entry.launch = Launch {
        show: Show::Minimized,
        args: "--sample".into(),
    };
    app.save(preset.clone(), 0).unwrap();
    app.act(Act::Add(Some(0)), false).unwrap();
    click(&mut app, Act::Check(1), false);
    assert!(app.list.picked.is_empty());
    click(&mut app, Act::Check(0), false);
    app.mix();
    drain(&mut app);
    click(&mut app, Act::Ok, false);
    assert!(app.state.page == Page::Add);
    assert_eq!(app.lib, preset);
    assert_eq!(app.list.picked, vec![0]);
    snapshot(h, "layouts-rerecord");
    click(&mut app, Act::Ok, false);
    let updated = &app.lib.items[0].entries[0];
    assert_eq!(updated.id, first.id);
    assert_ne!(updated.bounds, first.bounds);
    assert_eq!(updated.launch, preset.items[0].entries[0].launch);
    assert_eq!(updated.placement.edges, 14);
    assert_eq!(updated.bounds, updated.target(&screens().1).unwrap());
    assert!(app.lib.items[0].front.is_empty());
    assert_eq!(Store::open(root, true).unwrap().1, app.lib);
    // An already saved executable with a different window class is still
    // forbidden in a login plan. Keep the checked item and the file.
    let good = app.lib.clone();
    let mut login = good.clone();
    login.items[0].entries.truncate(1);
    login.items[0].entries[0].class = "previous-class".into();
    login.items[0].login = true;
    app.save(login.clone(), 0).unwrap();
    app.cache.clear();
    click(&mut app, Act::Add(None), false);
    click(&mut app, Act::Check(1), false);
    click(&mut app, Act::Check(0), false);
    click(&mut app, Act::Ok, false);
    assert!(app.state.page == Page::Add && app.state.message.contains("登录方案"));
    assert_eq!(app.list.picked, vec![1, 0]);
    assert!(app.cache.is_empty());
    assert_eq!(Store::open(root, true).unwrap().1, login);
    click(&mut app, Act::Cancel, false);
    // Replacing one row stays single-select. Don't forward launch
    // arguments across executables, even when "show minimized" is retained.
    app.act(Act::Add(Some(0)), false).unwrap();
    click(&mut app, Act::Check(0), false);
    click(&mut app, Act::Check(1), false);
    assert_eq!(app.list.picked, vec![1]);
    click(&mut app, Act::Ok, false);
    assert!(app.state.prompt().is_some());
    click(&mut app, Act::Dismiss, false);
    assert_eq!(app.lib, login);
    assert_eq!(app.list.picked, vec![1]);
    click(&mut app, Act::Ok, false);
    click(&mut app, Act::Ok, false);
    let switched = &app.lib.items[0].entries[0];
    assert!(switched.launch.args.is_empty());
    assert_eq!(switched.launch.show, Show::Minimized);
    assert_eq!(switched.placement.edges, 14);
    assert!(app.lib.items[0].front.is_empty());
    // An unrelated write failure must not navigate or mutate the cache.
    app.save(good, 0).unwrap();
    app.cache.clear();
    app.act(Act::Add(Some(0)), false).unwrap();
    click(&mut app, Act::Check(0), false);
    let (mut external, mut change) = Store::open(root, true).unwrap();
    let unchanged = change.clone();
    change.items[0].name = "外部修改".into();
    external.save(&change).unwrap();
    assert!(app.act(Act::Ok, false).is_err());
    assert!(app.state.page == Page::Add && app.cache.is_empty());
    assert_eq!(app.list.picked, vec![0]);
    assert_eq!(Store::open(root, true).unwrap().1, change);
    external.save(&unchanged).unwrap();
    click(&mut app, Act::Cancel, false);
    app.act(Act::Front(0), false).unwrap();
    click(&mut app, Act::Toggle(0), false);
    assert_eq!(app.lib.auto().count(), 2);
    app.act(Act::Remove(0), false).unwrap();
    click(&mut app, Act::Remove(0), false);
    assert!(app.lib.items[0].front.is_empty());
    assert_eq!(app.lib.auto().count(), 1);
    click(&mut app, Act::Add(None), false);
    snapshot(h, "layouts-add");
    gallery_sample(&mut app, "add");
    let j = app
        .list
        .windows
        .iter()
        .position(|w| w.hwnd == pair[0])
        .unwrap();
    click(&mut app, Act::Check(j), false);
    click(&mut app, Act::Ok, false);
    assert_eq!(app.lib.auto().count(), 2);
    assert!(app.lib.items[0].front.is_empty());
    // The second scheme may coexist for manual recovery, but an overlap
    // must block the entire change before either the file or cache mutates.
    let mut next = app.lib.clone();
    let mut second = next.items[0].clone();
    second.id = id();
    second.name = "备用".into();
    second.group.clear();
    second.entries.truncate(1);
    second.entries[0].placement.auto = false;
    next.items.push(second);
    app.save(next, 1).unwrap();
    app.select(1, None);
    let prior = app.lib.clone();
    click(&mut app, Act::Toggle(1), false);
    assert!(app.state.prompt().is_some());
    assert_eq!(app.lib, prior);
    assert_eq!(Store::open(root, true).unwrap().1, prior);
    click(&mut app, Act::Dismiss, false);
    app.select(0, None);
    click(&mut app, Act::Toggle(0), false);
    app.select(1, None);
    click(&mut app, Act::Toggle(1), false);
    assert_eq!(app.lib.auto().count(), 1);
    app.select(0, None);
    app.move_to(0, None, None).unwrap();
    assert!(app.lib.items[app.state.index].group.is_empty());
    app.refresh_ui();
    let pos = |act| {
        let b = app.state.layout.hits.iter().find(|x| x.1 == act).unwrap().0;
        (((b.y + b.h / 2) * app.state.layout.viewport.dpi / 96) << 16
            | (b.x + 24) * app.state.layout.viewport.dpi / 96) as isize
    };
    let a = pos(Act::Plan(app.state.index));
    let b = pos(Act::Fold(0));
    PostMessageW(h, WM_LBUTTONDOWN, 1, a);
    PostMessageW(h, WM_MOUSEMOVE, 1, b);
    PostMessageW(h, WM_LBUTTONUP, 0, b);
    drain(&mut app);
    assert_eq!(app.lib.items[app.state.index].group, "写作");
    app.act(Act::Dissolve(0), false).unwrap();
    assert!(app.lib.groups.is_empty());
    assert_eq!(Store::open(root, true).unwrap().1, app.lib);
    assert_eq!(
        Store::open(root, false).unwrap().1.items[0].entries.len(),
        2
    );
}
const RIGHTS: u32 = DESKTOP_CREATEMENU
    | DESKTOP_CREATEWINDOW
    | DESKTOP_ENUMERATE
    | DESKTOP_READOBJECTS
    | DESKTOP_WRITEOBJECTS;
const TAG: &str = "SPACE_LAYOUT_TEST_DESKTOP";
#[test]
fn private_desktop_real_controls_and_pair() {
    // Layered controls may keep a Windows helper thread alive after
    // DestroyWindow. Isolate it in a short-lived copy of this test binary.
    let exe = std::env::current_exe().unwrap();
    let Ok(name) = std::env::var(TAG) else {
        let name = format!("SpaceLayoutTest-{}", id());
        let desktop =
            unsafe { CreateDesktopW(wide(&name).as_ptr(), null(), null(), 0, RIGHTS, null()) };
        assert_ne!(desktop, 0, "{}", io::Error::last_os_error());
        let mut child = std::process::Command::new(exe)
            .env(TAG, name)
            .args([
                "--exact",
                "tests::private_desktop_real_controls_and_pair",
                "--nocapture",
            ])
            .spawn()
            .unwrap();
        let started = Instant::now();
        let result = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            // The watchdog covers the entire debug child, including a full
            // set of large screenshots per theme (over 400 MiB at 150% DPI).
            // Keep scheduling headroom during a full build. Individual
            // interaction and timer deadlines inside the child stay strict.
            if started.elapsed() > Duration::from_secs(35) {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_ne!(
            unsafe { CloseDesktop(desktop) },
            0,
            "{}",
            io::Error::last_os_error()
        );
        let result = result.expect("private desktop test exceeded the 35 s watchdog");
        assert!(
            result.success(),
            "private desktop child exited with {result}"
        );
        return;
    };
    assert!(name.starts_with("SpaceLayoutTest-R"));
    let root = exe.parent().unwrap().join(id());
    unsafe {
        let desktop = OpenDesktopW(wide(&name).as_ptr(), 0, 0, RIGHTS);
        assert_ne!(desktop, 0, "{}", io::Error::last_os_error());
        assert_ne!(
            SetThreadDesktop(desktop),
            0,
            "{}",
            io::Error::last_os_error()
        );
        assert_eq!(GetThreadDesktop(GetCurrentThreadId()), desktop);
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        exercise(&root);
    }
    let config = root.join("Config");
    fs::remove_file(config.join("SpaceKeys/launcher.json")).unwrap();
    fs::remove_dir(config.join("SpaceKeys")).unwrap();
    let layouts = config.join("SpaceLayout");
    for file in [
        "Preview.ini",
        "Preview.ini.bak",
        "SpaceLayout.ini",
        "SpaceLayout.ini.bak",
    ] {
        fs::remove_file(layouts.join(file)).unwrap();
    }
    fs::remove_dir(layouts).unwrap();
    fs::remove_file(root.join(space_storage::theme::FILE)).unwrap();
    fs::remove_dir(config.join("SpaceTome")).unwrap();
    fs::remove_dir(config).unwrap();
    fs::remove_dir(root).unwrap();
}
