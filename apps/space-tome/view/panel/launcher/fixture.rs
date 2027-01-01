//! Draw into the same private, process-owned DIB as the existing panel tests.
use super::*;
use std::sync::Arc;
use window::use_state;
mod replay;

/// The tray menu pumps messages even while the launcher is hidden.
/// Mark the synthetic catalog ready before that first message loop.
pub(crate) fn prepare_fixture() {
    use_state(|s| {
        assert!(s.index.pending.is_none());
        s.index.scanned = Some(Instant::now());
    })
    .unwrap();
}
pub(crate) fn exercise(capture: impl Fn(HWND, &str)) {
    let h = use_state(|s| {
        trial::populate(s, true);
        s.h
    })
    .unwrap();
    chords(h);
    let (_popup, other) =
        unsafe { popup("SpaceTome.TestFocus", "test", Some(DefWindowProcW)).unwrap() };
    launch_chords(h, other);
    open();
    assert!(unsafe { IsWindowVisible(h) != 0 });
    let blur = || unsafe {
        ShowWindow(other, SW_SHOW);
        SetForegroundWindow(other);
        SetActiveWindow(other);
        assert_ne!(GetActiveWindow(), h);
        // Deactivation leaves a retained panel underneath the newly active window.
        assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
        assert_eq!(GetWindowLongW(other, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
        assert_ne!(
            SetWindowPos(
                other,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
            ),
            0
        );
        let mut above = GetWindow(h, GW_HWNDPREV);
        while above != 0 && above != other {
            above = GetWindow(above, GW_HWNDPREV);
        }
        assert_eq!(above, other);
        assert_ne!(GetForegroundWindow(), h);
        let mut msg: MSG = zeroed();
        let code = window::BLURRED;
        assert_ne!(PeekMessageW(&mut msg, h, code, code, PM_REMOVE), 0);
        DispatchMessageW(&msg);
        ShowWindow(other, SW_HIDE);
        if IsWindowVisible(h) == 0 {
            return false;
        }
        SetActiveWindow(h);
        true
    };
    let search = use_state(|s| s.edits[0]).unwrap();
    test_ctrl_d(search, false);
    assert!(crate::popup::fixture_down(h, true).is_none());
    assert!(blur());
    use_state(|s| {
        assert!(s.pinned && s.picker.is_none());
        s.dispatch("example".into(), false, None, "test");
        assert!(s.visible);
        s.main_page(None);
    });
    capture(h, "launch-pinned");
    test_ctrl_d(search, true);
    use_state(|s| {
        assert_eq!(s.picker, Some(Picker::Location));
        s.perform(Op::Section(Section::Appearance));
        s.perform(Op::Appearance(AppearancePage::Typography));
    });
    capture(h, "launch-pinned-settings");
    test_ctrl_d(settings_hwnd(), false);
    assert_eq!(use_state(|s| s.pinned), Some(false));
    assert!(!blur());
    assert!(!shown(settings_hwnd()));
    use_state(|s| {
        s.invoke();
        assert!(s.visible && s.page == Page::Settings && s.options.section == Section::Appearance);
        assert!(unsafe { IsWindowVisible(settings_hwnd()) } != 0);
        s.dismiss(false);
    });
    open();
    test_ctrl_d(search, false);
    unsafe {
        SendMessageW(h, WM_CLOSE, 0, 0);
    }
    assert!(!shown(h));
    open();
    assert_eq!(use_state(|s| s.pinned), Some(false));
    measure_transitions(h);
    capture(h, "launch-today");
    verify_hover(
        h,
        &[
            (173, 103),
            (84, 232),
            (474, 232),
            (211, 396),
            (382, 396),
            (620, 410),
            (772, 102),
        ],
    );
    for (tab, name) in [
        (Some(Tab::Tools), "launch-tools"),
        (Some(Tab::Monitor), "launch-monitor"),
        (None, "launch-quick"),
    ] {
        use_state(|s| s.main_page(tab));
        capture(h, name);
    }
    desk_samples(h, &capture);
    for (theme, name) in [
        ("NordLight", "launch-nordlight"),
        ("Senyu", "launch-senyu"),
        ("Glass", "launch-glass"),
        ("White", "launch-white"),
        ("Nord", "launch-nord"),
    ] {
        use_state(|s| {
            s.theme = theme.into();
            s.arrange(false);
        });
        capture(h, name);
        if theme == "NordLight" {
            let original = style();
            for (body, secondary) in [(22, 19), (30, 26)] {
                let mut large = original.clone();
                large.body = body;
                large.secondary = secondary;
                large.numbers = 23;
                preferences::apply(large);
                let prefix = format!("{name}-reading-{body}");
                use_state(|s| s.main_page(None));
                capture(h, &prefix);
                use_state(|s| s.main_page(Some(Tab::Today)));
                capture(h, &format!("{prefix}-today"));
                use_state(|s| s.perform(Op::Section(Section::Appearance)));
                capture(h, &format!("{prefix}-settings"));
                use_state(|s| s.perform(Op::Appearance(AppearancePage::Typography)));
                capture(h, &format!("{prefix}-type"));
                use_state(|s| {
                    s.settings_back();
                    s.perform(Op::Section(Section::Keys));
                });
                capture(h, &format!("{prefix}-keys"));
                use_state(|s| s.perform(Op::Section(Section::Search)));
                capture(h, &format!("{prefix}-search-settings"));
                use_state(|s| s.main_page(Some(Tab::Monitor)));
                capture(h, &format!("{prefix}-monitor"));
                use_state(|s| {
                    s.main_page(None);
                    s.query = "峡湾".into();
                    window::set(s.edits[0], &s.query);
                    s.file_mode = true;
                    s.results.rows = (1..=5)
                        .map(|i| Item::disk(&format!(r"E:\示例\北方港口\图册\第 {i} 册\雪山与峡湾 · 冬季灯塔及航线资料汇编（第 {i} 次修订）.txt"), false))
                        .collect();
                    s.results.total = 13;
                    s.results.selected = 1;
                    s.arrange(false);
                });
                capture(h, &format!("{prefix}-files"));
                use_state(|s| s.main_page(None));
            }
            preferences::apply(original);
            use_state(|s| s.arrange(false));
        }
        let art = draw::palette(theme).art;
        if let Some(image) = art.panorama().filter(|img| img.opening_count() > 0) {
            unsafe {
                crate::window_tests::motion::check_home(h, image.opening_count(), art, || {
                    draw::active_opening(art)
                });
            }
        }
        let timing = std::env::var("SPACE_MOTION_TIMING").unwrap_or_default();
        if theme
            == match timing.as_str() {
                "Senyu" | "NordLight" => timing.as_str(),
                _ => "Nord",
            }
        {
            unsafe {
                // This test never writes to a user's settings or relies on
                // the calling checkout's theme selection.
                let unique = format!(
                    "motion-profile-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                );
                let root = crate::test_output::root().join(unique);
                std::fs::create_dir(&root).unwrap();
                let mut profile = space_storage::theme::Source::open(&root, 0);
                profile.update(|s| s.theme = theme.into()).unwrap();
                let ids = |s: &State| {
                    s.results
                        .rows
                        .iter()
                        .map(|item| item.id.clone())
                        .collect::<Vec<_>>()
                };
                let (prior, rows) =
                    use_state(|s| (std::mem::replace(&mut s.appearance, profile), ids(s))).unwrap();
                crate::window_tests::motion::costs(h, |mode| {
                    use_state(|s| {
                        s.perform(Op::Motion(mode));
                        assert_eq!(s.appearance.settings().motion, mode);
                        assert_eq!(s.theme, theme);
                    })
                    .unwrap();
                });
                use_state(|s| {
                    s.appearance = prior;
                    crate::view::appearance::install(s.appearance.settings());
                    assert!(s.index.pending.is_none());
                    assert_eq!(
                        ids(s),
                        rows,
                        "synthetic catalog changed during the motion test"
                    );
                })
                .unwrap();
            }
        }
        verify_hover(h, &[(163, 169), (75, 309), (694, 42), (202, 407)]);
        use_state(|s| s.main_page(Some(Tab::Today)));
        capture(h, &format!("{name}-today"));
        if draw::palette(theme).continuous() {
            verify_hover(h, &[(186, 236), (422, 240), (207, 394), (365, 394)]);
        }
        if theme == "Nord" {
            let before = print::CLOCK.with(|t| t.replace(1235));
            capture(h, "launch-nord-night");
            print::CLOCK.with(|t| t.set(before));
        }
        use_state(|s| s.perform(Op::Section(Section::Appearance)));
        capture(h, &format!("{name}-settings"));
        if space_theme::find(theme).unwrap().available {
            for (module, screen) in [
                (space_theme::Module::Host, "gallery"),
                (space_theme::Module::Sound, "mixer-policy"),
                (space_theme::Module::Notes, "note-policy"),
                (space_theme::Module::Clip, "clip-policy"),
            ] {
                use_state(|s| s.perform(Op::Appearance(AppearancePage::Choose(module))));
                capture(h, &format!("{name}-{screen}"));
                if module == space_theme::Module::Host && theme == "Nord" {
                    exercise_large_catalog(h, &capture);
                }
                use_state(|s| s.settings_back());
            }
        }
        use_state(|s| s.perform(Op::Appearance(AppearancePage::Typography)));
        unsafe { super::super::fixture() }
        capture(h, &format!("{name}-typography"));
        if draw::palette(theme).continuous() {
            verify_editor_surface(h);
        }
        use_state(|s| s.settings_back());
        if space_theme::find(theme).unwrap().available {
            use_state(|s| s.perform(Op::Section(Section::Keys)));
            capture(h, &format!("{name}-keys"));
            if matches!(theme, "NordLight" | "Senyu" | "Nord") {
                recovery_options(h, other, name, &capture);
                use_state(|s| s.perform(Op::Section(Section::Keys)));
            }
            use_state(|s| s.perform(Op::Edit(Editor::Site)));
            capture(h, &format!("{name}-sites"));
            use_state(|s| {
                // Leave the editor as the user would. A hidden site editor
                // would otherwise suppress the next theme's home animation.
                s.settings_back();
                assert!(s.options.editor == Editor::None);
                s.main_page(Some(Tab::Tools));
            });
            capture(h, &format!("{name}-tools"));
            use_state(|s| s.main_page(Some(Tab::Monitor)));
            capture(h, &format!("{name}-monitor"));
        }
        use_state(|s| s.main_page(None));
    }
    use_state(|s| {
        s.theme = "Mist".into();
        s.perform(Op::Settings);
    });
    capture(h, "launch-settings");
    for (op, name) in [
        (Op::Edit(Editor::Site), "launch-sites"),
        (Op::Edit(Editor::Type), "launch-types"),
        (Op::Edit(Editor::Folder), "launch-folders"),
        (Op::KeyScope(KeyGroup::Panel), "launch-hotkey"),
        (Op::Section(Section::Dashboard), "launch-personalize"),
        (Op::Section(Section::Search), "launch-preferences"),
        (Op::Section(Section::Keys), "launch-shortcuts"),
        (Op::KeyScope(KeyGroup::Global), "launch-modules"),
        (Op::Function(51), "launch-recording"),
        (Op::Section(Section::Sound), "launch-mixer"),
        (Op::Section(Section::Control), "launch-control"),
        (Op::Section(Section::Snippets), "launch-snippets-settings"),
        (Op::Section(Section::Input), "launch-input"),
        (Op::Section(Section::About), "launch-about"),
        (Op::About(AboutPage::Credits), "launch-credits"),
        (Op::Section(Section::Monitor), "launch-readings"),
        (Op::MonitorSettings(4), "launch-refresh"),
        (Op::MonitorSettings(5), "launch-taskbar-glass"),
        (Op::MonitorSettings(6), "launch-hardware"),
        (Op::Section(Section::Appearance), "launch-appearance"),
    ] {
        use_state(|s| {
            s.perform(op);
            if op == Op::Function(51) {
                s.options.held_space = Some(1);
            }
        });
        if unsafe { IsWindowVisible(settings_hwnd()) != 0 } {
            unsafe { super::super::fixture() }
        }
        capture(h, name);
        for sample in space_theme::available().filter(|s| {
            s.palette.continuous()
                || s.palette.tactile()
                    && matches!(
                        name,
                        "launch-readings"
                            | "launch-refresh"
                            | "launch-hardware"
                            | "launch-taskbar-glass"
                            | "launch-control"
                            | "launch-hotkey"
                            | "launch-personalize"
                            | "launch-preferences"
                    )
        }) {
            use_state(|s| {
                s.theme = sample.id.into();
                s.arrange(false);
            });
            if unsafe { IsWindowVisible(settings_hwnd()) != 0 } {
                unsafe { super::super::fixture() }
            }
            capture(
                h,
                &name.replace(
                    "launch-",
                    &format!("launch-{}-", sample.id.to_ascii_lowercase()),
                ),
            );
        }
        use_state(|s| {
            s.theme = "Mist".into();
            s.arrange(false);
        });
    }
    use_state(|s| {
        s.perform(Op::Section(Section::Search));
        s.options.find = "GPL".into();
        let hits = s.setting_matches();
        assert_eq!(hits[0].1, Op::About(AboutPage::Credits));
        s.perform(Op::SettingHit(0));
        assert_eq!(s.options.section, Section::About);
        assert_eq!(s.options.about, AboutPage::Credits);
        assert!(!s.finding());
        s.settings_back();
        assert_eq!(s.options.about, AboutPage::Overview);
        s.settings_back();
        assert_eq!(s.options.find, "GPL");
    });
    let before = use_state(|s| {
        s.main_page(None);
        s.generation
    })
    .unwrap();
    // One native burst, with a correction, then an action that beats the
    // posted refresh. The next action must already see the corrected row.
    unsafe {
        for c in ['知', '乎', 'x', '\x08'] {
            SendMessageW(search, WM_CHAR, c as usize, 1);
        }
        assert_eq!(window::text(search), "知乎");
        let code = window::QUERY_CHANGED;
        let mut msg = zeroed();
        assert_ne!(PeekMessageW(&mut msg, h, code, code, PM_REMOVE), 0);
        use_state(|s| {
            assert_eq!(s.generation, before + 1);
            assert_eq!(s.query, "知乎");
            assert_eq!(s.results.rows[0].id, "site:a");
        })
        .unwrap();
        DispatchMessageW(&msg);
        assert_eq!(PeekMessageW(&mut msg, h, code, code, PM_REMOVE), 0);
        assert_eq!(use_state(|s| s.generation), Some(before + 1));
    }
    capture(h, "launch-site");
    use_state(|s| {
        // The remaining screenshots supply their own queries. Don't save
        // the synthetic keystrokes in the unrelated history fixture.
        assert!(std::mem::take(&mut s.pending_query));
        s.query = "AI".into();
        window::set(s.edits[0], &s.query);
        assert_eq!(
            unsafe { SendMessageW(search, windows_sys::Win32::UI::Controls::EM_GETSEL, 0, 0) },
            0x0002_0002
        );
        s.refresh();
        assert_eq!(s.results.rows.len(), 3);
    });
    capture(h, "launch-web-ai");
    for theme in space_theme::THEMES.iter().map(|t| t.id) {
        use_state(|s| {
            s.theme = theme.into();
            s.arrange(false);
        });
        capture(h, &format!("launch-globe-{theme}"));
        verify_hover(h, &[(104, 113), (105, 161), (106, 209)]);
        if theme == "Mist" || draw::palette(theme).continuous() {
            for (scale, suffix) in [(1.0, "100"), (1.25, "125"), (1.5, "150"), (2.0, "200")] {
                fixture_scale(scale);
                capture(h, &format!("launch-globe-{theme}-{suffix}"));
            }
        }
    }
    use_state(|s| {
        s.query = "网".into();
        window::set(s.edits[0], &s.query);
        s.results.rows = (0..6)
            .map(|i| {
                let mut item = (*s.index.apps[i]).clone();
                item.name = format!("示例网盘 {}", i + 1);
                Arc::new(item)
            })
            .collect();
        s.results.total = 6;
        s.results.selected = 2;
        s.arrange(false);
    });
    capture(h, "launch-search");
    use_state(|s| {
        s.theme = "Glass".into();
        s.arrange(false);
    });
    capture(h, "launch-glass-search");
    for t in space_theme::available().filter(|t| t.palette.continuous()) {
        use_state(|s| {
            s.theme = t.id.into();
            s.arrange(false);
        });
        capture(h, &format!("launch-{}-search", t.id.to_ascii_lowercase()));
        verify_hover(h, &[(171, 112), (170, 260), (694, 42)]);
    }
    use_state(|s| {
        s.theme = "Mist".into();
        s.arrange(false);
    });
    verify_hover(h, &[(171, 112), (170, 260), (694, 42)]);
    use_state(|s| {
        s.query = "样本".into();
        window::set(s.edits[0], &s.query);
        s.file_mode = true;
        s.results.rows = (1..=5)
            .map(|i| Item::disk(&format!(r"E:\示例\样本 第{i:02}章.txt"), false))
            .collect();
        s.results.total = 13;
        s.arrange(false);
    });
    capture(h, "launch-files");
    use_state(|s| {
        s.perform(Op::ToggleHistory);
    });
    capture(h, "launch-history");
    for t in space_theme::available() {
        use_state(|s| {
            s.theme = t.id.into();
            s.arrange(false);
        });
        capture(h, &format!("suite-{}-history", t.id));
    }
    use_state(|s| {
        s.theme = "Mist".into();
        s.arrange(false);
    });
    let saved = use_state(|s| {
        s.main_page(None);
        let saved = s.results.rows.clone();
        let mut custom = (*s.index.sites[0]).clone();
        custom.name = "示例站点".into();
        custom.path = "https://example.org/".into();
        s.results.rows[1] = s.index.sites[1].clone();
        s.results.rows[3] = s.index.sites[3].clone();
        let start = s.results.top;
        s.results.rows[start] = s.index.sites[0].clone();
        s.results.rows[start + 1] = s.index.sites[2].clone();
        s.results.rows[start + 2] = s.index.sites[4].clone();
        s.results.rows[start + 3] = s.index.sites[5].clone();
        s.results.rows[start + 4] = s.index.sites[6].clone();
        s.results.rows[start + 5] = s.index.sites[7].clone();
        s.results.rows[start + 6] = Arc::new(custom);
        s.theme = "Nord".into();
        s.arrange(false);
        saved
    })
    .unwrap();
    capture(h, "launch-globe-quick-Nord");
    verify_hover(h, &[(180, 164), (380, 164), (87, 312), (675, 311)]);
    use_state(|s| {
        s.theme = "Mist".into();
        s.arrange(false);
    });
    capture(h, "launch-globe-quick-Mist");
    use_state(|s| s.results.rows = saved);
    tag_badges(h, &capture);
    adaptive_home(h, search, &capture);
    reopen_panel(h, &capture);
    shortcut_pages(h);
    use_state(|s| {
        s.main_page(None);
        let mut long = (*s.results.rows[0]).clone();
        long.name = "Windows 应用程序与系统管理工具".into();
        s.results.rows[0] = Arc::new(long);
    });
    for (scale, name) in [
        (1.0, "launch-100"),
        (1.25, "launch-125"),
        (1.5, "launch-150"),
        (2.0, "launch-200"),
    ] {
        fixture_scale(scale);
        capture(h, name);
        for t in space_theme::available().filter(|t| t.palette.art.panorama().is_some()) {
            use_state(|s| {
                s.theme = t.id.into();
                s.arrange(false);
            });
            fixture_scale(scale);
            capture(
                h,
                &name.replace("launch-", &format!("launch-{}-", t.id.to_ascii_lowercase())),
            );
            verify_sky_alignment(h, search, scale);
        }
        use_state(|s| {
            s.theme = "Mist".into();
            s.arrange(false);
        });
    }
    use_state(|s| {
        s.theme = "Glass".into();
        s.arrange(false);
        unsafe { s.glass.check_backdrop(h) }
        s.theme = "Mist".into();
        s.arrange(false);
        s.hide(false);
    });
}

// Stress the same renderer and hit map with three versions and a second
// page. Only the station integration tests actually start a data child.
fn recovery_options(h: HWND, other: HWND, name: &str, capture: &impl Fn(HWND, &str)) {
    use recovery::{Action, Selection, View};
    use space_storage::protection::recovery as wire;
    let versions = (1..=3)
        .rev()
        .map(|day| wire::Version {
            token: day.to_string(),
            day: format!("2026年12月{day}日"),
            time: "12:30:00".into(),
            info: "42 KiB".into(),
        })
        .collect();
    let items = [
        "旅行清单",
        "山间游记",
        "小城散步路线",
        "渡口和日落",
        "岛上生活",
        "备忘",
        "车次",
        "返程安排",
    ]
    .iter()
    .enumerate()
    .map(|(i, title)| wire::Item {
        info: String::new(),
        title: format!("{title}.md"),
        detail:
            "周五下午沿着小路走到码头。\r\n\r\n带上地图、笔记本和相机，回程前记得核对末班船的时间。"
                .into(),
        exists: i == 1,
        id: 0,
    })
    .collect();
    use_state(|s| {
        s.perform(Op::Section(Section::Data));
        s.options.recovery = Some(BackupScope::Notes);
        s.recovery.view = View::Ready(Selection::new(
            wire::Page {
                active: 0,
                versions,
                preview: Ok(wire::Preview {
                    items,
                    summary: String::new(),
                }),
            },
            "",
        ));
        s.arrange(false);
        assert!(!s
            .hits
            .iter()
            .any(|hit| hit.op == Op::Recovery(Action::Review)));
        s.perform(Op::Recovery(Action::Check(0)));
        assert!(s.settings_key(VK_DOWN, 0, false));
        assert!(s.settings_key(VK_RETURN, 0, false));
        assert!(s
            .hits
            .iter()
            .any(|hit| hit.op == Op::Recovery(Action::Review)));
        assert!(s.native_page.is_none() && s.filters_backups());
    })
    .unwrap();
    capture(h, &format!("{name}-recovery"));
    use_state(|s| {
        assert!(s.settings_key(VK_RETURN, 2, false));
        assert_eq!(s.recovery.review, Some(false));
        assert!(s.settings_key(VK_TAB, 0, false));
        assert_eq!(s.recovery.review, Some(true));
        assert!(s.settings_key(VK_ESCAPE, 0, false));
        assert_eq!(s.recovery.review, None);
        assert!(s.settings_key(VK_RETURN, 2, false));
        assert!(s.settings_key(VK_F, 2, false));
        assert_eq!(s.recovery.review, None);
        s.settings_scroll(true);
        let View::Ready(choice) = &s.recovery.view else {
            panic!("lost backup")
        };
        assert!(choice.cursor >= recovery::ROWS);
        assert_eq!(choice.checked.len(), 2);
        assert_eq!(choice.overwrites().collect::<Vec<_>>(), vec![1]);
        s.perform(Op::Recovery(Action::Review));
        assert_eq!(s.recovery.review, Some(false));
    });
    let outside = || unsafe {
        // The motion fixture toggles HWND visibility directly. Recall through
        // the real tray before simulating an outside click on this visit.
        window::tray();
        DispatchMessageW(&crate::popup::fixture_down(h, true).unwrap());
        assert_ne!(IsWindowVisible(h), 0);
        window::tray();
    };
    outside();
    let (tx, rx) = std::sync::mpsc::channel();
    let edit = use_state(|s| {
        assert_eq!(s.recovery.review, Some(false));
        s.recovery.review = None;
        s.options.recovery = Some(BackupScope::Settings);
        s.recovery.view = View::Applying(rx);
        s.arrange(false);
        s.focus();
        assert!(!shown(s.edits[1]));
        s.edits[1]
    })
    .unwrap();
    outside();
    unsafe {
        SendMessageW(h, WM_CLOSE, 0, 0);
    }
    window::external_settings(true, false);
    window::set(edit, "不应切换到搜索");
    use_state(|s| {
        s.perform(Op::Section(Section::Dashboard));
        s.resume_recovery();
        assert!(s.visible && s.page == Page::Settings && s.recovery.applying());
        assert!(s.options.find.is_empty() && !s.finding() && !shown(edit));
        assert!(s.hits.is_empty(), "no commands are active during a restore");
        assert!(
            s.options.section == Section::Data && s.options.recovery == Some(BackupScope::Settings)
        );
    });
    capture(h, &format!("{name}-recovery-applying"));
    unsafe {
        ShowWindow(other, SW_SHOW);
        SetForegroundWindow(other);
        SetActiveWindow(other);
        assert_eq!(GetActiveWindow(), other);
    }
    tx.send(Err("测试预检失败".into())).unwrap();
    use_state(|s| {
        s.poll_recovery();
        assert!(s.recovery.keep_open() && !s.recovery.applying());
        assert_eq!(unsafe { GetActiveWindow() }, other);
    });
    window::tray();
    unsafe {
        ShowWindow(other, SW_HIDE);
    }
    use_state(|s| {
        assert!(matches!(&s.recovery.view, View::Failed { message, unseen: false } if message == "测试预检失败"));
        assert!(shown(edit) && window::text(edit).is_empty());
        s.perform(Op::Back);
        assert!(s.options.recovery.is_none() && s.options.section == Section::Data);
    })
    .unwrap();
}

fn shortcut_pages(h: HWND) {
    use crate::activation::{Request, PANEL};
    let module = |settings| {
        Request::new(PANEL, space_platform::activation::foreground())
            .toggle()
            .deliver(|| open_module(settings))
            .unwrap();
    };
    module(false);
    assert_eq!(use_state(|s| s.display()), Some(Some(Tab::Monitor)));
    module(true);
    use_state(|s| {
        assert!(s.visible && s.page == Page::Settings);
        s.perform(Op::Edit(Editor::Site));
        assert!(!s.pending_form());
        window::set(s.edits[2], "未提交的名称");
        assert!(s.pending_form());
    })
    .unwrap();
    // Neither a repeated key nor another destination may erase the form.
    module(true);
    module(false);
    use_state(|s| {
        assert!(s.visible && s.page == Page::Settings);
        assert_eq!(window::text(s.edits[2]), "未提交的名称");
        s.form(None);
        assert!(!s.pending_form());
    })
    .unwrap();
    module(true);
    assert!(!shown(h));
    module(false);
    assert_eq!(use_state(|s| s.display()), Some(Some(Tab::Monitor)));
    module(false);
    assert!(!shown(h));
    open();
    assert_eq!(use_state(|s| s.display()), Some(Some(Tab::Today)));
    println!(
        "PASS module destinations, form draft protection, repeated shortcut and explicit open"
    );
}

fn reopen_panel(h: HWND, capture: &impl Fn(HWND, &str)) {
    let cfg = use_state(|s| s.cfg.clone()).unwrap();
    for theme in space_theme::THEMES.iter().map(|t| t.id) {
        use_state(|s| {
            s.theme = theme.into();
            s.cfg.hotkey = prefs::key(2, 32);
            s.perform(Op::Section(Section::Dashboard));
            s.dismiss(false);
            assert!(!s.visible);
            s.invoke();
            assert_eq!(s.page, Page::Settings);
            assert_eq!(s.options.section, Section::Dashboard);
            assert!(s.closed.is_none());
        });
        capture(h, &format!("resume-settings-{theme}"));
        verify_hover(
            h,
            &[(474, 454), (556, 454), (640, 454), (720, 454), (808, 454)],
        );
    }
    use_state(|s| {
        s.theme = "Mist".into();
        s.cfg.resume_seconds = 0;
        s.arrange(false);
    });
    capture(h, "resume-off-Mist");
    use_state(|s| {
        s.dismiss(false);
        assert!(s.closed.is_none());
        s.invoke();
        assert!(s.quick());
        s.cfg.resume_seconds = 30;
        s.main_page(Some(Tab::Today));
        s.cumulative = true;
        s.dismiss(false);
        s.closed.as_mut().unwrap().at -= Duration::from_secs(28);
        s.invoke();
        assert_eq!(s.display(), Some(Tab::Today));
        assert!(s.cumulative);
        s.dismiss(false);
        s.closed.as_mut().unwrap().at -= Duration::from_secs(31);
        s.invoke();
        assert!(s.quick() && !s.cumulative);

        s.cfg.pins[0] = s.cfg.recent[0].clone();
        s.main_page(None);
        s.results.selected = s.results.top;
        s.dismiss(false);
        s.invoke();
        assert_eq!(s.results.selected, s.results.top);
        assert!(s.results.top > 0);

        s.page = Page::All;
        s.rebuild(10, false, false);
        assert!(s.count() > 2);
        s.results.selected = 2;
        let item = s.results.rows[2].id.clone();
        s.perform(Op::Settings);
        s.perform(Op::Section(Section::Keys));
        s.perform(Op::KeyScope(KeyGroup::Global));
        s.perform(Op::Next);
        let offset = s.options.key_offset;
        assert!(offset > 0);
        s.perform(Op::Function(51));
        assert!(s.options.recording.is_some());
        s.dismiss(false);
        s.invoke();
        assert_eq!(s.options.key_offset, offset);
        assert_eq!(s.options.key_group, KeyGroup::Global);
        assert!(s.options.recording.is_none());
        s.perform(Op::KeyScope(KeyGroup::Panel));
        s.perform(Op::Function(hotkey::FIXED));
        s.perform(Op::PrefixPart(1));
        s.dismiss(false);
        s.invoke();
        assert!(s.options.prefix.is_none());
        assert_eq!(s.key_for(hotkey::FIXED).mods, 18);
        s.perform(Op::Back);
        assert_eq!(s.page, Page::All);
        assert_eq!((s.results.start, s.results.selected), (10, 2));
        assert_eq!(s.results.rows[2].id, item);

        s.page = Page::History;
        s.rebuild(0, false, false);
        s.results.selected = 1;
        let term = s.cfg.history[1].clone();
        s.dismiss(false);
        s.cfg.history.insert(0, "另一次搜索".into());
        s.invoke();
        assert_eq!(s.cfg.history[s.results.selected], term);
        s.main_page(Some(Tab::Monitor));
        s.dismiss(false);
    });
    // Explicit entry points bypass the previous page.
    open();
    use_state(|s| {
        assert_eq!(s.display(), Some(Tab::Today));
        s.cfg = cfg;
        s.main_page(None);
    });
}

fn inline_keys(h: HWND, theme: &str, capture: &impl Fn(HWND, &str)) {
    use hotkey::{FIXED, RECENT, RESULTS};
    use shortcuts::PrefixPlan;
    capture(h, &format!("inline-keys-{theme}"));
    use_state(|s| {
        s.perform(Op::Function(FIXED));
        assert_eq!(unsafe { GetFocus() }, h);
        assert!(s.options.prefix.is_some() && !s.modal);
        s.perform(Op::PrefixPart(1));
        assert_eq!(s.options.prefix.unwrap().mods, 19);
        assert_eq!(s.key_for(FIXED).mods, 18);
        assert_eq!(s.prefix_plan(), Some(PrefixPlan::Ready));
    });
    capture(h, &format!("inline-edit-{theme}"));
    verify_hover(
        h,
        &[
            (325, 401),
            (394, 401),
            (466, 401),
            (534, 401),
            (400, 355),
            (702, 401),
            (792, 401),
        ],
    );
    use_state(|s| s.perform(Op::PrefixPart(4)));
    if theme == "White" {
        capture(h, "inline-max-White");
    }
    use_state(|s| {
        s.perform(Op::PrefixPart(prefs::SPACE));
        assert_eq!(s.prefix_plan(), Some(PrefixPlan::Invalid));
        s.perform(Op::ApplyPrefix);
        assert_eq!(s.options.prefix.unwrap().mods, 7);
        assert_eq!(s.key_for(FIXED).mods, 18);
    });
    if theme == "Mist" {
        capture(h, "inline-invalid-Mist");
    }
    use_state(|s| {
        s.perform(Op::TogglePrefix);
        assert_eq!(s.options.prefix.unwrap().binding(), prefs::NONE);
        assert_eq!(s.prefix_plan(), Some(PrefixPlan::Ready));
    });
    if theme == "Glass" {
        capture(h, "inline-off-Glass");
    }
    use_state(|s| {
        s.perform(Op::TogglePrefix);
        assert_eq!(s.options.prefix.unwrap().mods, 7);
        s.perform(Op::CancelFunction);
        assert_eq!(s.key_for(FIXED).mods, 18);
        s.perform(Op::Function(RECENT));
        s.perform(Op::PrefixPart(2));
        assert_eq!(s.prefix_plan(), Some(PrefixPlan::Swap(FIXED)));
    });
    if theme == "Nord" {
        capture(h, "inline-conflict-Nord");
    }
    use_state(|s| {
        assert!(s.key(VK_ESCAPE, true, false));
        assert!(s.options.prefix.is_none());
        assert_eq!(s.key_for(RECENT).mods, 16);
        s.perform(Op::Function(RESULTS));
        s.perform(Op::PrefixPart(2));
        assert_eq!(s.prefix_plan(), Some(PrefixPlan::Ready));
    });
    let old = use_state(|s| s.generation).unwrap();
    let current = use_state(|s| {
        s.perform(Op::Function(RECENT));
        assert_eq!(s.key_for(RESULTS).mods, 16);
        s.generation
    })
    .unwrap();
    assert_ne!(current, old);
    unsafe {
        SendMessageW(h, keys::PREFIX_SPACE, 19, old as _);
    }
    use_state(|s| assert_eq!(s.options.prefix.unwrap().mods, 16));
    unsafe {
        SendMessageW(h, keys::PREFIX_SPACE, 16, current as _);
    }
    use_state(|s| {
        assert!(s.prefix_key(VK_RCONTROL, 2, true, false));
        assert_eq!(s.options.prefix.unwrap().mods, 18);
        assert!(s.prefix_key(VK_SPACE, 0, true, true));
        assert_eq!(s.options.prefix.unwrap().mods, 18);
        s.dispatch_shortcut(prefs::key(2, 32));
        assert!(s.visible && s.options.prefix.is_some());
        assert_eq!(s.key_for(RECENT).mods, 16);
        s.perform(Op::CancelFunction);
        assert_eq!(unsafe { GetFocus() }, s.edits[1]);
    });
}

fn tag_badges(h: HWND, capture: &impl Fn(HWND, &str)) {
    use space_core::snippets::Tag;
    let (cfg, previous) = use_state(|s| {
        let old = (s.cfg.clone(), std::mem::take(&mut s.index.tags));
        let tags = [("提示词", 7), ("强化", 3), ("翻译", 12), ("常用回复", 6)]
            .into_iter()
            .enumerate()
            .map(|(i, (name, count))| Tag {
                id: i as u32 + 1,
                name: name.into(),
                count,
            })
            .collect::<Vec<_>>();
        let custom = [(4, space_core::snippets::Badge { color: 3, icon: 7 })].into();
        s.index.tags = catalog::snippet_tags(&tags, &custom);
        s.index.sync(&s.cfg);
        let site = |host: &str| {
            s.index
                .sites
                .iter()
                .find(|item| item.path.contains(host))
                .unwrap()
                .id
                .clone()
        };
        s.cfg.recent = vec![
            "wenxia:1".into(),
            "wenxia:2".into(),
            site("zhihu"),
            "spacetome:layout".into(),
            "spacetome:notes".into(),
            "spacetome:snippets".into(),
            site("github"),
            s.index.apps[0].id.clone(),
        ];
        s.cfg.max_columns = 8;
        s.cfg.pins = vec![
            s.index.apps[1].id.clone(),
            s.index.apps[2].id.clone(),
            "spacetome:layout".into(),
            "spacetome:snippets".into(),
            "wenxia:3".into(),
            "wenxia:4".into(),
            "spacetome:notes".into(),
            site("github"),
        ];
        old
    })
    .unwrap();
    for theme in space_theme::THEMES.iter().map(|t| t.id) {
        use_state(|s| {
            s.theme = theme.into();
            s.cfg.pins.truncate(8);
            s.main_page(None);
            assert_eq!(s.results.top, 8);
            assert_eq!(s.count(), 16);
            assert_eq!(
                s.tip_for(Op::Row(0)).unwrap(),
                space_platform::hint::Content::new("提示词")
                    .keys("空格 + 1")
                    .detail("收藏标签 · 7 条")
            );
            assert!(s.tip_for(Op::Row(5)).unwrap().detail.is_empty());
            s.results.selected = 6;
            s.arrange(false);
        });
        capture(h, &format!("tags-home-{theme}"));
        verify_hover(
            h,
            &[(71, 157), (163, 157), (270, 157), (465, 303), (560, 305)],
        );
        if theme == "Mist" || draw::palette(theme).continuous() {
            hover_card(h, Op::Row(0), &format!("tags-hint-{theme}"));
            for (scale, suffix) in [(1., "100"), (1.25, "125"), (1.5, "150"), (2., "200")] {
                fixture_scale(scale);
                capture(h, &format!("tags-home-{theme}-{suffix}"));
                verify_hover(h, &[(71, 157), (163, 157), (465, 303)]);
            }
        }
        use_state(|s| {
            s.cfg.pins.extend([
                "wenxia:1".into(),
                "wenxia:2".into(),
                s.index.apps[0].id.clone(),
            ]);
            s.main_page(None);
            assert_eq!(s.count(), 19);
            assert_eq!(s.layout().rows, 2);
            let tip = s.tip_for(Op::Row(17)).unwrap();
            assert_eq!(tip.detail, "收藏标签 · 3 条");
            assert_eq!(tip.keys, "Ctrl + 空格 + 0");
            s.results.selected = 17;
            s.feedback.active = Some(1);
            s.arrange(false);
        });
        capture(h, &format!("tags-numbers-{theme}"));
        use_state(|s| {
            s.layer(None);
            s.query = "文匣".into();
            window::set(s.edits[0], &s.query);
            s.refresh();
            assert_eq!(s.results.rows[0].id, "spacetome:snippets");
            assert_eq!(
                s.results
                    .rows
                    .iter()
                    .filter(|r| matches!(r.source, Source::SnippetTag { .. }))
                    .count(),
                4
            );
        });
        capture(h, &format!("tags-search-{theme}"));
        verify_hover(h, &[(98, 305), (99, 354), (98, 399), (98, 450)]);
        if theme == "Mist" || draw::palette(theme).continuous() {
            fixture_scale(1.);
            capture(h, &format!("tags-search-{theme}-100"));
        }
    }
    use_state(|s| {
        s.cfg = cfg;
        s.index.tags = previous;
        s.index.sync(&s.cfg);
        s.main_page(None);
    });
}

fn verify_desk_tiles(h: HWND) {
    let draw = || {
        frame::invalidate(h);
        unsafe {
            RedrawWindow(h, null(), 0, RDW_UPDATENOW | RDW_ALLCHILDREN);
        }
        use_state(|s| s.buffer.snapshot()).unwrap()
    };
    let saved = use_state(|s| {
        let saved = s.cfg.resume_seconds;
        s.cfg.resume_seconds = resume::DEFAULT_SECONDS;
        s.arrange(false);
        // Remove spare pixels from the preceding 200% capture.
        s.buffer.clear();
        saved
    })
    .unwrap();
    let (stride, before) = draw();
    let full = desk::art::usage();
    assert!(full.0 > 0 && full.2 > 0 && full.3 > 1);
    use_state(|s| s.hide(false));
    let (raw, wood, tiles, n) = desk::art::usage();
    assert_eq!(raw, 0);
    assert!(wood + tiles <= 20 * 1024 * 1024 && n <= 65);
    let scale = use_state(|s| {
        assert!(!s.feedback.ticking && !s.visible);
        s.reveal(None, false);
        s.scale
    })
    .unwrap();
    // A stale message from a cancelled timer cannot discard a visible desk.
    unsafe {
        assert_eq!(KillTimer(h, window::DROP_TILES), 0, "show left a timer");
        SendMessageW(h, WM_TIMER, window::DROP_TILES, 0);
    }
    let (stride2, after) = draw();
    if scale <= 2.0 {
        assert!(tiles > 0);
        assert_eq!(desk::art::usage().0, 0, "warm show decoded the atlas");
    }
    assert_eq!(stride, stride2, "quick reopen resized the desk");
    assert_eq!(before.len(), after.len());
    assert_eq!(
        before
            .iter()
            .zip(&after)
            .position(|(a, b)| (a ^ b) & 0xffffff != 0),
        None,
        "quick reopen changed the desk"
    );
    use_state(|s| s.hide(false));
    unsafe {
        SendMessageW(h, WM_TIMER, window::DROP_TILES, 0);
        assert_eq!(KillTimer(h, window::DROP_TILES), 0, "eviction repeats");
    }
    assert_eq!(desk::art::usage(), (0, 0, 0, 0));
    use_state(|s| {
        s.cfg.resume_seconds = saved;
        s.reveal(None, false);
    });
    println!("PASS Desk warm show, stale timer, identical pixels and deferred eviction");
}

fn desk_samples(h: HWND, capture: &impl Fn(HWND, &str)) {
    use desk::{Action::*, Piece::*};
    let saved = use_state(|s| {
        let saved = (s.theme.clone(), s.cfg.clone());
        s.theme = "Desk".into();
        s.main_page(None);
        assert!(s.on_desk() && s.board().valid());
        assert_eq!(s.dimensions, (900, 560));
        assert_eq!(s.desk_group(), None);
        assert!(s.hits.iter().all(|hit| !matches!(hit.op, Op::Row(_))));
        assert!(s.number_index(1, 1).is_some());
        let stamp = s.tip_for(Op::Settings).unwrap();
        assert!(stamp.detail.contains("右键切换主题"));
        for id in &s.cfg.featured {
            let Source::Tool(command) = s.index.lookup[id].source else {
                panic!("Featured tool missing");
            };
            let op = Op::Command(command);
            assert!(s.hits.iter().any(|hit| hit.op == op));
            assert_eq!(s.tip_for(op).unwrap().title, catalog::title(command));
        }
        saved
    })
    .unwrap();
    let tap = |op: Op| {
        let pt = use_state(|s| {
            let area = s
                .hits
                .iter()
                .find(|hit| hit.op == op)
                .unwrap_or_else(|| panic!("missing {op:?}"))
                .area;
            let (x, y) = (area.0 + area.2 / 2, area.1 + area.3 / 2);
            assert_eq!(s.at(x, y).map(|hit| hit.op), Some(op));
            let pixel = |n: i32| (n as f64 * s.scale).round() as isize;
            pixel(x) | (pixel(y) << 16)
        })
        .unwrap();
        unsafe {
            SendMessageW(h, WM_LBUTTONDOWN, 1, pt);
            SendMessageW(h, WM_LBUTTONUP, 0, pt);
        }
        use_state(|s| {
            s.desk.advance(Instant::now() + Duration::from_secs(1));
            s.hits = s.render(0);
        });
    };
    for (factor, suffix) in [(1., "100"), (1.25, "125"), (1.5, "150"), (2., "200")] {
        fixture_scale(factor);
        capture(h, &format!("launch-desk-home-{suffix}"));
    }
    verify_desk_tiles(h);
    if std::env::var_os("SPACE_DESK_FRAMES").is_some() {
        replay::desk(h, capture);
    }
    use_state(|s| s.arrange(false));
    verify_hover(h, &[(316, 176), (556, 163), (776, 195), (224, 355)]);
    let capture = |h, name: &str| {
        fixture_scale(1.25);
        capture(h, name);
    };
    tap(Op::Desk(Open(1)));
    capture(h, "launch-desk-pins");
    use_state(|s| {
        assert_eq!(s.desk_group(), Some(1));
        assert!(s.hits.iter().any(|h| h.op == Op::Row(s.results.top)));
        assert!(s.hits.iter().all(|h| h.op != Op::ToggleExpand));
        s.feedback.active = Some(0);
        assert_eq!(s.desk_group(), Some(0));
        s.desk_rehit();
        assert!(s.hits.iter().any(|h| h.op == Op::Row(0)));
    });
    capture(h, "launch-desk-numbers");
    use_state(|s| {
        s.layer(None);
        assert_eq!(s.desk_group(), Some(1));
        assert!(s.hits.iter().any(|h| h.op == Op::Row(s.results.top)));
        assert!(s.hits.iter().all(|h| h.op != Op::Row(0)));
        s.perform(Op::Back);
        assert!(s.on_desk() && s.desk_group().is_none());
    });
    tap(Op::Desk(Open(0)));
    capture(h, "launch-desk-recent");
    let close_from_footer = |action, name: &str| {
        use_state(|s| {
            s.notice = "主面板唤出键已被占用".into();
            s.arrange(false);
            assert_eq!(s.dimensions.1, desk::HEIGHT + 42);
        });
        capture(h, name);
        use_state(|s| {
            let (x, y) = (s.dimensions.0 / 2, s.dimensions.1 - 22);
            assert_eq!(s.at(x, y).map(|a| a.op), Some(Op::Desk(action)));
            let unit = |v: i32| (v as f64 * s.scale).round() as isize;
            let pt = unit(x) | (unit(y) << 16);
            s.pointer(WM_LBUTTONDOWN, pt);
            s.pointer(WM_LBUTTONUP, pt);
            assert!(s.desk_group().is_none() && !s.desk.shelf);
            s.notice.clear();
            s.arrange(false);
        });
    };
    close_from_footer(Close, "launch-desk-recent-footer");
    use_state(|s| {
        s.local_key(prefs::key(0, VK_RIGHT.into()), false);
        assert_eq!(s.desk_group(), Some(0));
        s.perform(Op::Back);
    });
    tap(Op::Desk(Arrange));
    tap(Op::Desk(Shelf));
    close_from_footer(Shelf, "launch-desk-collection-footer");
    tap(Op::Desk(Shelf));
    capture(h, "launch-desk-collection");
    verify_hover(
        h,
        &[(115, 166), (300, 348), (546, 165), (660, 302), (752, 356)],
    );
    use_state(|s| {
        assert_eq!(
            s.hits
                .iter()
                .filter(|a| matches!(a.op, Op::Desk(Add(_))))
                .count(),
            18
        );
        assert!(!s.hits.iter().any(|a| matches!(a.op, Op::Desk(Pick(_)))));
        let before = s.board().clone();
        s.key(VK_RIGHT, true, false);
        s.key(VK_RIGHT, true, false);
        s.key(VK_DOWN, true, false);
        assert_eq!(s.desk.browsing, Some(5));
        s.key(VK_ESCAPE, true, false);
        assert!(!s.desk.shelf && s.decorating());
        assert_eq!(*s.board(), before);
        s.perform(Op::Desk(Shelf));
        s.key(VK_LEFT, true, false);
        s.key(VK_RETURN, true, false);
        assert_eq!(s.desk.selection, Some(Light));
        assert!(!s.desk.shelf);
        s.key(VK_DELETE, true, false);
        assert_eq!(*s.board(), before);
    });
    tap(Op::Desk(Shelf));
    tap(Op::Desk(Add(Duck)));
    tap(Op::Desk(Turn(15)));
    let start = use_state(|s| {
        let area = s.desk_area(Duck);
        let unit = |v: i32| (v as f64 * s.scale).round() as isize;
        unit(area.0 + 29) | (unit(area.1 + 29) << 16)
    })
    .unwrap();
    unsafe {
        SendMessageW(h, WM_LBUTTONDOWN, 1, start);
        assert_eq!(GetCapture(), h);
        use_state(|s| {
            assert!(s.key(VK_RETURN, true, false));
            assert!(s.decorating() && s.down.is_some());
            assert!(s.key(VK_ESCAPE, true, false));
            assert!(s.decorating() && s.down.is_none());
        });
        assert_ne!(GetCapture(), h);
        SendMessageW(h, WM_LBUTTONUP, 0, start);
        SendMessageW(h, WM_LBUTTONDOWN, 1, start);
        SendMessageW(h, WM_CANCELMODE, 0, 0);
        use_state(|s| assert!(s.down.is_none() && !s.drag && s.decorating()));
        assert_ne!(GetCapture(), h);
        SendMessageW(h, WM_LBUTTONUP, 0, start);
    }
    unsafe {
        SendMessageW(h, WM_LBUTTONDOWN, 1, start);
    }
    use_state(|s| {
        assert!(matches!(s.down, Some((Op::Desk(Pick(Duck)), _, _))));
        assert!(!s.drag);
        assert!(s.key(VK_DELETE, true, false));
        assert!(s.board().0.contains_key(&Duck));
    });
    verify_hover(
        h,
        &[
            (441, 303),
            (384, 351),
            (285, 395),
            (287, 391),
            (226, 259),
            (267, 128),
        ],
    );
    use_state(|s| {
        assert!(s.desk.dragging.is_some_and(|(p, _)| p == Duck));
        s.key(VK_ESCAPE, true, false);
    });
    use_state(|s| {
        assert!(s.decorating());
        assert_eq!(s.board().0[&Duck].turn, 15);
        assert_eq!(s.number_masks(), [0, 0]);
        assert!(s.cfg.desk.is_none());
        let area = s.desk_area(Duck);
        let pt = |x: i32, y: i32, scale: f64| {
            (x as f64 * scale).round() as isize | (((y as f64 * scale).round() as isize) << 16)
        };
        let start = pt(area.0 + 32, area.1 + 32, s.scale);
        assert!(!s.drag && s.desk.dragging.is_none());
        s.pointer(WM_LBUTTONDOWN, start);
        s.pointer(WM_MOUSEMOVE, pt(431, 448, s.scale));
        s.pointer(WM_LBUTTONUP, pt(431, 448, s.scale));
        assert!(s.board().valid() && s.desk.dragging.is_none());
        let after = s.desk_area(Duck);
        assert_ne!((area.0, area.1), (after.0, after.1));
        s.desk.advance(Instant::now() + Duration::from_secs(1));
    });
    capture(h, "launch-desk-edit");
    tap(Op::Desk(Remove));
    use_state(|s| {
        assert!(!s.board().0.contains_key(&Duck));
        s.down = Some((Op::Desk(Pick(Duck)), 0, 0));
        s.pointer(WM_MOUSEMOVE, start);
        assert!(s.down.is_none() && !s.drag && s.desk.dragging.is_none());
    });
    use_state(|s| {
        let Box2(l, t, w, height) = s.desk_area(Calendar);
        let unit = |v: i32| (v as f64 * s.scale).round() as isize;
        let press = unit(l + w / 2) | (unit(t + height / 2) << 16);
        s.pointer(WM_LBUTTONDOWN, press);
        assert!(s.down.is_some());
        s.perform(Op::Desk(Cancel));
        assert!(s.down.is_none() && !s.drag);
        assert_ne!(unsafe { GetCapture() }, h);
        s.pointer(WM_LBUTTONUP, press);
    });
    use_state(|s| {
        assert_eq!(s.desk.draft, None);
        assert!(s.cfg.desk.is_none());
        s.cfg.featured = ["sound", "layout", "notes", "picker"]
            .map(|id| format!("spacetome:{id}"))
            .to_vec();
        s.arrange(false);
    });
    tap(Op::Desk(Arrange));
    let drag_to = |id: desk::Piece, x: i32, y: i32| {
        use_state(|s| {
            let Box2(l, t, w, h) = s.desk_area(id);
            let pt = |x: i32, y: i32| {
                (x as f64 * s.scale).round() as isize
                    | (((y as f64 * s.scale).round() as isize) << 16)
            };
            let start = pt(l + w / 2, t + h / 2);
            let end = pt(x, y);
            s.pointer(WM_LBUTTONDOWN, start);
            s.pointer(WM_MOUSEMOVE, end);
            assert!(
                s.desk.dragging.is_some_and(|(p, _)| p == id),
                "dragging {id:?}"
            );
            s.pointer(WM_LBUTTONUP, end);
            assert!(s.desk.dragging.is_none() && s.board().valid());
        });
    };
    drag_to(Calendar, 583, 186);
    drag_to(Cup, 61, 170);
    for (id, x, y) in [
        (Plant, 168, 333),
        (Stamp, 468, 401),
        (Fish, 85, 272),
        (Duck, 650, 338),
    ] {
        tap(Op::Desk(Shelf));
        tap(Op::Desk(Add(id)));
        tap(Op::Desk(Turn(-15)));
        drag_to(id, x, y);
    }
    // This rendering fixture has no personal settings file. The separate
    // launch station exercises real commits, retry and a process restart.
    use_state(|s| {
        let board = s.board().clone();
        assert!(board.0[&Calendar].x < 650);
        assert_eq!(board.0[&Cup].x, 15);
        s.main_page(Some(Tab::Tools));
        assert_eq!(s.desk_draft.as_ref(), Some(&board));
        s.main_page(None);
        s.perform(Op::Desk(Arrange));
        assert_eq!(*s.board(), board);
        s.perform(Op::Desk(Cancel));
        assert!(s.desk_draft.is_none() && s.cfg.desk.is_none());
        s.cfg.desk = Some(board);
        s.arrange(false);
    });
    capture(h, "launch-desk-custom");
    tap(Op::ToggleExpand);
    capture(h, "launch-desk-today");
    for (tab, name) in [(Tab::Monitor, "monitor"), (Tab::Tools, "tools")] {
        use_state(|s| s.main_page(Some(tab)));
        capture(h, &format!("launch-desk-{name}"));
    }
    use_state(|s| {
        s.main_page(None);
        s.query = "设置".into();
        window::set(s.edits[0], &s.query);
        s.refresh();
        assert!(s.search() && s.count() > 0);
    });
    capture(h, "launch-desk-search");
    use_state(|s| s.perform(Op::Settings));
    capture(h, "launch-desk-settings");
    use_state(|s| {
        s.perform(Op::Appearance(AppearancePage::Choose(
            space_theme::Module::Host,
        )));
        assert_eq!(s.gallery(), Some(space_theme::Module::Host));
        let index = s.options.themes().position(|t| t.id == "Desk").unwrap();
        s.gallery_step(index as isize - s.options.find_selected as isize);
    });
    capture(h, "launch-desk-gallery");
    use_state(|s| {
        s.settings_back();
        s.perform(Op::Appearance(AppearancePage::Typography));
    });
    unsafe { super::super::fixture() }
    capture(h, "launch-desk-typography");
    use_state(|s| {
        s.settings_back();
        (s.theme, s.cfg) = saved;
        s.main_page(None);
        s.visits.clear();
    });
}

fn desk_layout_matrix(h: HWND, ids: &[String], capture: &impl Fn(HWND, &str)) {
    let original = preferences::style();
    let cfg = use_state(|s| s.cfg.clone()).unwrap();
    for (body, secondary, numbers) in [(13, 11, 18), (20, 17, 20), (30, 26, 32)] {
        let mut style = original.clone();
        (style.body, style.secondary, style.numbers) = (body, secondary, numbers);
        preferences::apply(style);
        for columns in 6..=12 {
            for rows in [1, 2] {
                use_state(|s| {
                    s.cfg.min_columns = columns;
                    s.cfg.max_columns = columns;
                    s.cfg.pin_rows = rows;
                    s.cfg.show_summary = columns % 2 == 0;
                    s.cfg.pins = ids.to_vec();
                    s.main_page(None);
                    s.perform(Op::Desk(desk::Action::Open(1)));
                    let layout = s.layout();
                    assert_eq!((layout.cols, layout.rows), (columns, rows));
                    let row_hits: Vec<_> = s
                        .hits
                        .iter()
                        .filter(|hit| matches!(hit.op, Op::Row(_)))
                        .collect();
                    assert_eq!(row_hits.len(), columns * rows);
                    for (i, hit) in row_hits.iter().enumerate() {
                        let Box2(x, y, w, h) = hit.area;
                        assert_eq!(hit.op, Op::Row(s.results.top + i));
                        assert_eq!(s.at(x + w / 2, y + h / 2).map(|a| a.op), Some(hit.op));
                        assert!(
                            x > 0
                                && y > 85
                                && w > 40
                                && h > 47
                                && x + w < s.dimensions.0
                                && y + h < desk::HEIGHT
                        );
                    }
                    assert!(s.hits.iter().any(|hit| hit.op == Op::Browse(Page::Pins)));
                    s.desk.advance(Instant::now() + Duration::from_secs(1));
                });
            }
        }
        if body == 30 {
            use_state(|s| {
                let mut first = (*s.results.rows[s.results.top]).clone();
                first.name = "这是一项附带补充说明的长应用名称（测试）".into();
                s.results.rows[s.results.top] = Arc::new(first);
            });
            fixture_scale(1.25);
            capture(h, "launch-desk-large");
        }
    }
    preferences::apply(original);
    use_state(|s| {
        s.cfg = cfg.clone();
        s.cfg.show_summary = false;
        s.cfg.show_recent = false;
        s.cfg.pins.clear();
        s.main_page(None);
        s.perform(Op::Desk(desk::Action::Close));
        assert_eq!(s.count(), 0);
        assert!(s
            .hits
            .iter()
            .all(|h| !matches!(h.op, Op::Summary(_) | Op::Desk(desk::Action::Open(0)))));
        s.perform(Op::Desk(desk::Action::Open(1)));
        assert!(s.hits.iter().any(|h| h.op == Op::Browse(Page::All)));
        assert_eq!(s.number_index(1, 0), None);
        assert_eq!(s.quick_selection(), Some(Op::Browse(Page::All)));
        s.desk.advance(Instant::now() + Duration::from_secs(1));
    });
    fixture_scale(1.);
    capture(h, "launch-desk-empty");
    use_state(|s| {
        s.perform(Op::Desk(desk::Action::Close));
        s.cfg = cfg;
        s.main_page(None);
        s.stop_icons();
        s.animate_desk(desk::Event::Open(0));
        s.sync_icons(space_theme::Motion::Natural);
        s.advance_icons(Instant::now() + Duration::from_secs(1));
        assert!(s.desk.animation.is_none() && !s.feedback.ticking);
        s.animate_desk(desk::Event::Open(1));
        s.sync_icons(space_theme::Motion::Off);
        assert!(s.desk.animation.is_none() && !s.feedback.ticking);
    });
    println!("PASS Desk columns 6-12, one and two rows, three type sizes, empty case, hidden summary and interruptible timer");
}

fn adaptive_home(h: HWND, search: HWND, capture: &impl Fn(HWND, &str)) {
    let (original, ids) = use_state(|s| {
        let ids = s
            .index
            .apps
            .iter()
            .chain(&s.index.sites)
            .chain(&s.index.tools)
            .map(|r| r.id.clone())
            .take(25)
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 25);
        (s.cfg.clone(), ids)
    })
    .unwrap();
    for theme in space_theme::THEMES.iter().map(|t| t.id) {
        use_state(|s| {
            s.theme = theme.into();
            s.cfg.recent = ids[9..21].to_vec();
            s.cfg.pins = ids[..14].to_vec();
            s.cfg.max_columns = 8;
            s.cfg.summary = vec![
                Metric::Keys,
                Metric::Clicks,
                Metric::Traffic,
                Metric::Online,
                Metric::Memory,
                Metric::DownRate,
            ];
            s.main_page(None);
            assert_eq!(
                s.dimensions,
                if s.on_desk() { (900, 560) } else { (828, 482) }
            );
            if s.on_desk() {
                s.desk.opened = Some(1)
            }
            assert_eq!((s.results.top, s.count()), (8, 22));
            assert_eq!(s.number_index(0, 8), None);
            assert_eq!(s.number_index(1, 8), Some(16));
            assert_eq!(s.number_index(1, 9), Some(17));
            assert_eq!(s.number_index(1, 10), None);
            assert!(s.tip_for(Op::Row(17)).unwrap().keys == "Ctrl + 空格 + 0");
            assert_eq!(
                s.tip_for(Op::Row(18)),
                Some(space_platform::hint::Content::new(&s.results.rows[18].name))
            );
            s.results.selected = 17;
            s.feedback.active = Some(1);
            s.arrange(false);
        });
        capture(h, &format!("launch-double-{theme}"));
        if !draw::palette(theme).tactile() {
            verify_overview_link(h, theme, capture);
        }
        hover_card(h, Op::Settings, &format!("hint-settings-{theme}"));
        hover_card(h, Op::Row(13), &format!("hint-pin-{theme}"));
        if theme == "Nord" {
            let old = use_state(|s| {
                let old = s.results.rows[18].clone();
                std::sync::Arc::make_mut(&mut s.results.rows[18]).name = concat!(
                    "完整名称 · SpaceTome-20261227-abcdefghijklmnopqrstuvwxyz0123456789-",
                    "LongNameWithoutSpaces-测试文档.md"
                )
                .into();
                old
            })
            .unwrap();
            hover_card(h, Op::Row(18), "hint-long-Nord");
            use_state(|s| s.results.rows[18] = old);
            use_state(|s| s.feedback.tip = Default::default());
            use_state(|s| {
                s.layer(None);
                s.hover = Some(Op::Row(13));
                s.arm_tip();
                s.feedback_timer(feedback::TIP);
                assert_eq!(s.feedback.tip.raw(), 0, "no tooltip before hover delay");
            });
            std::thread::sleep(Duration::from_millis(365));
            use_state(|s| {
                let r = s.layout().cell(true, 5).rect(s.scale);
                s.tip_timer(Some(POINT {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                }));
                assert_ne!(s.feedback.tip.raw(), 0);
                assert_ne!(unsafe { IsWindowVisible(s.feedback.tip.raw()) }, 0);
                assert_eq!(unsafe { GetFocus() }, s.edits[0]);
                s.layer(Some(0));
                assert_eq!(unsafe { IsWindowVisible(s.feedback.tip.raw()) }, 0);
                s.feedback_timer(feedback::NUMBERS);
                assert!(s.feedback.active.is_none());
            });
            std::thread::sleep(Duration::from_millis(195));
            use_state(|s| {
                s.feedback_timer(feedback::NUMBERS);
                assert_eq!(s.feedback.active, Some(0));
                s.layer(Some(1));
                assert_eq!(s.feedback.active, Some(1));
                s.layer(Some(0));
                assert_eq!(s.feedback.active, Some(0));
                s.layer(None);
                assert_eq!(s.layer_slot(), None);
                assert_eq!(s.results.selected, 17);
            });
            capture(h, "launch-two-highlights");
        }
        verify_hover(
            h,
            &[(65, 170), (166, 292), (76, 361), (162, 373), (633, 399)],
        );
        // The mode round trips rebuild the list. Run them only after checking
        // the independent keyboard and pointer selections on the original rows.
        verify_toolbar(h, theme, capture);
        use_state(|s| {
            s.perform(Op::Settings);
            s.perform(Op::Edit(Editor::Home));
        });
        capture(h, &format!("launch-layout-{theme}"));
        use_state(|s| {
            s.perform(Op::Section(Section::Keys));
        });
        inline_keys(h, theme, capture);
        use_state(|s| {
            s.perform(Op::GoKey(KeyLine::Action(hotkey::FILES)));
        });
        capture(h, &format!("launch-key-find-{theme}"));
        use_state(|s| {
            s.cfg.pins = ids[..3].to_vec();
            s.cfg.max_columns = 12;
            s.main_page(None);
            assert_eq!(
                s.dimensions,
                if s.on_desk() { (900, 560) } else { (630, 434) }
            );
            assert_eq!((s.results.top, s.count()), (6, 9));
            s.feedback.active = Some(0);
            s.arrange(false);
        });
        capture(h, &format!("launch-narrow-{theme}"));
        verify_hover(h, &[(566, 402), (516, 402)]);
        use_state(|s| {
            s.cfg.pins = ids.clone();
            s.main_page(None);
            assert_eq!((s.results.top, s.count()), (12, 36));
            assert_eq!(
                s.dimensions,
                if s.on_desk() {
                    (1182, 560)
                } else {
                    (1116, 482)
                }
            );
            assert!(s.layout().more_pins);
            assert_eq!(s.number_index(0, 10), None);
            assert_eq!(s.number_index(1, 9), Some(21));
            s.feedback.active = Some(1);
            s.arrange(false);
        });
        capture(h, &format!("launch-wide-{theme}"));
        verify_hover(
            h,
            &[
                (1012, 175),
                (1029, 305),
                (179, 362),
                (1056, 449),
                (1068, 51),
            ],
        );
        if draw::palette(theme).tactile() {
            desk_layout_matrix(h, &ids, capture);
        }
        if theme == "Glass" {
            // Cross the width of the panel, with the keyboard selection
            // remaining on the first item of the other row.
            verify_hover(
                h,
                &[(1068, 51), (179, 362), (1068, 51), (179, 362), (1068, 51)],
            );
        }
        if draw::palette(theme).art.panorama().is_some() {
            for (name, recent, pins, summary, n) in [
                ("recent", true, false, true, 0),
                ("pins", false, true, false, 13),
                ("empty", true, true, true, 0),
                ("no-summary", true, true, false, 7),
                ("edit-only", false, false, false, 0),
            ] {
                use_state(|s| {
                    s.cfg.show_summary = summary;
                    s.cfg.show_recent = recent;
                    s.cfg.show_pins = pins;
                    s.cfg.pins = ids[..n].to_vec();
                    s.main_page(None);
                    let layout = s.layout();
                    if let Some(frame) =
                        layout.framing(draw::palette(theme), s.has_more(layout, pins))
                    {
                        assert!(recent || pins);
                        assert!(frame.center - frame.span / 9 > 255);
                        assert!(frame.horizon > frame.clear + frame.span / 20);
                    } else {
                        assert!(!recent && !pins);
                    }
                });
                capture(h, &format!("launch-{name}-{theme}"));
            }
            use_state(|s| {
                s.cfg.show_summary = true;
                s.cfg.show_recent = true;
                s.cfg.show_pins = true;
                s.cfg.pins = ids.clone();
                s.main_page(None);
            });
            let scale = use_state(|s| s.scale).unwrap();
            verify_sky_alignment(h, search, scale);
        }
        if theme == "Nord" {
            use_state(|s| {
                s.query = "记".into();
                window::set(s.edits[0], &s.query);
                s.refresh();
                assert_eq!(s.dimensions.0, 1116);
            });
            capture(h, "launch-wide-search");
            use_state(|s| {
                s.cfg.pins = ids[..7].to_vec();
                s.cfg.show_summary = false;
                s.main_page(None);
                assert_eq!(s.dimensions, (729, 376));
                assert!(s.top_overview());
            });
            capture(h, "launch-no-summary");
            use_state(|s| {
                s.cfg.show_pins = false;
                s.cfg.show_recent = false;
                s.main_page(None);
                assert_eq!(s.dimensions, (630, 88));
            });
            capture(h, "launch-only-search");
            use_state(|s| {
                s.cfg.show_summary = true;
                s.cfg.show_pins = true;
                s.cfg.show_recent = true;
                s.main_page(None);
            });
        }
    }
    use_state(|s| {
        s.cfg = original;
        s.main_page(None);
    });
}

pub(crate) fn fixture_escape() {
    use_state(|s| s.perform(Op::Back));
}
pub(crate) fn fixture_controls(id: u16) {
    let page = match id {
        114 => Section::Input,
        103 | 43 | 47 => Section::Control,
        _ => Section::Dashboard,
    };
    use_state(|s| {
        s.perform(Op::Section(page));
        if page == Section::Control {
            s.layer(None);
            let split = crate::view::MODEL.with(|m| m.borrow().modes.split);
            assert!(s.hits.iter().any(|hit| hit.op == Op::Keyboard));
            assert_eq!(
                s.hits
                    .iter()
                    .any(|hit| hit.op == Op::Command(crate::commands::THIRD)),
                split
            );
            assert!(s.hits.iter().any(|hit| hit.op == Op::Command(id)));
        }
    });
}
pub(crate) fn fixture_scale(factor: f64) {
    use_state(|s| {
        let (w, h) = s.dimensions;
        s.scale = factor;
        unsafe {
            s.glass.outline(
                s.h,
                (w as f64 * factor).round() as i32,
                (h as f64 * factor).round() as i32,
                (19. * factor).round() as i32,
            );
        }
        unsafe {
            SetWindowPos(
                s.h,
                0,
                0,
                0,
                (w as f64 * factor).round() as i32,
                (h as f64 * factor).round() as i32,
                SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE,
            );
            s.arrange_edits();
        }
    });
}
// Start outside the panel. Dispatch the message the input engine actually
// posts, so manually posting a hotkey cannot mask a missed or duplicate tap.
fn launch_chords(h: HWND, other: HWND) {
    use space_core::engine::{Action, Engine, Modes};
    let (cfg, edit) = use_state(|s| {
        s.hide(false);
        let cfg = s.cfg.clone();
        s.cfg.hotkey = prefs::key(2, 32);
        s.cfg.module_keys.insert(54, prefs::key(18, 84));
        s.announce();
        (cfg, s.edits[0])
    })
    .unwrap();
    let mut edge = crate::hooks::panel_input(other);
    let take = || unsafe {
        let mut msg = zeroed();
        (PeekMessageW(&mut msg, h, keys::CHORD, keys::CHORD, PM_REMOVE) != 0).then_some(msg)
    };
    for ctrl_first in [true, false] {
        for ctrl in [VK_LCONTROL, VK_RCONTROL] {
            for ctrl_up in [true, false] {
                for space in [VK_SPACE, VK_F13] {
                    let (a, b) = if ctrl_first {
                        (ctrl, space)
                    } else {
                        (space, ctrl)
                    };
                    assert_eq!(edge(a, true), a == space);
                    assert_eq!(edge(b, true), b == space);
                    assert!(edge(space, true));
                    if ctrl_up {
                        edge(ctrl, false);
                    }
                    assert!(take().is_none());
                    let up = edge(space, false);
                    if !ctrl_up {
                        edge(ctrl, false);
                    }
                    let msg = take().expect("the overlapping pair must open the hidden panel");
                    assert!(up);
                    assert_eq!((msg.wParam & 255, msg.lParam), (2, 32));
                    assert_ne!(msg.wParam >> 8, 0);
                    assert!(take().is_none());
                    unsafe {
                        DispatchMessageW(&msg);
                        assert_ne!(IsWindowVisible(h), 0);
                        assert_eq!(GetFocus(), edit);
                        DispatchMessageW(&msg);
                        assert_ne!(IsWindowVisible(h), 0, "a replay must never toggle twice");
                        if ctrl_first && ctrl == VK_LCONTROL && ctrl_up && space == VK_SPACE {
                            crate::activation::exercise_recovery(h);
                        } else if ctrl_first && ctrl == VK_LCONTROL && ctrl_up && space == VK_F13 {
                            use crate::popup::fixture_down;
                            DispatchMessageW(&fixture_down(h, false).unwrap());
                            assert_ne!(IsWindowVisible(h), 0);
                            assert_eq!(GetActiveWindow(), h);
                            DispatchMessageW(&fixture_down(h, true).unwrap());
                            assert_eq!(IsWindowVisible(h), 0);
                        }
                    }
                    use_state(|s| s.hide(false)).unwrap();
                    // A check queued before dismissal must not bring the panel back.
                    unsafe {
                        let check = crate::activation::CHECK;
                        let mut pending = zeroed();
                        while PeekMessageW(&mut pending, h, check, check, PM_REMOVE) != 0 {
                            DispatchMessageW(&pending);
                        }
                        assert_eq!(IsWindowVisible(h), 0);
                        assert_eq!(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
                    }

                    edge(a, true);
                    edge(b, true);
                    assert!(edge(VK_T, true));
                    assert!(edge(VK_T, true));
                    let msg = take().expect("settings chord");
                    assert_eq!((msg.wParam & 255, msg.lParam), (18, 84));
                    assert!(edge(VK_T, false));
                    let (a, b) = if ctrl_up {
                        (ctrl, space)
                    } else {
                        (space, ctrl)
                    };
                    edge(a, false);
                    edge(b, false);
                    assert!(take().is_none());
                }
            }
        }
    }
    // Simulate an available Windows registration without installing a hotkey
    // on the user's desktop. Acknowledgement never commits the short action.
    // An outside click while queued or a mapping generation change cancels
    // before showing anything, even on an otherwise unchanged foreground.
    for click in [false, true] {
        edge(VK_LCONTROL, true);
        edge(VK_SPACE, true);
        edge(VK_SPACE, false);
        edge(VK_LCONTROL, false);
        let stale = take().unwrap();
        if click {
            crate::popup::fixture_down(other, true);
        } else {
            use_state(|s| s.announce());
        }
        unsafe {
            DispatchMessageW(&stale);
            assert_eq!(IsWindowVisible(h), 0);
        }
    }
    keys::control(true);
    keys::registrations([(2, 7)].into_iter());
    for third in [false, true] {
        assert!(!edge(VK_LCONTROL, true));
        assert!(!edge(VK_SPACE, true));
        assert!(edge(VK_SPACE, true));
        assert!(!keys::acknowledged(8, 32 << 16 | 2));
        assert!(keys::acknowledged(7, 32 << 16 | 2));
        assert!(
            keys::acknowledged(7, 32 << 16 | 2),
            "duplicates remain receipts"
        );
        assert!(!keys::acknowledged(7, 32 << 16 | 1));
        assert!(!keys::acknowledged(7, 84 << 16 | 2));
        assert!(take().is_none());
        if third {
            assert!(edge(VK_T, true));
            assert!(edge(VK_T, false));
        }
        edge(VK_LCONTROL, false);
        assert!(!edge(VK_SPACE, false));
        let msg = take().unwrap();
        assert_eq!(msg.lParam, if third { 84 } else { 32 });
        assert!(take().is_none());
    }
    // Missing receipts must not accumulate debt and eventually block the
    // next press. The physical edges always balance, even after cancellation.
    for _ in 0..40 {
        assert!(!edge(VK_LCONTROL, true));
        assert!(!edge(VK_SPACE, true));
        assert!(!edge(VK_SPACE, false));
        edge(VK_LCONTROL, false);
        let msg = take().unwrap();
        assert_eq!(msg.lParam, 32);
        assert!(keys::receive(msg.wParam, msg.lParam).is_some());
        assert!(take().is_none());
    }
    edge(VK_LCONTROL, true);
    edge(VK_SPACE, true);
    edge(VK_K, true);
    edge(VK_K, false);
    edge(VK_SPACE, false);
    edge(VK_LCONTROL, false);
    assert!(
        take().is_none(),
        "an unrelated third key cancels the prefix"
    );
    // Verify the same ownership rule using a free multi-modifier chord and
    // a real, short-lived registration in this private fixture. Never reserve
    // any daily binding or send a key through system input.
    let mask = [7u32, 6, 5, 3]
        .into_iter()
        .find(|&mask| unsafe { RegisterHotKey(h, 23, mask | MOD_NOREPEAT, VK_SPACE.into()) != 0 })
        .expect("one available test prefix");
    keys::chords([prefs::key(mask | prefs::SPACE, 75)].into_iter());
    keys::extra_spaces([prefs::key(mask, 32)].into_iter(), std::iter::empty());
    keys::registrations([(mask, 23)].into_iter());
    for third in [false, true] {
        for (bit, key) in [(1, VK_LMENU), (2, VK_LCONTROL), (4, VK_LSHIFT)] {
            if mask & bit != 0 {
                edge(key, true);
            }
        }
        assert!(!edge(VK_SPACE, true));
        assert!(keys::acknowledged(23, ((32 << 16) | mask) as isize));
        assert!(!keys::acknowledged(7, 32 << 16 | 2));
        if third {
            assert!(edge(VK_K, true));
            edge(VK_K, false);
        }
        assert!(!edge(VK_SPACE, false));
        for (bit, key) in [(1, VK_LMENU), (2, VK_LCONTROL), (4, VK_LSHIFT)] {
            if mask & bit != 0 {
                edge(key, false);
            }
        }
        let msg = take().unwrap();
        assert_eq!(msg.lParam, if third { 75 } else { 32 });
        assert!(keys::receive(msg.wParam, msg.lParam).is_some() && take().is_none());
    }
    assert_ne!(unsafe { UnregisterHotKey(h, 23) }, 0);
    keys::control(false);
    assert!(!keys::acknowledged(23, ((32 << 16) | mask) as isize));
    assert!(!keys::acknowledged(7, 32 << 16 | 2));
    keys::registrations(std::iter::empty());
    // A completed tap or a space used for navigation cannot be reclaimed.
    let mut keys = Keys::default();
    let mut engine = Engine::for_split(Modes::default());
    let mut edge = |vk, down| {
        let repeat = down && engine.down(vk);
        keys.edge(&mut engine, other, vk, down, repeat)
    };
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_SPACE, false), Action::Chord("Space"));
    edge(VK_LCONTROL, true);
    edge(VK_LCONTROL, false);
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_J, true), Action::Chord("Left"));
    edge(VK_J, false);
    edge(VK_LCONTROL, true);
    edge(VK_LCONTROL, false);
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    assert!(take().is_none());
    // A different binding, with the space between its two modifiers.
    for shared in [false, true] {
        use_state(|s| {
            s.cfg.hotkey = prefs::key(6, 32);
            s.cfg.module_keys.insert(54, prefs::key(22, 75));
            if shared {
                s.cfg.module_keys.insert(55, prefs::key(2, 32));
            }
            s.announce();
        });
        for long in [false, true] {
            edge(VK_LCONTROL, true);
            edge(VK_SPACE, true);
            edge(VK_LSHIFT, true);
            if long {
                assert_eq!(edge(VK_K, true), Action::Consume);
                edge(VK_K, false);
            }
            edge(VK_LSHIFT, false);
            assert_eq!(edge(VK_SPACE, false), Action::Consume);
            edge(VK_LCONTROL, false);
            let msg = take().unwrap();
            assert_eq!(
                (msg.wParam & 255, msg.lParam),
                if long { (22, 75) } else { (6, 32) }
            );
            assert_ne!(msg.wParam >> 8, 0);
            assert!(take().is_none());
        }
    }
    // A standalone Windows hotkey needs its original physical space down.
    // Typing a capital just after a space must not invoke the launcher.
    use_state(|s| {
        s.cfg = cfg;
        s.announce();
    });
    edge(VK_SPACE, true);
    edge(VK_LSHIFT, true);
    assert_eq!(edge(VK_SPACE, false), Action::Chord("Space"));
    edge(VK_LSHIFT, false);
    assert!(take().is_none());
    println!("PASS 16 hidden panel launches with search focus and 16 exclusive settings chords");
}

