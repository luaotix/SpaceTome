//! Production declarations. Names, not line numbers. Guards cover the control
//! path when the trigger or shutdown lives outside the creating function.
use super::{Function, Kind::*, Rule};

pub const TEST_MODULES: &[(&str, &str, &str)] = &[
    (
        "apps/space-tome/window_tests.rs",
        "apps/space-tome/main.rs",
        "window_tests",
    ),
    (
        "apps/space-layout/tests.rs",
        "apps/space-layout/main.rs",
        "tests",
    ),
    (
        "apps/space-monitor/layout/tests.rs",
        "apps/space-monitor/layout.rs",
        "tests",
    ),
    (
        "crates/keys/pairs/tests.rs",
        "crates/keys/pairs.rs",
        "tests",
    ),
];

const TOME: &str = "apps/space-tome/service.rs";
const INPUT: &str = "apps/space-tome/hooks.rs";
const CHECKPOINT: &str = "apps/space-tome/recorder.rs";
const LAYOUT: &str = "apps/space-tome/host/launch.rs";
const APPEARANCE: &str = "crates/monitor-win/appearance/mod.rs";
const EVENTS: &str = "crates/monitor-win/appearance/events.rs";
pub const POSITION: &str = "apps/space-monitor/layout/events.rs";
pub const LAYOUT_CALLS: usize = 4;
const DISPLAY: &str = "apps/space-monitor/display.rs";
const METER: &str = "apps/space-monitor/runtime.rs";
const HARDWARE: &str = "crates/monitor-win/hardware/sampler.rs";
const STORE: &str = "apps/space-data/db.rs";
const CLIP_QUEUE: &str = "apps/space-data/clip/retention/queue.rs";
const ANIMATION: &str = "apps/space-tome/clip/ui/preview/animation.rs";
const CLIP: &str = "apps/space-tome/clip/worker.rs";
const HISTORY: &str = "apps/space-data/space_sound/mod.rs";
const NOTES: &str = "apps/space-notes/store.rs";

const PLACEMENT: &str = "apps/space-tome/host/placement.rs";
const FOCUS: &str = "apps/space-tome/focus.rs";
const REPORTS: &str = "apps/space-data/monitor/activity/reports.rs";
const ACTIVITY: &str = "apps/space-data/monitor/activity.rs";

// New files in mixed libraries are safe by default. Each exception already
// owns a native boundary, e.g. handle validation and atomic replacement in store.
pub fn safe_module(path: &str) -> bool {
    path.starts_with("crates/")
        && !path.starts_with("crates/platform/")
        && !path.starts_with("crates/monitor-win/")
        && !matches!(
            path,
            "crates/layout-core/native.rs"
                | "crates/layout-core/store.rs"
                | "crates/keys/output.rs"
                | "crates/keys/pairs.rs"
                | "crates/keys/pairs/clipboard.rs"
                | "crates/transport/lib.rs"
        )
}

