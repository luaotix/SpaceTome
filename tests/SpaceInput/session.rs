//! Called only by the release replay in a private station with synthetic data.
use super::*;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::HWND;

pub(crate) unsafe fn check(root: &Path, failing_input: fn(HWND, PathBuf) -> InputThread) {
    assert!(space_storage::isolated_station() && !space_storage::daily_mode());
    let frame = Frame::new().unwrap();
    let main = frame.main;
    let mut host = Host {
        host_notices: None,
        frame,
        service: None,
        desktop: true,
        settings: HotkeySettings::open(&root.join("RustData")).unwrap(),
        shortcuts: Default::default(),
        practice: Engine::new(Default::default()),
        input: None,
        pending_save_error: None,
        input_epoch: Arc::new(AtomicU64::new(0)),
        selection_job: None,
    };
    let popup = FindWindowW(native::wide(view::notice::CLASS).as_ptr(), std::ptr::null());
    assert_ne!(popup, 0);
    let prepare = |host: &mut Host, name: &str| {
        host.stop_input();
        host.frame.notices.clear();
        host.input = Some(failing_input(main, root.join(name)));
    };
    // Like daily_station.py, inspect the window's own visibility. The parent
    // desktop in a private station is not the user's visible desktop.
    let visible = || GetWindowLongW(popup, GWL_STYLE) as u32 & WS_VISIBLE != 0;
    let warning = || {
        let mut text = [0; 256];
        let n = GetWindowTextW(popup, text.as_mut_ptr(), text.len() as i32);
        let caption = String::from_utf16_lossy(&text[..n as usize]);
        assert!(
            visible() && caption.contains("最后一批统计未能写入"),
            "{caption}"
        );
    };
    let command = |host: &mut Host, id: u16| {
        host.dispatch(&MSG {
            hwnd: main,
            message: frame::CMD,
            wParam: id as usize,
            ..zeroed()
        });
    };
    let session = |host: &mut Host, reason: usize, suspended: bool| {
        host.dispatch(&MSG {
            hwnd: main,
            message: frame::SESSION,
            wParam: reason,
            lParam: suspended as isize,
            ..zeroed()
        });
    };

    modal_delivery(&mut host, popup);
    prepare(&mut host, "pause");
    command(&mut host, view::PAUSE);
    assert!(host.shortcuts.disabled && host.input.is_none());
    warning();
    command(&mut host, view::PAUSE);
    assert!(host.input.is_some());
    prepare(&mut host, "reload");
    command(&mut host, view::RELOAD);
    assert!(host.input.is_some());
    warning();
    println!("PASS write failure on pause and reload leaves host interactive with visible notice");

    prepare(&mut host, "suspend");
    let reasons = [
        frame::LOCKED,
        frame::SLEEPING,
        frame::DISCONNECTED,
        frame::ENDING_SESSION,
    ];
    for reason in reasons {
        session(&mut host, reason, true);
    }
    for reason in reasons.into_iter().rev() {
        assert!(host.input.is_none() && host.pending_save_error.is_some());
        assert!(!visible());
        session(&mut host, reason, false);
    }
    assert!(host.input.is_some() && host.pending_save_error.is_none());
    warning();
    println!(
        "PASS overlapping session stops defer the warning until the last resume and restore input"
    );

    prepare(&mut host, "transfer");
    assert_eq!(host.finish_input(ExitReason::Transfer), ExitCode::FAILURE);
    prepare(&mut host, "shutdown");
    // WM_ENDSESSION can reach this window before the query is processed.
    SendMessageW(main, WM_ENDSESSION, 1, 0);
    let mut msg: MSG = zeroed();
    assert_ne!(
        PeekMessageW(&mut msg, main, frame::SESSION, frame::SESSION, PM_REMOVE),
        0
    );
    host.dispatch(&msg);
    assert_ne!(
        PeekMessageW(&mut msg, main, frame::CMD, frame::CMD, PM_REMOVE),
        0
    );
    assert!(matches!(host.dispatch(&msg), MessageResult::Exit));
    assert_eq!(host.finish_input(ExitReason::Ordinary), ExitCode::FAILURE);
    println!("PASS transfer and session termination return failure without a blocking dialog");

    session(&mut host, frame::ENDING_SESSION, false);
    prepare(&mut host, "ordinary");
    std::fs::File::create_new(root.join("ordinary-exit")).unwrap();
    assert_eq!(host.finish_input(ExitReason::Ordinary), ExitCode::FAILURE);
    assert!(host.input.is_none() && root.join("ordinary/Data/SpaceInput/Pending").is_file());
    println!("PASS persistent write failure reached the host synchronously on stop");
}

