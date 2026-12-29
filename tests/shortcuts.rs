//! Synthetic key edges only. No hooks, SendInput, clock, files or desktop queries.
//! Based on Next/tests/SpaceInput/Program.cs, with backtick now wrapping the selection.
use space_core::engine::{Action, Action::*, Binding, Engine, Modes, Tool};
use space_keys::output::codes;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

// IDs, physical triggers, effect kind and payload are all expected values. A
// production binding cannot change this replay's inputs or expected results.
#[rustfmt::skip]
const REFERENCE: [(u8, &str, Action);50] = [
    (1, "-", Chord("PageUp")),
    (2, "=", Chord("PageDown")),
    (3, "F1", Command(Tool::Help)),
    (4, "I", Chord("Up")),
    (5, "J", Chord("Left")),
    (6, "K", Chord("Down")),
    (7, "L", Chord("Right")),
    (8, "H", Chord("Home")),
    (9, "N", Chord("End")),
    (10, "D+I", Chord("Ctrl+Up")),
    (11, "D+J", Chord("Ctrl+Left")),
    (12, "D+K", Chord("Ctrl+Down")),
    (13, "D+L", Chord("Ctrl+Right")),
    (14, "A+H", Chord("Ctrl+Home")),
    (15, "A+N", Chord("Ctrl+End")),
    (16, "S+I", Chord("Shift+Up")),
    (17, "S+J", Chord("Shift+Left")),
    (18, "S+K", Chord("Shift+Down")),
    (19, "S+L", Chord("Shift+Right")),
    (20, "A+J", Chord("Ctrl+Shift+Left")),
    (21, "A+L", Chord("Ctrl+Shift+Right")),
    (22, "C", Chord("Ctrl+C")),
    (23, "X", Chord("Ctrl+X")),
    (24, "V", Chord("Ctrl+V")),
    (25, "Z", Chord("Ctrl+Z")),
    (26, "E", Chord("Shift+;")),
    (27, "R", Chord("Shift+/")),
    (28, "T", Chord("Shift+1")),
    (29, "F", Chord("Shift+6")),
    (30, ".", Text(".", false)),
    (31, "`", Pair("``")),
    (32, "6", Stamp),
    (33, "Y", Text("“", false)),
    (34, "B", Text("：“”", true)),
    (35, "[", Pair("【】")),
    (36, "]", Pair("『』")),
    (37, "'", Pair("‘’")),
    (38, "U", Pair("「」")),
    (39, "G", Pair("“”")),
    (40, "F2", Command(Tool::SpaceNotes)),
    (41, "F7", Command(Tool::SpaceLayout)),
    (42, "F6", Command(Tool::Jilu)),
    (43, "F10", Command(Tool::ToggleThirdCandidate)),
    (44, "/", Text("/", false)),
    (45, "\\", Text("\\", false)),
    (46, "9", Pair("（）")),
    (47, "F9", Command(Tool::ToggleWordMode)),
    (48, "7", Command(Tool::PageUp)),
    (49, "8", Command(Tool::PageDown)),
    (50, "F3", Command(Tool::Snippets)),
];

fn vk(key: &str) -> u16 {
    match key {
        "F1" => VK_F1,
        "F2" => VK_F2,
        "F3" => VK_F3,
        "F6" => VK_F6,
        "F7" => VK_F7,
        "F9" => VK_F9,
        "F10" => VK_F10,
        "-" => VK_OEM_MINUS,
        "=" => VK_OEM_PLUS,
        "." => VK_OEM_PERIOD,
        "`" => VK_OEM_3,
        "[" => VK_OEM_4,
        "]" => VK_OEM_6,
        "'" => VK_OEM_7,
        "/" => VK_OEM_2,
        "\\" => VK_OEM_5,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0] as u16,
        _ => panic!("unknown physical key {key}"),
    }
}

fn expected_chord(key: &str) -> u16 {
    match key {
        "PageUp" => VK_PRIOR,
        "PageDown" => VK_NEXT,
        "Home" => VK_HOME,
        "End" => VK_END,
        "Ctrl" => VK_CONTROL,
        "Shift" => VK_SHIFT,
        ";" => VK_OEM_1,
        "Up" => VK_UP,
        "Down" => VK_DOWN,
        "Left" => VK_LEFT,
        "Right" => VK_RIGHT,
        other => vk(other),
    }
}