// Drive the real reducer on this independent test desktop, consuming only the
// messages sent to the synthetic popup. No foreground input or global hook.
fn chords(h: HWND) {
    use space_core::engine::{Action, Engine, Modes};
    let mut reducer = Keys::default();
    let mut engine = Engine::for_split(Modes::default());
    let mut edge = |key, down| {
        let repeat = down && engine.down(key);
        reducer.edge(&mut engine, h, key, down, repeat)
    };
    let take = |code| {
        let mut msg: MSG = unsafe { zeroed() };
        (unsafe { PeekMessageW(&mut msg, h, code, code, PM_REMOVE) } != 0).then_some(msg)
    };
    keys::bind(h, Some(prefs::GLOBAL));
    edge(VK_LSHIFT, true);
    assert_eq!(edge(VK_SPACE, true), Action::Pass);
    assert_eq!(edge(VK_SPACE, true), Action::Consume);
    edge(VK_LSHIFT, false);
    assert_eq!(edge(VK_J, true), Action::Pass);
    assert_eq!(edge(VK_J, false), Action::Pass);
    assert_eq!(edge(VK_SPACE, false), Action::Pass);
    keys::bind(h, Some(prefs::key(prefs::SPACE, 115)));
    // A click or a remap during the held prefix supersedes both a custom
    // launcher binding and a regular function tool. Their key-ups still run.
    for terminal in [VK_F4, VK_F2] {
        for click in [true, false] {
            edge(VK_SPACE, true);
            if click {
                crate::popup::fixture_down(h, true);
            } else {
                keys::bind(h, Some(prefs::key(prefs::SPACE, 115)));
            }
            assert_eq!(edge(terminal, true), Action::Consume);
            assert!(take(keys::CHORD).is_none());
            edge(terminal, false);
            assert_eq!(edge(VK_SPACE, false), Action::Consume);
        }
    }
    edge(VK_SPACE, true);
    assert!(matches!(edge(VK_F2, true), Action::Command(_)));
    edge(VK_F2, false);
    edge(VK_SPACE, false);
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_F4, true), Action::Consume);
    let msg = take(keys::CHORD).unwrap();
    assert_eq!(
        (msg.wParam & 255, msg.lParam),
        (prefs::SPACE as usize, VK_F4 as isize)
    );
    assert!(keys::receive(msg.wParam, msg.lParam).is_some());
    assert_eq!(edge(VK_F4, true), Action::Consume);
    assert!(take(WM_HOTKEY).is_none() && take(keys::CHORD).is_none());
    assert_eq!(edge(VK_F4, false), Action::Consume);
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    keys::recording(true);
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_F4, true), Action::Pass);
    assert!(take(WM_HOTKEY).is_none() && take(keys::CHORD).is_none());
    edge(VK_F4, false);
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    keys::recording(false);
    keys::bind(h, Some(prefs::GLOBAL));
    // With no local chord active, focus must not change how the global
    // engine handles a plain key, its repeats or the final release.
    keys::numbers([0, 0], 180, false);
    for generation in [97, keys::IME] {
        keys::editor(generation);
        for vk in 1..=254 {
            let mut global = Engine::for_split(Modes::default());
            let mut focused = Engine::for_split(Modes::default());
            let mut keys = Keys::default();
            for down in [true, true, false] {
                let repeat = down && focused.down(vk);
                assert_eq!(
                    keys.edge(&mut focused, h, vk, down, repeat),
                    global.edge(vk, down),
                    "key {vk}, down {down}, repeat {repeat}, generation {generation}"
                );
            }
        }
    }
    keys::editor(97);
    // Only a bare tap that survived the engine is eligible for home open.
    // It has no dependency on which digit group owns the space prefix.
    // Drive the full input handler, which also asserts no output was queued
    // for the foreground application alongside the home command.
    let mut physical = crate::hooks::panel_input(h);
    for masks in [[16, 18], [0, 18], [2, 4], [0, 0]] {
        keys::numbers(masks, 180, true);
        for vk in [VK_SPACE, VK_F13] {
            assert!(physical(vk, true));
            assert!(take(keys::CONFIRM).is_none());
            assert!(physical(vk, false));
            let msg = take(keys::CONFIRM).expect("home tap on release");
            assert_eq!(msg.lParam, 97);
            assert_eq!(keys::take_tap(h, msg.wParam, 97), Some(false));
            assert!(keys::take_tap(h, msg.wParam, 97).is_none());
            assert!(take(keys::CONFIRM).is_none());
            assert!(!physical(vk, false));
        }
    }
    // A click or a new edit after release cancels the queued delivery.
    for click in [false, true] {
        assert!(physical(VK_SPACE, true));
        assert!(physical(VK_SPACE, false));
        let msg = take(keys::CONFIRM).unwrap();
        if click {
            crate::popup::fixture_down(h, true);
        } else {
            keys::editor(98);
        }
        assert!(keys::take_tap(h, msg.wParam, 97).is_none());
        keys::editor(97);
    }
    // Even with no number prefix, holding Space is not confirmation.
    keys::numbers([0, 0], 30, true);
    edge(VK_SPACE, true);
    std::thread::sleep(Duration::from_millis(45));
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    assert!(take(keys::CONFIRM).is_none());
    keys::numbers([16, 18], 180, true);
    for key in [VK_ESCAPE, VK_TAB, VK_LCONTROL, VK_LWIN, VK_I] {
        edge(VK_SPACE, true);
        edge(key, true);
        edge(key, false);
        edge(VK_SPACE, false);
        assert!(take(keys::CONFIRM).is_none(), "interrupted tap {key}");
    }
    edge(VK_SPACE, true);
    crate::popup::fixture_down(h, true);
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    assert!(take(keys::CONFIRM).is_none());
    edge(VK_SPACE, true);
    keys::editor(keys::IME);
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    assert!(take(keys::CONFIRM).is_none());
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_SPACE, false), Action::Chord("Space"));
    assert!(take(keys::CONFIRM).is_none());
    keys::editor(97);
    let mut split = Engine::for_split(Modes {
        third: true,
        ..Modes::default()
    });
    let mut right = Keys::default();
    for generation in [97, keys::IME, 0] {
        keys::editor(generation);
        assert_eq!(
            right.edge(&mut split, h, VK_F13, true, false),
            Action::Consume
        );
        let action = right.edge(&mut split, h, VK_F13, false, false);
        if generation == 97 {
            assert_eq!(action, Action::Consume);
            let msg = take(keys::CONFIRM).unwrap();
            assert_eq!(keys::take_tap(h, msg.wParam, 97), Some(true));
        } else {
            assert_eq!(action, Action::Candidate);
            assert!(take(keys::CONFIRM).is_none());
        }
    }
    keys::editor(97);
    while take(keys::LAYER).is_some() {}

    keys::extra_spaces(
        [prefs::key(3, 32)].into_iter(),
        [prefs::key(7, 32)].into_iter(),
    );
    edge(VK_LCONTROL, true);
    edge(VK_LMENU, true);
    assert_eq!(edge(VK_SPACE, true), Action::Pass);
    assert_eq!(edge(VK_SPACE, false), Action::Pass);
    edge(VK_LSHIFT, true);
    assert_eq!(edge(VK_SPACE, true), Action::Pass);
    assert_eq!(edge(VK_SPACE, false), Action::Pass);
    edge(VK_LSHIFT, false);
    edge(VK_LMENU, false);
    edge(VK_LCONTROL, false);
    keys::extra_spaces(std::iter::empty(), std::iter::empty());
    for recording in [true, false] {
        keys::recording(recording);
        keys::bind(h, Some(prefs::key(2, 32)));
        keys::chords(
            [prefs::key(17, 75), prefs::key(18, 75)]
                .into_iter()
                .filter(|_| !recording),
        );
        let msg = if recording {
            keys::CAPTURE
        } else {
            keys::CHORD
        };
        for (modifier, mods) in [(VK_LMENU, 1), (VK_LCONTROL, 2)] {
            edge(modifier, true);
            assert_eq!(edge(VK_SPACE, true), Action::Consume);
            assert!(take(msg).is_none());
            for _ in 0..2 {
                assert_eq!(edge(VK_K, true), Action::Consume);
            }
            let sent = take(msg).unwrap();
            assert_eq!((sent.wParam & 255, sent.lParam), (16 | mods, 75));
            edge(modifier, false);
            assert_eq!(edge(VK_SPACE, false), Action::Consume);
            assert_eq!(edge(VK_K, false), Action::Consume);
            assert!(take(msg).is_none());
        }
        edge(VK_LCONTROL, true);
        assert_eq!(edge(VK_SPACE, true), Action::Consume);
        edge(VK_LCONTROL, false);
        assert_eq!(edge(VK_SPACE, false), Action::Consume);
        let sent = take(msg).unwrap();
        assert_eq!((sent.wParam & 255, sent.lParam), (2, 32));
        assert_eq!(sent.wParam >> 8 == 0, recording);
    }
    keys::chords(std::iter::empty());
    keys::bind(h, Some(prefs::GLOBAL));
    for _ in 0..2 {
        assert_eq!(edge(VK_3, true), Action::Pass);
        assert_eq!(edge(VK_3, false), Action::Pass);
    }
    assert!(take(keys::CHOOSE).is_none());
    for prefix in [VK_SPACE, VK_F13] {
        for vk in (VK_0..=VK_9).chain(VK_NUMPAD0..=VK_NUMPAD9) {
            edge(prefix, true);
            for _ in 0..3 {
                assert_eq!(edge(vk, true), Action::Consume);
            }
            let chosen = take(keys::CHOOSE).expect("open on digit down without waiting");
            assert!(take(keys::CHOOSE).is_none());
            assert_eq!(edge(prefix, false), Action::Consume);
            assert_eq!(edge(vk, false), Action::Consume);
            assert_eq!(chosen.wParam, ((vk % 16 + 9) % 10) as usize);
            assert_eq!(chosen.lParam, 97);
            assert!(take(keys::CHOOSE).is_none());
        }
        edge(prefix, true);
        assert_eq!(edge(VK_J, true), Action::Chord("Left"));
        edge(VK_J, false);
        edge(prefix, false);
    }
    keys::bind(h, Some(prefs::key(2, 32)));
    keys::chords(std::iter::once(prefs::key(18, 84)));
    while take(keys::LAYER).is_some() {}
    for prefix in [VK_SPACE, VK_F13] {
        for ctrl_first in [true, false] {
            let (a, b) = if ctrl_first {
                (VK_LCONTROL, prefix)
            } else {
                (prefix, VK_LCONTROL)
            };
            edge(a, true);
            edge(b, true);
            if !ctrl_first {
                assert_eq!(take(keys::LAYER).unwrap().wParam, 1);
            }
            assert_eq!(take(keys::LAYER).unwrap().wParam, 2);
            assert_eq!(edge(VK_NUMPAD0, true), Action::Consume);
            assert_eq!(take(keys::CHOOSE).unwrap().wParam, 19);
            assert_eq!(edge(VK_NUMPAD0, true), Action::Consume);
            assert_eq!(edge(VK_J, true), Action::Pass);
            edge(VK_J, false);
            edge(VK_NUMPAD0, false);
            edge(b, false);
            edge(a, false);
            assert_eq!(take(keys::LAYER).unwrap().wParam, 0);
            assert!(take(keys::CHOOSE).is_none() && take(keys::CHORD).is_none());
            edge(a, true);
            edge(b, true);
            assert_eq!(edge(VK_T, true), Action::Consume);
            let msg = take(keys::CHORD).unwrap();
            assert_eq!((msg.wParam & 255, msg.lParam), (18, 84));
            edge(VK_T, false);
            edge(b, false);
            edge(a, false);
            while take(keys::LAYER).is_some() {}
        }
    }
    // A plain hold previews numbers. Every mapped release commits once,
    // even when a hint has appeared, the OS repeats or modifiers come up first.
    keys::numbers([16, 18], 30, true);
    edge(VK_SPACE, true);
    std::thread::sleep(Duration::from_millis(45));
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    assert!(take(keys::CHORD).is_none());
    for (mods, modifier) in [
        (2, VK_LCONTROL),
        (2, VK_RCONTROL),
        (1, VK_LMENU),
        (4, VK_RSHIFT),
    ] {
        keys::bind(h, Some(prefs::key(mods, 32)));
        keys::chords([prefs::key(16 | mods, 84)].into_iter());
        keys::numbers([16, 16 | mods], 30, true);
        for prefix in [VK_SPACE, VK_F13] {
            for (a, b) in [(modifier, prefix), (prefix, modifier)] {
                edge(a, true);
                edge(b, true);
                std::thread::sleep(Duration::from_millis(45));
                for _ in 0..4 {
                    assert_eq!(edge(prefix, true), Action::Consume);
                }
                assert!(take(keys::CHORD).is_none());
                edge(b, false);
                edge(a, false);
                let sent = take(keys::CHORD).expect("a hint cannot cancel a mapped release");
                assert_eq!((sent.wParam & 255, sent.lParam), (mods as usize, 32));
                assert!(take(keys::CHORD).is_none());
            }
            for third in [VK_ESCAPE, VK_NUMPAD0, VK_T, VK_K] {
                edge(modifier, true);
                edge(prefix, true);
                std::thread::sleep(Duration::from_millis(45));
                edge(third, true);
                edge(third, false);
                edge(prefix, false);
                edge(modifier, false);
                if third == VK_T {
                    let sent = take(keys::CHORD).unwrap();
                    assert_eq!((sent.wParam & 255, sent.lParam), ((16 | mods) as usize, 84));
                } else if third == VK_NUMPAD0 {
                    assert_eq!(take(keys::CHOOSE).unwrap().wParam, 19);
                }
                assert!(take(keys::CHORD).is_none() && take(keys::CHOOSE).is_none());
            }
        }
    }
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_ESCAPE, true), Action::Consume);
    edge(VK_ESCAPE, false);
    assert_eq!(edge(VK_SPACE, false), Action::Consume);
    assert!(take(keys::CHORD).is_none());
    assert!(take(keys::CONFIRM).is_none());
    keys::chords(std::iter::empty());
    keys::numbers([16, 18], 180, false);
    keys::bind(h, Some(prefs::GLOBAL));
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_SPACE, false), Action::Chord("Space"));
    edge(VK_SPACE, true);
    keys::editor(98);
    edge(VK_9, true);
    edge(VK_9, false);
    edge(VK_SPACE, false);
    assert!(take(keys::CHOOSE).is_none());
    keys::numbers([0, 0], 180, false);
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_6, true), Action::Consume);
    edge(VK_6, false);
    edge(VK_SPACE, false);
    assert!(take(keys::CHOOSE).is_none());
    keys::numbers([16, 18], 180, false);
    keys::editor(keys::IME);
    edge(VK_SPACE, true);
    assert_eq!(edge(VK_9, true), Action::Consume);
    edge(VK_9, false);
    edge(VK_SPACE, false);
    assert!(take(keys::CHOOSE).is_none());
    while take(keys::LAYER).is_some() {}
    keys::editor(0);
    // The inline editor must intercept both Space keys and repeated digits,
    // including when the global launcher also uses Ctrl+Space.
    keys::prefix_editor(123);
    keys::bind(h, Some(prefs::key(2, 32)));
    for space in [VK_SPACE, VK_F13] {
        for first in [true, false] {
            if first {
                edge(VK_LCONTROL, true);
            }
            assert_eq!(edge(space, true), Action::Consume);
            assert_eq!(edge(space, true), Action::Consume);
            let msg = take(keys::PREFIX_SPACE).unwrap();
            assert_eq!((msg.wParam, msg.lParam), (if first { 18 } else { 16 }, 123));
            if !first {
                edge(VK_LCONTROL, true);
            }
            for digit in [VK_5, VK_NUMPAD0] {
                assert_eq!(edge(digit, true), Action::Consume);
                assert_eq!(edge(digit, true), Action::Consume);
                assert_eq!(edge(digit, false), Action::Consume);
            }
            assert_eq!(edge(space, false), Action::Consume);
            edge(VK_LCONTROL, false);
            assert_eq!(take(keys::PREFIX_SPACE).unwrap().wParam, 0);
            for code in [
                keys::PREFIX_SPACE,
                keys::CHORD,
                keys::CAPTURE,
                keys::CHOOSE,
                keys::LAYER,
                WM_HOTKEY,
            ] {
                assert!(take(code).is_none(), "unexpected message {code}");
            }
        }
    }
    keys::prefix_editor(0);
    keys::bind(h, Some(prefs::GLOBAL));
    edge(VK_SPACE, true);
    assert_ne!(edge(VK_9, true), Action::Consume);
    edge(VK_9, false);
    edge(VK_SPACE, false);
    assert!(take(keys::CHOOSE).is_none());
}
// A child page uses a different logical width. Its free margins must match
// the parent pixels already painted by the launcher, including the darker base.
fn verify_editor_surface(panel: HWND) {
    let (stride, pixels) = use_state(|s| s.buffer.snapshot()).unwrap();
    unsafe {
        let child = settings_hwnd();
        assert_ne!(IsWindowVisible(child), 0);
        let mut pos = POINT { x: 0, y: 0 };
        MapWindowPoints(child, panel, &mut pos, 1);
        let mut r: RECT = zeroed();
        GetClientRect(child, &mut r);
        let image = buffer::Dib::new(r.right, r.bottom).unwrap();
        SendMessageW(
            child,
            WM_PRINTCLIENT,
            image.raw() as usize,
            PRF_CLIENT as isize,
        );
        for x in [3, r.right - 4] {
            for y in (2..r.bottom - 2).step_by(5) {
                let i = (pos.y + y) as usize * stride + (pos.x + x) as usize;
                let expected = crate::view::rgb(pixels[i]);
                let actual = GetPixel(image.raw(), x, y);
                assert_ne!(actual, CLR_INVALID);
                for shift in [0, 8, 16] {
                    let channel = |rgb: u32| (rgb >> shift) & 255u32;
                    assert!(
                        channel(expected).abs_diff(channel(actual)) <= 1,
                        "settings child seam at ({x},{y}): {expected:#x} vs {actual:#x}"
                    );
                }
            }
        }
    }
}

