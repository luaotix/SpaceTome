#[test]
fn reading_network_never_delays_an_independent_icon_reply() {
    let mut view = View::new();
    view.cache = Some(Cache::with_queued_result());
    let (_sender, rx) = mpsc::channel();
    view.pending = Some(rx);
    view.tick();
    assert!(view.pending.is_some());
    assert_eq!(
        view.cache.as_mut().unwrap().name("fixture").as_deref(),
        Some("ready")
    );
}
#[test]
fn network_waits_for_deadline_or_reply() {
    let mut view = View::new();
    let now = Instant::now();
    view.next = now + Duration::from_secs(10);
    assert_eq!(view.delay(now), Duration::from_secs(10));
    let (_sender, rx) = mpsc::channel();
    view.pending = Some(rx);
    assert_eq!(
        view.delay(now + Duration::from_secs(20)),
        Duration::from_secs(1)
    );
    view.pending = None;
    assert_eq!(view.delay(now + Duration::from_secs(20)), Duration::ZERO);
}

use super::*;
use space_monitor_core::apps::Counts;
fn sample() -> Network {
    let rows = [
        "Chrome",
        "Microsoft Edge",
        "媒体播放器",
        "资源管理器",
        "SpaceTome",
        "远程桌面",
        "终端",
        "邮件",
        "文档软件",
        "音乐",
        "检索工具",
        "示例代理",
    ]
    .iter()
    .enumerate()
    .map(|(i, n)| {
        let scale = 1. / (1usize << i) as f64;
        Row {
            id: i.to_string(),
            pid: None,
            totals: Counts {
                name: n.to_string(),
                relay: i == 11,
                bytes: [(620000000. * scale) as i64, (8600000000. * scale) as i64],
            },
            speed: (i != 9).then_some([14250. * (i + 1) as f64, 12600000. * scale]),
        }
    })
    .collect();
    Network {
        day: "2026-12-19".into(),
        rows,
        status: Status::Active,
        readable: 182,
        missed: 34,
        physical: Some([1240000., 26000000.]),
        trend: (0..=60)
            .map(|age| {
                let t = age as f64;
                let peak = |x: f64, w: f64| (-((t - x) / w).powi(2)).exp();
                let speed = if age == 0 {
                    [1240000., 26000000.]
                } else {
                    [
                        1.24 + 8. * peak(11., 3.) + 5. * peak(26., 5.) + 9. * peak(47., 4.),
                        3. + 23. * peak(0., 6.)
                            + 32. * peak(18., 4.)
                            + 12. * peak(24., 3.)
                            + 22. * peak(36., 6.)
                            + 6. * peak(49., 2.)
                            + 10. * peak(55., 5.)
                            + 1.3 * (1.7 * t).sin(),
                    ]
                    .map(|n| n * 1e6)
                };
                (age * 1000, speed)
            })
            .rev()
            .collect(),
        ms: 2180000,
    }
}
#[test]
fn orders_missing_last_and_separates_relays() {
    let mut v = View::new();
    v.data = sample();
    v.reorder();
    assert_eq!(v.order.len(), 10);
    assert_eq!(v.order[0], 0);
    v.act(Hit::Next);
    assert_eq!(v.page, 1);
    v.act(Hit::Tab(1));
    assert_eq!(v.order.len(), 11);
    assert_eq!(v.page, 0);
    v.act(Hit::Sort(2));
    assert_eq!(v.order[0], 10);
    v.act(Hit::Sort(2));
    assert_eq!(v.order.last(), Some(&9));
    v.act(Hit::Tab(2));
    assert_eq!(v.order, vec![11]);
    assert!(matches!(hit(65, TOP + STEP + 6, &v), Some(Hit::App(0))));
    assert!(matches!(
        hit(EDGE[1] + 2, TOP + STEP + 6, &v),
        Some(Hit::Sort(3))
    ));
    assert_eq!(paint::amount(1023., false), "1,023 B");
    assert_eq!(paint::amount(1024. * 1024., true), "1.00 MB/s");
    assert_eq!(paint::amount(0., false), "0 B");
}