// Run the real TrackPopupMenu loop on the private station. The outer loop
// cannot dispatch any of the three wake-ups while the menu is open.
unsafe fn modal_delivery(host: &mut Host, popup: HWND) {
    use service::Request;
    use std::time::Duration;
    let main = host.frame.main;
    let (service, listener, requests, status, notices) = service::modal_fixture();
    let _panel = view::panel::create(Some(&service)).unwrap();
    assert_ne!(view::panel::hwnd(), 0);
    host.service = Some(service);
    host.host_notices = Some(listener);
    let request = |host: &Host| {
        view::panel::request(host.service.as_ref());
        let Request::Panel(reply) = requests
            .try_recv()
            .expect("panel blocked by previous reply")
        else {
            panic!()
        };
        reply
    };
    let reply = request(host);
    let send = std::thread::spawn(move || {
        let class = native::wide("#32768");
        let open = (0..150).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            let menu = FindWindowW(class.as_ptr(), std::ptr::null());
            let mut pid = 0;
            menu != 0 && GetWindowThreadProcessId(menu, &mut pid) != 0 && pid == std::process::id()
        });
        let sent = open
            && reply.send(None).is_ok()
            && status.send(("菜单内统计回执", false)).is_ok()
            && notices
                .send(space_transport::HostNotice {
                    title: "SpaceTome · 机况提醒",
                    text: "菜单内机况提醒".into(),
                })
                .is_ok()
            && [service::PANEL_READY, service::HOST_NOTICE, service::STATUS]
                .into_iter()
                .all(|id| PostMessageW(main, id, 0, 0) != 0);
        // WM_CANCELMODE follows all three messages on the same queue.
        PostMessageW(main, WM_CANCELMODE, 0, 0);
        assert!(sent);
        (status, notices)
    });
    host.dispatch(&MSG {
        hwnd: main,
        message: frame::CMD,
        wParam: frame::TRAY_MENU as _,
        ..zeroed()
    });
    let (status, notices) = send.join().unwrap();
    let caption = || {
        let mut buf = [0; 256];
        let len = GetWindowTextW(popup, buf.as_mut_ptr(), buf.len() as _);
        String::from_utf16_lossy(&buf[..len as usize])
    };
    let second = request(host);
    assert!(
        caption().contains("菜单内统计回执") && caption().contains("菜单内机况提醒"),
        "{}",
        caption()
    );
    let tick = MSG {
        hwnd: main,
        message: WM_TIMER,
        wParam: DESKTOP_CHECK_TIMER,
        ..zeroed()
    };
    host.dispatch(&tick);
    // An old or duplicate wake-up cannot cancel an unfinished newer request.
    host.dispatch(&MSG {
        hwnd: main,
        message: service::PANEL_READY,
        ..zeroed()
    });
    // No wake-ups at all: the next desktop check must recover all queues.
    host.frame.notices.clear();
    status.send(("补收统计回执", false)).unwrap();
    notices
        .send(space_transport::HostNotice {
            title: "SpaceTome · 机况提醒",
            text: "补收机况提醒".into(),
        })
        .unwrap();
    second.send(None).expect("unfinished reply was dropped");
    host.dispatch(&tick);
    assert!(caption().contains("补收统计回执") && caption().contains("补收机况提醒"));
    host.frame.notices.clear();
    drop(request(host)); // A disconnected sender must also release the slot.
    host.dispatch(&tick);
    request(host).send(None).unwrap();
    host.dispatch(&tick);
    host.service = None;
    host.host_notices = None;
    host.frame.notices.clear();
    println!("PASS real modal menu recovered panel, notification and status; timer fallback, pending and disconnected receivers");
}