// The native edit also paints on its own DC, with a different origin from
// the composited screenshot. Check both sides of the hint at each scale.
fn verify_sky_alignment(panel: HWND, edit: HWND, scale: f64) {
    unsafe {
        let mut pos = POINT { x: 0, y: 0 };
        MapWindowPoints(edit, panel, &mut pos, 1);
        let mut rect: RECT = zeroed();
        GetClientRect(edit, &mut rect);
        let cue = buffer::Dib::new(rect.right, rect.bottom).unwrap();
        SendMessageW(
            edit,
            WM_PRINTCLIENT,
            cue.raw() as usize,
            PRF_CLIENT as isize,
        );
        let bg = buffer::Dib::new(
            (use_state(|s| s.dimensions.0).unwrap() as f64 * scale).ceil() as i32,
            (80. * scale).ceil() as i32,
        )
        .unwrap();
        SetStretchBltMode(bg.raw(), HALFTONE);
        SetBrushOrgEx(bg.raw(), 0, 0, std::ptr::null_mut());
        // Use the real parent paint. Recreating the edit's own calculation
        // here would miss mismatched framing on a resized home.
        use_state(|s| s.render(bg.raw())).unwrap();
        // These columns are clear of both the caret and the prompt text.
        for x in [2, rect.right - 5] {
            for y in 1..rect.bottom - 1 {
                let back = GetPixel(bg.raw(), pos.x + x, pos.y + y);
                let front = GetPixel(cue.raw(), x, y);
                assert_eq!(front, back, "Home edit seam at {scale} ({x},{y})");
            }
        }
    }
}

