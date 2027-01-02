//! Small in-memory examples. None of the Rust snippets are compiled or run.
use super::*;

fn check(path: &str, src: &str) -> Vec<String> {
    let rules: Vec<_> = registry::RULES
        .iter()
        .copied()
        .filter(|r| r.0 == path)
        .collect();
    check_file(path, &syn::parse_file(src).unwrap(), &rules)
}

#[test]
fn desk_sheet_workers_must_finish_with_the_paint() {
    let file = "apps/space-tome/view/panel/launcher/desk/art.rs";
    let good = "fn background() {
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new().spawn_scoped(scope, move || {
                let sheet = Self::sheet(id);
                tile::prepare(scale, parts, &sheet, renderer)
            }).unwrap();
            worker.join().unwrap();
        });
    }";
    assert!(check(file, good).is_empty());
    for bad in [
        good.replace("background", "poll"),
        good.replace("worker.join().unwrap()", "drop(worker)"),
        good.replace("spawn_scoped(scope, ", "spawn("),
        good.replace("Self::sheet(id)", "loop { Self::sheet(id); }"),
    ] {
        assert!(!check(file, &bad).is_empty(), "{bad}");
    }
}

#[test]
fn foreground_requests_belong_to_the_shared_activation_module() {
    let popup = "apps/space-tome/view/tool.rs";
    for call in [
        "fn show() { SetForegroundWindow(h); }",
        "fn show() { win::AllowSetForegroundWindow(pid); }",
        "use win::SetForegroundWindow as raise;",
        "fn show() { let raise = win::SetForegroundWindow; }",
        "fn show() { run!(SetForegroundWindow(h)); }",
    ] {
        assert!(!check(popup, call).is_empty(), "{call}");
    }
    assert!(check(
        popup,
        "fn show() { activation::present(h, focus, false, valid); }"
    )
    .is_empty());
    let raw = "fn apply() { SetForegroundWindow(h); }";
    assert!(check("crates/platform/activation.rs", raw).is_empty());
    assert!(!check("apps/space-tome/frame.rs", raw).is_empty());
    assert!(check(
        "apps/space-tome/frame.rs",
        "fn track() { SetForegroundWindow(h); }"
    )
    .is_empty());
}

#[test]
fn pure_requires_unconditional_crate_forbid() {
    let accepted = |s| forbidden(&syn::parse_file(s).unwrap());
    assert!(accepted("#![forbid(unsafe_code, unused_imports)]"));
    for path in ["crates/layout-core/model.rs", "crates/storage/lib.rs"] {
        assert!(check(path, "#![forbid(unsafe_code)]").is_empty());
        assert!(!check(path, "#![deny(unsafe_code)]").is_empty());
        assert!(!check(path, "fn pure() {}").is_empty());
    }
    for bad in [
        "",
        "// #![forbid(unsafe_code)]",
        "#![deny(unsafe_code)]",
        "#![cfg_attr(test, forbid(unsafe_code))]",
        "#[forbid(unsafe_code)] mod limited {}",
    ] {
        assert!(!accepted(bad), "{bad}");
    }
}

#[test]
fn global_visibility_and_thread_geometry_must_stay_separate() {
    let path = registry::POSITION;
    let ok = "
        unsafe fn hook(first:u32, last:u32, callback:Callback, thread:u32) {
            let raw = SetWinEventHook(first, last, 0, Some(callback), 0, thread, WINEVENT_OUTOFCONTEXT,);
            EventHook::from_raw(raw);
        }
        impl Watch {
            fn attach(&mut self, bar: HWND) {
                if bar == 0 { *self = Self::default(); BAR.set(0); return; }
                self.bar.clear();
                let tid = GetWindowThreadProcessId(bar, std::ptr::null_mut());
                if tid != 0 {
                    self.bar.extend(hook(EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER, geometry, tid));
                    self.bar.extend(hook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, geometry, tid));
                }
                hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, visibility, 0);
                hook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, visibility, 0);
            }
        }
    ";
    assert_eq!(check(path, ok), Vec::<String>::new());
    let renamed = ok
        .replace("tid", "taskbar_thread")
        .replace("let raw =", "let registration =")
        .replace("from_raw(raw)", "from_raw(registration)")
        .replace("first", "begin")
        .replace("last", "end")
        .replace("self.bar.clear();", "self.bar.clear(); trace();");
    assert!(check(path, &renamed).is_empty());

    for (before, after) in [
        ("geometry, tid", "geometry, 0"),
        ("0, thread, WINEVENT", "0, 0, WINEVENT"),
        ("EVENT_OBJECT_SHOW", "EVENT_OBJECT_CREATE"),
        ("if tid != 0", "if true"),
        ("self.bar.clear();", ""),
        ("self.bar.clear();", "hook(A,B,C,0); self.bar.clear();"),
        (
            "self.bar.clear();",
            "SetWinEventHook(A,B,0,None,0,0,0); self.bar.clear();",
        ),
    ] {
        assert!(
            !check(path, &ok.replacen(before, after, 1)).is_empty(),
            "{before} -> {after}"
        );
    }
}