#[test]
fn replay_200_independent_shortcuts() {
    assert_eq!(replay_shortcuts(false), 200);
}

#[test]
fn replay_98_standard_shortcuts_in_both_word_modes() {
    assert_eq!(replay_shortcuts(true), 98);
}

fn replay_shortcuts(standard: bool) -> usize {
    let mut seen = 0;
    for prefix in [VK_SPACE, VK_F13] {
        if standard && prefix == VK_F13 {
            continue;
        }
        for word in [false, true] {
            for (id, trigger, normal) in REFERENCE {
                if standard && id == 43 {
                    continue;
                }
                let expected_id = match (word, id) {
                    (true, 5) => 11,
                    (true, 11) => 5,
                    (true, 7) => 13,
                    (true, 13) => 7,
                    _ => id,
                };
                let expected = REFERENCE.iter().find(|r| r.0 == expected_id).unwrap().2;
                let mut engine = if standard {
                    Engine::new(Modes {
                        split: false,
                        word,
                        third: true,
                    })
                } else {
                    Engine::for_split(Modes {
                        split: true,
                        word,
                        third: false,
                    })
                };
                let (leader, key) = match trigger.split_once('+') {
                    Some((leader, key)) => (vk(leader), vk(key)),
                    None => (0, vk(trigger)),
                };
                let context = format!("prefix={prefix}, word={word}, {id} / {trigger}");
                let binding = Binding::by_id(id).expect("missing legacy action ID");
                assert_eq!(
                    (binding.leader, binding.vk, binding.keys, binding.action),
                    (leader, key, trigger, normal),
                    "{context}"
                );
                assert_eq!(binding.mapped(engine.modes).id, expected_id, "{context}");
                assert_eq!(engine.edge(prefix, true), Consume, "{context}");
                if leader != 0 {
                    assert_eq!(engine.edge(leader, true), Consume, "{context}");
                }
                assert_eq!(engine.edge(key, true), expected, "{context}");
                let hit = engine.gesture.unwrap();
                assert_eq!(
                    (hit.id, hit.side, hit.binding),
                    (expected_id, if prefix == VK_F13 { 2 } else { 1 }, trigger),
                    "{context}"
                );
                if let Chord(chord) = expected {
                    let keys = chord.split('+').map(expected_chord).collect::<Vec<_>>();
                    assert_eq!(codes(chord).unwrap(), keys, "{context}");
                }
                let once = matches!(id, 3 | 31 | 35..=43 | 46 | 47 | 50);
                assert_eq!(
                    engine.edge(key, true),
                    if once { Consume } else { expected },
                    "repeat {context}"
                );
                assert_eq!(engine.gesture, (!once).then_some(hit), "repeat {context}");
                assert_eq!(
                    engine.modes,
                    Modes {
                        split: !standard,
                        word: word ^ (id == 47),
                        third: id == 43
                    },
                    "{context}"
                );
                // Prefix up first, including the holding/repeating trigger.
                assert_eq!(engine.edge(prefix, false), Consume, "{context}");
                assert_eq!(
                    engine.edge(key, true),
                    Consume,
                    "held after prefix {context}"
                );
                assert_eq!(engine.edge(key, false), Consume, "{context}");
                if leader != 0 {
                    assert_eq!(engine.edge(leader, false), Consume, "{context}");
                }
                assert!(
                    !engine.prefix() && !engine.down(leader) && !engine.down(key),
                    "{context}"
                );
                seen += 1;
            }
        }
    }
    seen
}