// Exercise the actual controls without dispatching a query or launching a
// browser. Time is advanced explicitly so a slow test machine gets the same frames.
fn verify_toolbar(h: HWND, theme: &str, capture: &impl Fn(HWND, &str)) {
    use space_theme::Motion;
    let move_to = |op: Op| {
        let point = use_state(|s| {
            let hit = s.hits.iter().find(|hit| hit.op == op && hit.icon).unwrap();
            let side = if s.is_desk() && op == Op::Settings {
                78
            } else {
                38
            };
            assert_eq!((hit.area.2, hit.area.3), (side, side));
            assert!(s.tip_for(op).is_some());
            let r = hit.area.rect(s.scale);
            ((r.left + r.right) / 2 | (((r.top + r.bottom) / 2) << 16)) as isize
        })
        .unwrap();
        unsafe {
            SendMessageW(h, WM_MOUSEMOVE, 0, point);
        }
        point
    };
    let leave = || unsafe {
        SendMessageW(h, windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, 0, 0);
    };
    let finish = || {
        unsafe {
            RedrawWindow(h, null(), 0, RDW_UPDATENOW);
        }
        use_state(|s| {
            s.advance_icons(Instant::now() + Duration::from_millis(260));
            assert!(!s.feedback.ticking);
        })
        .unwrap();
        unsafe {
            RedrawWindow(h, null(), 0, RDW_UPDATENOW);
        }
    };
    use_state(|s| {
        s.layer(None);
        assert!(s.term().is_empty());
    });
    leave();
    finish();
    capture(h, &format!("launch-toolbar-idle-{theme}"));
    for (op, label) in [
        (Op::Files, "files"),
        (Op::Google, "web"),
        (Op::ToggleHistory, "history"),
        (Op::Settings, "product"),
    ] {
        let point = move_to(op);
        finish();
        use_state(|s| {
            assert_eq!(s.hover, Some(op));
            assert_eq!(
                s.icon_frame(op),
                space_theme::icons::State {
                    hovered: true,
                    ..Default::default()
                }
                .frame()
            );
        });
        capture(h, &format!("launch-toolbar-{label}-{theme}"));
        if op == Op::Google {
            unsafe {
                SendMessageW(h, WM_LBUTTONDOWN, 1, point);
            }
            use_state(|s| {
                s.sync_icons(Motion::Natural);
                if space_platform::gdi::motion::allowed() {
                    assert!(s.feedback.ticking);
                    s.advance_icons(Instant::now() + Duration::from_millis(80));
                    let visual = s.icon_frame(op).style(
                        draw::palette(theme),
                        draw::palette(theme).bar,
                        space_theme::icons::Role::Action,
                    );
                    assert!((visual.scale - 0.94).abs() < 0.001);
                }
            });
            unsafe {
                SendMessageW(h, WM_CANCELMODE, 0, 0);
                SendMessageW(h, WM_LBUTTONUP, 0, point);
            }
            use_state(|s| assert_ne!(s.scope, Scope::Google));
        }
    }
    leave();
    finish();
    use_state(|s| {
        assert_eq!(s.hover, None);
        assert_eq!(
            s.icon_frame(Op::Settings),
            space_theme::icons::Frame::default()
        );
        s.perform(Op::Google);
    });
    leave();
    finish();
    use_state(|s| {
        assert_eq!(s.scope, Scope::Google);
        assert_eq!(
            s.icon_frame(Op::Google),
            space_theme::icons::State {
                selected: true,
                ..Default::default()
            }
            .frame()
        );
    });
    capture(h, &format!("launch-toolbar-selected-{theme}"));
    use_state(|s| {
        s.perform(Op::Google);
        s.sync_icons(Motion::Off);
        assert!(!s.feedback.ticking);
        assert_eq!(s.scope, Scope::Auto);
        assert_eq!(
            s.icon_frame(Op::Google),
            space_theme::icons::Frame::default()
        );
    });
    use_state(|s| {
        s.perform(Op::Files);
        assert!(s.file_mode);
    });
    leave();
    finish();
    use_state(|s| {
        assert_eq!(
            s.icon_frame(Op::Files),
            space_theme::icons::State {
                selected: true,
                ..Default::default()
            }
            .frame()
        )
    });
    capture(h, &format!("launch-toolbar-local-{theme}"));
    use_state(|s| s.main_page(None));
    finish();
    verify_hover(h, &[(653, 44), (696, 44), (739, 44), (782, 44)]);
    finish();
}