#[test]
fn disallow_new_registrations_but_skip_comments_test_code_processes_and_tasks() {
    let path = "apps/example.rs";
    let ok = r#"
        // SetWinEventHook(0); thread::spawn(job);
        fn run() { let _ = "SetWinEventHook()"; cmd.spawn(); tokio::spawn(async {}); }
        #[cfg(test)] mod tests { fn fixture() { thread::spawn(job); } }
        #[test] fn local() { scope.spawn(job); }
    "#;
    assert!(check(path, ok).is_empty());
    for extra in [
        "ffi::SetWinEventHook(1,2,0,None,0,0,0);",
        "let handle = SetWinEventHook;",
        "use ffi::SetWinEventHook as register; register();",
        "std::thread::spawn(job);",
        "std::thread::spawn::<_, ()>(job);",
        "thread::Builder::new().spawn(move || work());",
        "scope.spawn(job);",
        "CreateThread(0);",
        "wrap!(thread::spawn(job));",
        "tokio::task::spawn_blocking(|| work());",
        "rt.spawn_blocking(|| work());",
        "let task = tokio::task::spawn_blocking;",
        "use tokio::task::spawn_blocking as background; background(job);",
        "tokio::task::block_in_place(|| work());",
        "wrap!(rt.spawn_blocking(|| work()));",
    ] {
        assert!(
            !check(path, &format!("{ok} fn added() {{ {extra} }}")).is_empty(),
            "{extra}"
        );
    }
}

#[test]
fn clipboard_opens_one_destination_only_on_request() {
    let path = "apps/space-tome/clip/ui/open.rs";
    let once = "fn open_item() {
        if self.opening.is_some() { return; }
        thread::Builder::new().spawn(move || {
            target.open(shell);
            PostMessageW(owner, OPENED, 0, 0);
        });
    }";
    assert!(check(path, once).is_empty());
    for bad in [
        once.replace("target.open(shell);", "loop { target.open(shell); }"),
        once.replace("self.opening.is_some()", "false"),
        once.replace("PostMessageW(owner, OPENED, 0, 0);", ""),
        once.replace("target.open(shell);", ""),
    ] {
        assert!(!check(path, &bad).is_empty());
    }
}

#[test]
fn backup_preview_is_a_single_exchange_with_a_completion_message() {
    let path = "apps/space-tome/view/panel/launcher/recovery.rs";
    let once="fn request() { thread::Builder::new().spawn(move || { exchange(profile, request); PostMessageW(h,READY,0,0); }); }";
    assert!(check(path, once).is_empty());
    for forbidden in [
        once.replace(
            "exchange(profile, request);",
            "loop { exchange(profile, request); }",
        ),
        once.replace("PostMessageW(h,READY,0,0);", ""),
        once.replace("exchange(profile, request);", ""),
    ] {
        assert!(!check(path, &forbidden).is_empty());
    }
}

#[test]
fn reject_an_idle_daemon_or_missing_teardown() {
    let path = "apps/space-monitor/layout/space.rs";
    let once = "fn observe() { thread::Builder::new().spawn(move || Connection::open(bar.hwnd)); }";
    assert!(check(path, once).is_empty());
    for repetition in [
        "loop",
        "for job in requests",
        "while let Ok(job) = rx.recv()",
    ] {
        let job = "Connection::open(bar.hwnd)";
        let daemon = once.replace(job, &format!("{repetition} {{ {job}; }}"));
        assert!(!check(path, &daemon).is_empty(), "{repetition}");
    }

    let path = "crates/monitor-win/hardware/sampler.rs";
    let on_demand = "
        fn spawn() { thread::spawn(move || while let Ok(request) = requests.recv() { read(request); }); }
        fn update(&mut self) {
            if wanted == SensorPlan::default() {
                if let Some(worker) = &mut self.0 { worker.tx.take(); }
                return None;
            }
            if self.0.is_none() && trigger != Trigger::Stop { self.0 = Worker::start().ok(); }
        }";
    assert!(check(path, on_demand).is_empty());
    for (before, after) in [
        ("worker.tx.take();", ""),
        ("&& trigger != Trigger::Stop", ""),
        ("requests.recv()", "requests.try_recv()"),
        ("read(request);", "read(request); thread::spawn(job);"),
    ] {
        assert!(
            !check(path, &on_demand.replace(before, after)).is_empty(),
            "{before}"
        );
    }
}

