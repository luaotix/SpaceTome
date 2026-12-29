use super::*;

space_core::mark_edition!();

#[test]
fn thumbnail_keeps_the_underlying_window_until_peek_ends() {
    let t = Instant::now();
    for base in [1, 2] {
        let mut scene = Scene::default();
        scene.select(base, 0, t);
        scene.current = 3;
        for i in 1..10 {
            scene.select(0, 123, t + Duration::from_secs(i));
            assert_eq!(scene.current, base);
        }
        let end = t + Duration::from_secs(10);
        scene.select(0, 0, end);
        assert_eq!(scene.current, base);
        scene.select(1, 0, end + Duration::from_millis(70));
        assert_eq!(scene.current, 1);
        scene.select(0, 0, end + Duration::from_secs(1));
        assert_eq!(scene.current, 1);
        scene.select(0, 0, end + Duration::from_secs(2));
        assert_eq!(scene.current, 0);
    }
}

#[test]
fn full_screen_thumbnail_host_is_not_task_view() {
    let screen = RECT {
        left: 0,
        top: 0,
        right: 3840,
        bottom: 2160,
    };
    let clipped = RECT {
        left: 3537,
        top: 1300,
        right: 3768,
        bottom: 1588,
    };
    assert!(task_view_island(&screen, false, 3840, 2160));
    assert!(!task_view_island(&screen, true, 3840, 2160));
    assert!(!task_view_island(&clipped, false, 3840, 2160));
    assert!(!task_view_island(&clipped, true, 3840, 2160));
    let cls: Vec<_> = "XamlExplorerHostIslandWindow".encode_utf16().collect();
    assert!(thumbnail(&cls, &clipped, 3768, 2160));
}

#[test]
fn only_adjacent_small_islands_are_previews() {
    let cls: Vec<_> = "XamlExplorerHostIslandWindow".encode_utf16().collect();
    let mut rect = RECT {
        left: 1660,
        top: 300,
        right: 1840,
        bottom: 570,
    };
    assert!(thumbnail(&cls, &rect, 1848, 1080));
    assert!(!thumbnail(&cls, &rect, 2180, 1080));
    rect.top = 0;
    rect.bottom = 1080;
    assert!(!thumbnail(&cls, &rect, 1848, 1080));
}

