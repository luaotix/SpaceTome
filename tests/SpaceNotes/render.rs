//! Same-process drawing is needed on a window station with no display surface.
//! Use the real window layout, RichEdit WM_PRINTCLIENT and the normal paint routines.
use super::*;
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::System::StationsAndDesktops::*;

fn app<T>(f: impl FnOnce(&mut App) -> T) -> T {
    APP.with(|a| f(a.borrow_mut().as_mut().unwrap()))
}

unsafe fn pump(ms: u64) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        let mut msg = zeroed();
        while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

unsafe fn size(h: HWND, width: i32, height: i32) {
    let dpi = GetDpiForWindow(h) as i32;
    MoveWindow(h, 10, 10, width * dpi / 96, height * dpi / 96, 1);
    SendMessageW(h, WM_ACTIVATE, WA_ACTIVE as usize, 0);
    pump(180);
}

unsafe fn render(h: HWND) -> (Vec<u8>, i32, i32) {
    let r = client(h);
    let (w, ht) = (r.right, r.bottom);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -ht;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let memory = space_platform::gdi::MemoryDc::new(0);
    let dc = memory.raw();
    let mut data = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, 0, 0);
    assert_ne!(bitmap, 0);
    let owner = space_platform::gdi::Object::from_raw(bitmap);
    let selected = space_platform::gdi::Selection::select(dc, owner.raw());
    assert!(selected.valid());
    let state = SaveDC(dc);
    app(|a| a.draw(dc));
    RestoreDC(dc, state);
    let mut child = GetWindow(h, GW_CHILD);
    while child != 0 {
        if shown(child) {
            let mut origin = POINT { x: 0, y: 0 };
            MapWindowPoints(child, h, &mut origin, 1);
            let view = client(child);
            let state = SaveDC(dc);
            SetViewportOrgEx(dc, origin.x, origin.y, null_mut());
            IntersectClipRect(dc, 0, 0, view.right, view.bottom);
            if child == app(|a| a.find) {
                SendMessageW(
                    child,
                    WM_PRINT,
                    dc as usize,
                    (PRF_CLIENT | PRF_NONCLIENT | PRF_ERASEBKGND) as isize,
                );
            } else {
                SendMessageW(child, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
            }
            RestoreDC(dc, state);
        }
        child = GetWindow(child, GW_HWNDNEXT);
    }
    app(|a| {
        if a.tip.visible() {
            a.tip.print(h, dc).unwrap();
        }
    });
    GdiFlush();
    let mut bytes = std::slice::from_raw_parts(data as *const u8, (w * ht * 4) as usize).to_vec();
    for pixel in bytes.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    (bytes, w, ht)
}

fn targets(a: &App) -> Vec<([i32; 4], Action)> {
    a.hits
        .zones
        .iter()
        .map(|(r, op)| ([r.left, r.top, r.right, r.bottom], *op))
        .collect()
}

unsafe fn before_paint(h: HWND, name: &str) {
    let bounds = rect(h);
    let width = bounds.right - bounds.left;
    let height = bounds.bottom - bounds.top;
    let old = client(h).right;
    let px = |n| n * GetDpiForWindow(h) as i32 / 96;
    // WM_SIZE is synchronous. Do not pump the queue or request a paint.
    assert_ne!(MoveWindow(h, 10, 10, width - px(110), height, 0), 0);
    let w = client(h).right;
    assert!(w < old);
    let expected = app(|a| {
        assert!(a.hits_dirty && a.hits.zones.is_empty());
        assert_eq!(a.zone(old - px(14), px(17)), None);
        assert_eq!(a.zone(w - px(14), px(17)), Some(Action::Minimize));
        assert_eq!(a.zone(px(17), px(17)), Some(Action::Tab(0)));
        if a.helping {
            if a.guide.scroll == 0 {
                assert_eq!(a.zone(w - px(54), a.toolbar + px(32)), Some(Action::Back));
            }
            assert!(a
                .hits
                .zones
                .iter()
                .any(|(_, op)| *op == Action::Scroll(scroll::HELP)));
        } else {
            for i in 0..a.session.tab().files.len() {
                let (left, end) = a.pane_span(i, w);
                let y = a.toolbar + px(18);
                assert!(matches!(a.zone(left+px(12),y),Some(Action::Gutter(pane,_)) if pane==i));
                assert_eq!(a.zone(end - px(9), y), Some(Action::Scroll(i)));
            }
            if a.searching {
                assert_eq!(
                    a.zone(w - px(20), client(h).bottom - px(20)),
                    Some(Action::EndFind)
                );
            }
        }
        assert!(!a.hits_dirty);
        targets(a)
    });
    render(h);
    app(|a| assert_eq!(targets(a), expected, "pre-paint targets on {name}"));
    assert_ne!(MoveWindow(h, bounds.left, bounds.top, width, height, 0), 0);
}