#[test]
fn standard_has_one_space_and_passes_standard_keys_unchanged() {
    let mut e = Engine::new(Modes {
        split: false,
        word: false,
        third: true,
    });
    assert!(!e.modes.third);
    for vk in [VK_F10, VK_F13, VK_F14, VK_F15, VK_BACK] {
        assert_eq!(e.edge(vk, true), Pass);
        assert!(e.gesture.is_none() && !e.prefix());
        assert_eq!(e.edge(vk, true), Pass);
        assert_eq!(e.edge(vk, false), Pass);
        assert!(e.gesture.is_none() && !e.prefix());
        assert_eq!(e.edge(vk, true), Pass);
        assert!(!e.reset());
    }
    assert_eq!(e.edge(VK_F13, true), Pass);
    stroke(&mut e, VK_J, Pass);
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    assert_gesture(&e, 0, 1, "Space");
    for vk in [VK_F10, VK_F14, VK_F15, VK_BACK] {
        assert_eq!(e.edge(vk, true), Pass);
        assert!(e.gesture.is_none());
        assert_eq!(e.edge(vk, false), Pass);
    }
    assert!(!e.modes.third);
    assert_eq!(e.edge(VK_J, true), Chord("Left"));
    assert_gesture(&e, 5, 1, "J");
    assert_eq!(e.edge(VK_J, false), Consume);
    assert_eq!(e.edge(VK_SPACE, false), Consume);
    assert!(!e.prefix());
    stroke(&mut e, VK_J, Pass);
    assert_eq!(e.edge(VK_F13, false), Pass);
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    assert_eq!(e.edge(VK_SPACE, false), Chord("Space"));
}

fn stroke(e: &mut Engine, key: u16, expected: Action) {
    assert_eq!(e.edge(key, true), expected);
    assert_eq!(
        e.edge(key, false),
        if expected == Pass { Pass } else { Consume }
    );
}

#[test]
fn f6_is_global_only_with_a_prefix() {
    assert_eq!(Binding::by_id(42).unwrap().action, Command(Tool::Jilu));
    for word in [false, true] {
        for third in [false, true] {
            let initial = Modes {
                split: true,
                word,
                third,
            };
            let mut e = Engine::for_split(initial);
            stroke(&mut e, VK_F6, Pass);
            for prefix in [VK_SPACE, VK_F13] {
                assert_eq!(e.edge(prefix, true), Consume);
                for leader in [0, VK_A, VK_S, VK_D] {
                    if leader != 0 {
                        assert_eq!(e.edge(leader, true), Consume);
                    }
                    assert_eq!(e.edge(VK_F6, true), Command(Tool::Jilu));
                    assert_eq!(e.edge(VK_F6, true), Consume);
                    assert_eq!(e.edge(VK_F6, false), Consume);
                    if leader != 0 {
                        assert_eq!(e.edge(leader, false), Consume);
                    }
                }
                stroke(
                    &mut e,
                    VK_J,
                    if word {
                        Chord("Ctrl+Left")
                    } else {
                        Chord("Left")
                    },
                );
                assert_eq!(e.edge(prefix, false), Consume);
                assert_eq!(e.modes, initial);
            }
        }
    }
}

#[test]
fn exceptions_only_suppress_the_intended_outputs() {
    // Check both the shared executable rule and the full-name comparison.
    for (id, _, action) in REFERENCE {
        let excluded = match id {
            24 => Some("potplayermini64.exe"),
            _ => None,
        };
        assert_eq!(Binding::excluded_executable(action), excluded, "{id}");
        for app in ["PotPlayerMini64.exe", "POTPLAYERMINI64.EXE"] {
            assert_eq!(Binding::allowed(action, app), id != 24, "{app} {id}");
        }
        for app in [
            "Obsidian.exe",
            "ExampleEditor.exe",
            "PotPlayerMini64.exe.bak",
            "ExampleEditor",
            "PotPlayerMini64",
        ] {
            assert!(Binding::allowed(action, app), "{app} {id}");
        }
    }
}

fn assert_gesture(engine: &Engine, id: u8, side: u8, binding: &str) {
    let hit = engine.gesture.expect("missing gesture on key-down");
    assert_eq!((hit.id, hit.side, hit.binding), (id, side, binding));
}