#[test]
fn event_lists_may_move_but_not_widen() {
    let path = "apps/space-tome/host/placement.rs";
    let ranges = "[(EVENT_OBJECT_CREATE,EVENT_OBJECT_SHOW), (EVENT_SYSTEM_MOVESIZESTART,EVENT_SYSTEM_MOVESIZESTART)]";
    let example = "fn reload() {
        self.clear();
        if rules.is_empty() { trace(); return Ok(()); }
        for (lo,hi) in ranges() {
            let registration = SetWinEventHook(lo,hi,0,Some(event),0,0,WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            EventHook::from_raw(registration);
        }
    }";
    let good = format!("fn ranges() -> [(u32,u32);2] {{ {ranges} }} {example}");
    assert!(check(path, &good).is_empty());
    let named = format!(
        "const RANGES: [(u32,u32);2] = {ranges}; {}",
        example.replace("ranges()", "RANGES")
    );
    assert!(check(path, &named).is_empty());
    for bad in [
        good.replace("EVENT_OBJECT_SHOW", "EVENT_OBJECT_LOCATIONCHANGE"),
        good.replace("lo,hi,0", "lo,lo,0"),
        good.replace(" | WINEVENT_SKIPOWNPROCESS", ""),
        good.replace("rules.is_empty()", "false"),
        good.replace("rules.is_empty()", "!rules.is_empty()"),
        good.replace("self.clear();", ""),
    ] {
        assert!(!check(path, &bad).is_empty(), "{bad}");
    }
}

#[test]
fn history_activation_follows_the_spawn_not_local_initializers() {
    let path = "apps/space-data/space_sound/mod.rs";
    let start = r#"
        fn eligible(hosted:bool,private:bool)->bool {
            hosted && space_storage::daily_mode() && (space_platform::interactive() || private)
        }
        fn start(db:Db, launched:bool) {
            let trial=space_storage::isolated_station()
                && std::env::var("MONITOR").as_deref()==Ok("synthetic")
                && std::env::var("HTTP").as_deref()==Ok("recovery");
            let active = eligible(launched, trial);
            if active { note_status(); }
            if active { trace(); let copy = state.clone(); thread::spawn(move || run(copy)); }
        }
        fn run() {
            let overloaded = state.pending.len() >= 4096;
            let ready = cfg.enabled && space_platform::session_unlocked();
            if cfg.enabled && ready && !overloaded { probe::sample(); }
            work.recv_timeout(delay);
        }
        fn stop() { self.stop.send(()); }"#;
    assert!(check(path, start).is_empty());
    let reordered = start
        .replace(
            "hosted && space_storage::daily_mode() && (space_platform::interactive() || private)",
            "(private || space_platform::interactive()) && (space_storage::daily_mode() && hosted)",
        )
        .replace(
            "cfg.enabled && ready && !overloaded",
            "ready && (!overloaded && cfg.enabled)",
        );
    assert!(check(path, &reordered).is_empty());
    for bad in [
        start.replace("if active { trace()", "if true { trace()"),
        start.replace("hosted && ", ""),
        start.replace(
            "space_storage::isolated_station()",
            "!space_storage::isolated_station()",
        ),
        start.replace("space_storage::daily_mode()", "true"),
        start.replace("&& !overloaded", ""),
        start.replace("self.stop.send(());", ""),
    ] {
        assert!(!check(path, &bad).is_empty(), "{bad}");
    }
}

#[test]
fn backup_and_expiration_use_separate_bounded_jobs() {
    let path = "apps/space-data/maintenance.rs";
    let ok = "async fn scheduled_at() {
        if save { tokio::task::spawn_blocking(move || snapshot()).await; }
        if prune { tokio::task::spawn_blocking(move || retention::expire()).await; }
    }";
    assert!(check(path, ok).is_empty());
    for replacement in ["snapshot()", "loop { retention::expire(); }", "unrelated()"] {
        assert!(!check(path, &ok.replace("retention::expire()", replacement)).is_empty());
    }
}

