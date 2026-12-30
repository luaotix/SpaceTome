//! Drive real, low-priority WM_TIMER messages on the private desktop.
//! Only the synthetic, process-owned back buffer is ever copied for proofs.
use super::*;
use space_platform::gdi::motion;
use std::time::{Duration, Instant};

pub(crate) unsafe fn check(h: HWND, name: &str, patches: usize) {
    check_scene(h, name, patches, None);
}

// Exercise the retained HWND itself, including both sides of the bag
// boundary. An unrelated paint must never advance the opening order.
pub(crate) unsafe fn check_home(
    h: HWND,
    count: usize,
    art: space_theme::Art,
    current: impl Fn() -> Option<usize>,
) {
    let (name, patches) = match art {
        space_theme::Art::Lake => ("lake", 1),
        space_theme::Art::Snow => ("snow", 1),
        _ => ("home", 3),
    };
    if !motion::allowed() {
        return check(h, name, patches);
    }
    let mut order = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..2 * count {
        if i != 0 {
            ShowWindow(h, SW_HIDE);
            assert!(current().is_none());
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        RedrawWindow(
            h,
            null(),
            0,
            RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
        );
        let index = current().expect("no opening on a visible home");
        assert!(index < count && (count == 1 || order.last() != Some(&index)));
        order.push(index);
        if seen.insert(index) {
            println!("OPENING {index} scene={name}");
            check_scene(h, name, patches, Some(index));
            assert_eq!(current(), Some(index));
        }
    }
    assert_eq!(seen.len(), count);
    println!("PASS home openings {order:?}, no consecutive repeats, stable on redraw");
}

unsafe fn check_scene(h: HWND, name: &str, patches: usize, opening: Option<usize>) {
    RedrawWindow(
        h,
        null(),
        0,
        RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
    );
    if !motion::allowed() {
        assert!(motion::activity(h).is_none());
        println!("PASS {name} system policy disables theme animation");
        return;
    }
    let interval = GetPropW(h, wide("SpaceTome.Motion.Interval").as_ptr()) - 1;
    let Some((initial, _, count)) = motion::activity(h) else {
        panic!(
            "missing motion scene: {name} visible={} interval={interval}",
            IsWindowVisible(h)
        );
    };
    assert_eq!(count, patches, "{name}");
    assert!(interval > 0, "{name}");
    let pace = std::env::var_os("SPACE_PANEL_ROUNDS").is_some();
    let span = Duration::from_millis(if pace { 2400 } else { 480 });
    let start = Instant::now();
    let mut measure = vec![];
    let focus = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
    while start.elapsed() < span {
        let mut msg: MSG = zeroed();
        if PeekMessageW(&mut msg, h, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {
            let sent = Instant::now();
            DispatchMessageW(&msg);
            GdiFlush();
            if msg.wParam == motion::TIMER {
                measure.push(sent.elapsed().as_micros());
            }
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let ms = start.elapsed().as_millis();
    let (count, elapsed, _) = motion::activity(h).unwrap();
    let frames = count - initial;
    assert!(elapsed > 0);
    RedrawWindow(h, null(), 0, RDW_INVALIDATE | RDW_UPDATENOW);
    assert_eq!(
        motion::activity(h).unwrap().1,
        elapsed,
        "paint restarted the opening"
    );
    assert_eq!(
        focus,
        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus()
    );
    assert!(
        frames > 0,
        "{name} timer fired {} times without advancing",
        measure.len()
    );
    measure.sort_unstable();
    let n = measure.len();
    println!("MOTION {name} interval={interval} frames={frames} elapsed_ms={ms} p50_us={} p95_us={} total_us={}",measure[n/2],measure[(n-1)*95/100],measure.iter().sum::<u128>());
    let mut bounds: RECT = zeroed();
    GetClientRect(h, &mut bounds);
    let (w, height) = (bounds.right, bounds.bottom);
    let size = (w * height) as usize;
    let dc = space_platform::gdi::MemoryDc::new(0);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits = std::ptr::null_mut();
    let bitmap = space_platform::gdi::Object::from_raw(CreateDIBSection(
        dc.raw(),
        &info,
        DIB_RGB_COLORS,
        &mut bits,
        0,
        0,
    ));
    let select = space_platform::gdi::Selection::select(dc.raw(), bitmap.raw());
    assert!(select.valid() && !bits.is_null());
    SendMessageW(h, WM_PRINTCLIENT, dc.raw() as usize, PRF_CLIENT as _);
    let copy = || {
        GdiFlush();
        std::slice::from_raw_parts(bits.cast::<u32>(), size).to_vec()
    };
    let original = copy();
    let sample = |ms| {
        motion::present(h, dc.raw(), Some(ms));
        copy()
    };
    let lake = name == "lake";
    let snow = name == "snow";
    let a = sample(0);
    let quarter = sample(250);
    let b = sample(500);
    let settled = sample(4300);
    let mut rise = 0;
    let mut fall = 0;
    let mut early = 0;
    assert!(a == sample(0), "{name} non-deterministic light");
    let mut changed = 0;
    let mut peak = 0;
    for (i, (&x, &y)) in a.iter().zip(&b).enumerate() {
        let color = original[i];
        let row = i / w as usize;
        let opening = quarter[i];
        let channel = |v: u32| {
            ((v >> if lake || snow || name.starts_with("mist-") {
                16
            } else {
                8
            }) & 255) as i32
        };
        if name != "home" || row < height as usize * 46 / 100 {
            early += usize::from((channel(opening) - channel(x)).abs() >= 6);
            let d = channel(y) - channel(x);
            rise += usize::from(d >= 8);
            fall += usize::from(d <= -8);
        }
        if [x, opening, y, settled[i]]
            .into_iter()
            .all(|value| (value ^ color) & 0xffffff == 0)
        {
            continue;
        }
        changed += 1;
        for rgb in [x, opening, y, settled[i]] {
            for shift in [0u32, 8, 16] {
                peak = peak.max(((rgb >> shift) as u8).abs_diff((color >> shift) as u8));
            }
        }
        if name == "home" || lake || snow {
            assert!(row >= 64 * w as usize / 828, "native search hint changed");
        } else {
            assert!(
                row > height as usize * 8 / 10,
                "light reached content at {row} of {height}"
            );
        }
    }
    assert!(
        changed > 20
            && if name == "home" {
                peak >= 60
            } else if snow {
                peak >= 18
            } else if lake {
                peak >= 19
            } else {
                peak <= 26
            },
        "{name} {changed} pixels peak {peak}"
    );
    // A glance should see spatial travel, not a uniform brightness pulse.
    // Scale the visible-area thresholds to the test monitor's DPI.
    let target = if name == "home" {
        size / 300
    } else if snow {
        size / 9000
    } else if lake {
        size / 1800
    } else {
        size / 20000
    };
    println!("GLANCE {name} early={early} rise={rise} fall={fall} minimum={target}");
    assert!(early > target && rise > target && fall > target);
    println!("PASS {name} {w}x{height} repeated phase, {changed} animated pixels, max RGB deviation {peak}, focus unchanged");
    let output = std::env::var("SPACE_MOTION_SAMPLES").unwrap_or_default();
    if let Some(index) = opening.filter(|index| {
        if snow {
            output == "NordLight" && *index == 0
        } else if lake {
            output == "Senyu"
        } else {
            output == "all"
        }
    }) {
        // Save only opt-in synthetic previews under the managed test root.
        // Pixel conversion is confined to the export, outside timing samples.
        let root = crate::test_output::root().join(format!("opening-{index}"));
        std::fs::create_dir(&root).unwrap();
        let frames = if snow { 168 } else { 72 };
        for frame in 0..frames {
            let pixels = sample(frame * 1000 / 24);
            let rgb: Vec<_> = pixels
                .into_iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
                .collect();
            let file = std::fs::File::create(root.join(format!("{frame:02}.png"))).unwrap();
            let mut png = png::Encoder::new(std::io::BufWriter::new(file), w as u32, height as u32);
            png.set_color(png::ColorType::Rgb);
            png.set_depth(png::BitDepth::Eight);
            png.set_compression(png::Compression::Fast);
            png.write_header().unwrap().write_image_data(&rgb).unwrap();
        }
        println!("SAMPLES {index} {w} {height} 24 {frames}");
    } else if name == "home" && opening == Some(0) && output == "1" {
        // Opt-in only. Keep the raw stream inside the ephemeral run directory.
        use std::io::{BufWriter, Write};
        let file = std::fs::File::create(crate::test_output::root().join("motion.raw")).unwrap();
        let mut out = BufWriter::new(file);
        let fps = 24u32;
        let frames = 3 * fps;
        for header in [w as u32, height as u32, fps, frames] {
            out.write_all(&header.to_le_bytes()).unwrap();
        }
        for frame in 0..frames {
            let next = sample(frame as u64 * 1000 / fps as u64);
            out.write_all(std::slice::from_raw_parts(next.as_ptr().cast(), size * 4))
                .unwrap();
        }
        out.flush().unwrap();
    }
}

/// Alternate real policy changes in one synthetic host, on a private
/// desktop with an actual visible client DC. Opt in to long samples only
/// when the launcher test runs alone in a release build.
pub(crate) unsafe fn costs(h: HWND, mut select: impl FnMut(space_theme::Motion)) {
    use space_theme::Motion::{Natural, Off, Subtle};
    use windows_sys::Win32::System::Threading::*;
    if !motion::allowed() {
        return;
    }
    let profile = std::env::var_os("SPACE_MOTION_TIMING").is_some();
    let prop = || {
        GetPropW(h, wide("SpaceTome.Motion.Interval").as_ptr())
            .saturating_sub(1)
            .max(0)
    };
    let gdi = || GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
    let now = || {
        let (mut born, mut end, mut k, mut u) = (zeroed(), zeroed(), zeroed(), zeroed());
        assert_ne!(
            GetProcessTimes(GetCurrentProcess(), &mut born, &mut end, &mut k, &mut u),
            0
        );
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        (ticks(k), ticks(u))
    };
    let paint = || {
        RedrawWindow(
            h,
            null(),
            0,
            RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
        );
        GdiFlush();
    };
    let pump = |span: Duration| {
        let start = Instant::now();
        while let Some(left) = span.checked_sub(start.elapsed()) {
            let mut msg: MSG = zeroed();
            if PeekMessageW(&mut msg, h, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
                RedrawWindow(h, null(), 0, RDW_UPDATENOW);
            } else {
                MsgWaitForMultipleObjectsEx(0, null(), left.as_millis().max(1) as u32, QS_TIMER, 0);
            }
        }
        GdiFlush();
    };
    for level in [Off, Natural, Subtle] {
        select(level);
        paint();
        assert_eq!(motion::activity(h).is_some(), level != Off);
        assert_eq!(prop() != 0, level != Off);
        pump(Duration::from_millis(215));
        if level != Off {
            assert!(motion::activity(h).unwrap().0 > 0);
        } else {
            assert!(motion::activity(h).is_none());
        }
    }
    println!(
        "PASS motion off stops native timer, natural and subtle restart it in the same window"
    );
    if !profile {
        return;
    }
    let mut measure = |level, visible: bool, ms| {
        select(level);
        if visible {
            paint();
        }
        pump(Duration::from_millis(400));
        let active = visible && level != Off;
        assert_eq!(IsWindowVisible(h) != 0, visible);
        assert_eq!(prop() != 0, active);
        let initial = motion::activity(h).map_or(0, |v| v.0);
        let (k, u) = now();
        let start = Instant::now();
        pump(Duration::from_millis(ms));
        let wall = start.elapsed().as_micros();
        let (kernel, user) = now();
        let frames = motion::activity(h)
            .map_or(0, |v| v.0)
            .saturating_sub(initial);
        assert_eq!(frames > 0, active);
        println!("MOTION_CPU home level={level:?} visible={visible} interval={} frames={frames} wall_us={wall} kernel_100ns={} user_100ns={} gdi={}",prop(),kernel-k,user-u,gdi());
    };
    for m in [Subtle, Off, Off, Subtle, Off, Subtle, Subtle, Off] {
        measure(m, true, 6000);
    }
    measure(Subtle, true, 1000);
    ShowWindow(h, SW_HIDE);
    assert_eq!(prop(), 0);
    measure(Subtle, false, 4500);
    measure(Off, false, 4500);
    select(Subtle);
    let mut counts = vec![];
    for _ in 0..12 {
        ShowWindow(h, SW_SHOWNOACTIVATE);
        paint();
        assert!(prop() > 0);
        assert_eq!(
            motion::activity(h).unwrap().1,
            0,
            "stale phase after reopening"
        );
        pump(Duration::from_millis(175));
        let elapsed = motion::activity(h).unwrap().1;
        assert!((1..=240).contains(&elapsed), "opening time {elapsed}");
        paint();
        assert_eq!(
            motion::activity(h).unwrap().1,
            elapsed,
            "repaint rewound the clock"
        );
        ShowWindow(h, SW_HIDE);
        assert_eq!(prop(), 0);
        counts.push(gdi());
    }
    println!("PASS twelve openings from zero with redraw preserving elapsed time");
    println!("MOTION_GDI hidden {counts:?}");
    assert!(counts[0] > 0 && counts.last().unwrap() <= &(counts[1] + 3));
    ShowWindow(h, SW_SHOWNOACTIVATE);
    paint();
}