unsafe fn snap(h: HWND, name: &str) {
    if matches!(name, "main" | "dual" | "help" | "help-end" | "find") {
        before_paint(h, name);
    }
    let (bytes, w, ht) = render(h);
    verify_window(h, &bytes, name);
    if name == "find" {
        let field = app(|a| a.find);
        let mut r = rect(field);
        MapWindowPoints(0, h, &mut r as *mut RECT as *mut POINT, 2);
        let mid = ht - 20 * GetDpiForWindow(h) as i32 / 96;
        assert!(
            ((r.top + r.bottom) / 2 - mid).abs() <= 1,
            "search field not centered"
        );
        assert!(
            (r.left..r.right)
                .any(|x| (r.top..r.bottom).any(|y| pixel(&bytes, w, x, y) == chrome::TEXT)),
            "the search control must paint the query"
        );
    }
    encode(name, &bytes, w, ht);
}
fn encode(name: &str, bytes: &[u8], w: i32, ht: i32) {
    let file = std::fs::File::create(format!("{name}.png")).unwrap();
    let mut png = png::Encoder::new(file, w as u32, ht as u32);
    png.set_compression(png::Compression::Fast);
    png.set_filter(png::Filter::NoFilter);
    png.set_color(png::ColorType::Rgba);
    png.write_header().unwrap().write_image_data(bytes).unwrap();
}