#[test]
fn long_async_watch_may_only_borrow_a_worker_for_one_snapshot() {
    let path = "apps/space-data/monitor/activity/reports.rs";
    let ok = "
        impl Drop for Watch { fn drop(&mut self) { self.0.abort(); } }
        async fn observe() {
            loop {
                let files=tokio::task::spawn_blocking(move || {
                    let guard = Subscription::bind(watch, &dir);
                    wind::inventory(&dir)
                }).await;
                tokio::time::timeout(limit, watch.directory.changed()).await;
            }
        }";
    assert!(check(path, ok).is_empty());
    assert!(check(
        path,
        &ok.replace("tokio::task::spawn_blocking", "runtime.spawn_blocking")
    )
    .is_empty());
    for wait in [
        "loop {}",
        "while !done() { poll(); }",
        "for item in messages { process(item); }",
        "std::thread::park();",
        "rx.blocking_recv();",
        "rx.recv();",
        "WaitForSingleObject(parent, INFINITE);",
        "runtime.block_on(stop.changed());",
        "std::sync::Condvar::wait(lock);",
        "rt.spawn_blocking(move || work());",
    ] {
        let bad = ok.replace("wind::inventory", &format!("{wait} wind::inventory"));
        assert!(!check(path, &bad).is_empty(), "{wait}");
    }
    assert!(!check(path, &ok.replace("self.0.abort();", "")).is_empty());
    let path = "apps/space-data/lifetime.rs";
    let watch =
        "async fn observe() { let dir=wait::Directory::open(path); let exited=wait::exited(parent);
        while !stop.exists() { tokio::select!{ _ = dir.changed() => {}, _ = exited => break } } }";
    assert!(check(path, watch).is_empty());
    for wait in [
        "spawn_blocking(|| loop { check(); });",
        "rt.spawn_blocking(|| parent.wait());",
    ] {
        assert!(!check(path, &format!("{watch} fn old_lifetime() {{ {wait} }}")).is_empty());
    }
}

#[test]
fn mixed_crates_only_permit_unsafe_in_reviewed_native_files() {
    for path in [
        "crates/layout-core/new/rules.rs",
        "crates/keys/lib.rs",
        "crates/storage/delivery.rs",
        "crates/transport/frames.rs",
        "crates/future-model/lib.rs",
    ] {
        assert!(check(path, r#"fn model() { /* unsafe {} */ let _="unsafe"; }"#).is_empty());
        for bad in [
            "fn model() { unsafe { f(); } }",
            "unsafe fn model() {}",
            "unsafe impl Send for Model {}",
            "unsafe trait Model {}",
            "wrap!(unsafe { call(); });",
        ] {
            assert!(!check(path, bad).is_empty(), "{path}: {bad}");
        }
    }
    assert!(check("crates/layout-core/native.rs", "unsafe fn adapter() {}").is_empty());
}

#[test]
fn releasing_a_subscription_and_waking_a_disabled_worker_are_required() {
    let activity = "apps/space-data/monitor/activity.rs";
    let refresh = "fn refresh() {
        if active[1] && watcher.is_none() {
            watcher = Some(reports::Watch::start(db));
        } else if !active[1] { watcher = None; }
    }";
    assert!(check(activity, refresh).is_empty());
    assert!(check(
        activity,
        &refresh.replace(
            "active[1] && watcher.is_none()",
            "watcher.is_none() && active[1]"
        )
    )
    .is_empty());
    assert!(!check(activity, &refresh.replace("watcher = None;", "")).is_empty());
    let appearance = "crates/monitor-win/appearance/mod.rs";
    let update = "fn update(&mut self, opts: Config) {
        if !opts.enabled { old.stop.take(); trace(); old.wake.signal(); }
        if !opts.enabled { return Status::Off; }
        if self.worker.is_none() { builder.spawn(move || drive()); }
    }
    fn drive() { loop { if !schedule.wait() { break; } } }";
    assert!(check(appearance, update).is_empty());
    for bad in [
        "old.stop.take();",
        "old.wake.signal();",
        "!",
        "return Status::Off;",
    ] {
        assert!(
            !check(appearance, &update.replacen(bad, "", 1)).is_empty(),
            "{bad}"
        );
    }
}

#[test]
fn clipboard_worker_wakes_and_can_exit_with_a_full_channel() {
    let path = "apps/space-tome/clip/worker.rs";
    let sample = "fn start() { builder.spawn(move || run(root, rx, running)); }
        fn listen() {
            builder.spawn(move || { monitor.shutdown_channel(); monitor.recv(); });
            drop(stop);
        }
        fn run() { loop { if let Ok(Job::Quit) = writer.q.next(&rx, deadline) { break; } } }
        fn next() {
            if self.stopping.load(Acquire) { return Ok(rx.try_recv().unwrap_or(Job::Quit)); }
            match deadline { Some(d) => rx.recv_timeout(d), None => rx.recv() }
        }
        fn stop() {
            self.stopping.store(true, Release);
            self.jobs.try_send(Job::Quit);
        }
        fn drop() { self.listen(false); self.queue.stop(); finish(thread); }";
    assert!(check(path, sample).is_empty());
    for guard in [
        "self.stopping.store(true, Release)",
        "self.jobs.try_send(Job::Quit)",
        "self.stopping.load(Acquire)",
        "rx.try_recv().unwrap_or(Job::Quit)",
        "rx.recv()",
        "self.queue.stop()",
    ] {
        assert!(
            !check(path, &sample.replace(guard, "missing")).is_empty(),
            "{guard}"
        );
    }
}