#[test]
fn overlapping_spaces_share_capture_but_attribute_each_action_once() {
    let mut e = Engine::for_split(Modes::default());
    assert_eq!(e.edge(VK_F13, true), Consume);
    assert_gesture(&e, 0, 2, "F13");
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    assert_gesture(&e, 0, 1, "Space");
    // Auto-repeat cannot make the right space the most recent physical press.
    assert_eq!(e.edge(VK_F13, true), Consume);
    assert_eq!(e.gesture, None);
    assert_eq!(e.edge(VK_F2, true), Command(Tool::SpaceNotes));
    assert_gesture(&e, 40, 1, "F2");
    assert_eq!(e.edge(VK_F2, false), Consume);
    assert_eq!(e.gesture, None);
    assert_eq!(e.edge(VK_J, true), Chord("Left"));
    assert_gesture(&e, 5, 2, "J");

    // Releasing one space keeps the other active, including on a held trigger.
    assert_eq!(e.edge(VK_SPACE, false), Consume);
    assert_eq!(e.edge(VK_F6, true), Command(Tool::Jilu));
    assert_gesture(&e, 42, 2, "F6");
    assert_eq!(e.edge(VK_F6, false), Consume);
    assert_eq!(e.edge(VK_J, true), Chord("Left"));
    assert_gesture(&e, 5, 2, "J");
    assert_eq!(e.edge(VK_F13, false), Consume);
    assert_eq!(e.edge(VK_J, true), Consume);
    assert_eq!(e.gesture, None);
    assert_eq!(e.edge(VK_J, false), Consume);
}

#[test]
fn each_space_tap_is_independent_until_a_shortcut_claims_it() {
    let mut e = Engine::for_split(Modes {
        split: true,
        word: false,
        third: true,
    });
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    stroke(&mut e, VK_J, Chord("Left"));
    assert_eq!(e.edge(VK_F13, true), Consume);
    stroke(&mut e, VK_Q, Pass);
    assert_eq!(e.edge(VK_F14, true), Backspace { up: false });
    assert_eq!(e.edge(VK_F14, false), Backspace { up: true });
    assert_eq!(e.edge(VK_SPACE, false), Consume);
    assert_eq!(e.edge(VK_F13, false), Candidate);
    assert_eq!(e.gesture, None);
}

#[test]
fn one_shot_repeat_claims_a_fresh_space_without_counting_or_toggling_again() {
    let mut e = Engine::for_split(Modes::default());
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    assert_eq!(e.edge(VK_F9, true), Command(Tool::ToggleWordMode));
    assert_gesture(&e, 47, 1, "F9");
    assert_eq!(e.edge(VK_SPACE, false), Consume);
    assert_eq!(e.edge(VK_F13, true), Consume);
    assert_eq!(e.edge(VK_F9, true), Consume);
    assert_eq!(e.gesture, None);
    assert!(e.modes.word);
    assert_eq!(e.edge(VK_F9, false), Consume);
    assert_eq!(e.edge(VK_F13, false), Consume);
}

#[test]
fn a_leader_survives_one_space_release_but_does_not_reappear_by_itself() {
    let mut e = Engine::for_split(Modes::default());
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    assert_eq!(e.edge(VK_F13, true), Consume);
    assert_eq!(e.edge(VK_D, true), Consume);
    assert_eq!(e.edge(VK_F13, false), Consume);
    assert_eq!(e.edge(VK_J, true), Chord("Ctrl+Left"));
    assert_gesture(&e, 11, 1, "D+J");
    assert_eq!(e.edge(VK_S, true), Consume);
    assert_eq!(e.edge(VK_J, true), Chord("Shift+Left"));
    assert_gesture(&e, 17, 1, "S+J");
    assert_eq!(e.edge(VK_S, false), Consume);
    assert_eq!(e.edge(VK_J, true), Chord("Left"));
    assert_gesture(&e, 5, 1, "J");

    // D is still held. Only another physical down event can make it active.
    assert_eq!(e.edge(VK_D, true), Consume);
    assert_eq!(e.edge(VK_J, true), Chord("Ctrl+Left"));
    assert_eq!(e.edge(VK_SPACE, false), Consume);
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    assert_eq!(e.edge(VK_J, true), Chord("Left"));
    assert_eq!(e.edge(VK_D, false), Consume);
    assert_eq!(e.edge(VK_J, false), Consume);
    assert_eq!(e.edge(VK_SPACE, false), Consume);
}

