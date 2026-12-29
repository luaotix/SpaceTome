use super::*;
use crate::config::Readings;

fn centered() -> Bar {
    Bar {
        hwnd: 1,
        tray_hwnd: 2,
        left: 3768,
        top: 0,
        width: 72,
        height: 2160,
        start: 624,
        start_end: 693,
        tray: 1572,
        dpi: 144,
    }
}
fn aligned() -> Bar {
    Bar {
        start: 0,
        start_end: 83,
        ..centered()
    }
}
fn eight() -> Settings {
    Settings {
        order: vec![0, 1, 2, 3, 5, 6, 7, 8],
        size: 12,
        ..Settings::default()
    }
}

#[test]
fn original_gap_and_top_alignment() {
    let bar = centered();
    let four = bar.fit(Some(1485), &Settings::default()).unwrap();
    assert_eq!(
        four,
        Slot {
            x: 0,
            y: 1490,
            w: 72,
            h: 77,
            rows: 4,
            dpi: 144
        }
    );
    // Prior tray positions, including the original 144-DPI regression.
    for tray in [1524, 1476] {
        let s = Bar { tray, ..bar }
            .fit(Some(tray - 87), &Settings::default())
            .unwrap();
        assert_eq!(s.y + s.h, tray - 5);
        assert_eq!(s.h, 77);
    }
    let eight = eight();
    let slot = aligned().fit(Some(941), &eight).unwrap();
    assert_eq!(
        slot,
        Slot {
            x: 0,
            y: 1393,
            w: 72,
            h: 174,
            rows: 8,
            dpi: 144
        }
    );
    assert_eq!(slot.items(&eight.order, 0), eight.order);
    let five = Settings {
        order: vec![0, 1, 2, 3, 8],
        size: 10,
        ..Settings::default()
    };
    let other = aligned().fit(Some(941), &five).unwrap();
    assert_eq!(other.y + other.h, slot.y + slot.h);
    assert_eq!(other.rows, 5);
    let max = Settings {
        order: (0..super::super::config::N).collect(),
        ..eight
    };
    assert_eq!(
        aligned().fit(Some(941), &max).unwrap().rows,
        max.order.len()
    );
}

#[test]
fn overflow_stays_at_tray_and_only_explicit_top_can_go_above_start() {
    let mut c = eight();
    let bar = centered();
    let slot = bar.fit(Some(1485), &c).unwrap();
    assert_eq!(slot.y, 1490);
    assert_eq!(slot.rows, 4);
    assert_eq!(slot.items(&c.order, 0), [0, 1, 2, 3]);
    assert_eq!(slot.items(&c.order, 1), [5, 6, 7, 8]);
    assert_eq!(slot.items(&c.order, 2), [0, 1, 2, 3]);
    for edge in [None, Some(1572), Some(1590), Some(1560), Some(400)] {
        assert!(bar.fit(edge, &c).is_none());
    }
    c.place = 1;
    assert!(bar.fit(Some(1485), &c).is_none());
    assert_eq!(bar.fit(Some(1100), &c).unwrap().y, 1393);
    c.place = 2;
    let top = bar.fit(None, &c).unwrap();
    assert_eq!(top.y, 10);
    assert!(top.y + top.h < bar.start);
    assert!(aligned().fit(Some(941), &c).is_none());
    assert!(Bar {
        width: 3840,
        height: 72,
        ..bar
    }
    .fit(None, &c)
    .is_none());
}