#[test]
fn measured_chart_uses_independent_axes_and_real_samples() {
    assert_eq!(paint::axis(0.), (2., "2 B/s".into(), "1 B/s".into()));
    assert_eq!(
        paint::axis(2.25 * 1024.),
        (3072., "3 KB/s".into(), "1.5 KB/s".into())
    );
    assert_eq!(paint::axis(33. * 1048576.).0, 40. * 1048576.);
    let mut data = Network::default();
    let kb = 1024.;
    let mb = kb * 1024.;
    data.trend = vec![
        (59000, [12. * kb, 33. * mb]),
        (10000, [240. * kb, 6. * mb]),
        (0, [8. * kb, 3. * mb]),
    ];
    let [down, up] = paint::axes(&data);
    assert_eq!(down.high, "40 MB/s");
    assert_eq!(up.high, "300 KB/s");
    data.trend.remove(0);
    let [new_down, new_up] = paint::axes(&data);
    assert_eq!(new_down.high, "6 MB/s");
    assert_eq!(new_up, up);
    data.trend[0].1[0] = 9. * mb;
    let [same_down, higher_up] = paint::axes(&data);
    assert_eq!(same_down, new_down);
    assert_eq!(higher_up.high, "10 MB/s");
    data.trend.clear();
    assert_eq!(paint::position(60_000), 26.);
    assert_eq!(paint::position(0), 370.);
    assert!(paint::on_chart(26, 110) && paint::on_chart(370, 110));
    assert!(!paint::on_chart(25, 110) && !paint::on_chart(371, 110));
    assert_eq!(paint::nearest(&data, 370), None);
    data.trend = vec![(31200, [7., 20.]), (28000, [5., 11.]), (0, [4., 0.])];
    assert_eq!(paint::nearest(&data, 26), None);
    assert_eq!(paint::nearest(&data, 198), Some(data.trend[0]));
    assert_eq!(paint::nearest(&data, 206), Some(data.trend[1]));
    assert_eq!(paint::nearest(&data, 370), Some(data.trend[2]));
    data.trend.clear();
    assert_eq!(paint::nearest(&data, 206), None);
}

// A brief upload outlier between two download bursts. Speeds are synthetic.
fn spike_sample() -> Network {
    let mut data = sample();
    let upload = [
        1., 2., 1., 2., 4., 3., 7., 9., 35., 48., 37., 19., 11., 4., 1490., 2., 4., 7., 9., 12.,
        19., 27., 33., 50.9, 42., 14., 5., 21., 3., 1.14,
    ];
    let download = [
        91., 3., 4., 2., 8., 1., 8., 6., 810., 1220., 1200., 236., 9., 11., 2., 3., 4., 6., 11.,
        4., 911., 1100., 1300., 923., 1020., 867., 57., 11., 4., 1.82,
    ];
    data.trend = upload
        .into_iter()
        .zip(download)
        .enumerate()
        .map(|(i, (up, down))| ((29 - i as u32) * 2050, [up * 1024., down * 1024.]))
        .collect();
    data.physical = data.trend.last().map(|p| p.1);
    data
}
#[test]
fn burst_does_not_flatten_ordinary_uploads() {
    let mut data = spike_sample();
    let [down, up] = paint::axes(&data);
    assert!(!down.compressed());
    assert!(up.compressed());
    assert_eq!(up.high, "1.46 MB/s");
    assert_eq!(up.mid, "50 KB/s");
    assert_eq!(up.y(0.), 54.);
    assert_eq!(up.y(up.middle), 30.);
    assert_eq!(up.y(up.peak), 6.);
    let (age, [u, d]) = paint::nearest(&data, 299).unwrap();
    assert_eq!(age, 12300);
    assert_eq!(paint::amount(u, true), "50.9 KB/s");
    assert_eq!(paint::amount(d, true), "923 KB/s");
    assert!(up.y(u) < 31.);
    for scale in [1., 1.3, 1.95] {
        let points = paint::trace(&data, 1, &up, 1. / scale);
        let highest = points.iter().map(|p| p.1).fold(54., f64::min);
        assert!((6.0..=9.2).contains(&highest));
        assert!(points.iter().all(|p| (5.999..=54.001).contains(&p.1)));
        assert!((points.last().unwrap().1 - up.y(data.physical.unwrap()[0])).abs() < 0.01);
    }
    for (_, s) in &mut data.trend {
        s.swap(0, 1)
    }
    assert_eq!(paint::axes(&data), [up, down]);
    data.trend.retain(|(_, s)| s[1] < 1400. * 1024.);
    assert!(!paint::axes(&data)[0].compressed());
}