#[test]
fn clipboard_counters_share_a_bounded_delivery() {
    let path = "apps/space-tome/clip/activity.rs";
    let sample = "fn checkpoint() {
        if self.deadline.take().is_none() || !job.is_finished() { return; }
        self.stage(root)?;
        let deliver = move || async move { space_transport::drain_pending(&root).await };
        if wait { rt.block_on(tokio::time::timeout(limit, deliver())); }
        else { self.sending = Some(rt.spawn(deliver())); }
    }";
    assert!(check(path, sample).is_empty());
    for guard in [
        "self.deadline.take()",
        "job.is_finished()",
        "self.stage(root)",
        "tokio::time::timeout",
    ] {
        assert!(!check(path, &sample.replace(guard, "missing")).is_empty());
    }
}

#[test]
fn clipboard_cleanup_waits_for_events_without_an_idle_timer() {
    let path = "apps/space-data/clip/retention/queue.rs";
    let ok = "async fn worker() {
        tokio::select! {
            _ = stop.changed() => break,
            _ = rx.changed() => continue,
            _ = async {
                match deadline {
                    Some(due) => tokio::time::sleep_until(due.into()).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
    }";
    assert!(check(path, ok).is_empty());
    for poll in ["tokio::time::interval(period)", "sleep(period).await"] {
        assert!(!check(
            path,
            &ok.replace("tokio::select!", &format!("{poll}; tokio::select!"))
        )
        .is_empty());
    }
    assert!(!check(path, &ok.replace("rx.changed()", "timer.tick()")).is_empty());
}

#[test]
fn clipboard_startup_http_peer_and_dictionary_work_are_bounded() {
    for (path, name, ops) in [
        (
            "apps/space-data/web_listener.rs",
            "accept",
            &["peer::allowed(local,client)"][..],
        ),
        (
            "apps/space-tome/clip/mod.rs",
            "init",
            &["transfer::recover(&profile)"],
        ),
        (
            "apps/space-data/api.rs",
            "dispatch",
            &[
                "filters.choices(&p)",
                "filters.save(&p,&body)",
                "words::sync(&p)",
            ],
        ),
    ] {
        let source = |calls: &[&str]| {
            let jobs = calls
                .iter()
                .map(|op| format!("rt.spawn_blocking(move || {op});"))
                .collect::<String>();
            format!("fn {name}() {{ {jobs} }}")
        };
        let ok = source(ops);
        assert!(check(path, &ok).is_empty(), "{path}");
        for bad in [
            source(&ops[1..]),
            ok.replace(ops[0], "unrelated()"),
            ok.replace(ops[0], &format!("loop {{ {}; }}", ops[0])),
            ok.replace(
                ops[0],
                &format!("{{ {}; rt.spawn_blocking(|| scan()); }}", ops[0]),
            ),
        ] {
            assert!(!check(path, &bad).is_empty(), "{path} {bad}");
        }
    }
}

#[test]
fn animation_has_one_bounded_cancellable_worker() {
    let path = "apps/space-tome/clip/ui/preview/animation.rs";
    let good = "fn submit() {
            state.pending=Some(request);
            if !state.running { std::thread::Builder::new().spawn(Self::run); }
        }
        fn run() { state.pending.take(); state.running=false; render(&bytes,&stop,&post); }
        fn start() { mpsc::sync_channel(PREFETCH-1); Decoder::submit(request); }
        fn drop() { self.cancelled.store(true,Release); }
        fn stop() { KillTimer(owner,window::ANIMATION); self.stream=None; }";
    assert!(check(path, good).is_empty(), "{:?}", check(path, good));
    for bad in [
        good.replace("!state.running", "true"),
        good.replace("mpsc::sync_channel(PREFETCH-1)", "mpsc::channel()"),
        good.replace("state.running=false", "state.running=true"),
        good.replace(".store(true", ".store(false"),
        good.replace("KillTimer", "SetTimer"),
    ] {
        assert!(!check(path, &bad).is_empty(), "{bad}");
    }
}