#[test]
fn ordered_pages_never_overlap_confirmed_buttons_or_tray() {
    for dpi in [96, 120, 144, 192] {
        let bar = Bar {
            dpi,
            width: 48 * dpi / 96,
            ..centered()
        };
        for size in [7, 10, 12, 24] {
            for spacing in [0, 3, 10] {
                for gap in [0, 3, 9, 40] {
                    let padding = (gap * dpi + 48) / 96;
                    for n in 1..=super::super::config::N {
                        let c = Settings {
                            gap,
                            spacing,
                            size,
                            order: (0..n).rev().collect(),
                            ..Settings::default()
                        };
                        for free in [0, 5, 15, 19, 33, 52, 75, 77, 87, 124, 150, 174, 350, 650] {
                            let edge = bar.tray - free;
                            let Some(s) = bar.fit(Some(edge), &c) else {
                                continue;
                            };
                            assert_eq!(s.y + s.h, bar.tray - padding);
                            assert!(s.y >= edge + padding && s.x >= 0 && s.x + s.w <= bar.width);
                            assert!(s.rows > 0 && s.rows <= n);
                            assert!((0..s.pages(n))
                                .flat_map(|p| s.items(&c.order, p))
                                .eq(&c.order));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn popup_missing_buttons_and_late_measurements_do_not_change_anchor() {
    let t = Instant::now();
    let bar = centered();
    let mut cache = Stable::default();
    let sample = |at: Instant, edge| Some((Request { bar, at }, edge));
    let step = |ms| t + Duration::from_millis(ms);
    let first = Some(1485);
    assert_eq!(cache.update(t, bar, false, sample(t, first)), first);
    assert_eq!(
        cache.update(step(750), bar, false, sample(step(600), None)),
        first
    );
    assert_eq!(
        cache.update(step(1300), bar, false, sample(step(1100), Some(1570))),
        first
    );
    // The popup can outlive both the old three-second timeout and the normal read grace period.
    let moved_start = Bar {
        start: 621,
        start_end: 690,
        ..bar
    };
    assert_eq!(cache.update(step(1400), moved_start, true, None), first);
    for ms in [1500, 3500, 6000, 12500, 20000] {
        assert_eq!(
            cache.update(step(ms), bar, true, sample(step(ms), Some(1572))),
            first
        );
    }
    // Even two identical results obtained during a menu must be rejected.
    for ms in [20100, 20200] {
        assert_eq!(
            cache.update(step(ms), bar, false, sample(step(19900), Some(1572))),
            first
        );
    }
    assert_eq!(
        cache.update(step(20600), bar, false, sample(step(20300), first)),
        first
    );
    let changed = Some(1320);
    assert_eq!(
        cache.update(step(21600), bar, false, sample(step(21200), changed)),
        first
    );
    assert_eq!(
        cache.update(step(22600), bar, false, sample(step(22200), changed)),
        changed
    );
    // An actual invalidation starts the grace period. Mere silence is valid.
    assert_eq!(cache.update(step(23000), bar, false, None), changed);
    cache.last.as_mut().unwrap().2.invalidate(step(23100));
    assert_eq!(cache.update(step(30000), bar, false, None), None);
    assert_eq!(
        cache.update(step(30100), bar, false, sample(step(22600), first)),
        None
    );
    assert_eq!(
        cache.update(step(30500), bar, false, sample(step(30300), first)),
        first
    );
}

#[test]
fn stable_layout_waits_for_events_and_coalesces_a_burst() {
    let mut locator = Locator::new(false);
    let now = Instant::now();
    locator.requested = Some(aligned());
    locator.next = now + PROBE_INTERVAL;
    assert_eq!(locator.interval(false), DEGRADED);
    locator.subscribed(true, now);
    assert_eq!(locator.interval(false), Duration::from_secs(30));
    assert_eq!(locator.interval(true), DEGRADED);
    let bar = aligned();
    let sample = Some((Request { bar, at: now }, Some(941)));
    locator.stable.update(now, bar, false, sample);
    assert_eq!(
        locator
            .stable
            .update(now + PROBE_INTERVAL, bar, false, None),
        Some(941)
    );
    assert_eq!(locator.deadline(now), now + Duration::from_secs(2));
    let event = now + Duration::from_secs(30);
    locator.next = event + PROBE_INTERVAL;
    locator.recheck(event);
    locator.recheck(event + Duration::from_millis(80));
    assert_eq!(locator.deadline(event), event + Duration::from_millis(150));
    locator.recheck(event + Duration::from_secs(5));
    assert_eq!(
        locator
            .stable
            .update(event + HOLD + Duration::from_millis(1), bar, false, None),
        None
    );
    locator.next = event + PROBE_INTERVAL;
    locator.subscribed(false, event);
    assert_eq!(locator.next, event + DEGRADED);
    locator.reset();
    assert_eq!(locator.deadline(now), now + Duration::from_secs(2));
}

#[test]
fn stale_results_cannot_attach_to_another_explorer_or_screen() {
    let t = Instant::now();
    let bar = aligned();
    let sample = Some((Request { bar, at: t }, Some(941)));
    for other in [
        Bar { hwnd: 22, ..bar },
        Bar {
            tray_hwnd: 45,
            ..bar
        },
        Bar { dpi: 96, ..bar },
        Bar { left: -1440, ..bar },
        Bar { tray: 1350, ..bar },
    ] {
        let mut cache = Stable::default();
        assert_eq!(cache.update(t, bar, false, sample), Some(941));
        assert_eq!(cache.update(t, other, false, sample), None);
        assert_eq!(cache.update(t, other, true, sample), None);
    }
}

#[test]
#[ignore = "Read-only geometry probe for an interactive, vertical taskbar"]
fn desktop_layout() {
    use windows_sys::Win32::UI::HiDpi::*;
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        assert!(super::super::interactive());
        let mut locator = Locator::new(false);
        let t = Instant::now();
        let five = Settings {
            order: vec![0, 1, 2, 3, 8],
            size: 10,
            ..Settings::default()
        };
        let all = Settings {
            order: (0..super::super::config::N).collect(),
            ..eight()
        };
        for c in [five, eight(), all] {
            let (hwnd, slot) = loop {
                if let Some(pos) = locator.position(&c) {
                    break pos;
                }
                assert!(
                    t.elapsed() < Duration::from_secs(5),
                    "no confirmed tray space"
                );
                std::thread::sleep(Duration::from_millis(100));
            };
            let (bar, edge, _) = locator.stable.last.unwrap();
            assert_eq!(hwnd, bar.hwnd);
            let pad = (c.gap * bar.dpi + 48) / 96;
            assert_eq!(slot.y + slot.h, bar.tray - pad);
            assert!(slot.y >= edge + pad);
            println!(
                "dpi {} buttons end {edge} tray {} free {} items {} size {} slot {slot:?} pages {}",
                bar.dpi,
                bar.tray,
                bar.tray - edge,
                c.order.len(),
                c.size,
                slot.pages(c.order.len())
            );
        }
    }
}

#[test]
fn reserve_before_the_twelfth_button_and_release_with_room_for_another() {
    let mut c = Settings {
        size: 12,
        spacing: 2,
        gap: 3,
        place: 0,
        auto_space: true,
        order: (0..6).collect(),
        ..Settings::default()
    };
    let eleven = Bar {
        start: 683,
        start_end: 750,
        tray: 1620,
        ..centered()
    };
    let twelve = Bar {
        start: 650,
        start_end: 717,
        ..eleven
    };
    assert_eq!(eleven.height_for(6, 1, &c), 131);
    assert_eq!(twelve.fit(Some(1510), &c).unwrap().rows, 4);
    assert_eq!(eleven.target(1477, 1620, 0, &c), 56);
    assert_eq!(twelve.target(1510, 1620, 0, &c), 56);
    let held = Bar {
        tray: 1564,
        ..eleven
    };
    let shifted = Bar {
        start: 617,
        start_end: 686,
        ..held
    };
    let ten = Bar {
        start: 716,
        start_end: 784,
        ..held
    };
    for (b, edge) in [(held, 1477), (shifted, 1478), (held, 1477)] {
        assert_eq!(b.target(edge, 1620, 56, &c), 56);
        assert_eq!(Bar { tray: 1620, ..b }.fit(Some(edge), &c).unwrap().rows, 6);
    }
    assert_eq!(ten.target(1444, 1620, 56, &c), 0);
    assert_eq!(Bar { tray: 1620, ..ten }.target(1444, 1620, 0, &c), 0);
    c.order.truncate(4);
    assert_eq!(held.target(1477, 1620, 56, &c), 0);
    c.order.extend([4, 5]);
    c.spacing += 1;
    assert_eq!(held.target(1477, 1620, 56, &c), 65);
    c.auto_space = false;
    assert_eq!(held.target(1477, 1620, 56, &c), 0);
}

#[test]
fn bridge_only_known_reflows_until_the_first_reply() {
    let mut loc = Locator::new(false);
    loc.spacing = Spacing::Applied(56);
    let now = Instant::now();
    let c = Settings {
        order: (0..6).collect(),
        size: 12,
        spacing: 2,
        gap: 3,
        ..Settings::default()
    };
    let old = Bar {
        start: 683,
        start_end: 750,
        tray: 1564,
        ..centered()
    };
    let new = Bar {
        start: 617,
        start_end: 686,
        ..old
    };
    loc.anchor = Some(Anchor {
        bar: old,
        icons: 1620,
        moving_to: None,
    });
    let last = Some((old, 1477, ValidUntil::confirmed(now)));
    assert_eq!(
        loc.reserved_edge(now, new, 1620, None, last, &c),
        Some(1477)
    );
    // A second notification can restart measurement after 150ms.
    assert_eq!(
        loc.reserved_edge(now + Duration::from_millis(190), new, 1620, None, None, &c),
        Some(1477)
    );
    assert_eq!(
        loc.reserved_edge(now + REFLOW, new, 1620, None, None, &c),
        None
    );
    assert_eq!(
        loc.reserved_edge(now, new, 1620, None, last, &c),
        Some(1477)
    );
    assert_eq!(
        loc.reserved_edge(now, new, 1620, Some(1510), None, &c),
        Some(1510)
    );
    assert!(loc.reflow.is_none());
    for changed in [
        Bar { dpi: 120, ..new },
        Bar { tray: 1560, ..new },
        Bar { hwnd: 9, ..new },
    ] {
        assert_eq!(loc.reserved_edge(now, changed, 1620, None, last, &c), None);
    }
    loc.spacing = Spacing::Idle;
    // With no confirmed margin the projected edge cannot fit six.
    assert_eq!(loc.reserved_edge(now, new, 1620, None, last, &c), None);
    let natural = Bar { tray: 1620, ..old };
    loc.anchor = Some(Anchor {
        bar: old,
        icons: 1620,
        moving_to: Some((1620, now + REPLY_LIMIT)),
    });
    assert_eq!(
        loc.reserved_edge(now, natural, 1620, None, last, &c),
        Some(1477)
    );
    assert_eq!(
        loc.reserved_edge(now + REPLY_LIMIT, natural, 1620, None, last, &c),
        None
    );
    let ten = Bar {
        start: 716,
        start_end: 784,
        ..natural
    };
    loc.anchor = Some(Anchor {
        bar: ten,
        icons: 1620,
        moving_to: None,
    });
    let prev = Some((ten, 1444, ValidUntil::confirmed(now)));
    assert_eq!(
        loc.reserved_edge(now, natural, 1620, None, prev, &c),
        Some(1477)
    );
    loc.spacing = Spacing::Adjusting;
    loc.anchor = Some(Anchor {
        bar: natural,
        icons: 1620,
        moving_to: Some((1564, now + REPLY_LIMIT)),
    });
    let prev = Some((natural, 1477, ValidUntil::confirmed(now)));
    assert_eq!(
        loc.reserved_edge(now, old, 1620, None, prev, &c),
        Some(1477)
    );
    assert_eq!(
        loc.reserved_edge(now, Bar { tray: 1560, ..old }, 1620, None, prev, &c),
        None
    );
}

#[test]
fn requests_only_the_shortfall_and_releases_unused_pixels() {
    let bar = centered();
    let mut c = eight();
    let edge = 1485;
    assert_eq!(bar.target(edge, 1572, 0, &c), 74);
    let moved = Bar {
        tray: 1498,
        start: 550,
        start_end: 619,
        ..bar
    };
    assert_eq!(moved.target(1412, 1572, 74, &c), 74);
    c.order.truncate(4);
    assert_eq!(moved.target(1412, 1572, 74, &c), 0);
    assert_eq!(bar.target(edge, 1572, 0, &c), 0);
    assert_eq!(aligned().target(edge, 1572, 0, &eight()), 0);
    c = eight();
    c.auto_space = false;
    assert_eq!(bar.target(edge, 1572, 0, &c), 0);
    assert_eq!(bar.target(1590, 1572, 0, &eight()), 0);
}
#[test]
fn remeasures_partial_displacement_and_respects_top_clearance() {
    let bar = centered();
    let c = eight();
    let partial = Bar {
        tray: 1498,
        start: 558,
        start_end: 627,
        ..bar
    };
    assert_eq!(partial.target(1420, 1572, 74, &c), 83);
    for dpi in [96, 120, 144, 168, 192, 240] {
        for start in [0, 1, 16, 88, 624] {
            let b = Bar {
                start,
                start_end: start + 69,
                dpi,
                width: dpi / 2,
                ..bar
            };
            for free in 0..=300 {
                let need = b.target(b.tray - free, b.tray, 0, &c);
                assert!((0..=(start - 1).max(0).min(360)).contains(&need));
                if need == 0 {
                    continue;
                }
                let after = Bar {
                    start: start - need,
                    start_end: b.start_end - need,
                    tray: b.tray - need,
                    ..b
                };
                let next = after.target(b.tray - free - need, b.tray, need, &c);
                assert_eq!(next, need, "dpi {dpi}, start {start}, free {free}");
            }
        }
    }
}

#[test]
#[ignore = "Right taskbar only, requires explicit live validation"]
fn live_space() {
    use windows_sys::Win32::UI::HiDpi::*;
    assert_eq!(std::env::var("SPACE_TRAY_PROBE").as_deref(), Ok("1"));
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        assert!(super::super::interactive());
        let initial = Bar::read().unwrap();
        let mut locator = Locator::new(true);
        for n in [4, 8, 13, 4] {
            let mut c = eight();
            c.order = (0..n).collect();
            let mut prev = None;
            let mut hits = 0;
            let t = Instant::now();
            loop {
                assert!(t.elapsed() < Duration::from_secs(18), "no convergence");
                let slot = locator.position(&c).map(|p| p.1);
                let px = locator.space.pixels();
                let info = (px, slot);
                if prev != Some(info) {
                    println!("items {n}, margin {px}, slot {slot:?}");
                    prev = Some(info);
                    hits = 0;
                }
                if let Some(s) = slot {
                    if s.rows == n && (n != 4 || px == 0) && (n != 13 || px > 0) {
                        hits += 1;
                        if hits >= 10 {
                            let (bar, edge, _) = locator.stable.last.unwrap();
                            let pad = (c.gap * bar.dpi + 48) / 96;
                            assert!(s.y >= edge + pad);
                            assert_eq!(s.y + s.h, initial.tray - pad);
                            break;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(160));
            }
        }
        locator.reset();
        std::thread::sleep(Duration::from_millis(850));
        assert_eq!(Bar::read().unwrap().tray, initial.tray);
    }
}

#[test]
#[ignore = "Only via monitor_station.py in a private station"]
fn popup_and_overlay() {
    assert!(space_platform::noninteractive_station());
    assert!(std::path::Path::new("station-ok").is_file());
    unsafe { exercise_overlay() }
}

// No WM_TIMER is dispatched here. Events travel through the real WinEvent
// hooks, the thread queue and the same handler used by the SpaceMonitor pump.
unsafe fn check_bar_events(view: &mut super::super::Display, bar: HWND, flags: u32) {
    use super::super::BAR_RAISED;
    use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
    let hwnd = view.hwnd;
    let tray = space_platform::window::Window::from_raw(CreateWindowExW(
        0,
        wide("STATIC").as_ptr(),
        null(),
        WS_CHILD,
        0,
        0,
        4,
        4,
        bar,
        0,
        0,
        null(),
    ));
    assert_ne!(tray.raw(), 0);
    {
        let mut watch = Watch::default();
        watch.attach(bar);
        assert!(watch.tracks_layout());
        for (event, source, expected) in [
            (EVENT_OBJECT_LOCATIONCHANGE, hwnd, (false, false)),
            (EVENT_OBJECT_REORDER, bar, (false, true)),
            (EVENT_OBJECT_LOCATIONCHANGE, tray.raw(), (false, true)),
            (EVENT_SYSTEM_FOREGROUND, bar, (true, false)),
            (EVENT_SYSTEM_MOVESIZEEND, hwnd, (true, false)),
        ] {
            let mut msg = zeroed::<MSG>();
            // Foreground also posts BAR_RAISED. Leaving it at the head of
            // the queue prevents PM_NOREMOVE from delivering the next event.
            while PeekMessageW(&mut msg, 0, BAR_RAISED, BAR_RAISED, PM_REMOVE) != 0 {}
            watch.take();
            NotifyWinEvent(event, source, OBJID_WINDOW, 0);
            let at = Instant::now();
            let received = loop {
                PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);
                let signals = watch.take();
                if signals != (false, false) || at.elapsed() > Duration::from_millis(250) {
                    break signals;
                }
                std::thread::sleep(Duration::from_millis(2));
            };
            assert_eq!(received, expected, "event {event}");
            assert_eq!(watch.take(), (false, false));
        }
        println!(
            "PASS shell geometry, tray child, foreground, move-end and ignored overlay movement"
        );
    }
    assert_eq!(view.events.len(), 2);
    let mut msg = zeroed::<MSG>();
    while PeekMessageW(&mut msg, 0, BAR_RAISED, BAR_RAISED, PM_REMOVE) != 0 {}
    for (event, source) in [
        (EVENT_SYSTEM_FOREGROUND, bar),
        (EVENT_SYSTEM_CAPTURESTART, tray.raw()),
    ] {
        assert_ne!(SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, flags), 0);
        assert_eq!(GetWindow(bar, GW_HWNDNEXT), hwnd);
        // Even on the same thread, a top-level window outside the bar is irrelevant.
        let wake = |source: HWND| {
            let mut msg = zeroed::<MSG>();
            NotifyWinEvent(event, source, OBJID_WINDOW, 0);
            let start = Instant::now();
            while PeekMessageW(&mut msg, 0, BAR_RAISED, BAR_RAISED, PM_REMOVE) == 0 {
                assert!(
                    start.elapsed() < Duration::from_secs(2),
                    "missing event {event}"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(msg.wParam as HWND, source);
            msg
        };
        assert!(view.handle_bar_event(&wake(hwnd)));
        assert_eq!(GetWindow(bar, GW_HWNDNEXT), hwnd);
        let start = Instant::now();
        assert!(view.handle_bar_event(&wake(source)));
        assert_eq!(GetWindow(hwnd, GW_HWNDNEXT), bar);
        println!(
            "PASS event {event} restored Z order without timer in {:?}",
            start.elapsed()
        );
    }
    // NotifyWinEvent associates these events with the HWND's owning thread.
    // Use a second real child of the bar: both pass the geometry filter,
    // but the subscriptions scoped to the owner must ignore the other one.
    let (ready, child) = std::sync::mpsc::channel();
    let (done, stop) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || {
        let other = space_platform::window::Window::from_raw(CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            WS_CHILD,
            0,
            0,
            4,
            4,
            bar,
            0,
            0,
            null(),
        ));
        ready.send(other.raw()).unwrap();
        let _ = stop.recv_timeout(Duration::from_secs(5));
    });
    let mut msg = zeroed::<MSG>();
    // Dispatch synchronous parent notifications during creation and destruction.
    let start = Instant::now();
    let other = loop {
        PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);
        if let Ok(h) = child.try_recv() {
            break h;
        }
        assert!(start.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_ne!(IsChild(bar, other), 0);
    assert_ne!(
        GetWindowThreadProcessId(bar, std::ptr::null_mut()),
        GetWindowThreadProcessId(other, std::ptr::null_mut())
    );
    let observe = |watch: &Watch, target: HWND| {
        let mut msg = zeroed::<MSG>();
        while PeekMessageW(&mut msg, 0, BAR_RAISED, BAR_RAISED, PM_REMOVE) != 0 {}
        watch.take();
        NotifyWinEvent(EVENT_OBJECT_LOCATIONCHANGE, target, OBJID_WINDOW, 0);
        NotifyWinEvent(EVENT_SYSTEM_FOREGROUND, target, OBJID_WINDOW, 0);
        // Keep pumping even after the first callback. Each negative assertion
        // below has a positive control for delivery of the same foreground event.
        let mut raised = 0;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(250) {
            PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);
            while PeekMessageW(&mut msg, 0, BAR_RAISED, BAR_RAISED, PM_REMOVE) != 0 {
                assert_eq!(msg.wParam as HWND, target);
                raised += 1;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        (watch.take(), raised)
    };
    let mut watch = Watch::default();
    watch.attach(bar);
    assert_eq!(observe(&watch, tray.raw()), ((true, true), 1));
    assert_eq!(observe(&watch, other), ((true, false), 0));
    watch.attach(0);
    assert!(!watch.tracks_layout());
    assert_eq!(observe(&watch, tray.raw()), ((false, false), 1));
    watch.attach(bar);
    view.events.clear();
    assert_eq!(observe(&watch, tray.raw()), ((true, true), 0));
    drop(watch);
    drop(done);
    while !worker.is_finished() {
        PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);
        std::thread::sleep(Duration::from_millis(1));
    }
    worker.join().unwrap();
    println!("PASS WinEvent global, owner thread, detach and reattach");

    // Simulate failed subscriptions. The normal periodic path must still work.
    assert_ne!(SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, flags), 0);
    assert_eq!(GetWindow(bar, GW_HWNDNEXT), hwnd);
    NotifyWinEvent(EVENT_SYSTEM_FOREGROUND, bar, OBJID_WINDOW, 0);
    assert_eq!(
        PeekMessageW(&mut msg, 0, BAR_RAISED, BAR_RAISED, PM_REMOVE),
        0
    );
    view.maintain();
    assert_eq!(GetWindow(hwnd, GW_HWNDNEXT), bar);
    println!("PASS periodic readout repair with subscriptions removed");
}

// A real topmost popup, with an explicit foreground candidate because
// foreground activation isn't available on a noninteractive window station.
unsafe fn check_readout_restore(view: &mut super::super::Display, bar: HWND, flags: u32) {
    use crate::config::DisplayMode;
    let text = view.hwnd;
    let mut locator = Locator::new(false);
    locator.mode = DisplayMode::Visible;
    let helper = |style| {
        let window = space_platform::window::Window::from_raw(CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP | style,
            20,
            20,
            100,
            100,
            0,
            0,
            0,
            null(),
        ));
        assert_ne!(window.raw(), 0);
        window
    };
    ShowWindow(text, SW_HIDE);
    assert_eq!(
        view.status(&locator, 1).mode,
        DisplayMode::WindowUnavailable
    );
    assert_ne!(SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, flags), 0);
    let hidden = helper(0);
    let popup = helper(WS_VISIBLE);
    assert_eq!(GetWindow(bar, GW_HWNDPREV), hidden.raw());
    assert_eq!(GetWindow(hidden.raw(), GW_HWNDPREV), popup.raw());
    view.maintain_for(0);
    assert_eq!(view.status(&locator, 1).mode, DisplayMode::Visible);
    assert_eq!(GetWindow(popup.raw(), GW_HWNDNEXT), text);
    assert_eq!(GetWindow(text, GW_HWNDNEXT), hidden.raw());
    // Deterministically lose the chosen reference between lookup and use.
    let stale = popup.raw();
    drop(popup);
    assert_eq!(IsWindow(stale), 0);
    ShowWindow(text, SW_HIDE);
    let (_, slot) = view.anchor.unwrap();
    assert_eq!(
        SetWindowPos(text, stale, 0, 0, 0, 0, flags | SWP_SHOWWINDOW),
        0
    );
    assert_eq!(
        view.status(&locator, 1).mode,
        DisplayMode::WindowUnavailable
    );
    view.place(Some(stale), 0, 0, slot, flags | SWP_SHOWWINDOW);
    assert_eq!(view.status(&locator, 1).mode, DisplayMode::Visible);
    drop(hidden);
    view.maintain_for(0);
    assert_eq!(GetWindow(text, GW_HWNDNEXT), bar);
    println!("PASS readout visibility, hidden neighbor, popup order and lost insertion reference");
}

unsafe fn check_overlap(view: &mut super::super::Display, bar: HWND, flags: u32) {
    use windows_sys::Win32::Graphics::Gdi::*;
    let text = view.hwnd;
    let mut area = zeroed::<RECT>();
    assert_ne!(GetWindowRect(text, &mut area), 0);
    let popup = space_platform::window::Window::from_raw(CreateWindowExW(
        WS_EX_NOACTIVATE | WS_EX_TOPMOST,
        wide("STATIC").as_ptr(),
        null(),
        WS_POPUP | WS_VISIBLE,
        area.left - 120,
        area.top,
        123,
        area.bottom - area.top,
        0,
        0,
        0,
        null(),
    ));
    let app = popup.raw();
    assert_ne!(app, 0);
    let visible = || GetWindowLongW(text, GWL_STYLE) as u32 & WS_VISIBLE != 0;
    let layered = || {
        assert!(visible());
        assert_eq!(GetWindow(app, GW_HWNDNEXT), text);
        assert_eq!(GetWindow(text, GW_HWNDNEXT), bar);
        let mut r = zeroed::<RECT>();
        assert_ne!(GetWindowRect(text, &mut r), 0);
        assert_eq!(
            (r.left, r.top, r.right, r.bottom),
            (area.left, area.top, area.right, area.bottom)
        );
    };
    for overlap in [3, (area.right - area.left) / 2, area.right - area.left] {
        // Explorer has risen over the text but is still below the popup.
        assert_ne!(SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, flags), 0);
        assert_ne!(
            SetWindowPos(
                app,
                HWND_TOPMOST,
                area.left - 120,
                area.top,
                120 + overlap,
                area.bottom - area.top,
                SWP_NOACTIVATE
            ),
            0
        );
        assert_eq!(GetWindow(app, GW_HWNDNEXT), bar);
        view.maintain_for(app);
        layered();
        // Exercise promotion from the normal band with a topmost popup present.
        assert_ne!(SetWindowPos(text, HWND_NOTOPMOST, 0, 0, 0, 0, flags), 0);
        view.maintain_for(app);
        assert_ne!(GetWindowLongW(text, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
        layered();
        assert_ne!(
            SetWindowPos(
                text,
                0,
                area.left + 4,
                area.top,
                0,
                0,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE
            ),
            0
        );
        view.maintain_for(app);
        layered();
        println!("PASS popup overlap {overlap}px, order popup > text > bar after repair and move");
    }
    let mut info = zeroed::<MONITORINFO>();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    assert_ne!(
        GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTONULL), &mut info),
        0
    );
    let screen = info.rcMonitor;
    let width = screen.right - screen.left;
    let height = screen.bottom - screen.top;
    let size = |x, w| {
        assert_ne!(
            SetWindowPos(app, HWND_TOPMOST, x, screen.top, w, height, SWP_NOACTIVATE),
            0
        )
    };
    size(screen.left, width - 1);
    view.maintain_for(app);
    layered();
    size(screen.right, width);
    view.maintain_for(app);
    layered();
    let mut locator = Locator::new(false);
    locator.mode = crate::config::DisplayMode::Rotating;
    assert_eq!(
        view.status(&locator, 1).mode,
        crate::config::DisplayMode::Rotating
    );
    // The taskbar hosts a clipped media flyout in a monitor-sized XAML
    // window. Both maintenance and painting must keep the numbers visible.
    {
        let mut wc = zeroed::<WNDCLASSW>();
        wc.hInstance = super::super::GetModuleHandleW(null());
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.lpszClassName = windows_sys::w!("XamlExplorerHostIslandWindow");
        let _class = space_platform::window::WindowClass::register(&wc).unwrap();
        let host = space_platform::window::Window::from_raw(CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            wc.lpszClassName,
            null(),
            WS_POPUP | WS_VISIBLE,
            screen.left,
            screen.top,
            width,
            height,
            0,
            0,
            wc.hInstance,
            null(),
        ));
        let h = host.raw();
        assert_ne!(h, 0);
        let mut client = zeroed::<RECT>();
        assert_ne!(GetClientRect(h, &mut client), 0);
        assert_eq!((client.right, client.bottom), (width, height));
        let region =
            space_platform::gdi::Object::from_raw(CreateRectRgn(width - 303, 40, width - 72, 328));
        assert_ne!(region.raw(), 0);
        assert_ne!(SetWindowRgn(h, region.raw(), 0), 0);
        region.into_raw();
        let frames = view.frames;
        let slot = view.anchor.unwrap().1;
        let c = eight();
        for frame in 0..5 {
            // Keep painting while Explorer clears and then reapplies its clip.
            if frame == 1 {
                assert_ne!(SetWindowRgn(h, 0, 0), 0);
            } else if frame == 3 {
                let clip = space_platform::gdi::Object::from_raw(CreateRectRgn(
                    width - 303,
                    40,
                    width - 72,
                    328,
                ));
                assert_ne!(SetWindowRgn(h, clip.raw(), 0), 0);
                clip.into_raw();
            }
            view.maintain_for(h);
            assert!(visible(), "taskbar preview hid the readout");
            view.render_for(
                || {
                    let mut v = super::super::config::Live::default().display(&c);
                    v[c.order[0]] = format!("{frame} KB/s");
                    v
                },
                &c,
                bar,
                slot,
                0,
                h,
            );
            assert!(visible() && !view.deferred);
        }
        assert_eq!(view.frames, frames + 5);
        // Explorer can briefly clear the clip while switching tracks.
        assert_ne!(SetWindowRgn(h, 0, 0), 0);
        view.maintain_for(h);
        assert!(visible());
        println!(
            "PASS full-size taskbar preview host: five live frames, visible during clip reset"
        );
    }
    size(screen.left, width);
    view.maintain_for(app);
    assert_eq!(
        view.status(&locator, 1).mode,
        crate::config::DisplayMode::Fullscreen
    );
    assert!(!visible());
    view.maintain_for(app);
    assert!(!visible());
    let frames = view.frames;
    let slot = view.anchor.unwrap().1;
    let c = eight();
    let values = super::super::config::Live::default().display(&c);
    for _ in 0..5 {
        view.render_for(
            || panic!("formatting while fullscreen"),
            &c,
            bar,
            slot,
            0,
            app,
        );
    }
    assert_eq!(view.frames, frames);
    size(screen.left, width - 1);
    view.maintain_for(app);
    assert!(!visible());
    view.render_for(|| values, &c, bar, slot, 0, app);
    assert_eq!(view.frames, frames + 1);
    layered();
    println!("PASS skipped five fullscreen frames, repainted before showing");
    ShowWindow(app, SW_HIDE);
    view.maintain_for(0);
    assert_eq!(
        view.status(&locator, 1).mode,
        crate::config::DisplayMode::Rotating
    );
    assert!(visible());
    println!("PASS full monitor hides, one pixel short and offset do not, restore under popup");
}

unsafe fn exercise_overlay() {
    use windows_sys::Win32::UI::HiDpi::*;
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let mut settings = eight();
    let live = super::super::config::Live::default();
    use super::super::Display;
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    assert!(!super::super::interactive());
    let _class = Display::register().unwrap();
    let parent = space_platform::window::Window::from_raw(CreateWindowExW(
        WS_EX_NOACTIVATE,
        wide("STATIC").as_ptr(),
        null(),
        WS_POPUP | WS_VISIBLE,
        0,
        0,
        72,
        2160,
        0,
        0,
        0,
        null(),
    ));
    assert_ne!(parent.raw(), 0);
    ShowWindow(parent.raw(), SW_SHOWNOACTIVATE);
    let parent_id = parent.raw();
    let owner = parent_id;
    assert_ne!(GetWindowLongW(parent_id, GWL_STYLE) as u32 & WS_VISIBLE, 0);
    let mut view = Display::default();
    settings.ink = 0;
    let values = live.display(&settings);
    let at = Instant::now();
    let bar = Bar {
        hwnd: parent.raw(),
        ..aligned()
    };
    let mut stable = Stable::default();
    let edge = stable.update(at, bar, false, Some((Request { bar, at }, Some(941))));
    let target = bar.fit(edge, &settings).unwrap();
    view.refresh(
        || values.clone(),
        &settings,
        Some((parent.raw(), target)),
        0,
    );
    let hwnd = view.hwnd;
    assert_ne!(hwnd, 0);
    let mut stress = values.clone();
    for v in &mut stress {
        *v = "123.4 MB/s".to_owned();
    }
    let start = Instant::now();
    let mut timings = Vec::new();
    let mut warmed = 0;
    let before = view.frames;
    for i in 0..12 {
        // A value not shown on the taskbar still changes in the source.
        stress[4] = format!("hidden {i}");
        let begin = Instant::now();
        view.refresh(
            || stress.clone(),
            &settings,
            Some((parent.raw(), target)),
            0,
        );
        timings.push(begin.elapsed());
        if timings.len() == 1 {
            warmed = super::super::paint::FONTS.load(std::sync::atomic::Ordering::Relaxed);
        }
    }
    assert_eq!(
        warmed,
        super::super::paint::FONTS.load(std::sync::atomic::Ordering::Relaxed)
    );
    assert_eq!(view.frames - before, 1);
    println!("PASS 12 samples, 11 unchanged visible frames skipped");
    timings.sort();
    println!(
        "12 synthetic samples: {:?}, median {:?}, GDI fonts {}",
        start.elapsed(),
        timings[6],
        super::super::paint::FONTS.load(std::sync::atomic::Ordering::Relaxed)
    );
    view.refresh(
        || values.clone(),
        &settings,
        Some((parent.raw(), target)),
        0,
    );
    let mut origin = zeroed::<POINT>();
    assert_ne!(ClientToScreen(parent.raw(), &mut origin), 0);
    let matches_position = move |slot: Slot| {
        let mut r = zeroed::<RECT>();
        // On an invisible station IsWindowVisible also checks the hidden desktop.
        // Inspect top-level tool-window styles and the actual composed bounds.
        GetWindowRect(hwnd, &mut r) != 0
            && GetParent(hwnd) == 0
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD == 0
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW == 0
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0
            && r.left == origin.x + slot.x
            && r.top == origin.y + slot.y
            && r.bottom == origin.y + slot.y + slot.h
            && r.right - r.left == slot.w
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0
    };
    assert!(matches_position(target));
    let c = settings.clone();
    let check = std::thread::spawn(move || {
        // The tray menu is hosted by SpaceTome. A separate thread
        // owns the real taskbar, and does not run this modal loop.
        let other_bar = space_platform::window::Window::from_raw(CreateWindowExW(
            WS_EX_NOACTIVATE,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            72,
            2160,
            0,
            0,
            0,
            null(),
        ));
        let mut separate = 0;
        let start = Instant::now();
        let mut observed = 0;
        let mut stayed = true;
        while start.elapsed() < Duration::from_secs(4) && observed < 4 {
            std::thread::sleep(Duration::from_millis(40));
            if buttons::menu_open(owner) {
                let mut rect = zeroed::<RECT>();
                stayed &=
                    GetWindowRect(hwnd, &mut rect) != 0 && buttons::color_menu_open(owner, rect);
                let popup = FindWindowW(wide("#32768").as_ptr(), null());
                let mut menu = zeroed::<RECT>();
                if other_bar.raw() != 0
                    && GetWindowRect(popup, &mut menu) != 0
                    && GetWindowThreadProcessId(other_bar.raw(), std::ptr::null_mut())
                        != GetWindowThreadProcessId(popup, std::ptr::null_mut())
                {
                    let beside = RECT {
                        left: menu.right,
                        right: menu.right + 72,
                        top: menu.top,
                        bottom: menu.top + 99,
                    };
                    if buttons::color_menu_open(other_bar.raw(), beside) {
                        separate += 1;
                    }
                }
                let now = Instant::now();
                let bad = Some((Request { bar, at: now }, Some(bar.tray)));
                let edge = stable.update(now, bar, true, bad);
                stayed &= bar.fit(edge, &c) == Some(target) && matches_position(target);
                observed += 1;
            }
        }
        PostMessageW(owner, WM_CANCELMODE, 0, 0);
        (observed, stayed, separate)
    });
    let menu = space_platform::window::Menu::popup();
    assert_ne!(menu.raw(), 0);
    AppendMenuW(menu.raw(), MF_STRING, 1, wide("SpaceTome").as_ptr());
    TrackPopupMenu(
        menu.raw(),
        TPM_RETURNCMD | TPM_NONOTIFY,
        1,
        1,
        0,
        owner,
        null(),
    );
    assert_eq!(check.join().unwrap(), (4, true, 4));
    assert!(!buttons::menu_open(owner));
    let mut area = zeroed::<RECT>();
    assert_ne!(GetWindowRect(hwnd, &mut area), 0);
    assert!(!buttons::color_menu_open(owner, area));
    println!("PASS menu guard for shell and separate tray-owner threads, released after closing");
    assert!(matches_position(target));
    // Same screen rectangle, wrong Z order. Reproduce both a lost
    // topmost flag and another topmost bar moving in front of the text.
    let z_only = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    assert_ne!(SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, z_only), 0);
    assert!(matches_position(target));
    assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
    view.maintain();
    assert_ne!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
    check_bar_events(&mut view, parent_id, z_only);
    check_readout_restore(&mut view, parent_id, z_only);
    check_overlap(&mut view, parent_id, z_only);
    assert!(matches_position(target));
    // An external layout pass can move the window even if the saved slot is unchanged.
    assert_ne!(
        SetWindowPos(
            hwnd,
            0,
            0,
            10,
            0,
            0,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE
        ),
        0
    );
    assert!(!matches_position(target));
    view.maintain();
    assert!(matches_position(target));
    let shifted = Slot {
        y: target.y + 1,
        ..target
    };
    view.refresh(
        || values.clone(),
        &settings,
        Some((parent.raw(), shifted)),
        0,
    );
    assert_eq!(view.hwnd, hwnd);
    assert!(matches_position(shifted));
    let compact = centered().fit(Some(1485), &settings).unwrap();
    for page in 0..2 {
        view.refresh(
            || values.clone(),
            &settings,
            Some((parent.raw(), compact)),
            page,
        );
        let mut r = zeroed::<RECT>();
        assert_ne!(GetWindowRect(view.hwnd, &mut r), 0);
        assert_eq!((r.top - origin.y, r.bottom - origin.y), (1490, 1567));
    }
    // Last page with only one item: releasing in a blank row cancels a press.
    let partial = Slot { rows: 7, ..target };
    view.refresh(
        || values.clone(),
        &settings,
        Some((parent.raw(), partial)),
        1,
    );
    assert_eq!(
        view.hwnd, hwnd,
        "changing the slot keeps the readout and event subscriptions"
    );
    assert_eq!(view.first_row_y, 6 * partial.h / 7);
    assert_eq!(
        SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0),
        MA_NOACTIVATE as isize
    );
    for (y, accepted) in [(2, false), (partial.h - 3, true)] {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, ((partial.h - 2) as isize) << 16);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, (y as isize) << 16);
        let mut msg = zeroed();
        assert_ne!(PeekMessageW(&mut msg, hwnd, WM_APP, 0xbfff, PM_REMOVE), 0);
        assert_eq!(view.click(&msg).is_some(), accepted);
    }
    println!("PASS readout skips blank rows and accepts the final populated row");
    assert_eq!(view.events.len(), 2);
    // Render the actual taskbar text, including mixed Latin/Chinese labels.
    let mut input = live;
    input.sample.speed = Some([246000., 26000000.]);
    input.sample.cpu = Some(23.);
    input.sample.mem = Some(46.);
    input.activity = crate::book::Activity {
        day: chrono::Local::now().date_naive().to_string(),
        keys: Some(28651),
        chars: Some(8632),
        score: Some(126),
        grade: "SS".into(),
    };
    settings.order = vec![0, 1, 2, 3, 13, 14, 15];
    settings.ink = 1;
    settings.size = 12;
    let slot = bar.fit(edge, &settings).unwrap();
    assert_eq!(slot.rows, 7);
    view.refresh(
        || input.display(&settings),
        &settings,
        Some((parent.raw(), slot)),
        0,
    );
    view.canvas.as_ref().unwrap().check_readout(slot);
    view.clear();
    assert!(view.events.is_empty());
    println!("PASS eight-row transparent tool window, real popup menu, tray anchor, external move recovery and two crowded pages");
}