// Complete multisets. Reordering the list, renaming its bindings or moving
// the data to a constant or a small function leaves these facts unchanged.
pub fn subscriptions(path: &str) -> &'static [&'static str] {
    match path {
        FOCUS => &["global Some(changed) (EVENT_SYSTEM_FOREGROUND,EVENT_SYSTEM_FOREGROUND)"],
        PLACEMENT => &[
            "global skip Some(event) (EVENT_OBJECT_CREATE,EVENT_OBJECT_SHOW)",
            "global skip Some(event) (EVENT_SYSTEM_MOVESIZESTART,EVENT_SYSTEM_MOVESIZESTART)",
        ],
        LAYOUT => &[
            "global skip Some(event) EVENT_SYSTEM_MOVESIZESTART",
            "global skip Some(event) EVENT_OBJECT_DESTROY",
            "global skip Some(event) EVENT_SYSTEM_MINIMIZEEND",
            "global skip Some(event) EVENT_OBJECT_SHOW",
        ],
        EVENTS => &[
            "global supplied Some(notify) (EVENT_SYSTEM_FOREGROUND,EVENT_SYSTEM_FOREGROUND)",
            "global supplied Some(notify) (EVENT_SYSTEM_MINIMIZESTART,EVENT_SYSTEM_MINIMIZEEND)",
            "global supplied Some(notify) (EVENT_SYSTEM_DESKTOPSWITCH,EVENT_SYSTEM_DESKTOPSWITCH)",
            "global supplied Some(notify) (EVENT_OBJECT_DESTROY,EVENT_OBJECT_HIDE)",
            "global supplied Some(notify) (EVENT_SYSTEM_MOVESIZEEND,EVENT_SYSTEM_MOVESIZEEND)",
            "global supplied Some(notify) (EVENT_OBJECT_CLOAKED,EVENT_OBJECT_UNCLOAKED)",
        ],
        POSITION => &[
            "forward",
            "taskbar geometry (EVENT_OBJECT_SHOW,EVENT_OBJECT_REORDER)",
            "taskbar geometry (EVENT_OBJECT_LOCATIONCHANGE,EVENT_OBJECT_LOCATIONCHANGE)",
            "global visibility (EVENT_SYSTEM_FOREGROUND,EVENT_SYSTEM_FOREGROUND)",
            "global visibility (EVENT_SYSTEM_MOVESIZEEND,EVENT_SYSTEM_MOVESIZEEND)",
        ],
        DISPLAY => &[
            "taskbar Some(bar_event) EVENT_SYSTEM_FOREGROUND",
            "taskbar Some(bar_event) EVENT_SYSTEM_CAPTURESTART",
        ],
        _ => &[],
    }
}

// A gate may include extra restrictions. Parentheses and operand order
// within the same boolean operation do not affect its required conditions.
fn terms(source: &str, operator: &str) -> Vec<String> {
    fn collect(expr: &syn::Expr, op: &str, out: &mut Vec<String>) {
        match expr {
            syn::Expr::Paren(p) => collect(&p.expr, op, out),
            syn::Expr::Binary(b) if super::code(&b.op) == op => {
                collect(&b.left, op, out);
                collect(&b.right, op, out);
            }
            _ => out.push(super::code(expr)),
        }
    }
    let mut out = vec![];
    if let Ok(expr) = syn::parse_str::<syn::Expr>(source) {
        collect(&expr, operator, &mut out);
    }
    out
}

fn history_gate(expr: &str, host: &str, private: &str) -> bool {
    let required = terms(expr, "&&");
    [host, "space_storage::daily_mode()"]
        .iter()
        .all(|item| required.iter().any(|term| term == item))
        && required.iter().any(|term| {
            let allowed = terms(term, "||");
            allowed
                .iter()
                .any(|item| item == "space_platform::interactive()")
                && allowed
                    .iter()
                    .all(|item| item == "space_platform::interactive()" || item == private)
        })
}