fn verify_overview_link(h: HWND, theme: &str, capture: &impl Fn(HWND, &str)) {
    let (x, y) = use_state(|s| {
        let footer = s.layout().footer.unwrap();
        let x = s.dimensions.0 - 100;
        let y = footer.1 + (footer.3 - 34) / 2;
        for (dx, dy) in [(0, 0), (77, 33)] {
            assert_eq!(s.at(x + dx, y + dy).unwrap().op, Op::ToggleExpand);
        }
        // Sample the empty space to the left of the text, inside the hit area.
        let pixel = |n: i32| (n as f64 * s.scale).round() as usize;
        (pixel(x + 8), pixel(y + 17))
    })
    .unwrap();
    let sample = || {
        let (stride, pixels) = use_state(|s| s.buffer.snapshot()).unwrap();
        pixels[y * stride + x] & 0xffffff
    };
    let p = draw::palette(theme);
    let idle = sample();
    assert_ne!(idle, p.strong, "{theme} persistent overview fill");
    unsafe {
        SendMessageW(h, WM_MOUSEMOVE, 0, (x | (y << 16)) as isize);
    }
    capture(h, &format!("launch-overview-hover-{theme}"));
    assert_eq!(sample(), p.hover, "{theme} overview hover");
    unsafe {
        SendMessageW(h, windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, 0, 0);
        RedrawWindow(h, null(), 0, RDW_UPDATENOW);
    }
    assert_ne!(sample(), p.hover, "{theme} overview hover was not cleared");
}