#[test]
#[ignore = "only on the synthetic monitor window station"]
fn taskbar_events() {
    assert!(space_platform::noninteractive_station());
    unsafe {
        let mut wc = zeroed::<WNDCLASSW>();
        wc.hInstance = GetModuleHandleW(null());
        wc.lpfnWndProc = Some(events::control_proc);
        wc.lpszClassName = windows_sys::w!("TaskListThumbnailWnd");
        let _class = WindowClass::register(&wc).unwrap();
        let create = |name, style, owner| {
            let win = Window::from_raw(CreateWindowExW(
                0,
                name,
                null(),
                style,
                20,
                20,
                240,
                180,
                owner,
                0,
                wc.hInstance,
                null(),
            ));
            assert_ne!(win.raw(), 0);
            win
        };
        let control = create(wc.lpszClassName, 0, HWND_MESSAGE);
        let popup = create(wc.lpszClassName, WS_POPUP, 0);
        wc.lpszClassName = windows_sys::w!("XamlExplorerHostIslandWindow");
        let _island_class = WindowClass::register(&wc).unwrap();
        let island = create(wc.lpszClassName, WS_POPUP, 0);
        // Mirror the live 3840 x 2160 Explorer host and 231 x 288 flyout,
        // including a nonzero origin to check conversion to screen pixels.
        let h = island.raw();
        assert_ne!(
            SetWindowPos(h, HWND_TOP, 10, 12, 3840, 2160, SWP_NOACTIVATE),
            0
        );
        let initial = shell_bounds(h).unwrap();
        assert_eq!(
            (initial.right - initial.left, initial.bottom - initial.top),
            (3840, 2160)
        );
        let region = space_platform::gdi::Object::from_raw(CreateRectRgn(3537, 1300, 3768, 1588));
        assert_ne!(SetWindowRgn(h, region.raw(), 0), 0);
        region.into_raw(); // Windows owns the region on success.
        let clipped = shell_bounds(h).unwrap();
        assert_eq!(
            (clipped.left, clipped.top, clipped.right, clipped.bottom),
            (3547, 1312, 3778, 1600)
        );
        assert!(!task_view_island(&clipped, false, 3840, 2160));
        assert!(thumbnail(class(h, &mut [0; 128]), &clipped, 3778, 2160));
        // Exercise the foreground path used when a media button takes focus.
        // Its clipped region may be absent for several refreshes during a track change.
        ShowWindow(h, SW_SHOWNOACTIVATE);
        for base in [1, 2] {
            let mut scene = Scene::default();
            scene.select(base, 0, Instant::now());
            let region =
                space_platform::gdi::Object::from_raw(CreateRectRgn(3537, 1300, 3768, 1588));
            assert_ne!(SetWindowRgn(h, region.raw(), 0), 0);
            region.into_raw();
            assert!(scene.keep_flyout(h, control.raw(), 3778, 2160));
            assert_ne!(SetWindowRgn(h, 0, 0), 0);
            for _ in 0..5 {
                assert!(scene.keep_flyout(h, control.raw(), 3778, 2160));
                assert_eq!((scene.current, scene.preview), (base, h));
                assert!(!scene.geometry.changed());
            }
            ShowWindow(h, SW_HIDE);
            assert!(!scene.keep_flyout(h, control.raw(), 3778, 2160));
            scene.select(base, 0, Instant::now());
            ShowWindow(h, SW_SHOWNOACTIVATE);
            assert!(!scene.keep_flyout(h, control.raw(), 3778, 2160));
        }
        ShowWindow(h, SW_HIDE);
        println!("PASS media foreground retains ordinary/maximized scene through clip reset and releases on hide");
        wc.lpszClassName = windows_sys::w!("SpaceMonitor.Test.Application");
        let _app_class = WindowClass::register(&wc).unwrap();
        let app = create(wc.lpszClassName, WS_OVERLAPPEDWINDOW, 0);
        let mut distinct = Appearance::default();
        distinct.modes[1] = ORIGINAL;
        distinct.modes[2] = 1;
        // Three ordinary windows on a private station. No hooks are installed
        // yet, so neither ShowWindow nor an incidental focus event can help.
        {
            let third = create(wc.lpszClassName, WS_OVERLAPPEDWINDOW, 0);
            let second = create(wc.lpszClassName, WS_OVERLAPPEDWINDOW, 0);
            let first = create(wc.lpszClassName, WS_OVERLAPPEDWINDOW, 0);
            for w in [&third, &second, &first] {
                SetWindowPos(
                    w.raw(),
                    HWND_TOP,
                    20,
                    20,
                    240,
                    180,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
            let mut scene = Scene::default();
            let mut schedule = events::Schedule::default();
            let t = Instant::now();
            scene.scan(GetCurrentProcessId(), 260, 0, &mut schedule);
            let probe = |s: &mut events::Schedule, scene: &Scene, ms| {
                let now = t + Duration::from_millis(ms);
                let next = s.deadline(now, t + RECHECK, Some(&scene.geometry));
                (next.duration_since(t).as_millis(), s.refresh(now))
            };
            assert_eq!(scene.current, 1);
            assert_ne!(GetForegroundWindow(), third.raw());
            assert_ne!(GetWindow(third.raw(), GW_HWNDPREV), 0);
            let mut same = distinct;
            same.modes[2] = ORIGINAL;
            // Replay thirty quiet seconds. A fast shape-only timeout stays
            // inside wait, even when the two brushes differ.
            for (config, checks) in [(same, 3), (distinct, 15)] {
                let mut s = events::Schedule::default();
                s.observed(t, &scene.geometry, config, false);
                let (mut now, mut beat) = (t, t + RECHECK);
                let (mut timeouts, mut drives) = (0, 0);
                while now < t + RECHECK * 3 {
                    let next = s.deadline(now, beat, Some(&scene.geometry));
                    if next <= now {
                        drives += 1;
                        assert_eq!(now, beat);
                        assert!(!s.refresh(now));
                        beat += RECHECK;
                    } else {
                        now = next;
                        timeouts += 1;
                    }
                }
                assert_eq!(s.deadline(now, beat, Some(&scene.geometry)), now);
                assert!(s.refresh(now));
                assert_eq!((timeouts, drives + 1), (checks, 3));
            }
            println!("PASS 30s replay: 3 maintenance rounds, 3 or 15 timeouts, 1 reconciliation");
            let mut idle = events::Schedule::default();
            idle.observed(t, &scene.geometry, same, false);
            assert_eq!(probe(&mut idle, &scene, 0), (10000, false));
            schedule.observed(t, &scene.geometry, distinct, false);
            assert_eq!(probe(&mut schedule, &scene, 0), (2000, false));
            assert_eq!(probe(&mut schedule, &scene, 2000), (4000, false));
            // Stale handles must not turn a hidden or iconic maximized
            // application into a reason for another enumeration.
            ShowWindow(third.raw(), SW_MAXIMIZE);
            ShowWindow(third.raw(), SW_HIDE);
            assert_ne!(IsZoomed(third.raw()), 0);
            assert_eq!(probe(&mut schedule, &scene, 4000), (6000, false));
            ShowWindow(third.raw(), SW_MINIMIZE);
            assert_ne!(IsIconic(third.raw()), 0);
            assert_eq!(probe(&mut schedule, &scene, 6000), (8000, false));
            ShowWindow(third.raw(), SW_MAXIMIZE);
            assert_eq!(probe(&mut schedule, &scene, 7999), (8000, false));
            assert_eq!(probe(&mut schedule, &scene, 8000), (8000, true));
            assert_eq!(probe(&mut idle, &scene, 8000), (10000, false));
            assert_eq!(probe(&mut idle, &scene, 10000), (10000, true));
            scene.scan(GetCurrentProcessId(), 260, 0, &mut schedule);
            assert_eq!(scene.current, 2);
            schedule.observed(t, &scene.geometry, distinct, false);
            ShowWindow(third.raw(), SW_RESTORE);
            assert_eq!(probe(&mut schedule, &scene, 2000), (2000, true));
            scene.scan(GetCurrentProcessId(), 260, 0, &mut schedule);
            assert_eq!(scene.current, 1);
            println!("PASS matching brushes share the 10s beat and ignore stale zoom hints");
            println!("PASS third nonforeground window without events or readout updates");
        }
        let watch = events::Watch::install(control.raw(), 0);
        assert!(!watch.needs_fallback(Appearance::default()));
        let (_tx, rx) = mpsc::channel();
        let wake = Wake::new().unwrap();
        let mut schedule = events::Schedule::default();
        let mut scene = Scene::default();
        let mut pump = |ms: u64| {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                assert!(schedule.wait(&rx, &wake, end, Some(&scene.geometry)));
                if schedule.refresh(Instant::now()) {
                    scene.scan(GetCurrentProcessId(), 260, 0, &mut schedule);
                    schedule.observed(Instant::now(), &scene.geometry, distinct, false);
                }
            }
            (scene.current, scene.preview, scene.scans)
        };
        // The private window station has no interactive foreground window.
        let show = |h| {
            assert_ne!(
                SetWindowPos(
                    h,
                    HWND_TOP,
                    20,
                    20,
                    240,
                    180,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE
                ),
                0
            )
        };
        show(app.raw());
        assert!(visible(app.raw()));
        let normal = pump(600);
        assert_eq!(normal.0, 1);
        // Off-screen helper windows can be destroyed before the callback runs.
        for _ in 0..8 {
            drop(create(wc.lpszClassName, WS_POPUP, 0));
        }
        let tool = create(wc.lpszClassName, WS_POPUP, 0);
        SetWindowLongW(
            tool.raw(),
            GWL_EXSTYLE,
            (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as i32,
        );
        show(tool.raw());
        ShowWindow(tool.raw(), SW_HIDE);
        SetWindowPos(app.raw(), HWND_TOP, 25, 30, 300, 190, SWP_NOACTIVATE);
        // Location-only bursts from a shell host must not schedule a scan.
        for _ in 0..32 {
            windows_sys::Win32::UI::Accessibility::NotifyWinEvent(
                EVENT_OBJECT_LOCATIONCHANGE,
                popup.raw(),
                OBJID_WINDOW,
                0,
            );
        }
        assert_eq!(normal, pump(1050), "idle window scans");
        ShowWindow(app.raw(), SW_MAXIMIZE);
        assert_eq!(pump(2150).0, 2);
        // Restoring a window under the same foreground can send only
        // LOCATIONCHANGE, so the appearance worker must catch it on its own.
        ShowWindow(app.raw(), SW_RESTORE);
        let back = pump(2150);
        assert_eq!(back.0, 1);
        assert_eq!(
            pump(500),
            back,
            "ordinary window must settle without polling"
        );
        ShowWindow(app.raw(), SW_MAXIMIZE);
        assert_eq!(pump(2150).0, 2);
        show(popup.raw());
        ShowWindow(app.raw(), SW_HIDE);
        let preview = pump(700);
        assert_eq!((preview.0, preview.1), (2, popup.raw()));
        assert_eq!(preview, pump(600));
        ShowWindow(popup.raw(), SW_HIDE);
        ShowWindow(app.raw(), SW_RESTORE);
        show(app.raw());
        let restored = pump(650);
        assert_eq!((restored.0, restored.1), (1, 0));
        ShowWindow(app.raw(), SW_MINIMIZE);
        assert_eq!(pump(800).0, 0);
        ShowWindow(app.raw(), SW_RESTORE);
        assert_eq!(pump(650).0, 1);
        drop(app);
        assert_eq!(pump(800).0, 0);

        // A synthetic reply window stands in for the DLL. A transition to
        // Original withdraws the lease and waits for the old brush to clear.
        let link = tool.raw();
        let mut session = Session {
            bar: 0,
            link,
            owner: GetCurrentProcessId(),
            watch,
            scene: Scene::default(),
            control,
            _class,
            last: 0,
            confirmed: Instant::now(),
        };
        let h = session.control.raw();
        // Use a private name, never the marker of a real taskbar tool.
        let name = format!(
            r"Local\SpaceTome.Appearance.{}",
            space_platform::random_id().unwrap()
        );
        let start = || {
            let (lock, exists) = space_platform::process::instance_lock(&name).unwrap();
            assert!(!exists);
            lock
        };
        let other = start();
        assert_eq!(session.exchange(0, 1, false, &name), Status::Conflict);
        assert_eq!(GetPropW(h, BEAT.as_ptr()), 0);
        assert_eq!(GetPropW(h, MODE.as_ptr()), 0);
        drop(other);
        assert_eq!(session.exchange(0, 1, true, &name), Status::Connecting);
        assert_eq!(GetPropW(h, MODE.as_ptr()), 1);
        SetPropW(link, APPLIED.as_ptr(), 1);
        SetPropW(link, PING.as_ptr(), GetTickCount() as isize);
        assert_eq!(session.exchange(0, 1, true, &name), Status::Active(0));
        let other = start();
        SetPropW(h, BEAT.as_ptr(), 42);
        assert_eq!(session.exchange(0, 1, true, &name), Status::Conflict);
        assert_eq!(GetPropW(h, BEAT.as_ptr()), 42);
        assert_eq!(
            session.exchange(1, ORIGINAL, true, &name),
            Status::Connecting
        );
        assert_eq!(GetPropW(h, MODE.as_ptr()), 0);
        assert_eq!(GetPropW(h, BEAT.as_ptr()), 0);
        RemovePropW(link, APPLIED.as_ptr());
        assert_eq!(
            session.exchange(1, ORIGINAL, true, &name),
            Status::Active(1)
        );
        SetPropW(
            link,
            PING.as_ptr(),
            GetTickCount().wrapping_sub(LEASE + 1) as isize,
        );
        assert_eq!(
            session.exchange(2, ORIGINAL, false, &name),
            Status::Active(2)
        );
        assert_eq!(GetPropW(h, BEAT.as_ptr()), 0);
        assert_eq!(session.exchange(0, 1, true, &name), Status::Conflict);
        drop(other);
        assert_eq!(session.exchange(0, 1, true, &name), Status::Connecting);
        assert_ne!(GetPropW(h, BEAT.as_ptr()), 0);
        assert_eq!(GetPropW(h, MODE.as_ptr()), 1);
        // Immediate restart. A plain renewal is cheap but a fresh paint
        // or a new scene decision must yield before publishing anything.
        let _again = start();
        SetPropW(link, PING.as_ptr(), GetTickCount() as isize);
        SetPropW(link, APPLIED.as_ptr(), 1);
        assert_eq!(session.exchange(0, 1, false, &name), Status::Active(0));
        SetPropW(h, BEAT.as_ptr(), 42);
        assert_eq!(session.exchange(2, 3, false, &name), Status::Conflict);
        assert_eq!(GetPropW(h, BEAT.as_ptr()), 42);
        assert_eq!(GetPropW(h, MODE.as_ptr()), 1);
        SetPropW(
            link,
            PING.as_ptr(),
            GetTickCount().wrapping_sub(LEASE + 1) as isize,
        );
        assert_eq!(session.exchange(0, 1, false, &name), Status::Conflict);
        assert_eq!(GetPropW(h, BEAT.as_ptr()), 42);
        drop(session);
        assert_eq!(IsWindow(h), 0);
        println!(
            "PASS appearance conflict: attach, scene review, renewal, expiry, restart, original"
        );
        // Both reconfiguration and stop must interrupt the long idle wait.
        let mut idle = events::Schedule::default();
        wake.signal();
        let before = Instant::now();
        assert!(idle.wait(&rx, &wake, before + RECHECK, None));
        assert!(before.elapsed() < Duration::from_secs(1));
        drop(_tx);
        wake.signal();
        assert!(!idle.wait(&rx, &wake, Instant::now() + RECHECK, None));
    }
}