// The branch must still own the operation. Do not require adjacency, a
// particular local name, or the original arrangement of unrelated statements.
pub fn guards(path: &str, name: &str, f: &Function, functions: &[Function]) -> bool {
    let branch = |cond: &str, ops: &[&str]| {
        f.branches.iter().any(|(condition, body)| {
            (condition == cond
                || condition.strip_suffix(cond).is_some_and(|local| {
                    cond.starts_with(['.', '=']) && syn::parse_str::<syn::Ident>(local).is_ok()
                }))
                && ops.iter().all(|op| body.contains(op))
        })
    };
    match (path, name) {
        (CLIP_QUEUE, "worker") => {
            !["interval(", "interval_at(", "sleep(", "timeout("]
                .iter()
                .any(|timer| f.body.contains(timer))
                && f.body.matches("sleep_until(").count() == 1
        }
        (POSITION, "attach") => f.params.first().is_some_and(|bar| {
            branch(
                &format!("{bar}==0"),
                &["*self=Self::default()", "BAR.set(0)", "return"],
            )
        }),
        (PLACEMENT, "reload") => branch(".is_empty()", &["returnOk(())"]),
        (DISPLAY, "refresh") => branch("self.events.is_empty()", &["self.events=watch_bar("]),
        (HARDWARE, "update") => {
            branch("==SensorPlan::default()", &[".tx.take()", "returnNone"])
                && f.branches.iter().any(|(cond, body)| {
                    let required = terms(cond, "&&");
                    required.iter().any(|term| term == "self.0.is_none()")
                        && required
                            .iter()
                            .any(|term| term.ends_with("!=Trigger::Stop"))
                        && body.contains("Worker::start()")
                })
        }
        (APPEARANCE, "update") => {
            let Some(config) = f.params.first() else {
                return false;
            };
            let off = format!("!{config}.enabled");
            branch(&off, &[".stop.take()", ".wake.signal()"])
                && branch(&off, &["returnStatus::Off"])
                && branch("self.worker.is_none()", &[".spawn("])
        }
        ("apps/space-tome/host.rs", "restart_input") => f.branches.iter().any(|(cond, body)| {
            f.bindings
                .get(cond)
                .is_some_and(|value| value.starts_with("self.shortcuts.needs_listener("))
                && body.contains("InputThread::start(")
        }),
        (HISTORY, "start") => {
            // Require the actual spawn to be gated. The status text consults
            // the same flag but is not evidence of worker lifetime.
            let Some(host) = f.params.last() else {
                return false;
            };
            let Some((recovery, _)) = f.bindings.iter().find(|(_, value)| {
                let gate = terms(&value.replace('#', "_"), "&&");
                gate.iter()
                    .any(|item| item == "space_storage::isolated_station()")
                    && gate.iter().any(|item| item.contains("std::env::var("))
            }) else {
                return false;
            };
            f.branches.iter().any(|(cond, body)| {
                let gate = f.bindings.get(cond).unwrap_or(cond);
                (body.contains(".spawn(") || body.contains("thread::spawn("))
                    && (history_gate(gate, host, recovery)
                        || functions.iter().any(|helper| {
                            helper.params.len() == 2
                                && gate == &format!("{}({host},{recovery})", helper.name)
                                && history_gate(
                                    helper.body.trim_matches(['{', '}']),
                                    &helper.params[0],
                                    &helper.params[1],
                                )
                        }))
            })
        }
        (HISTORY, "run") => f.branches.iter().any(|(cond, body)| {
            if !body.contains("probe::sample(") {
                return false;
            }
            let required = terms(cond, "&&");
            required
                .iter()
                .any(|term| term.ends_with(".enabled") && !term.starts_with('!'))
                && required.iter().any(|term| {
                    f.bindings
                        .get(term)
                        .is_some_and(|value| value.contains("session_unlocked()"))
                })
                && required.iter().any(|term| {
                    term.strip_prefix('!')
                        .and_then(|key| f.bindings.get(key))
                        .is_some_and(|value| value.contains(".pending.len()"))
                })
        }),
        ("apps/space-tome/host.rs", "needs_listener") => {
            f.params.first().is_some_and(|recording| {
                let required = terms(f.body.trim_matches(['{', '}']), "&&");
                required.iter().any(|term| term == "self.suspended_by==0")
                    && required.iter().any(|term| {
                        let allowed = terms(term, "||");
                        allowed.iter().any(|item| item == "!self.disabled")
                            && allowed.contains(recording)
                            && allowed
                                .iter()
                                .all(|item| item == "!self.disabled" || item == recording)
                    })
            })
        }
        ("crates/monitor-core/book.rs", "run") => f
            .params
            .last()
            .is_some_and(|submit| f.body.contains(&format!("{submit}("))),
        (APPEARANCE, "drive") => f.branches.iter().any(|(cond, body)| {
            cond.starts_with('!') && cond.contains(".wait(") && body.contains("break")
        }),
        (LAYOUT, "run") => f
            .loops
            .iter()
            .any(|cond| cond.starts_with('!') && cond.contains(".load(")),
        (METER, "heartbeat") => f
            .loops
            .iter()
            .any(|cond| cond.starts_with('!') && cond.contains(".stop.load(")),
        (INPUT, "start") => f.branches.iter().any(|(cond, body)| {
            let off = terms(cond, "||");
            off.iter()
                .any(|term| term == "!space_storage::daily_mode()")
                && off
                    .iter()
                    .any(|term| term == "crate::space_input::paused()")
                && body.contains("returnNone")
        }),
        (ACTIVITY, "refresh") => f.branches.iter().any(|(cond, body)| {
            let required = terms(cond, "&&");
            let Some(want) = required
                .iter()
                .find(|term| term.ends_with("[1]") && !term.starts_with('!'))
            else {
                return false;
            };
            let Some(watch) = required
                .iter()
                .find_map(|term| term.strip_suffix(".is_none()"))
            else {
                return false;
            };
            body.contains(&format!("{watch}=Some(reports::Watch::start("))
                && f.branches.iter().any(|(off, stop)| {
                    off == &format!("!{want}") && stop.contains(&format!("{watch}=None"))
                })
        }),
        _ => true,
    }
}

