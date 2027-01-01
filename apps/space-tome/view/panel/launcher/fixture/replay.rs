//! Opt-in client-area sequence, only on the visual test's private desktop.
//! No screen capture. The suffix records how many 30 Hz samples the frame
//! lasts, so pauses require a single bitmap and no sleeping or polling.
use super::desk::{Action, Piece};
use super::*;

pub(super) fn desk(h: HWND, capture: &impl Fn(HWND, &str)) {
    let root = crate::test_output::root().join(format!("desk-replay-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let mut source = space_storage::theme::Source::open(&root, 0);
    source
        .update(|s| {
            s.theme = "Desk".into();
            s.motion = space_theme::Motion::Natural;
        })
        .unwrap();
    let old = use_state(|s| {
        let path = root.join("Config/SpaceKeys/launcher.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = (
            std::mem::replace(&mut s.appearance, source),
            std::mem::replace(&mut s.path, path),
            std::mem::replace(&mut s.revision, Revision::Known(None)),
            s.cfg.clone(),
        );
        s.main_page(None);
        original
    })
    .unwrap();
    let seq = Cell::new(0);
    let frame = |ticks: i32| {
        if use_state(|s| s.scale != 1.2).unwrap() {
            fixture_scale(1.2);
        }
        capture(h, &format!("launch-replay-{:03}-{ticks:03}", seq.get()));
        seq.set(seq.get() + 1);
    };
    let point = |op: Op| {
        use_state(|s| {
            let Box2(x, y, w, h) = s
                .hits
                .iter()
                .filter(|hit| hit.op == op)
                .min_by_key(|hit| hit.area.2 * hit.area.3)
                .unwrap_or_else(|| panic!("missing {op:?}"))
                .area;
            assert_eq!(s.at(x + w / 2, y + h / 2).map(|hit| hit.op), Some(op));
            (x + w / 2, y + h / 2)
        })
        .unwrap()
    };
    let send = |msg, (x, y): (i32, i32)| {
        let scale = use_state(|s| s.scale).unwrap();
        let px = |v: i32| (f64::from(v) * scale).round() as isize;
        unsafe {
            SendMessageW(
                h,
                msg,
                usize::from(msg == WM_LBUTTONDOWN),
                px(x) | (px(y) << 16),
            );
        }
    };
    let moves = |frames: i32, hold| {
        let start = use_state(|s| {
            s.sync_icons(space_theme::Motion::Natural);
            Instant::now()
        })
        .unwrap();
        for i in 0..frames {
            use_state(|s| {
                s.advance_icons(start + Duration::from_micros(i as u64 * 1_000_000 / 30))
            });
            frame(1);
        }
        use_state(|s| {
            s.advance_icons(start + Duration::from_millis(500));
            assert!(!s.feedback.ticking && s.desk.animation.is_none());
        });
        frame(hold);
    };
    let click = |op: Op, dwell| {
        let pos = point(op);
        send(WM_MOUSEMOVE, pos);
        if use_state(|s| s.hits.iter().any(|hit| hit.op == op && hit.icon)).unwrap() {
            moves(5, 3);
            send(WM_LBUTTONDOWN, pos);
            moves(3, 1);
        } else {
            frame(6);
            send(WM_LBUTTONDOWN, pos);
        }
        send(WM_LBUTTONUP, pos);
        if use_state(|s| s.desk.animation.is_some()).unwrap() {
            moves(10, dwell);
        } else {
            frame(dwell);
        }
    };
    let drag = |id: Piece, end: (i32, i32)| {
        let start = point(Op::Desk(Action::Pick(id)));
        send(WM_MOUSEMOVE, start);
        frame(5);
        send(WM_LBUTTONDOWN, start);
        for i in 1..=24 {
            let t = (1. - (std::f64::consts::PI * i as f64 / 24.).cos()) * 0.5;
            let mix = |a: i32, b: i32| a + (f64::from(b - a) * t).round() as i32;
            send(WM_MOUSEMOVE, (mix(start.0, end.0), mix(start.1, end.1)));
            frame(1);
        }
        send(WM_LBUTTONUP, end);
        moves(6, 10);
    };
    frame(27);
    click(Op::Desk(Action::Open(1)), 28);
    click(Op::Desk(Action::Close), 8);
    click(Op::Desk(Action::Open(0)), 26);
    click(Op::Desk(Action::Close), 8);
    click(Op::Desk(Action::Arrange), 12);
    click(Op::Desk(Action::Shelf), 36);
    click(Op::Desk(Action::Add(Piece::Plant)), 10);
    drag(Piece::Plant, (471, 183));
    click(Op::Desk(Action::Turn(-15)), 9);
    drag(Piece::Calendar, (583, 188));
    click(Op::Desk(Action::Save), 25);
    use_state(|s| {
        let saved = Config::load(&s.path).unwrap();
        assert!(saved.desk.as_ref().unwrap().valid());
        assert_eq!(saved.desk, s.cfg.desk);
        assert!(s.on_desk() && !s.decorating());
    });
    click(Op::ToggleExpand, 36);
    use_state(|s| {
        assert_eq!(s.display(), Some(Tab::Today));
        s.stop_icons();
        (s.appearance, s.path, s.revision, s.cfg) = old;
        s.main_page(None);
        s.visits.clear();
    });
    println!(
        "PASS Desk {} private client frames, natural motion and saved layout",
        seq.get()
    );
}