fn pixel(bytes: &[u8], w: i32, x: i32, y: i32) -> u32 {
    let start = ((w * y + x) * 4) as usize;
    (bytes[start] as u32) << 16 | (bytes[start + 1] as u32) << 8 | bytes[start + 2] as u32
}
fn point_param(x: i32, y: i32) -> isize {
    ((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize
}
unsafe fn pressed(h: HWND, x: i32, y: i32) {
    SendMessageW(h, WM_LBUTTONDOWN, 1, point_param(x, y));
}
unsafe fn move_over(h: HWND, x: i32, y: i32, drag: bool) {
    SendMessageW(h, WM_MOUSEMOVE, drag as usize, point_param(x, y));
}
unsafe fn release(h: HWND, x: i32, y: i32) {
    SendMessageW(h, WM_LBUTTONUP, 0, point_param(x, y));
}
unsafe fn click(h: HWND, x: i32, y: i32) {
    pressed(h, x, y);
    release(h, x, y);
    move_over(h, -1, -1, false);
    pump(70);
}

unsafe fn verify_window(h: HWND, bytes: &[u8], name: &str) {
    app(|a| {
        let w = client(h).right;
        let ht = client(h).bottom;
        let px = |n| n * a.dpi / 96;
        if name == "hidden" {
            assert_eq!(a.toolbar, 0);
            assert!(!a
                .hits
                .zones
                .iter()
                .any(|(_, action)| matches!(action, Action::Tab(_))));
        } else {
            assert_eq!(a.toolbar, px(36));
            let at = |x| a.current_zone(x, px(17));
            assert_eq!(at(px(17)), Some(Action::Tab(0)));
            assert_eq!(at(px(51)), Some(Action::Tab(1)));
            let step = px(if w < px(608) { 24 } else { 28 });
            assert_eq!(at(w - step / 2), Some(Action::Minimize));
            assert_eq!(at(w - step - step / 2), Some(Action::Pin));
            assert_eq!(at(w - 2 * step - step / 2), Some(Action::Help));
            let mut last = 0;
            let mut visible = Vec::new();
            for &(r, action) in &a.hits.zones {
                if r.top >= a.toolbar {
                    continue;
                }
                assert!(
                    r.left >= last && r.right <= w && r.top >= 0 && r.bottom <= a.toolbar,
                    "control {action:?} outside the single row"
                );
                last = r.right;
                visible.push(action);
            }
            assert!(visible.contains(&Action::Menu(MenuKind::Files)));
            assert!(visible.contains(&Action::Menu(MenuKind::More)));
            if !a.helping {
                for action in [
                    Action::Counter,
                    Action::Menu(MenuKind::Font),
                    Action::Meter,
                    Action::Clean,
                    Action::Menu(MenuKind::Paper),
                ] {
                    assert!(visible.contains(&action), "{action:?} missing");
                }
                assert_eq!(visible.contains(&Action::Swap), a.session.active_tab == 1);
                assert_eq!(
                    visible.contains(&Action::Menu(MenuKind::Split)),
                    a.session.is_free_tab()
                );
            }
            assert_eq!(pixel(bytes, w, 0, 0), 0xe5e9f0);
        }
        if a.helping {
            assert!(a.docs.values().all(|d| !shown(d.h)));
            assert_eq!(pixel(bytes, w, 4, ht - 5), 0xf4efe6);
            if a.guide.scroll == 0 {
                assert!(a
                    .hits
                    .zones
                    .iter()
                    .any(|(_, action)| *action == Action::Back));
            }
            return;
        }
        let current = a.session.tab();
        for (i, file) in current.files.iter().enumerate() {
            let d = &a.docs[file];
            assert!(shown(d.h));
            let (_, end) = a.pane_span(i, w);
            let mut origin = POINT { x: 0, y: 0 };
            MapWindowPoints(d.h, h, &mut origin, 1);
            let width = client(d.h).right;
            assert_eq!(origin.y, a.toolbar + px(8));
            assert_eq!(origin.x + width, end - px(4) - px(10).max(10));
            let clip = space_platform::gdi::Object::from_raw(CreateRectRgn(0, 0, 0, 0));
            let region = clip.raw();
            assert_ne!(GetWindowRgn(d.h, region), 0);
            assert_ne!(PtInRegion(region, width - 1, 4), 0);
            assert_eq!(
                PtInRegion(region, width + 1, 4),
                0,
                "exposed native scrollbar"
            );
            if name == "last" {
                assert!(
                    a.hits.thumbs[i].is_none(),
                    "short page should have no thumb"
                );
            } else {
                assert!(a.hits.thumbs[i].is_some(), "missing scrollbar on {name}");
            }
            if let Some(t) = a.hits.thumbs[i] {
                assert_eq!(
                    (t.track.left, t.track.right),
                    (origin.x + width, end - px(4))
                );
                assert_eq!(
                    a.current_zone(t.track.left + px(5), t.track.top + px(8)),
                    Some(Action::Scroll(i))
                );
                let base = [0xeceff4, 0xe5e9f0, 0xd8dee9, 0xe4ede3, 0xe8e9e8][d.prefs.paper];
                for x in t.track.left..end {
                    let color = pixel(bytes, w, x, t.track.bottom - 4);
                    assert!(
                        color == base || base == 0xe8e9e8 && color == 0xd8dbdb,
                        "mismatched paper {name}"
                    );
                }
                if matches!(
                    name,
                    "main" | "pulse" | "hover" | "snow" | "frost" | "blue" | "paper" | "sage"
                ) {
                    let y = t.track.top + px(10);
                    let ink = (t.track.left..t.track.right)
                        .filter(|&x| {
                            let c = pixel(bytes, w, x, y);
                            c != base && c != 0xd8dbdb
                        })
                        .count() as i32;
                    let expected = match name {
                        "main" => 0,
                        "hover" => px(8),
                        _ => px(3),
                    };
                    assert!(
                        (ink - expected).abs() <= 2,
                        "thumb width in {name}, {ink} vs {expected}"
                    );
                    let at = pixel(bytes, w, (t.track.left + t.track.right) / 2, y);
                    assert_eq!(
                        at,
                        match name {
                            "main" => base,
                            "hover" => 0x5e81ac,
                            _ => 0xb2bece,
                        }
                    );
                }
            }
        }
    });
}

unsafe fn verify_drag(h: HWND, editor: HWND) {
    let thumb = app(|a| a.hits.thumbs[0].unwrap());
    let r = thumb.track;
    let x = (r.left + r.right) / 2;
    let start = r.top + 6;
    let mut hit = POINT { x, y: start };
    ClientToScreen(h, &mut hit);
    assert_eq!(
        SendMessageW(h, WM_NCHITTEST, 0, point_param(hit.x, hit.y)),
        HTCLIENT as isize
    );
    pressed(h, x, start);
    assert!(app(|a| a.scroll.drag.is_some()));
    move_over(h, x, r.bottom - 1, true);
    assert!(edit::scroll(editor) > 0);
    release(h, x, r.bottom - 1);
    assert!(app(|a| a.scroll.drag.is_none()));
    move_over(h, -1, -1, false);
    edit::jump(editor, 0);
    app(|a| a.pulse(0));
    pump(1340);
    assert!(!app(|a| a.scroll.visible[0]), "idle thumb did not fade");
}

unsafe fn verify_panes(h: HWND) {
    app(|a| {
        a.action(Action::Tab(1));
    });
    pump(150);
    let (left, right) = app(|a| (a.docs[LEFT].h, a.docs[RIGHT].h));
    let width = client(h).right;
    let mut hit = POINT {
        x: width * 3 / 4,
        y: client(h).bottom / 2,
    };
    ClientToScreen(h, &mut hit);
    let wheel = |delta: i16, mods: usize| {
        SendMessageW(
            h,
            WM_MOUSEWHEEL,
            ((delta as u16 as usize) << 16) | mods,
            point_param(hit.x, hit.y),
        );
    };
    wheel(-40, 4);
    assert_eq!((edit::scroll(left), edit::scroll(right)), (0, 0));
    wheel(-80, 4);
    assert_eq!(edit::scroll(left), 0);
    let right_y = edit::scroll(right);
    assert!(
        right_y > 0,
        "Shift+wheel should use the pane under the pointer"
    );
    wheel(-120, 0);
    assert!(edit::scroll(left) > 0 && edit::scroll(right) > right_y);
    let first = edit::ReadingPosition::capture(right, 0).unwrap();
    app(|a| a.run_menu_item(menus::MenuItem::ParagraphGap(10)));
    assert!((edit::point(right, first.character).y + first.offset).abs() <= 2);
    app(|a| a.run_menu_item(menus::MenuItem::ParagraphGap(25)));
    app(|a| {
        assert_eq!(a.current_file(), LEFT);
        assert!(!a.key(VK_TAB, false, false));
        assert!(!a.key(VK_NEXT, false, false));
    });
    edit::jump(left, 0);
    edit::jump(right, 0);
    let saved = edit::range(right);
    SetFocus(left);
    SendMessageW(left, WM_KEYDOWN, VK_NEXT as usize, 1);
    SendMessageW(left, WM_KEYUP, VK_NEXT as usize, 1);
    assert!(
        edit::scroll(left) > 0 && edit::scroll(right) > 0,
        "native paging should advance both panes"
    );
    assert_eq!(edit::range(right), saved);
    assert_ne!(edit::range(left), (0, 0));
    let center = width / 2;
    let y = client(h).bottom / 2;
    // No pump or paint between switches. A stale double-click must never
    // balance a single page or index a missing second pane.
    render(h);
    app(|a| {
        assert!(a.select_tab(0));
        assert!(a.session.tab().edges.is_empty());
        assert_ne!(a.zone(center, y), Some(Action::Divider(0)));
        a.pointer_down(center, y, true);
        a.action(Action::Divider(0));
        assert!(a.moving.is_none());
        assert!(a.session.tab().edges.is_empty());
        assert!(a.select_tab(1));
        assert_eq!(a.zone(center, y), Some(Action::Divider(0)));
        a.pointer_down(center, y, false);
        assert_eq!(a.moving, Some(0));
        assert!(a.select_tab(0));
        assert!(a.moving.is_none());
        assert_ne!(GetCapture(), h);
        assert!(a.select_tab(1));
    });
    assert_eq!(app(|a| a.zone(center, y)), Some(Action::Divider(0)));
    pressed(h, center, y);
    assert_eq!(app(|a| a.moving), Some(0));
    move_over(h, center * 2 / 3, y, true);
    release(h, center * 2 / 3, y);
    let end = app(|a| a.pane_span(0, width).1);
    assert!(
        (end - width / 3).abs() < 3,
        "divider at {end}, window width {width}"
    );
    pump(100);
    render(h);
    SendMessageW(h, WM_LBUTTONDBLCLK, 1, point_param(end + 3, y));
    release(h, end + 3, y);
    assert_eq!(app(|a| a.session.tab().edges.clone()), vec![500]);
    assert_eq!(app(|a| a.zone(center, y)), Some(Action::Divider(0)));
    assert_ne!(app(|a| a.zone(end + 3, y)), Some(Action::Divider(0)));
    let pin = app(|a| {
        a.hits
            .zones
            .iter()
            .find(|(_, a)| *a == Action::Pin)
            .unwrap()
            .0
    });
    let before = app(|a| a.pinned);
    pressed(h, (pin.left + pin.right) / 2, pin.bottom / 2);
    release(h, center, y);
    assert_eq!(
        before,
        app(|a| a.pinned),
        "release outside the button must cancel the click"
    );
    println!(
        "PASS wheel, Shift, page key, divider drag and equalization, cancel and paragraph reflow"
    );
}

unsafe fn live_themes(h: HWND, editor: HWND) {
    use space_theme::{Mode, Module, Policy, Scope};
    let root = checked_profile(&std::env::current_exe().unwrap()).unwrap();
    assert!(space_storage::isolated_station());
    let mut host = space_storage::theme::Source::open(&root, 0);
    assert!(!host.failed);
    let saved_paper = app(|a| a.docs[&a.current_file()].prefs.paper);
    let native = PAPERS[saved_paper].1;
    let original = edit::raw(editor);
    let before = edit::range(editor);
    let scroll = edit::scroll(editor);
    edit::replace(editor, 0, 0, "草稿 · ");
    edit::select(editor, 0, 2);
    // The style timer commits the projection after a typing pause. Starting
    // the comparison sooner can capture old line numbers and character count.
    let projected = || app(|a| !a.docs[&a.current_file()].stale);
    for _ in 0..100 {
        if projected() {
            break;
        }
        pump(20);
    }
    assert!(projected(), "draft projection did not settle");
    let draft = edit::raw(editor);
    assert_ne!(draft, original);
    let selection = edit::range(editor);
    let viewport = edit::scroll(editor);
    let focus = GetFocus();
    let mut baseline = None;
    for (mode, scope, label) in [
        (Mode::Native, Scope::Controls, "native"),
        (Mode::Follow, Scope::Controls, "controls"),
        (Mode::Follow, Scope::Whole, "whole"),
        (Mode::Native, Scope::Controls, "restored"),
    ] {
        for theme in space_theme::available().map(|t| t.id) {
            host.update(|s| {
                s.theme = theme.into();
                s.set(
                    Module::Notes,
                    Policy {
                        mode: mode.clone(),
                        scope,
                    },
                );
            })
            .unwrap();
            let resolved = host.resolve(Module::Notes);
            // Wait for the real directory notification, never call the consumer directly.
            for _ in 0..100 {
                if skin::applied() == Some(resolved) {
                    break;
                }
                pump(20)
            }
            assert_eq!(skin::applied(), Some(resolved));
            pump(40);
            assert_eq!(edit::raw(editor), draft);
            assert_eq!(edit::range(editor), selection);
            assert_eq!(edit::scroll(editor), viewport);
            assert_eq!(GetFocus(), focus);
            assert_ne!(SendMessageW(editor, 0xc6, 0, 0), 0, "draft undo was lost");
            assert_eq!(app(|a| a.docs[&a.current_file()].prefs.paper), saved_paper);
            let (bytes, w, ht) = render(h);
            let paper = resolved.paper().map_or(native, |p| p.paper);
            let rendered = pixel(&bytes, w, w * 3 / 4, ht / 2);
            assert_eq!(rendered, paper, "{label} {theme} reading area");
            let header = pixel(&bytes, w, w / 2, 3);
            if mode == Mode::Native {
                let original = baseline.get_or_insert_with(|| bytes.clone());
                assert!(
                    original == &bytes,
                    "{label} {theme} changed the native window"
                );
            } else {
                assert_eq!(header, resolved.theme.palette.bar);
            }
            encode(&format!("suite-{theme}-{label}-notes"), &bytes, w, ht);
            println!(
                "LIVE_NOTE {theme} {label} hwnd={editor} header={header:06x} paper={paper:06x}"
            );
        }
    }
    assert_ne!(SendMessageW(editor, WM_UNDO, 0, 0), 0);
    pump(70);
    assert_eq!(edit::raw(editor), original);
    edit::select(editor, before.0, before.1);
    edit::jump(editor, scroll);
    println!(
        "PASS native, controls, whole and restored paper with draft, undo, focus and selection"
    );
}
unsafe fn check(h: HWND) {
    assert_ne!(
        GetClassLongPtrW(h, GCLP_HICON),
        0,
        "application icon missing"
    );
    // This is a verified non-interactive station. Start a modifier-free
    // input queue for this test thread only. No keys are sent.
    assert_ne!(
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetKeyboardState([0; 256].as_ptr()),
        0
    );
    // Use an independent RichEdit for Ctrl+A including its final paragraph.
    let test = edit::create(h, "首🙂\n\n尾", false);
    assert_ne!(test, 0);
    edit::select(test, 0, -1);
    let (start, end) = edit::range(test);
    let (a, b, cleaned) = edit::clean(&edit::raw(test), start, end).unwrap();
    edit::replace(test, a, b, &cleaned);
    assert_eq!(edit::raw(test), "首🙂\n尾");
    edit::select(test, 0, -1);
    edit::bold(test);
    assert_eq!(edit::raw(test), "**首🙂\n尾**");
    edit::select(test, 0, -1);
    edit::bold(test);
    assert_eq!(edit::raw(test), "首🙂\n尾");
    DestroyWindow(test);
    size(h, 800, 540);
    let editor = app(|a| a.docs[&a.current_file()].h);
    let dpi = GetDpiForWindow(h) as i32;
    let px = |n| n * dpi / 96;
    let raw = edit::raw(editor);
    let line2 = app(|a| a.docs[&a.current_file()].view.lines[1]);
    assert!(
        (px(48)..=px(58)).contains(&edit::point(editor, line2).y),
        "cached startup wrap"
    );
    snap(h, "main");
    live_themes(h, editor);
    let focus = GetFocus();
    app(|a| {
        a.ensure_hits();
        let r = a
            .hits
            .zones
            .iter()
            .find(|(_, op)| *op == Action::Clean)
            .unwrap()
            .0;
        let pt = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        a.set_hover(Some(Action::Clean));
        assert!(a.zone(pt.x, pt.y) == Some(Action::Clean));
        assert!(a.pressed.is_none() && !a.menu_open && !a.ime && a.moving.is_none());
        assert_eq!(GetCapture(), 0);
        a.show_tip_at(pt);
        let last = GetLastError();
        assert!(
            a.tip.visible(),
            "hint {:?}, error {last}, owner {} visible {}, minimized {}",
            a.tip.raw(),
            h,
            IsWindowVisible(h),
            IsIconic(h)
        );
        assert!(shown(a.tip.raw()));
    });
    assert_eq!(GetFocus(), focus);
    snap(h, "hint-note");
    app(|a| {
        a.set_hover(None);
        assert!(!a.tip.visible());
    });
    verify_drag(h, editor);
    app(|a| {
        a.pulse(0);
    });
    snap(h, "pulse");
    let track = app(|a| a.hits.thumbs[0].unwrap().track);
    move_over(h, (track.left + track.right) / 2, track.top + px(15), false);
    snap(h, "hover");
    app(|a| {
        let thumb = a.hits.thumbs[0].unwrap();
        edit::jump(editor, thumb.position(thumb.track.bottom, 0) / 2);
        assert!(edit::scroll(editor) > client(editor).bottom);
    });
    snap(h, "middle");
    let y = edit::scroll(editor);
    app(|a| {
        let hidden = a.hidden;
        assert!(
            a.key(VK_F11, false, false),
            "F11 must be accepted without modifiers, IME={}",
            a.ime
        );
        assert_ne!(a.hidden, hidden);
        assert_eq!(a.toolbar, if a.hidden { 0 } else { a.s(36) });
    });
    assert!(
        (edit::scroll(editor) + px(36) - y).abs() <= 2,
        "F11 must hold the reading position, before={y}, after={}, bar={}",
        edit::scroll(editor),
        px(36)
    );
    app(|a| {
        let hidden = a.hidden;
        assert!(
            a.key(VK_F11, false, false),
            "F11 must be accepted without modifiers, IME={}",
            a.ime
        );
        assert_ne!(a.hidden, hidden);
        assert_eq!(a.toolbar, if a.hidden { 0 } else { a.s(36) });
    });
    assert!((edit::scroll(editor) - y).abs() <= 2);
    app(|a| {
        edit::jump(editor, 0);
        a.set_hover(None);
    });
    for (n, paper) in [
        (0, "snow"),
        (1, "frost"),
        (2, "blue"),
        (4, "paper"),
        (3, "sage"),
    ] {
        app(|a| {
            a.run_menu_item(menus::MenuItem::ChoosePaper(n));
            a.pulse(0);
        });
        snap(h, paper);
    }
    app(|a| a.page(1));
    snap(h, "page-down");
    app(|a| a.page(-1));
    snap(h, "page-up");
    app(|a| {
        edit::jump(editor, 0);
        a.scroll.visible[0] = false;
    });
    size(h, 480, 300);
    snap(h, "small");
    size(h, 1100, 640);
    snap(h, "large");
    click(h, px(51), px(17));
    assert_eq!(app(|a| a.session.active_tab), 1);
    size(h, 800, 540);
    snap(h, "dual");
    app(|a| a.action(Action::Swap));
    snap(h, "dual-swapped");
    app(|a| a.action(Action::Swap));
    let x = client(h).right - px(70);
    click(h, x, px(17));
    assert!(app(|a| a.helping));
    pump(150);
    snap(h, "help");
    app(|a| a.page(1));
    snap(h, "help-page");
    app(|a| {
        a.key(VK_END, false, false);
    });
    snap(h, "help-end");
    app(|a| {
        a.key(VK_HOME, false, false);
    });
    size(h, 1220, 700);
    snap(h, "help-wide");
    size(h, 800, 540);
    // Exercise the real pointer path. This station need not paint after WM_SIZE.
    click(h, client(h).right - px(54), px(36) + px(32));
    assert!(!app(|a| a.helping));
    for name in ["code", "table", "triple", "last"] {
        app(|a| a.action(Action::Next(1)));
        pump(175);
        snap(h, name);
        if name == "code" || name == "table" {
            let reveal = |needle: &str| {
                app(|a| {
                    let file = a.current_file();
                    let d = a.docs.get_mut(&file).unwrap();
                    let pos = d
                        .source
                        .split_once(needle)
                        .unwrap()
                        .0
                        .encode_utf16()
                        .count() as i32;
                    d.reveal(pos, pos + 2);
                    assert_eq!(edit::range(d.h), (pos, pos + 2));
                    assert!(edit::raw(d.h) == d.source);
                    assert_eq!(SendMessageW(d.h, 0xc6, 0, 0), 0);
                })
            };
            reveal(if name == "code" { "Lake" } else { "下午" });
            pump(100);
            snap(h, &format!("{name}-source"));
            if name == "code" {
                reveal("地图");
                pump(100);
                snap(h, "list-source");
                for (entry, needle) in [
                    ("inline", "Metro"),
                    ("heading", "城市"),
                    ("list-first", "车票"),
                ] {
                    reveal(needle);
                    pump(60);
                    snap(h, entry);
                }
            }
        }
    }
    app(|a| a.action(Action::Tab(0)));
    pump(180);
    app(|a| a.action(Action::Gutter(0, 2)));
    snap(h, "mark");
    app(|a| {
        a.action(Action::Gutter(0, 2));
        a.find_bar(true);
    });
    SetFocus(editor);
    snap(h, "find-empty");
    let field = app(|a| a.find);
    SetFocus(field);
    for c in "车站".encode_utf16() {
        SendMessageW(field, WM_CHAR, c as usize, 1);
    }
    assert!(caption(field) == "车站");
    SetFocus(editor);
    pump(120);
    app(|a| {
        assert_eq!(a.hit, Some(0));
        assert_eq!(a.matches.len(), 2);
    });
    snap(h, "find");
    app(|a| {
        a.action(Action::Find(1));
        assert_eq!(a.hit, Some(1));
        a.action(Action::Find(-1));
        assert_eq!(a.hit, Some(0));
    });
    app(|a| {
        a.find_bar(false);
        a.find_bar(true);
        assert!(caption(a.find) == "车站");
        assert_eq!(a.hit, Some(0));
    });
    app(|a| {
        a.find_bar(false);
        edit::select(editor, 0, 0);
        a.action(Action::Numbers);
    });
    snap(h, "plain");
    app(|a| {
        let hidden = a.hidden;
        assert!(
            a.key(VK_F11, false, false),
            "F11 must be accepted without modifiers, IME={}",
            a.ime
        );
        assert_ne!(a.hidden, hidden);
        assert_eq!(a.toolbar, if a.hidden { 0 } else { a.s(36) });
    });
    snap(h, "hidden");
    app(|a| {
        let hidden = a.hidden;
        assert!(
            a.key(VK_F11, false, false),
            "F11 must be accepted without modifiers, IME={}",
            a.ime
        );
        assert_ne!(a.hidden, hidden);
        assert_eq!(a.toolbar, if a.hidden { 0 } else { a.s(36) });
        a.action(Action::Numbers);
    });
    for pt in [12, 24, 30, 16] {
        app(|a| a.run_menu_item(menus::MenuItem::FontSize(pt)));
        pump(70);
        if pt != 16 {
            snap(h, &format!("font-{pt}"));
        }
    }
    for half_points in [0, 40, 25] {
        app(|a| a.run_menu_item(menus::MenuItem::ParagraphGap(half_points)));
        pump(70);
        if half_points != 25 {
            snap(h, &format!("gap-{}", half_points / 2));
        }
    }
    SendMessageW(h, OPACITY, (-600i32) as usize, 0);
    app(|a| a.action(Action::Pin));
    snap(h, "unpinned");
    app(|a| a.action(Action::Pin));
    SendMessageW(h, OPACITY, 600, 0);
    move_over(h, client(h).right - px(106), px(17), false);
    snap(h, "tool-hover");
    move_over(h, -1, -1, false);
    assert!(
        raw == edit::raw(editor),
        "appearance commands modified the note"
    );
    assert_eq!(
        SendMessageW(editor, 0xc6, 0, 0),
        0,
        "view commands polluted undo"
    );
    verify_panes(h);
    println!("PASS one toolbar row, tabs, paper, native clipping, scroll drag/idle, page overlap, F11, help and search");
    PostMessageW(h, WM_CLOSE, 0, 0);
}

fn check_snippet_clipboard() {
    use space_platform::clipboard::{Opened, Owner};
    use std::sync::mpsc;
    let owner = Owner::new().unwrap();
    let h = owner.hwnd();
    let (ready, wait) = mpsc::sync_channel(0);
    let (release, signal) = mpsc::sync_channel(0);
    let busy = std::thread::spawn(move || {
        let window = Owner::new().unwrap();
        let _lock = Opened::new(window.hwnd()).unwrap();
        ready.send(()).unwrap();
        signal.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(7));
    });
    wait.recv().unwrap();
    assert!(Opened::new(h).is_none());
    release.send(()).unwrap();
    let sample = "合成短语\n第二行";
    snippets::copy_text(h, sample).unwrap();
    busy.join().unwrap();
    assert!(snippets::copy_text(h, "foo\0bar")
        .unwrap_err()
        .contains("空字符"));
    assert_eq!(
        Opened::new(h).unwrap().unicode(1024, true).as_deref(),
        Some(sample)
    );
    println!("PASS snippet clipboard retry, embedded NUL preserves previous text");
}

#[test]
#[ignore = "run through build.ps1 on the private test station only"]
fn private() {
    let dir = std::env::current_dir().unwrap();
    assert_eq!(dir, std::env::current_exe().unwrap().parent().unwrap());
    assert!(dir
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("pairs-appearance-"));
    assert_eq!(
        dir.parent().unwrap().parent().unwrap(),
        crate::test_output::root()
    );
    unsafe {
        let mut flags = [0u32; 3];
        assert_ne!(
            GetUserObjectInformationW(
                GetProcessWindowStation(),
                UOI_FLAGS,
                flags.as_mut_ptr().cast(),
                12,
                null_mut()
            ),
            0
        );
        assert_eq!(flags[2] & 1, 0);
        let logical = std::env::var("SPACE_PAPER_TEST_DPI").as_deref() == Ok("96");
        SetProcessDpiAwarenessContext(if logical {
            DPI_AWARENESS_CONTEXT_UNAWARE
        } else {
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
        });
        let _ole = space_platform::com::Apartment::ole().unwrap();
        check_snippet_clipboard();
        run(|h| {
            println!("Paper DPI {}", GetDpiForWindow(h));
            if logical {
                assert_eq!(GetDpiForWindow(h), 96);
            }
            check(h)
        })
        .unwrap();
    }
    println!("PASS isolated appearance");
}