// Compare each partial repaint with a full redraw from identical state. This
// catches stale selection, chart guides and icons outside the invalid area.
fn verify_hover(h: HWND, points: &[(i32, i32)]) {
    let paint = |full: bool| unsafe {
        if full {
            frame::invalidate(h);
        }
        RedrawWindow(h, null(), 0, RDW_UPDATENOW | RDW_ALLCHILDREN);
        use_state(|s| s.buffer.snapshot()).unwrap()
    };
    paint(true);
    for &(x, y) in points {
        let scale = use_state(|s| s.scale).unwrap();
        let p = |v: i32| (v as f64 * scale).round() as isize;
        unsafe {
            SendMessageW(h, WM_MOUSEMOVE, 0, p(x) | (p(y) << 16));
        }
        let (w, partial) = paint(false);
        let (w2, whole) = paint(true);
        assert_eq!(w, w2);
        assert_eq!(partial.len(), whole.len());
        let mut differing = partial
            .iter()
            .zip(&whole)
            .enumerate()
            .filter(|(_, pair)| (pair.0 ^ pair.1) & 0xffffff != 0);
        if let Some((i, (a, b))) = differing.next() {
            let mut span = (i % w, i / w, i % w, i / w);
            let mut count = 1;
            for (j, _) in differing {
                span.0 = span.0.min(j % w);
                span.2 = span.2.max(j % w);
                span.3 = j / w;
                count += 1;
            }
            let theme = use_state(|s| s.theme.clone()).unwrap();
            panic!(
                "{theme} hover ({x},{y}) at {scale}x: first difference ({},{}), partial {a:x}, full {b:x}, {count} pixels in {span:?}",
                i % w,
                i / w,
            );
        }
    }
    unsafe {
        SendMessageW(h, windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, 0, 0);
    }
}
// Measure at the end of the paint path on this thread. Cross-process window
// messages can return before WM_PAINT and do not measure rendering time.
// Deterministic phases let the optional timing run distinguish a first
// decode from hinge motion and from a completely open, idle container.
fn measure_containers(h: HWND) {
    for (group, name) in [(1, "pencil"), (0, "index")] {
        for pass in 1..=2 {
            use_state(|s| s.perform(Op::Desk(desk::Action::Open(group))));
            let mut times = Vec::new();
            for phase in 0..=10 {
                use_state(|s| {
                    if let Some(animation) = s.desk.animation.as_mut() {
                        animation.progress = f64::from(phase) * 0.1;
                    }
                });
                let start = Instant::now();
                frame::invalidate(h);
                unsafe {
                    RedrawWindow(h, null(), 0, RDW_UPDATENOW | RDW_ALLCHILDREN);
                    GdiFlush();
                }
                times.push(start.elapsed().as_micros());
            }
            use_state(|s| s.perform(Op::Desk(desk::Action::Close)));
            println!("DESK {name} pass={pass} phases_us={times:?}");
        }
    }
}

