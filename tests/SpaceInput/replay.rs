//! Release-test executable only. Direct calls with artificial Windows structs,
//! never system input. The fixture deliberately discards every queued output.
use super::super::{Event, HookState, InputThread, DISPATCH, DRAIN, HOOK_STATE};
use super::*;
use crate::{focus, native, recorder::Recorder};
use std::{
    fs,
    io::{self, Write},
    mem::zeroed,
    sync::{
        atomic::{AtomicIsize, AtomicU64},
        mpsc, Arc,
    },
    time::Instant,
};
use windows_sys::Win32::System::Threading::{GetCurrentThreadId, Sleep};

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
    fn timeEndPeriod(ms: u32) -> u32;
}

fn signal(label: &str) {
    println!("\n{label}");
    io::stdout().flush().unwrap();
    let mut line = String::new();
    assert!(io::stdin().read_line(&mut line).unwrap() > 0);
    assert_eq!(line.trim(), "go");
}

unsafe fn deliver(msg: u32, a: u32, b: u32, data: u32, flags: u32) {
    if msg == WM_KEYDOWN || msg == WM_KEYUP || msg == WM_SYSKEYDOWN || msg == WM_SYSKEYUP {
        let k = KBDLLHOOKSTRUCT {
            vkCode: a,
            scanCode: b,
            flags,
            ..zeroed()
        };
        keyboard(0, msg as usize, &k as *const _ as isize);
    } else {
        let m = MSLLHOOKSTRUCT {
            pt: POINT {
                x: a as i32,
                y: b as i32,
            },
            mouseData: data,
            flags,
            ..zeroed()
        };
        mouse(0, msg as usize, &m as *const _ as isize);
    }
}

unsafe fn pump() -> bool {
    let mut msg: MSG = zeroed();
    let mut drained = false;
    while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
        match msg.message {
            DRAIN => {
                HOOK_STATE.with(|s| {
                    if let Some(r) = s.borrow_mut().as_mut().and_then(|s| s.recorder.as_mut()) {
                        r.checkpoint();
                        drained = true;
                    }
                });
            }
            DISPATCH => HOOK_STATE.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    s.pending.clear();
                }
            }),
            _ => {
                DispatchMessageW(&msg);
            }
        }
    }
    drained
}

unsafe fn registration(usage: u16) -> Option<RAWINPUTDEVICE> {
    let mut devices: [RAWINPUTDEVICE; 8] = zeroed();
    let mut count = devices.len() as u32;
    let n = GetRegisteredRawInputDevices(
        devices.as_mut_ptr(),
        &mut count,
        size_of::<RAWINPUTDEVICE>() as u32,
    );
    assert!(n as usize <= devices.len());
    devices[..n as usize]
        .iter()
        .find(|d| d.usUsagePage == 1 && d.usUsage == usage)
        .copied()
}

unsafe fn check_probes(window: HWND, enabled: bool) {
    for usage in [2, 6] {
        let device = registration(usage);
        if enabled {
            let d = device.unwrap();
            assert_eq!(d.hwndTarget, window);
            assert_eq!(d.dwFlags & RIDEV_DEVNOTIFY, 0);
            assert_eq!(d.dwFlags & RIDEV_INPUTSINK != 0, enabled);
        } else {
            assert!(device.is_none());
        }
    }
}

