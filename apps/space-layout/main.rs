#![cfg_attr(not(test), windows_subsystem = "windows")]
use space_layout_core::{model, native, store};
use space_platform::activation::{self, Focus, Outcome};
// Window creation and resources live in ui.rs. Follow input through
// events -> input -> actions, persisted changes through plans / restore.
// See docs/native-ui.md and docs/space-layout.md for the rendering path.
mod actions;
mod events;
mod input;
mod navigation;
mod plans;
mod restore;
mod selection;
mod ui;
use model::*;
use native::*;
use std::{io, mem::zeroed, path::Path, ptr::null};
use store::Store;
use ui::*;
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const TIMER: usize = 41;
struct App {
    return_to: activation::ReturnTo,
    visits: space_platform::navigation::History<navigation::Location>,
    ui: Ui,
    state: State,
    theme_source: theme::Source,
    report_path: std::path::PathBuf,
    report: (usize, Vec<String>),
    scope: Scope,
    store: Store,
    lib: Library,
    cache: Session,

    pub edit: Option<adjust::Editor>,
    list: selection::WindowList,
    pub picker: Option<Picker>,
    pub restore: Option<Restoring>,
    pub problems: Vec<String>,
    pending: Option<Pending>,
    quitting: bool,
}

impl App {
    unsafe fn open(root: &Path, desktop: bool) -> io::Result<Self> {
        let (store, lib) = Store::open(root, desktop)?;
        let mut ui = Ui::create(desktop)?;
        let mut state = State::new(desktop);
        let theme_source = theme::Source::open(root, ui.h, &mut state);
        let scope = if desktop {
            Scope::Desktop
        } else {
            Scope::Examples(examples(&mut ui)?)
        };
        let mut app = Self {
            return_to: activation::ReturnTo::capture(ui.h),
            visits: Default::default(),
            ui,
            state,
            theme_source,
            report_path: root.join("Runtime/layout-result"),
            report: Default::default(),
            scope,
            store,
            lib,
            cache: Session::new(),
            edit: None,
            list: Default::default(),
            picker: None,
            restore: None,
            problems: vec![],
            pending: None,
            quitting: false,
        };
        let select = app
            .lib
            .items
            .iter()
            .position(|p| p.id == app.lib.last)
            .unwrap_or(0);

        app.state.index = select;
        if desktop {
            app.read_report();
        }
        if !desktop && app.lib.items.is_empty() {
            app.record_pair()?;
        }
        app.refresh_ui();
        let launch = activation::Launch::read();
        let h = app.ui.h;
        let result = launch.show(
            h,
            Focus::Control(h),
            cfg!(test) || space_storage::isolated_station(),
        );
        app.report(launch.ticket, result);
        Ok(app)
    }

    fn report(&self, ticket: usize, result: Outcome) {
        if ticket != 0 && matches!(self.scope, Scope::Desktop) {
            post_host(
                space_protocol::window::REVEAL_RESULT,
                result.reply(ticket),
                self.ui.h,
            );
        }
    }

    unsafe fn show_panel(&mut self) -> Outcome {
        self.refresh_theme();
        let h = self.ui.h;
        if activation::foreground() != h {
            self.return_to = activation::ReturnTo::capture(h);
        }
        let target = self.ui.restore_focus();
        activation::present(
            h,
            Focus::Control(target),
            cfg!(test) || space_storage::isolated_station(),
            || true,
        )
        .outcome
    }
}
struct Restoring {
    screen: String,
    windows: Vec<Window>,
    answers: Vec<Option<usize>>,
}
struct Picker {
    label: String,
    windows: Vec<Window>,
    trial: bool,
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            self.cancel_pointer();
            KillTimer(self.ui.h, TIMER);
            KillTimer(self.ui.h, IDLE);
            KillTimer(self.ui.h, VERIFY);
            self.cancel_edit();
            if let Scope::Examples(pair) = self.scope {
                for h in pair {
                    DestroyWindow(h);
                }
            }
        }
    }
}
fn main() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let desktop = match args.as_slice() {
        [] => space_storage::daily_mode(),
        [arg] if arg == "--daily" || (arg == "--desktop" && !space_storage::installed()) => true,
        _ => return,
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(root) = std::panic::catch_unwind(space_storage::profile) else {
            alert(0, "无法使用资料目录。请检查目录权限、身份标记及链接。");
            return;
        };
        let _instance = match instance(&root, desktop) {
            Ok(Some(handle)) => handle,
            Ok(None) => return,
            Err(e) => {
                alert(0, &e.to_string());
                return;
            }
        };
        match App::open(&root, desktop) {
            Ok(mut app) => app.pump(),
            Err(e) => alert(0, &format!("无法打开窗序。\n{e}")),
        }
    }
}

#[cfg(test)]
mod tests;

space_core::mark_edition!();

#[cfg(test)]
#[path = "../../tests/output.rs"]
mod test_output;