#[test]
fn leaders_fallback_and_release_ownership() {
    for prefix in [VK_SPACE, VK_F13] {
        let mut e = Engine::for_split(Modes::default());
        assert_eq!(e.edge(VK_J, true), Pass);
        assert_eq!(e.edge(prefix, true), Consume);
        assert_eq!(e.edge(VK_J, true), Pass);
        assert_eq!(e.edge(VK_J, false), Pass);
        assert_eq!(e.edge(VK_D, true), Consume);
        stroke(&mut e, VK_J, Chord("Ctrl+Left"));
        stroke(&mut e, VK_C, Chord("Ctrl+C"));
        assert_eq!(e.edge(VK_S, true), Consume);
        assert_eq!(e.edge(VK_D, false), Consume);
        stroke(&mut e, VK_J, Chord("Shift+Left"));
        assert_eq!(e.edge(VK_S, false), Consume);
        stroke(&mut e, VK_J, Chord("Left"));
        assert_eq!(e.edge(prefix, false), Consume);
        stroke(&mut e, VK_D, Pass);
        stroke(&mut e, VK_J, Pass);
    }
    let mut e = Engine::for_split(Modes {
        split: true,
        word: false,
        third: true,
    });
    assert_eq!(e.edge(VK_F13, true), Consume);
    assert_eq!(e.edge(VK_SPACE, true), Consume);
    stroke(&mut e, VK_J, Chord("Left"));
    stroke(&mut e, VK_F2, Command(Tool::SpaceNotes));
    assert_eq!(e.edge(VK_SPACE, false), Consume);
    assert_eq!(e.edge(VK_F13, false), Consume);
}

#[test]
fn candidate_and_word_switches_can_be_reversed_without_reset() {
    let mut e = Engine::for_split(Modes::default());
    for enabled in [true, false] {
        assert_eq!(e.edge(VK_F13, true), Consume);
        stroke(&mut e, VK_F9, Command(Tool::ToggleWordMode));
        stroke(&mut e, VK_F10, Command(Tool::ToggleThirdCandidate));
        assert_eq!(
            e.modes,
            Modes {
                split: true,
                word: enabled,
                third: enabled
            }
        );
        stroke(
            &mut e,
            VK_L,
            if enabled {
                Chord("Ctrl+Right")
            } else {
                Chord("Right")
            },
        );
        assert_eq!(e.edge(VK_F13, false), Consume);
        for prefix in [VK_SPACE, VK_F13] {
            assert_eq!(e.edge(prefix, true), Consume);
            assert_eq!(e.edge(prefix, true), Consume);
            assert_eq!(
                e.edge(prefix, false),
                if enabled && prefix == VK_F13 {
                    Candidate
                } else {
                    Chord("Space")
                }
            );
            assert_eq!(e.edge(prefix, false), Pass);
        }
        for modifier in [
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ] {
            assert_eq!(e.edge(modifier, true), Pass);
            assert_eq!(e.edge(VK_F13, true), Consume);
            assert_eq!(e.edge(VK_F13, false), Chord("Space"));
            assert_eq!(e.edge(modifier, false), Pass);
        }
    }
}

#[test]
fn repeated_backspace_and_reset_release_exactly_once() {
    for (first, last) in [(VK_F14, VK_F15), (VK_F15, VK_F14)] {
        let modes = Modes {
            split: true,
            word: true,
            third: true,
        };
        let mut e = Engine::for_split(modes);
        e.functions = e.functions.assign(50, 8);
        stroke(&mut e, VK_BACK, Pass);
        for k in [first, first, last] {
            assert_eq!(e.edge(k, true), Backspace { up: false });
        }
        assert_eq!(e.edge(first, false), Consume);
        assert_eq!(e.edge(last, false), Backspace { up: true });
        assert!(!e.reset());
        e.edge(VK_LWIN, true);
        e.edge(VK_SPACE, true);
        e.edge(VK_A, true);
        e.edge(last, true);
        assert!(e.reset());
        assert!(!e.reset());
        assert_eq!(e.modes, modes);
        assert_eq!(e.functions.number(50), Some(8));
        assert!(!e.win() && !e.prefix() && !e.down(VK_A));
        for k in [last, VK_LWIN, VK_SPACE, VK_A] {
            assert_eq!(e.edge(k, false), Pass);
        }
        stroke(&mut e, VK_J, Pass);
    }
}