fn measure_transitions(h: HWND) {
    let Some(rounds) = std::env::var("SPACE_PANEL_ROUNDS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    else {
        return;
    };
    assert!((5..=200).contains(&rounds));
    let original = use_state(|s| s.theme.clone()).unwrap();
    for theme in space_theme::THEMES.iter().map(|t| t.id) {
        use_state(|s| {
            s.theme = theme.into();
            s.main_page(None);
        });
        let mut samples = std::collections::BTreeMap::<&str, Vec<(u128, u128)>>::new();
        let desk = draw::palette(theme).tactile();
        for round in 0..rounds + 2 {
            if desk {
                // Compare a cold paint, a full repaint, and a repeat show
                // after dropping all decoded source sheets.
                desk::art::release();
                for name in ["reopen", "cached", "resume"] {
                    if name == "resume" {
                        desk::art::park();
                    }
                    let t = Instant::now();
                    frame::invalidate(h);
                    unsafe {
                        RedrawWindow(h, null(), 0, RDW_UPDATENOW | RDW_ALLCHILDREN);
                        GdiFlush();
                    }
                    samples
                        .entry(name)
                        .or_default()
                        .push((0, t.elapsed().as_micros()));
                    if round == 0 && name != "cached" {
                        let (raw, wood, tiles, images) = desk::art::usage();
                        let (scale, size) = use_state(|s| (s.scale, s.dimensions)).unwrap();
                        println!("DESK {name} {scale:.3}x {size:?} raw={raw} wood={wood} tiles={tiles} bitmaps={images}");
                    }
                }
            }
            for (name, x, y, click) in [
                ("hoverGrid", if desk { 310 } else { 68 }, 171, false),
                ("hoverGrid", if desk { 570 } else { 171 }, 171, false),
                ("expand", 777, if desk { 196 } else { 405 }, true),
                ("hoverTab", 167, 102, false),
                ("hoverHour", 146, 246, false),
                ("hoverHour", 466, 246, false),
                ("hoverMetric", 206, 397, false),
                ("hoverMetric", 357, 397, false),
                ("monitor", 167, 102, true),
                ("tools", 276, 102, true),
                ("overview", 68, 102, true),
                ("cumulative", 68, 440, true),
                ("today", 66, 400, true),
                ("settings", 785, 44, true),
                ("searchSettings", 82, 224, true),
                ("appearance", 83, 182, true),
                ("keys", 80, 266, true),
                ("personalize", 82, 140, true),
                ("back", 39, 37, true),
                ("collapse", 776, 102, true),
            ] {
                let (pt, hit) = use_state(|s| {
                    let unit = |n| (n as f64 * s.scale).round() as isize;
                    (
                        unit(x) | (unit(y) << 16),
                        s.hits.iter().any(|b| b.area.hit(x, y)),
                    )
                })
                .unwrap();
                assert!(hit, "{theme} {name} ({x},{y})");
                let t = Instant::now();
                unsafe {
                    if click {
                        SendMessageW(h, WM_LBUTTONDOWN, 1, pt);
                        SendMessageW(h, WM_LBUTTONUP, 0, pt);
                    } else {
                        SendMessageW(h, WM_MOUSEMOVE, 0, pt);
                    }
                    let action = t.elapsed().as_micros();
                    RedrawWindow(h, null(), 0, RDW_UPDATENOW | RDW_ALLCHILDREN);
                    GdiFlush();
                    samples
                        .entry(name)
                        .or_default()
                        .push((action, t.elapsed().as_micros()));
                }
            }
            assert!(use_state(|s| s.home() && s.expanded.is_none()).unwrap());
        }
        if desk {
            measure_containers(h);
        }
        for (name, times) in samples {
            let n = times.len() / (rounds + 2);
            let (mut handlers, mut values): (Vec<_>, Vec<_>) =
                times[n * 2..].iter().copied().unzip();
            values.sort_unstable();
            handlers.sort_unstable();
            let len = values.len();
            println!(
                "PAINT {theme:6} {name:12} handler={:5} p50={:6} p95={:6} max={:6} cold={:6} us",
                handlers[len / 2],
                values[len / 2],
                values[(len * 95 - 1) / 100],
                values[len - 1],
                times[0].1
            );
        }
    }
    use_state(|s| {
        s.theme = original;
        s.main_page(Some(Tab::Today));
    });
}