unsafe fn faults(hooks: &mut Hooks, notices: &mpsc::Receiver<Event>) {
    // A noninteractive station cannot generate hardware WM_INPUT. Exercise
    // the real registration and real hook removal; simulate activity bits only.
    let now = GetTickCount64();
    deliver(WM_KEYDOWN, 65, 30, 0, 0);
    deliver(WM_MOUSEMOVE, 10, 10, 0, 0);
    hooks.check_at(now, 0);
    hooks.check_at(now + 2_250, 0);
    check_probes(hooks.host.main, true);
    for h in &hooks.entries {
        assert!(h.probing, "raw device probe unavailable: {:?}", h.device);
    }
    // Intentionally invalidate the live handles behind their owners. This
    // simulates an OS removal, so the normal repair path must tolerate it.
    let old_mouse = hooks.entries[1].handle.raw();
    let original = hooks.entries[0].handle.raw();
    hooks.check_at(now + 2_500, Device::Keyboard as u8);
    hooks.check_at(now + 5_250, 0);
    assert_eq!(hooks.entries[0].handle.raw(), original);
    assert!(notices.try_recv().is_err());
    println!("PASS a lone raw keyboard pulse preserves the original handle");
    let now = now + 5_250;
    assert_ne!(UnhookWindowsHookEx(hooks.entries[0].handle.raw()), 0);
    for offset in [3_000, 4_500, 5_250] {
        deliver(WM_MOUSEMOVE, 13, 14, 0, 0);
        hooks.check_at(now + offset, Device::Keyboard as u8);
    }
    assert!(matches!(notices.try_recv(), Ok(Event::Restored("键盘"))));
    assert_eq!(hooks.entries[1].handle.raw(), old_mouse);
    let keyboard = hooks.entries[0].handle.raw();
    assert_ne!(keyboard, 0);
    // Missed release must not turn the next A into a repeat.
    deliver(WM_KEYDOWN, 65, 30, 0, 0);
    deliver(WM_KEYUP, 65, 30, 0, 128);
    hooks.check_at(now + 6_000, 0);
    assert_ne!(UnhookWindowsHookEx(old_mouse), 0);
    hooks.check_at(now + 7_500, 0);
    for offset in [8_250, 10_500, 11_250] {
        deliver(WM_KEYDOWN, 66, 48, 0, 0);
        deliver(WM_KEYUP, 66, 48, 0, 128);
        hooks.check_at(now + offset, Device::Mouse as u8);
    }
    assert!(matches!(notices.try_recv(), Ok(Event::Restored("鼠标"))));
    assert_eq!(hooks.entries[0].handle.raw(), keyboard);
    deliver(WM_MOUSEMOVE, 66, 88, 0, 0);
    deliver(WM_MOUSEMOVE, 69, 92, 0, 0);
    hooks.check_at(now + 12_000, 0);
    // Both channels disappear. No raw evidence during a long idle spell.
    for h in &hooks.entries {
        assert_ne!(UnhookWindowsHookEx(h.handle.raw()), 0);
    }
    hooks.check_at(now + 15_000, 0);
    hooks.check_at(now + 90_000, 0);
    assert!(notices.try_recv().is_err());
    hooks.check_at(now + 90_750, 3 | MORE_KEYBOARD);
    assert!(notices.try_recv().is_err());
    hooks.check_at(now + 91_500, 0);
    check_probes(hooks.host.main, false);
    assert!(matches!(notices.try_recv(), Ok(Event::Restored("键盘"))));
    assert!(matches!(notices.try_recv(), Ok(Event::Restored("鼠标"))));
    assert!(notices.try_recv().is_err());
    for h in &mut hooks.entries {
        assert!(h.handle.remove().unwrap(), "invalid replacement handle");
    }
}

// Exercise the real worker and thread queue too, without a test-only command
// or anything capable of removing a hook in the production executable.
unsafe fn worker_check(window: HWND) {
    let mut owner = InputThread::start(
        window,
        Default::default(),
        Arc::new(AtomicU64::new(0)),
        true,
    )
    .unwrap();
    let start = Instant::now();
    let mut restored = Vec::new();
    while start.elapsed().as_secs() < 10 && restored.len() < 2 {
        Sleep(750);
        assert!(!owner.finished());
        if start.elapsed().as_millis() >= 3_000 && restored.is_empty() {
            owner.activity = Device::Keyboard as u8 | Device::Mouse as u8;
        }
        owner.check_health();
        pump();
        while let Some(event) = owner.next_event() {
            assert!(start.elapsed().as_millis() >= u128::from(SILENCE_MS));
            match event {
                Event::KeyboardRefreshed => restored.push("键盘"),
                Event::Restored("鼠标") => restored.push("鼠标"),
                _ => panic!("a live keyboard handle must not report lost input"),
            }
        }
    }
    assert_eq!(restored, ["键盘", "鼠标"]);
    println!(
        "PASS worker quietly refreshed a live keyboard hook and reported mouse recovery in {} ms (synthetic activity)",
        start.elapsed().as_millis()
    );
    drop(owner);
    check_probes(window, false);

    let mut owner = InputThread::start(
        window,
        Default::default(),
        Arc::new(AtomicU64::new(0)),
        true,
    )
    .unwrap();
    Sleep(1_650);
    owner.check_health();
    let deadline = Instant::now();
    loop {
        let mut count = 0;
        GetRegisteredRawInputDevices(
            std::ptr::null_mut(),
            &mut count,
            size_of::<RAWINPUTDEVICE>() as u32,
        );
        if count >= 2 || deadline.elapsed().as_secs() >= 2 {
            break;
        }
        Sleep(20);
    }
    check_probes(window, true);
    owner.activity = 3;
    owner.check_health();
    drop(owner);
    check_probes(window, false);
    println!("PASS stop during pending detection removes both background registrations");
}