#[rustfmt::skip]
pub const RULES: &[Rule] = &[
    (ANIMATION, "submit", Worker, &["if!state.running", "state.pending=Some(request)", ".spawn(Self::run)"]),
    (ANIMATION, "run", Guard, &["state.pending.take()", "state.running=false", "render(&bytes,&stop,"]),
    (ANIMATION, "start", Guard, &["mpsc::sync_channel(PREFETCH-1)", "Decoder::submit("]),
    (ANIMATION, "drop", Guard, &["self.cancelled.store(true,"]),
    (ANIMATION, "stop", Guard, &["KillTimer(owner,window::ANIMATION)", "self.stream=None"]),
    ("crates/platform/change.rs", "start", Worker, &["WaitForMultipleObjects(", "stop.raw()", "watch.rearm()", "PostMessageW("]),
    ("crates/platform/change.rs", "drop", Guard, &["self.cancel.signal()", "worker.join()"]),
    (FOCUS, "start", Hook, &["EventHook::from_raw("]),
    (PLACEMENT, "reload", Hook, &["self.clear()", "EventHook::from_raw("]),
    (LAYOUT, "hooks", Hook, &["EventHook::from_raw("]),
    (EVENTS, "new", Guard, &["Self::install(", ",WINEVENT_SKIPOWNPROCESS)"]),
    (EVENTS, "install", Hook, &["EventHook::from_raw("]),
    (POSITION, "hook", Hook, &["EventHook::from_raw("]),
    (POSITION, "attach", Layout, &["self.bar.clear()", "self.bar.extend(hook("]),
    (DISPLAY, "watch_bar", Hook, &["EventHook::from_raw("]),
    (DISPLAY, "clear", Guard, &["self.events.clear()"]),
    (DISPLAY, "refresh", Guard, &["watch_bar("]),
    ("crates/platform/hooks.rs", "drop", Guard, &["UnhookWinEvent(self.0)"]),

    // One operation per blocking closure. The async outer task may stay
    // subscribed, but its worker must finish after each bounded snapshot.
    (TOME, "supervise", Blocking, &["show(", "traffic::read(", ".run(", "panel_snapshot("]),
    ("apps/space-data/api.rs", "dispatch", Blocking, &["words::sync(", "filters.choices(", "filters.save("]),
    ("apps/space-data/web_listener.rs", "accept", Blocking, &["peer::allowed("]),
    ("apps/space-tome/clip/mod.rs", "init", Blocking, &["transfer::recover("]),
    (STORE, "read", Blocking, &[".transaction("]),
    (CLIP_QUEUE, "worker", Guard, &[
        "rx.changed()", "stop.changed()", "Some(due)=>tokio::time::sleep_until(due.into())",
        "None=>std::future::pending().await",
    ]),
    // One clipboard writer owns both foreground updates and idle batches.
    ("apps/space-data/clip.rs", "serve", Blocking, &["writer.apply("]),
    ("apps/space-data/icons.rs", "sync", Blocking, &["uri("]),
    ("apps/space-data/maintenance.rs", "scheduled_at", Blocking, &["snapshot(", "retention::expire("]),
    ("apps/space-data/protection.rs", "scheduled", Blocking, &["backup(&profile,true)"]),
    ("apps/space-data/clip/retention.rs", "scheduled", Blocking, &["self.run("]),
    ("apps/space-data/monitor/vault.rs", "stage", Blocking, &["Staged::create("]),
    ("apps/space-data/wind.rs", "collect", Blocking, &["report("]),
    ("crates/transport/lib.rs", "serve_monitor", Blocking, &["handle("]),
    (REPORTS, "observe", Blocking, &["wind::inventory("]),
    (REPORTS, "observe", Guard, &["Subscription::bind(", ".directory.changed()", "tokio::time::timeout("]),
    (REPORTS, "drop", Guard, &[".abort()"]),
    (ACTIVITY, "refresh", Guard, &["reports::Watch::start("]),
    ("apps/space-data/lifetime.rs", "observe", Guard, &["wait::exited(", "Directory::open(", ".changed()", ".exists()"]),

    // Supervised host: commands or process exit. Input and checkpoints
    // follow desktop/listener and daily recording demand respectively.
    (TOME, "new", Worker, &["supervise("]),
    // One drain per checkpoint, with outstanding work retained in the existing outbox.
    ("apps/space-tome/clip/activity.rs", "checkpoint", Worker, &[
        "self.deadline.take()", "job.is_finished()", "self.stage(root)", "space_transport::drain_pending(", "tokio::time::timeout(", "rt.spawn(deliver())",
    ]),
    (CLIP, "start", Worker, &["run(root,rx,running)"]),
    (CLIP, "listen", Worker, &["monitor.recv()", "monitor.shutdown_channel()", "drop(stop)"]),
    (CLIP, "run", Guard, &["writer.q.next(&rx,deadline)", "Job::Quit"]),
    (CLIP, "next", Guard, &[
        "self.stopping.load(", "rx.try_recv().unwrap_or(Job::Quit)", "rx.recv_timeout(", "rx.recv()",
    ]),
    (CLIP, "stop", Guard, &["self.stopping.store(true,", "self.jobs.try_send(Job::Quit)"]),
    (CLIP, "drop", Guard, &["self.listen(false)", "self.queue.stop()", "finish("]),
    (TOME, "supervise", Guard, &[".next(", "Ok(Request::Stop)"]),
    (TOME, "drop", Guard, &["self.tx.send(Request::Stop)"]),
    ("apps/space-tome/host.rs", "restart_input", Guard, &[
        "self.stop_input()", "self.shortcuts.needs_listener(", "self.input = Some("]),
    ("apps/space-tome/host.rs", "needs_listener", Guard, &["self.suspended_by"]),
    (INPUT, "start_with", Worker, &["daily_mode().then(focus::Watch::start)", "run_input_loop("]),
    (INPUT, "stop", Guard, &["PostThreadMessageW(self.thread, WM_QUIT", ".join()"]),
    (INPUT, "start", Guard, &["crate::space_input::paused()"]),
    (CHECKPOINT, "start", Worker, &[".block_on(run_checkpoints("]),
    (CHECKPOINT, "stop", Guard, &[".join()"]),
    (LAYOUT, "start", Worker, &["self.stop()", "run("]),
    (LAYOUT, "run", Guard, &["=hooks()else", ".load(Ordering::Acquire)", "MsgWaitForMultipleObjectsEx("]),
    (LAYOUT, "stop", Guard, &[".store(true", "PostThreadMessageW("]),

    // Panel and popups: queues block until the next request or disconnection.
    // Hiding the launcher cancels the current search, not the worker.
    ("apps/space-layout/ui/icons.rs", "start", Worker, &[
        "whileletOk(", "input.recv()", "output.send((path,icon)).is_err(){break;"]),
    ("apps/space-tome/view/panel/launcher/content.rs", "new", Worker, &["whileletOk(", ".recv()"]),
    ("apps/space-tome/view/panel/launcher/files.rs", "start", Worker, &["whileletOk(", ".recv()"]),
    ("apps/space-tome/view/panel/launcher/window.rs", "hide", Guard, &[".cancel()", "KillTimer("]),
    ("apps/space-tome/view/panel/space_sound/worker.rs", "start", Worker, &[
        ".recv_timeout(", "Err(mpsc::RecvTimeoutError::Disconnected) => return"]),
    ("apps/space-tome/view/panel/space_sound/worker/assets.rs", "with_wake", Worker, &[
        ".send((", ")).is_err(){break;"]),

    // SQLite consumes jobs until None; history lives for the hosted interactive
    // session. The on-demand word-cloud reader ends at EOF or lost receiver.
    (STORE, "new", Worker, &["whileletSome(Some(", ".blocking_recv()"]),
    (STORE, "stop", Guard, &["self.tx.send(None).await", "self.tx.closed().await"]),
    (HISTORY, "start", Worker, &["run("]),
    (HISTORY, "run", Guard, &["probe::sample(", ".recv_timeout("]),
    (HISTORY, "stop", Guard, &["self.stop.send(())"]),
    ("apps/space-data/words/bridge.rs", "spawn", Worker, &[
        "read_until(", ".send(", ").is_err(){break;"]),
    (NOTES, "new", Worker, &["Request::Stop => break"]),
    (NOTES, "finish", Guard, &["self.queue.send(Request::Stop)", ".join()"]),

    // Meter lifetime: watchdog, sampler, final submission and UIA receiver.
    (METER, "heartbeat", Worker, &[".stop.load(", ".wait("]),
    (METER, "run", Worker, &["sample(", ".0.stop.store(true", ".thread().unpark()", ".join()"]),
    (METER, "sample", Worker, &["book::Delivery::run(", "submit(", ".join()"]),
    ("crates/monitor-core/book.rs", "run", Guard, &[".recv().is_ok()", ".or_else("]),
    ("apps/space-monitor/layout.rs", "new", Worker, &[".send((", ")).is_err(){break;"]),
    // Optional appearance and drivers must relinquish demand on disable.
    (APPEARANCE, "update", Worker, &["drive("]),
    (APPEARANCE, "drive", Guard, &[".wait("]),
    (HARDWARE, "spawn", Worker, &["whileletOk(", ".recv()"]),
    (HARDWARE, "update", Guard, &["Worker::start()"]),

    // One-shot jobs. Two bounded searches explicitly allow retry loops.
    ("apps/space-tome/host/desktop.rs", "wrap_selection", Short, &["pairs::wrap("]),
    ("apps/space-tome/view/panel/launcher/content.rs", "scan", Short, &["catalog::scan("]),
    ("apps/space-tome/view/panel/launcher/desk/art.rs", "background", Short, &[
        "std::thread::scope(", "spawn_scoped(scope,", "Self::sheet(", "tile::prepare(", "worker.join()"]),
    ("apps/space-tome/view/panel/launcher/interaction.rs", "dispatch", Short, &["shell("]),
    ("apps/space-tome/clip/ui/open.rs", "open_item", Short, &["self.opening.is_some()", "target.open(shell)", "PostMessageW("]),
    ("apps/space-tome/view/panel/launcher/recovery.rs", "request", Short, &["exchange(", "PostMessageW("]),
    ("apps/space-monitor/layout/space.rs", "observe", Short, &["Connection::open(", ".hwnd)"]),
    ("apps/space-data/devices/window/task.rs", "run", Short, &["spawn_scoped(", "Update::Done("]),
    ("apps/space-tome/service/tabs.rs", "locate", Worker, &["whileInstant::now()<", "&&!*", ".borrow()"]),
    ("crates/monitor-win/xaml/tap_core.rs", "subscribe", Short, &["for _ in 0..60", ".0,obj(&WATCH))", "ENABLED.store(false"]),
];