// Use the actual hit rectangle, popup DIB and system hand cursor. The
// isolated desktop has no physical pointer and no desktop pixels are read.
fn hover_card(h: HWND, op: Op, name: &str) {
    use space_platform::gdi::Object;
    unsafe {
        let mut card: RECT = zeroed();
        let mut bounds: RECT = zeroed();
        GetClientRect(h, &mut bounds);
        let hand = LoadCursorW(0, IDC_HAND);
        let mut icon: ICONINFO = zeroed();
        assert_ne!(GetIconInfo(hand, &mut icon), 0);
        let _mask = Object::from_raw(icon.hbmMask);
        let _color = Object::from_raw(icon.hbmColor);
        let mut bm: BITMAP = zeroed();
        let mono = icon.hbmColor == 0;
        assert_ne!(
            GetObjectW(
                if mono { icon.hbmMask } else { icon.hbmColor },
                size_of::<BITMAP>() as _,
                (&mut bm as *mut BITMAP).cast()
            ),
            0
        );
        let (cw, ch) = (bm.bmWidth, bm.bmHeight / if mono { 2 } else { 1 });
        let pt = use_state(|s| {
            s.layer(None);
            let area = s
                .hits
                .iter()
                .find(|hit| hit.op == op)
                .unwrap()
                .area
                .rect(s.scale);
            POINT {
                x: (area.left + area.right) / 2,
                y: area.bottom - 4,
            }
        })
        .unwrap();
        SendMessageW(h, WM_MOUSEMOVE, 0, (pt.x | (pt.y << 16)) as _);
        let focus = GetFocus();
        use_state(|s| {
            assert_eq!(s.hover, Some(op));
            s.tip_timer(Some(pt));
            assert!(!s.feedback.tip.visible());
        });
        std::thread::sleep(Duration::from_millis(365));
        let popup = use_state(|s| {
            s.tip_timer(Some(pt));
            assert!(s.feedback.tip.visible(), "{name}");
            s.feedback.tip.raw()
        })
        .unwrap();
        assert_eq!(GetFocus(), focus);
        assert_ne!(IsWindowVisible(popup), 0);
        assert_eq!(GetWindow(popup, GW_OWNER), h);
        assert_eq!(
            SendMessageW(popup, WM_NCHITTEST, 0, 0),
            HTTRANSPARENT as isize
        );
        assert_eq!(
            SendMessageW(popup, WM_MOUSEACTIVATE, 0, 0),
            MA_NOACTIVATE as isize
        );
        GetWindowRect(popup, &mut card);
        MapWindowPoints(0, h, (&mut card as *mut RECT).cast(), 2);
        let left = pt.x - icon.xHotspot as i32;
        let top = pt.y - icon.yHotspot as i32;
        assert!(
            left + cw <= card.left
                || left >= card.right
                || top + ch <= card.top
                || top >= card.bottom,
            "cursor overlaps {name}, y={top} height={ch}, hint top={}",
            card.top
        );
        let pad = 12;
        let x = 0.min(card.left) - pad;
        let y = 0.min(card.top) - pad;
        let w = bounds.right.max(card.right) - x + pad;
        let height = bounds.bottom.max(card.bottom) - y + pad;
        crate::window_tests::capture(name, w, height, &|dc| {
            let brush = Object::solid(0x00d9d2cd);
            FillRect(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: height,
                },
                brush.raw(),
            );
            SetViewportOrgEx(dc, -x, -y, std::ptr::null_mut());
            let saved = SaveDC(dc);
            let shape = Object::from_raw(CreateRectRgn(0, 0, 0, 0));
            GetWindowRgn(h, shape.raw());
            OffsetRgn(shape.raw(), -x, -y);
            SelectClipRgn(dc, shape.raw());
            SendMessageW(h, WM_PRINTCLIENT, dc as _, 0);
            RestoreDC(dc, saved);
            use_state(|s| {
                s.feedback.tip.print(h, dc).unwrap();
            });
            DrawIconEx(dc, left, top, hand, cw, ch, 0, 0, DI_NORMAL);
            if op == Op::Settings {
                // Read the complete frame. The EDIT child sets its own viewport
                // while printing and cannot be rendered with an extra offset.
                let scale = use_state(|s| s.scale).unwrap();
                let width = ((scale * 305.) as i32)
                    .max(card.right - card.left + 2 * pad)
                    .min(w);
                let bottom = (card.bottom - y + (scale * 32.) as i32).min(height);
                SetViewportOrgEx(dc, 0, 0, std::ptr::null_mut());
                crate::window_tests::capture(&format!("{name}-detail"), width, bottom, &|out| {
                    assert_ne!(
                        BitBlt(out, 0, 0, width, bottom, dc, w - width, 0, SRCCOPY),
                        0
                    );
                });
            }
        });
        let leave = windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
        SendMessageW(h, leave, 0, 0);
        assert_eq!(IsWindowVisible(popup), 0);
        if name == "hint-settings-Nord" {
            // The next icon responds faster. A timer that was queued for a
            // prior target cannot display old help or reopen it after leave.
            let p = use_state(|s| {
                let r = s
                    .hits
                    .iter()
                    .find(|hit| hit.op == Op::Files)
                    .unwrap()
                    .area
                    .rect(s.scale);
                POINT {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                }
            })
            .unwrap();
            let hover = |p: POINT| {
                SendMessageW(h, WM_MOUSEMOVE, 0, (p.x | (p.y << 16)) as _);
            };
            hover(p);
            std::thread::sleep(Duration::from_millis(135));
            use_state(|s| {
                s.tip_timer(Some(p));
                assert!(s.feedback.tip.visible());
                assert_eq!(s.feedback.tip.raw(), popup);
            });
            hover(pt);
            assert_eq!(IsWindowVisible(popup), 0);
            std::thread::sleep(Duration::from_millis(135));
            use_state(|s| {
                s.tip_timer(Some(p));
                assert!(!s.feedback.tip.visible());
            });
            hover(p);
            SendMessageW(h, leave, 0, 0);
            std::thread::sleep(Duration::from_millis(135));
            use_state(|s| {
                s.tip_timer(Some(p));
                assert!(!s.feedback.tip.visible());
            });
            assert_eq!(GetFocus(), focus);
        }
    }
}

// Only this isolated fixture contains more entries. Exercise the real hit
// regions and keyboard paths without registering or persisting sample IDs.
fn exercise_large_catalog(h: HWND, capture: &impl Fn(HWND, &str)) {
    use space_theme::Theme;
    const IDS: [&str; 11] = [
        "样本 01",
        "样本 02",
        "样本 03",
        "样本 04",
        "样本 05",
        "样本 06",
        "样本 07",
        "样本 08",
        "样本 09",
        "样本 10",
        "样本 11",
    ];
    let visible = |s: &State| {
        s.hits
            .iter()
            .filter_map(|h| {
                if let Op::SelectTheme(id) = h.op {
                    Some(id)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    use_state(|s| {
        let themes: Vec<_> = space_theme::available().collect();
        s.options.sample_catalog = IDS
            .iter()
            .enumerate()
            .map(|(i, &id)| Theme {
                id,
                name: id,
                ..*themes[i % themes.len()]
            })
            .collect();
        s.perform(Op::ThemePage(0));
        assert_eq!(visible(s), IDS[0..4]);
        assert!(s.settings_key(VK_RIGHT, 0, false));
        assert_eq!(s.options.find_selected, 1);
        assert!(s.settings_key(VK_DOWN, 0, false));
        assert_eq!(s.options.find_selected, 3);
        assert!(s.settings_key(VK_NEXT, 0, false));
        assert_eq!(visible(s), IDS[4..8]);
    });
    capture(h, "launch-catalog-page-2");
    use_state(|s| {
        s.perform(Op::ThemePage(2));
        assert_eq!(visible(s), IDS[8..11]);
    });
    let selected = use_state(|s| s.theme.clone()).unwrap();
    // Both keyboard and pointer paging are visits. Moving the highlight
    // within the first page must not add a stop or change the active theme.
    for (button, highlight) in [(1, 7), (1, 3), (2, 7), (2, 8)] {
        unsafe {
            SendMessageW(h, WM_XBUTTONDOWN, button << 16, 0);
            SendMessageW(h, WM_XBUTTONUP, button << 16, 0);
        }
        use_state(|s| {
            assert_eq!(s.options.find_selected, highlight);
            let start = highlight / THEMES_PER_PAGE * THEMES_PER_PAGE;
            assert_eq!(
                visible(s),
                IDS[start..(start + THEMES_PER_PAGE).min(IDS.len())]
            );
            assert_eq!(s.theme, selected);
        });
    }
    use_state(|s| {
        s.gallery_step(THEMES_PER_PAGE as isize);
        assert_eq!(s.options.find_selected, 10);
        assert!(s.settings_key(VK_PRIOR, 0, false));
        assert_eq!(visible(s), IDS[4..8]);
        s.options.find = "样本 10".into();
        s.options.find_selected = 0;
        s.arrange(false);
        assert_eq!(visible(s), ["样本 10"]);
        s.options.sample_catalog.clear();
        s.perform(Op::ClearThemeSearch);
        let ids = space_theme::available().map(|t| t.id).collect::<Vec<_>>();
        for (n, items) in ids.chunks(THEMES_PER_PAGE).enumerate() {
            s.perform(Op::ThemePage(n));
            assert_eq!(visible(s), items);
        }
        s.perform(Op::ThemePage(0));
        println!("PASS gallery with 11 temporary entries, 3 pages, keyboard and side buttons, filtering and return");
    });
}