// Keep the real recorder, Flush and Input pipes and SQLite service. No hook or
// system input is needed to supply two independent sets of synthetic totals.
unsafe fn save_retry(profile: &std::path::Path, host: HostSender, rx: mpsc::Receiver<Event>) {
    use space_transport as ipc;
    use std::time::Duration;

    let pending = profile.join("Data/SpaceInput/Pending");
    fs::create_dir_all(pending.parent().unwrap()).unwrap();
    // A regular file in place of the test directory prevents even the first write.
    fs::File::create_new(&pending).unwrap();
    let started = Instant::now();
    let mut r = Recorder::start(profile.to_owned(), GetCurrentThreadId(), host).unwrap();
    let now = space_keys::now();
    r.counts().key(now, "fixture", "A", "A", false);
    let drain = |recorder: &mut Recorder| {
        let mut msg: MSG = zeroed();
        if PeekMessageW(&mut msg, 0, DRAIN, DRAIN, PM_REMOVE) == 0 {
            return false;
        }
        recorder.checkpoint();
        true
    };
    // Consume the startup replay request. Keep all requests before the next tick.
    while !drain(&mut r) {
        assert!(started.elapsed() < Duration::from_secs(2));
        Sleep(1);
    }
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)),
        Ok(Event::Notice(_))
    ));
    r.counts().key(now, "fixture", "B", "B", false);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let flush = |recorder: &mut Recorder| {
        runtime.block_on(async {
            let request = ipc::flush(profile);
            tokio::pin!(request);
            loop {
                tokio::select! {
                    ack = &mut request => break ack.unwrap(),
                    _ = tokio::time::sleep(Duration::from_millis(1)) => { drain(recorder); }
                }
            }
        })
    };
    assert_eq!(flush(&mut r), ipc::Ack::Unconfirmed);
    assert!(
        rx.try_recv().is_err(),
        "repeated disk warnings were not throttled"
    );
    fs::remove_file(&pending).unwrap();
    assert_eq!(flush(&mut r), ipc::Ack::Confirmed);
    // Check the actual commit before another tick, a second save or Drop can hide a false ACK.
    assert!(started.elapsed() < Duration::from_secs(5));
    // Let the independent Python harness read SQLite before we allow
    // another checkpoint. The SpaceKeys test binary has no database driver.
    let work = profile.parent().unwrap();
    fs::File::create_new(work.join("flush-confirmed")).unwrap();
    while !work.join("commit-checked").is_file() {
        assert!(started.elapsed() < Duration::from_secs(5));
        Sleep(1);
    }
    assert!(fs::read_dir(&pending).unwrap().next().is_none());
    assert_eq!(flush(&mut r), ipc::Ack::Confirmed);

    // Stop with a real caller waiting for a snapshot. A missing ACK would
    // surface as a transport error here, a positive one would be incorrect.
    let root = profile.to_owned();
    let client = std::thread::spawn(move || runtime.block_on(ipc::flush(&root)));
    let mut msg: MSG = zeroed();
    while PeekMessageW(&mut msg, 0, DRAIN, DRAIN, PM_REMOVE) == 0 {
        assert!(started.elapsed() < Duration::from_secs(5));
        Sleep(1);
    }
    r.stop().unwrap();
    assert_eq!(client.join().unwrap().unwrap(), ipc::Ack::Unconfirmed);
    println!("PASS interrupted Flush returned an explicit negative ACK");
}

fn failing_input(window: HWND, profile: std::path::PathBuf) -> InputThread {
    let pending = profile.join("Data/SpaceInput/Pending");
    fs::create_dir_all(pending.parent().unwrap()).unwrap();
    fs::File::create_new(&pending).unwrap();
    InputThread::start_with(
        window,
        Default::default(),
        Arc::new(AtomicU64::new(0)),
        true,
        move |thread, host| {
            let mut recorder = Recorder::start(profile, thread, host.clone()).unwrap();
            recorder
                .counts()
                .key(space_keys::now(), "fixture", "C", "C", false);
            Some(recorder)
        },
    )
    .unwrap()
}