fn pin_directory() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "SpaceTome-network-{}",
        space_platform::random_id().unwrap()
    ));
    std::fs::create_dir_all(dir.join("Config/SpaceKeys")).unwrap();
    dir
}
fn clean_pins(root: &std::path::Path) {
    let dir = root.join("Config/SpaceKeys");
    std::fs::remove_file(dir.join("network-pins.json")).unwrap();
    let options = dir.join("network-view.json");
    if options.exists() {
        std::fs::remove_file(options).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
    std::fs::remove_dir(root.join("Config")).unwrap();
    std::fs::remove_dir(root).unwrap();
}
#[test]
fn persistent_pins_survive_idle_reopen_new_day_and_sort() {
    let root = pin_directory();
    let mut a = View::new();
    a.data = sample();
    a.load_pins(root.clone());
    a.toggle_app(2);
    a.toggle_app(4);
    let ids = |v: &View| v.visible().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert_eq!(&ids(&a)[..2], ["4", "2"]);
    a.act(Hit::Sort(2));
    a.act(Hit::Next);
    assert_eq!(&ids(&a)[..2], ["4", "2"]);
    a.act(Hit::Tab(2));
    assert_eq!(ids(&a), ["11"]);
    drop(a);
    let mut b = View::new();
    b.load_pins(root.clone());
    assert_eq!(ids(&b), ["4", "2"]);
    assert!(b.visible().all(|r| r.speed.is_none()));
    b.data = sample();
    b.data.rows[4].speed = Some([0., 0.]);
    b.data.rows[2].speed = None;
    b.reorder();
    assert_eq!(&ids(&b)[..2], ["4", "2"]);
    assert_eq!(b.total(), 10);
    b.act(Hit::Tab(1));
    assert_eq!(b.total(), 11);
    b.toggle_app(0);
    b.toggle_app(0);
    assert!(pins::load(&root).unwrap().is_empty());
    b.act(Hit::Tab(0));
    assert_eq!(b.total(), 8);
    clean_pins(&root);
}
#[test]
fn traffic_total_is_fixed_and_excludes_relays_and_duplicate_pins() {
    let mut v = View::new();
    v.data = sample();
    let root = pin_directory();
    v.load_pins(root.clone());
    v.act(Hit::Tab(1));
    let expected = [0, 1].map(|i| {
        v.data.rows[..11]
            .iter()
            .map(|r| i128::from(r.totals.bytes[i]))
            .sum::<i128>()
    });
    assert_eq!(v.traffic, Some(expected));
    for y in v.header_end()..v.top() {
        assert!(hit(90, y, &v).is_none());
        assert!(hit(158, y, &v).is_none());
    }
    assert_eq!(v.top() + v.step() * v.capacity() as i32, 517);
    assert!(matches!(hit(90, 322, &v), Some(Hit::App(0))));
    assert_eq!(v.visible().count(), 7);
    v.toggle_app(0);
    v.act(Hit::Sort(4));
    v.act(Hit::Next);
    assert_eq!(v.page, 1);
    assert_eq!(v.traffic, Some(expected));
    assert!(matches!(hit(158, 322, &v), Some(Hit::Unpin(0))));
    clean_pins(&root);
}
#[test]
fn navigation_restores_period_and_sort_without_changing_pins() {
    use space_platform::navigation::Direction::*;
    let mut v = View::new();
    v.data = sample();
    v.reorder();
    v.act(Hit::Next);
    assert_eq!(v.page, 1);
    v.act(Hit::Tab(1));
    v.act(Hit::Sort(2));
    v.act(Hit::Period(3));
    v.act(Hit::Pin);
    v.act(Hit::Tab(2));
    v.travel(Back);
    assert_eq!((v.tab, v.history.period, v.sort), (1, 3, 2));
    v.travel(Back);
    assert_eq!((v.tab, v.history.period), (1, 0));
    v.travel(Back);
    assert_eq!((v.tab, v.page), (0, 1));
    v.travel(Forward);
    assert_eq!((v.tab, v.history.period, v.sort), (1, 0, 2));
    assert!(v.pinned);
}

#[test]
fn periods_preserve_today_and_drop_stale_requests() {
    let mut v = View::new();
    v.data = sample();
    let (tx, rx) = mpsc::channel();
    v.history.service = Some(crate::service::Commands::new(tx).unwrap());
    v.act(Hit::Tab(1));
    let [up, down] = v.traffic.unwrap();
    v.act(Hit::Period(1));
    assert_eq!(v.traffic, None);
    let Request::Traffic {
        start,
        end,
        reply: old,
        ..
    } = rx.try_recv().unwrap()
    else {
        panic!()
    };
    assert_eq!(
        (start.to_string(), end.to_string()),
        ("2026-12-13".into(), "2026-12-18".into())
    );
    v.act(Hit::Period(4));
    assert!(old.send(Default::default()).is_err());
    let Request::Traffic { reply, .. } = rx.try_recv().unwrap() else {
        panic!()
    };
    let counts = Counts {
        name: "历史应用".into(),
        relay: false,
        bytes: [100, 300],
    };
    reply
        .send([("0".into(), counts.clone()), ("99".into(), counts)].into())
        .unwrap();
    assert!(v.history.poll());
    for _ in 0..2 {
        v.reorder();
        assert_eq!(v.total(), 12);
        assert_eq!(v.traffic, Some([up + 200, down + 600]));
        assert_eq!(
            v.visible().next().unwrap().totals.bytes,
            [620000100, 8600000300]
        );
        assert_eq!(v.data.rows[0].totals.bytes, [620000000, 8600000000]);
    }
    v.data.day = "2026-12-20".into();
    v.reorder();
    assert_eq!(v.total(), 0);
    assert!(matches!(rx.try_recv(),Ok(Request::Traffic{end,..}) if end.to_string()=="2026-12-19"));
}

#[test]
fn reorder_across_pages_and_remember_interval() {
    let root = pin_directory();
    let mut v = View::new();
    v.data = sample();
    v.load_pins(root.clone());
    v.sample_ms = 2000;
    assert_eq!(v.interval().as_millis(), 2000);
    assert!(pins::set_interval(&root, 0, INTERVALS[4]));
    assert!(!pins::set_interval(&root, 0, INTERVALS[3]));
    assert!(!pins::set_interval(&root, 5000, 8000));
    for _ in 0..9 {
        v.toggle_app(7);
        if v.top_rows.len() == 8 {
            break;
        }
    }
    v.act(Hit::Next);
    v.toggle_app(0);
    assert_eq!(v.top_rows.len(), 9);
    let first = v.top_rows[0].id.clone();
    v.act(Hit::Next);
    v.move_pin(&first, 0);
    let mut other = View::new();
    other.load_pins(root.clone());
    assert_eq!(other.top_rows[8].id, first);
    assert_eq!(other.interval().as_millis(), 5000);
    clean_pins(&root);
}

pub(super) unsafe fn exercise(render: impl Fn(HWND, &str)) {
    show(None).unwrap();
    let h = HANDLE.with(Cell::get);
    VIEW.with(|v| {
        let mut v = v.borrow_mut();
        let v = v.as_mut().unwrap();
        v.link = Some(Link {
            alias: "WLAN".into(),
            description: "Wireless network".into(),
        });
        v.data = sample();
        for (i, path) in [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Windows Media Player\wmplayer.exe",
            r"C:\Windows\explorer.exe",
            "",
            r"C:\Windows\System32\mstsc.exe",
            r"C:\Windows\System32\cmd.exe",
        ]
        .iter()
        .enumerate()
        {
            let path = if path.is_empty() {
                std::env::current_exe().unwrap()
            } else {
                std::path::PathBuf::from(path)
            };
            if let Some(icon) = FileIcon::load(&path) {
                v.icons.insert(i.to_string(), Arc::new(icon));
            }
        }
        v.reorder();
    });
    render(h, "app-network");
    for (w, height, name) in [
        (396, 568, "app-network-small"),
        (515, 738, "app-network-100"),
    ] {
        SetWindowPos(
            h,
            0,
            0,
            0,
            w,
            height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        render(h, name);
    }
    let s = width_scale(h, WIDTH);
    let mut original = zeroed::<RECT>();
    GetWindowRect(h, &mut original);
    let fixed = || {
        let mut r = zeroed::<RECT>();
        GetWindowRect(h, &mut r);
        assert_eq!(
            (r.left, r.top, r.right, r.bottom),
            (original.left, original.top, original.right, original.bottom)
        );
    };
    let hover = |x: f64| {
        let point = (x * s).round() as isize | (((111. * s).round() as isize) << 16);
        SendMessageW(h, WM_MOUSEMOVE, 0, point);
    };
    hover(paint::position(18_000));
    VIEW.with(|v| {
        let slot = v.borrow();
        let v = slot.as_ref().unwrap();
        assert_eq!(
            paint::nearest(&v.data, v.chart_x.unwrap()).unwrap().0,
            18000
        );
    });
    render(h, "app-network-hover");
    hover(paint::position(0));
    render(h, "app-network-now");
    SendMessageW(h, 0x02a3, 0, 0);
    VIEW.with(|v| assert!(v.borrow().as_ref().unwrap().chart_x.is_none()));
    let click = |x: f64, y: f64| {
        let point = (x * s).round() as isize | (((y * s).round() as isize) << 16);
        SendMessageW(h, WM_LBUTTONDOWN, 1, point);
        SendMessageW(h, WM_LBUTTONUP, 0, point);
    };
    let root = pin_directory();
    VIEW.with(|v| v.borrow_mut().as_mut().unwrap().load_pins(root.clone()));
    click(86., 330.);
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().top_rows[0].id, "2"));
    hover(paint::position(18_000));
    render(h, "app-network-pinned");
    VIEW.with(|v| {
        let mut slot = v.borrow_mut();
        let data = &mut slot.as_mut().unwrap().data;
        for (_, rates) in &mut data.trend {
            rates[0] /= 32.;
        }
        data.physical.as_mut().unwrap()[0] /= 32.;
    });
    render(h, "app-network-asymmetric");
    VIEW.with(|v| v.borrow_mut().as_mut().unwrap().data = spike_sample());
    hover(paint::position(12_300));
    render(h, "app-network-burst");
    hover(paint::position(30_750));
    render(h, "app-network-burst-peak");
    SendMessageW(h, 0x02a3, 0, 0);
    SetWindowPos(
        h,
        0,
        0,
        0,
        772,
        1108,
        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    render(h, "app-network-burst-large");
    // Exercise four-digit axis labels on the narrowest view and at high DPI.
    VIEW.with(|v| {
        let mut slot = v.borrow_mut();
        let data = &mut slot.as_mut().unwrap().data;
        *data = sample();
        for (i, target) in [920. * 1024., 9. * 1048576.].into_iter().enumerate() {
            let peak = data
                .trend
                .iter()
                .map(|(_, rates)| rates[i])
                .fold(0f64, f64::max);
            for (_, rates) in &mut data.trend {
                rates[i] *= target / peak;
            }
        }
        let [down, up] = paint::axes(data);
        assert_eq!(down.high, "10 MB/s");
        assert_eq!(up.high, "1,000 KB/s");
        data.physical = data.trend.last().map(|p| p.1);
    });
    for (w, height, name) in [
        (772, 1108, "app-network-axis-large"),
        (396, 568, "app-network-axis-small"),
    ] {
        SetWindowPos(
            h,
            0,
            0,
            0,
            w,
            height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let scale = width_scale(h, WIDTH);
        let point = (paint::position(35_000) * scale).round() as isize
            | (((111. * scale).round() as isize) << 16);
        SendMessageW(h, WM_MOUSEMOVE, 0, point);
        render(h, name);
    }
    SendMessageW(h, 0x02a3, 0, 0);
    SetWindowPos(
        h,
        0,
        0,
        0,
        515,
        738,
        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    VIEW.with(|v| v.borrow_mut().as_mut().unwrap().data = sample());
    SendMessageW(h, 0x02a3, 0, 0);
    click(84., 262.);
    assert_eq!(pins::load(&root).unwrap().len(), 1);
    click(84., 296.);
    let at = |y: f64| (83. * s).round() as isize | (((y * s).round() as isize) << 16);
    SendMessageW(h, WM_LBUTTONDOWN, 1, at(262.));
    SendMessageW(h, WM_MOUSEMOVE, 1, at(296.));
    render(h, "app-network-sort");
    SendMessageW(h, WM_LBUTTONUP, 0, at(296.));
    assert_eq!(pins::load(&root).unwrap()[0].id, "2");
    click(158., 262.);
    click(158., 262.);
    click(283., 22.);
    assert_eq!(IsWindowVisible(h), 0);
    assert_ne!(IsWindowVisible(hwnd()), 0);
    fixture();
    render(hwnd(), "app-network-options");
    launcher::fixture_escape();
    fixed();
    assert_ne!(IsWindowVisible(h), 0);
    assert!(pins::load(&root).unwrap().is_empty());
    click(330., 227.);
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().order[0], 10));
    SendMessageW(h, WM_KEYDOWN, VK_NEXT as usize, 0);
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().page, 1));
    click(320., 21.);
    test_ctrl_d(h, false);
    VIEW.with(|v| assert!(!v.borrow().as_ref().unwrap().pinned));
    test_ctrl_d(h, false);
    dismiss();
    assert_ne!(IsWindowVisible(h), 0);
    show(None).unwrap();
    SendMessageW(h, WM_ACTIVATE, 0, 0);
    crate::popup::flush_blur(h);
    assert_ne!(IsWindowVisible(h), 0);
    fixed();
    render(h, "app-network-next");
    let mut before: RECT = zeroed();
    GetWindowRect(h, &mut before);
    click(283., 22.);
    assert_eq!(IsWindowVisible(h), 0);
    fixture();
    launcher::fixture_controls(114);
    assert_eq!(IsWindowVisible(settings_hwnd()), 0);
    SendMessageW(hwnd(), WM_XBUTTONUP, 1 << 16, 0);
    assert_ne!(IsWindowVisible(settings_hwnd()), 0);
    SendMessageW(hwnd(), WM_XBUTTONUP, 1 << 16, 0);
    assert_ne!(IsWindowVisible(h), 0);
    SendMessageW(h, WM_XBUTTONUP, 2 << 16, 0);
    assert_eq!(IsWindowVisible(h), 0);
    assert_ne!(IsWindowVisible(hwnd()), 0);
    assert_ne!(IsWindowVisible(settings_hwnd()), 0);
    SendMessageW(hwnd(), WM_XBUTTONUP, 2 << 16, 0);
    assert_eq!(IsWindowVisible(settings_hwnd()), 0);
    SendMessageW(hwnd(), WM_XBUTTONUP, 1 << 16, 0);
    assert_ne!(IsWindowVisible(settings_hwnd()), 0);
    fixture();
    launcher::fixture_escape();
    let mut after: RECT = zeroed();
    GetWindowRect(h, &mut after);
    assert_eq!((before.left, before.top), (after.left, after.top));
    VIEW.with(|v| {
        let view = v.borrow();
        let view = view.as_ref().unwrap();
        assert!(view.pinned);
        assert_eq!(view.page, 1);
        assert_eq!(view.order[0], 10);
    });
    click(190., 186.);
    fixed();
    render(h, "app-network-today");
    click(90., 328.);
    click(90., 358.);
    assert_eq!(pins::load(&root).unwrap().len(), 2);
    SendMessageW(h, 0x02a3, 0, 0);
    for (w, height, name) in [
        (772, 1108, "app-network-summary-large"),
        (396, 568, "app-network-summary-small"),
    ] {
        SetWindowPos(
            h,
            0,
            0,
            0,
            w,
            height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        render(h, name);
    }
    VIEW.with(|v| v.borrow_mut().as_mut().unwrap().traffic = Some([1023 << 30, 1023 << 40]));
    render(h, "app-network-summary-long");
    SetWindowPos(
        h,
        0,
        0,
        0,
        515,
        738,
        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    click(158., 328.);
    click(158., 328.);
    assert!(pins::load(&root).unwrap().is_empty());
    clean_pins(&root);
    click(335., 262.);
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().sort, 4));
    click(315., 186.);
    render(h, "app-network-proxy");
    fixed();
    SendMessageW(h, WM_XBUTTONUP, 1 << 16, 0);
    VIEW.with(|v| {
        let v = v.borrow();
        let state = v.as_ref().unwrap();
        assert_eq!((state.tab, state.sort, state.pinned), (1, 4, true));
    });
    SendMessageW(h, WM_APPCOMMAND, 0, 2 << 16);
    VIEW.with(|v| assert_eq!(v.borrow().as_ref().unwrap().tab, 2));
    click(64., 186.);
    fixed();
    VIEW.with(|v| {
        let mut slot = v.borrow_mut();
        let v = slot.as_mut().unwrap();
        v.data.rows.clear();
        v.reorder();
        v.data.trend.clear();
        v.data.physical = None;
    });
    click(315., 186.);
    fixed();
    hover(paint::position(18_000));
    render(h, "app-network-empty");
    SendMessageW(h, WM_KEYDOWN, VK_P as usize, 0);
    SendMessageW(h, WM_ACTIVATE, 0, 0);
    crate::popup::flush_blur(h);
    assert_eq!(IsWindowVisible(h), 0);
    show(None).unwrap();
    let stale = crate::popup::fixture_down(h, true).expect("temporary network must subscribe");
    show(None).unwrap();
    DispatchMessageW(&stale);
    assert_ne!(
        IsWindowVisible(h),
        0,
        "an earlier click cannot dismiss a new reveal"
    );
    DispatchMessageW(&crate::popup::fixture_down(h, true).unwrap());
    assert_eq!(IsWindowVisible(h), 0);
    show(None).unwrap();
    SendMessageW(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    assert_eq!(IsWindowVisible(h), 0);
    VIEW.with(|v| assert!(v.borrow().is_none()));
}