#[test]
#[ignore = "only via tests/SpaceInput/compare.py in a noninteractive station"]
fn capture() {
    assert!(space_storage::isolated_station() && !space_storage::daily_mode());
    let exe = std::env::current_exe().unwrap();
    let root = exe.parent().unwrap();
    assert!(root
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("pairs-input-"));
    let profile = root.join("RustData");
    assert!(profile.join("Runtime/activity.json").is_file());
    space_storage::checked_dir(&profile).unwrap();
    let input = fs::read(root.join("fixture.bin")).unwrap();
    assert_eq!(input.len() % 24, 0);
    let events: Vec<[u32; 6]> = input
        .chunks_exact(24)
        .map(|r| {
            std::array::from_fn(|i| u32::from_le_bytes(r[i * 4..i * 4 + 4].try_into().unwrap()))
        })
        .collect();
    let mut samples = Vec::with_capacity(events.len());
    unsafe {
        let window = CreateWindowExW(
            0,
            native::wide("STATIC").as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            1,
            1,
            HWND_MESSAGE,
            0,
            0,
            std::ptr::null(),
        );
        assert_ne!(window, 0);
        let (tx, rx) = mpsc::channel();
        let host = HostSender {
            main: window,
            sender: tx,
        };
        if root.join("save-retry").is_file() {
            save_retry(&profile, host, rx);
            assert_ne!(DestroyWindow(window), 0);
            crate::host::session::check(root, failing_input);
            return;
        }
        let _focus = focus::Watch::start();
        let start_capture = || {
            let recorder =
                Recorder::start(profile.clone(), GetCurrentThreadId(), host.clone()).unwrap();
            let hooks = Hooks::install(host.clone()).unwrap();
            HOOK_STATE.with(|slot| {
                *slot.borrow_mut() = Some(HookState::new(
                    host.clone(),
                    Default::default(),
                    Arc::new(AtomicU64::new(0)),
                    Arc::new(AtomicIsize::new(0)),
                    Some(recorder),
                    true,
                ))
            });
            hooks
        };
        let mut hooks = start_capture();
        if root.join("faults").is_file() {
            faults(&mut hooks, &rx);
        } else {
            if root.join("populated").is_file() {
                HOOK_STATE.with(|slot| {
                    let mut state = slot.borrow_mut();
                    let totals = state.as_mut().unwrap().recorder.as_mut().unwrap().counts();
                    let now = space_keys::now();
                    for i in 0..100 {
                        let app = format!("fixture{i:03}");
                        for key in 'A'..='Z' {
                            let k = key.to_string();
                            totals.key(now, &app, &k, &k, false);
                        }
                    }
                });
            }
            for _ in 0..200 {
                deliver(WM_KEYDOWN, 90, 44, 0, 0);
                deliver(WM_KEYUP, 90, 44, 0, 128);
            }
            // Drain the recorder's first (immediate) interval tick only after
            // the entire warm-up. Do not charge the warm-up to an idle run.
            let waiting = Instant::now();
            while !pump() {
                assert!(waiting.elapsed().as_secs() < 4);
                Sleep(5);
            }
            assert_eq!(timeBeginPeriod(1), 0);
            signal("READY");
            let start = Instant::now();
            let mut check = 750;
            let mut panel = 0;
            for (i, [ms, msg, a, b, data, flags]) in events.into_iter().enumerate() {
                if ms > 0 {
                    loop {
                        let wait = ms.saturating_sub(start.elapsed().as_millis() as u32);
                        if wait == 0 {
                            break;
                        }
                        Sleep(wait);
                    }
                }
                if ms > 0 || i % 256 == 0 {
                    pump();
                    if start.elapsed().as_millis() >= check {
                        hooks.check(0);
                        check += 750;
                    }
                }
                if msg == 0 {
                    continue;
                }
                if msg == 0x10000 {
                    // Synthetic session boundary. Use a new recorder and hooks
                    // as on stop/resume, without sleeping or locking the PC.
                    drop(hooks);
                    HOOK_STATE.with(|s| drop(s.borrow_mut().take()));
                    pump();
                    hooks = start_capture();
                    continue;
                }
                if msg == 0x10001 {
                    panel = fs::read_to_string(root.join("panels.txt"))
                        .unwrap()
                        .lines()
                        .nth(a as usize)
                        .unwrap()
                        .parse::<HWND>()
                        .unwrap();
                    assert_ne!(IsWindow(panel), 0);
                    focus::update(panel);
                    continue;
                }
                let t = Instant::now();
                if panel == 0 {
                    deliver(msg, a, b, data, flags);
                } else {
                    let key = space_core::aggregate::Physical {
                        vk: a as u16,
                        scan: b,
                        extended: flags & 1 != 0,
                    };
                    HOOK_STATE.with(|slot| {
                        slot.borrow_mut()
                            .as_mut()
                            .unwrap()
                            .key(panel, key, msg == WM_KEYDOWN);
                    });
                }
                samples.push(t.elapsed().as_nanos() as u64);
            }
            let elapsed = start.elapsed().as_micros();
            signal("DONE");
            timeEndPeriod(1);
            samples.sort_unstable();
            let p = |i| {
                samples
                    .get(samples.len().saturating_sub(1) * i / 100)
                    .copied()
                    .unwrap_or(0)
            };
            println!(
                "TIMING {elapsed} {} {} {} {}",
                samples.len(),
                p(50),
                p(95),
                p(99)
            );
            pump();
            assert!(!rx.try_iter().any(|e| matches!(
                e,
                Event::Notice(_) | Event::Restored(_) | Event::KeyboardRefreshed
            )));
        }
        drop(hooks);
        HOOK_STATE.with(|s| drop(s.borrow_mut().take()));
        if root.join("faults").is_file() {
            worker_check(window);
        }
        assert_ne!(DestroyWindow(window), 0);
    }
}
