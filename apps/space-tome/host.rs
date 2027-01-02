//! Main window lifecycle and message routing. Only the UI thread owns Host.
mod desktop;
mod instance;
mod launch;
mod placement;
#[cfg(test)]
#[path = "../../tests/SpaceInput/session.rs"]
pub(crate) mod session;
mod settings;
pub(crate) use settings::{read_functions, FUNCTIONS};
mod startup;

use crate::{
    frame::{self, Frame},
    hooks::{self, InputThread},
    native,
    service::{self, Request, Service},
    view::{self, MODEL},
};
use settings::HotkeySettings;
use space_core::engine::{Modes, Tool};
use std::{
    mem::zeroed,
    process::ExitCode,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    thread::JoinHandle,
};
use windows_sys::Win32::{
    System::RemoteDesktop::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

const DESKTOP_CHECK_TIMER: usize = 1;
enum CommandSource {
    GlobalShortcut,
    Window,
}
enum MessageResult {
    Handled,
    Forward,
    Exit,
}
enum ExitReason {
    Ordinary,
    Transfer,
}

#[derive(Default)]
struct ShortcutAvailability {
    disabled: bool,
    suspended_by: usize,
}
impl ShortcutAvailability {
    fn active(&self) -> bool {
        !self.disabled && self.suspended_by == 0
    }
    fn needs_listener(&self, recording: bool) -> bool {
        self.suspended_by == 0 && (!self.disabled || recording)
    }
    // A resume clears only its own reason. The user's tray setting survives
    // every lock, disconnect, suspend and cancelled sign-out.
    fn set_suspended(&mut self, reason: usize, suspended: bool) {
        if suspended {
            self.suspended_by |= reason;
        } else {
            self.suspended_by &= !reason;
        }
    }
}

struct Host {
    host_notices: Option<service::HostNotices>,
    service: Option<Service>,
    frame: Frame,
    settings: HotkeySettings,
    shortcuts: ShortcutAvailability,
    input: Option<InputThread>,
    pending_save_error: Option<&'static str>,
    // Keystrokes, clicks and session changes invalidate delayed input.
    input_epoch: Arc<AtomicU64>,
    selection_job: Option<JoinHandle<Result<(), String>>>,
}

impl Host {
    fn warning(&self, reason: impl Into<String>) {
        let reason = reason.into();
        self.sync_status();
        self.frame.alert(&reason, true);
    }
    fn sync_status(&self) {
        unsafe {
            for (key, paused) in [
                (space_protocol::window::PAUSED_MARK, self.shortcuts.disabled),
                (
                    space_protocol::window::RECORDER_PAUSED_MARK,
                    crate::space_input::paused(),
                ),
            ] {
                let mark = native::wide(key);
                if paused {
                    SetPropW(self.frame.main, mark.as_ptr(), 1);
                } else {
                    RemovePropW(self.frame.main, mark.as_ptr());
                }
            }
        }
        let keyboard_changed = MODEL.with(|model| {
            let mut m = model.borrow_mut();
            let was_split = m.modes.split;
            m.modes = self.settings.modes();
            m.disabled = self.shortcuts.disabled;
            was_split != m.modes.split
        });
        if keyboard_changed {
            view::panel::launcher::sync_keyboard_targets();
        }
        self.frame.refresh();
    }
    fn stop_input(&mut self) {
        view::panel::launcher::control(false);
        crate::clip::control(false);
        self.input_epoch.fetch_add(1, Ordering::SeqCst);
        if let Some(mut input) = self.input.take() {
            if let Some(service) = &self.service {
                let _ = service.request(Request::Recorder(None));
            }
            if let Err(message) = input.stop() {
                self.pending_save_error = Some(message);
            }
        }
    }

    // Let the command finish updating its status first. A lock, disconnect
    // and suspend can overlap, so wait for the last reason to clear.
    fn report_save_error(&mut self) {
        if self.shortcuts.suspended_by == 0 {
            if let Some(message) = self.pending_save_error.take() {
                self.sync_status();
                self.frame.alert(message, true);
            }
        }
    }

    fn finish_input(&mut self, reason: ExitReason) -> ExitCode {
        self.stop_input();
        let Some(message) = self.pending_save_error.take() else {
            return ExitCode::SUCCESS;
        };
        // Only ordinary interactive exit needs an acknowledgement. Transfer
        // reads the exit code, and session shutdown must never wait for a click.
        if matches!(reason, ExitReason::Ordinary) && self.shortcuts.suspended_by == 0 {
            native::notify(self.frame.main, message);
        }
        ExitCode::FAILURE
    }

    fn restart_input(&mut self) -> Result<(), String> {
        self.stop_input();
        let recording = space_storage::daily_mode() && !crate::space_input::paused();
        let conflict = self.shortcuts.active() && native::other_engine();
        if conflict {
            self.shortcuts.disabled = true;
        }
        let enabled = self.shortcuts.needs_listener(recording);
        // Session and background messages wake the host directly. With no
        // hooks installed only a slow fallback for lost posts is needed.
        let period = if enabled { 750 } else { 5000 };
        if unsafe { SetTimer(self.frame.main, DESKTOP_CHECK_TIMER, period, None) } == 0 {
            return Err("无法启动状态检查。".into());
        }
        if enabled {
            self.input = Some(
                InputThread::start(
                    self.frame.main,
                    self.settings.modes(),
                    self.input_epoch.clone(),
                    !self.shortcuts.disabled,
                )
                .inspect_err(|_| self.shortcuts.disabled = true)?,
            );
            view::panel::launcher::control(!self.shortcuts.disabled);
            crate::clip::control(!self.shortcuts.disabled);
            if let (Some(service), Some(input)) = (&self.service, &self.input) {
                let _ = service.request(Request::Recorder(input.checkpoint.clone()));
            }
        }
        if conflict {
            self.warning("检测到另一套空格键操作，已暂停键控。");
        }
        Ok(())
    }

    fn handle_tool(
        &mut self,
        tool: Tool,
        modes: Modes,
        source: CommandSource,
    ) -> Result<(), String> {
        match tool {
            Tool::Help => self.frame.open_help(),
            Tool::Snippets => crate::clip::launch(
                crate::activation::current_target(),
                crate::commands::SNIPPETS,
            ),
            Tool::PickColor => {
                if let Err(error) = view::picker::show() {
                    self.warning(error);
                }
            }
            Tool::Mixer => unsafe {
                view::panel::space_sound::show();
            },
            Tool::Monitor => view::panel::launcher::open_module(false),
            Tool::Settings => view::panel::launcher::open_module(true),
            Tool::AppNetwork => {
                self.handle_command(view::APP_NETWORK)?;
            }
            Tool::Jilu => self
                .service
                .as_ref()
                .ok_or("无法启动迹录")?
                .request(Request::Show {
                    visit: service::Visit::new(None),
                    checkpoint: self.input.is_some() && !crate::space_input::paused(),
                    page: service::Page::Home,
                })?,
            Tool::SpaceNotes | Tool::SpaceLayout | Tool::PageUp | Tool::PageDown => {
                native::open(tool)?
            }
            Tool::ToggleThirdCandidate if !self.settings.modes().split => return Ok(()),
            Tool::ToggleWordMode | Tool::ToggleThirdCandidate => {
                if let Err(e) = self.settings.save(modes) {
                    // The originating engine already toggled its in-memory mode.
                    // Restart from the last accepted settings on failure.
                    self.restart_input()?;
                    return Err(format!("未能保存，已恢复切换前的设置。{e}"));
                }
                if matches!(source, CommandSource::Window) {
                    self.restart_input()?;
                }
                let (key, label, on) = if tool == Tool::ToggleWordMode {
                    (FUNCTIONS.get().key(47), "默认按词移动", modes.word)
                } else {
                    (FUNCTIONS.get().key(43), "右空格第三候选", modes.third)
                };
                let shortcut = crate::shortcuts::binding_label(if tool == Tool::ToggleWordMode {
                    47
                } else {
                    43
                });
                if key.is_empty() && !shortcut.is_empty() {
                    self.frame.alert(
                        &format!("{shortcut}  {label}已{}", if on { "开启" } else { "关闭" }),
                        false,
                    );
                } else if key.is_empty() {
                    self.frame.alert(
                        &format!("{label}已{}", if on { "开启" } else { "关闭" }),
                        false,
                    );
                } else {
                    self.frame.notices.toggle(key, label, on);
                }
                self.sync_status();
            }
        }
        Ok(())
    }

    fn handle_command(&mut self, mut id: u16) -> Result<MessageResult, String> {
        let target = unsafe { GetForegroundWindow() };
        if id == view::panel::FETCH {
            view::panel::request(self.service.as_ref());
            return Ok(MessageResult::Handled);
        }
        if id == view::panel::OPEN {
            view::panel::launcher::open();
            return Ok(MessageResult::Handled);
        }
        if matches!(id, view::MENU | frame::TRAY_MENU) {
            id = self.frame.menu(id == frame::TRAY_MENU);
            // TrackPopupMenu dispatches wake-ups directly to the window proc.
            // Finish queued work even when the menu was cancelled.
            self.drain_background();
        }
        if id == 0 {
            return Ok(MessageResult::Handled);
        }
        self.input_epoch.fetch_add(1, Ordering::Relaxed);
        match id {
            crate::commands::CLIP => crate::clip::open(target),
            frame::TOOLS_HELP => self.frame.show_guide(view::guide::TOOLS_INDEX),
            crate::commands::COLOR_STUDIO if space_storage::daily_mode() => {
                if let Err(error) = view::picker::studio(None) {
                    self.frame.alert(error, true);
                }
            }
            view::EXIT => return Ok(MessageResult::Exit),
            view::SYS_SETTINGS | view::SYS_ALERTS if space_storage::daily_mode() => unsafe {
                view::panel::settings(false, id == view::SYS_ALERTS);
                view::panel::network::dismiss();
            },
            view::APPEARANCE if space_storage::daily_mode() => view::panel::settings(true, false),
            view::KEY_VIEW if space_storage::daily_mode() => {
                self.service
                    .as_ref()
                    .ok_or("统计服务不可用")?
                    .request(Request::Show {
                        visit: service::Visit::new(None),
                        checkpoint: self.input.is_some() && !crate::space_input::paused(),
                        page: service::Page::SpaceInput,
                    })?;
            }
            view::KEY_PAUSE if space_storage::daily_mode() => {
                crate::space_input::toggle();
                self.restart_input()?;
                self.sync_status();
            }
            view::TOGGLE_NETWORK if space_storage::daily_mode() => unsafe {
                view::panel::network::toggle(self.service.as_ref())?;
            },
            view::APP_NETWORK if space_storage::daily_mode() => unsafe {
                view::panel::network::show(self.service.as_ref())?;
            },
            view::MONITOR | view::APP_HISTORY if space_storage::daily_mode() => {
                self.service
                    .as_ref()
                    .ok_or("无法启动迹录")?
                    .request(Request::Show {
                        visit: service::Visit::new(None),
                        checkpoint: self.input.is_some() && !crate::space_input::paused(),
                        page: if id == view::APP_HISTORY {
                            service::Page::Network
                        } else {
                            service::Page::SpaceMonitor
                        },
                    })?;
            }
            view::SAVE_STATS => {
                if crate::space_input::paused() {
                    self.frame.alert("键迹记录已暂停。", false);
                } else if !self.input.as_ref().is_some_and(InputThread::recording) {
                    self.frame
                        .alert("键迹记录未运行，请检查资料目录并重载。", true);
                } else {
                    self.service
                        .as_ref()
                        .ok_or("统计管理不可用")?
                        .request(Request::Save)?;
                }
            }
            view::PAUSE => {
                self.shortcuts.disabled = !self.shortcuts.disabled;
                self.restart_input()?;
                self.sync_status();
            }
            view::RELOAD => {
                self.settings.reload_all()?;
                self.restart_input()?;
                if self.pending_save_error.is_none() {
                    self.sync_status();
                    self.frame.alert("快捷键和设置已重载。", false);
                }
            }
            _ => {
                if let Some(tool) = crate::commands::tool(id) {
                    let mut modes = self.settings.modes();
                    match tool {
                        Tool::ToggleWordMode => modes.word = !modes.word,
                        Tool::ToggleThirdCandidate => modes.third = !modes.third,
                        Tool::AppNetwork => return Ok(MessageResult::Handled), // desktop-only arm above
                        _ => {}
                    }
                    self.handle_tool(tool, modes, CommandSource::Window)?;
                }
            }
        }
        Ok(MessageResult::Handled)
    }

    fn dispatch(&mut self, message: &MSG) -> MessageResult {
        let result = self.route_message(message);
        self.report_save_error();
        result
    }

    fn drain_background(&mut self) {
        view::panel::try_complete();
        if let Some(listener) = &self.host_notices {
            for text in listener.messages.try_iter() {
                self.frame.host_notice(&text);
            }
        }
        while let Some((text, warning)) = self.service.as_ref().and_then(Service::notice) {
            self.sync_status();
            self.frame.alert(text, warning);
        }
        self.handle_input_events();
    }

    fn route_message(&mut self, message: &MSG) -> MessageResult {
        if message.hwnd != self.frame.main {
            return MessageResult::Forward;
        }
        match message.message {
            frame::CMD => {
                let id = message.wParam as u16;
                match crate::activation::routed(id, message.lParam, || self.handle_command(id)) {
                    Some(Ok(result)) => return result,
                    Some(Err(error)) => self.warning(error),
                    None => return MessageResult::Handled,
                }
            }
            service::HOST_NOTICE | service::PANEL_READY | service::STATUS | hooks::UPDATE => {
                self.drain_background()
            }
            space_protocol::window::CLIP_CLEANED => crate::clip::cleaned(),
            space_protocol::window::NOTES_CHANGED => {
                if let Some(input) = &mut self.input {
                    input.notes_changed();
                }
            }
            WM_INPUT => {
                if let Some(input) = &mut self.input {
                    input.observe_device(message);
                }
                // Foreground raw input still needs DefWindowProc cleanup.
                return MessageResult::Forward;
            }
            frame::SESSION => {
                let suspended = message.lParam != 0;
                if suspended {
                    self.frame.notices.clear();
                }
                self.shortcuts.set_suspended(message.wParam, suspended);
                if let Err(error) = self.restart_input() {
                    self.warning(error);
                }
            }
            WM_TIMER if message.wParam == DESKTOP_CHECK_TIMER => {
                // The regular desktop timer also covers missed posts and a dead sender.
                self.drain_background();
                self.check_desktop()
            }
            id if self.frame.handle_display_message(id) => {}
            _ => return MessageResult::Forward,
        }
        MessageResult::Handled
    }

    fn listen(&mut self, first_run: bool) -> Result<ExitCode, String> {
        unsafe {
            if SetPropW(
                self.frame.main,
                native::wide(frame::DESKTOP_MARK).as_ptr(),
                1,
            ) == 0
                || WTSRegisterSessionNotification(self.frame.main, NOTIFY_FOR_THIS_SESSION) == 0
            {
                return Err("无法注册桌面会话切换通知，已取消启用。".into());
            }
        }
        self.sync_status();
        let _clip = crate::clip::init(self.frame.main);
        let _panel = match unsafe { view::panel::create(self.service.as_ref()) } {
            Ok(panel) => Some(panel),
            Err(reason) => {
                self.warning(reason);
                None
            }
        };
        // A panel installs its global bindings and publishes the function map.
        // A failed panel startup still needs the bindings before the first edge.
        if _panel.is_none() {
            if let Err(e) = self.settings.publish_without_window() {
                self.warning(e);
            }
        }
        // A recorder-only startup failure must not take down the tray or
        // register empty hooks. Reload can retry after the cause is fixed.
        let only_recording = self.shortcuts.disabled;
        if let Err(e) = self.restart_input() {
            if !only_recording {
                return Err(e);
            }
            self.warning(e);
        }
        if first_run && _panel.is_some() {
            view::panel::launcher::open();
        } else if _panel.is_some() && space_storage::daily_mode() {
            view::panel::launcher::recovery_result();
        }
        let mut launcher = launch::Launcher::default();
        let mut placement = placement::Watch::default();
        let root = space_storage::profile();
        if let Err(e) = placement.reload(self.frame.main, &root) {
            self.warning(e);
        }
        if launcher.login(&root).is_err() {
            self.warning("登录布局未能启动，请在窗序中手动启动。");
        }
        let mut message: MSG = unsafe { zeroed() };
        while unsafe { GetMessageW(&mut message, 0, 0, 0) } > 0 {
            if message.hwnd == self.frame.main
                && message.message == space_protocol::window::STOP_FOR_TRANSFER
            {
                let now =
                    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
                if space_storage::daily_mode() && now <= message.wParam as u64 {
                    // The transfer window reports failure and resumes the host.
                    // A blocking dialog here would prevent it from observing exit.
                    return Ok(self.finish_input(ExitReason::Transfer));
                }
                continue;
            }
            if message.hwnd == self.frame.main {
                if message.message == space_protocol::window::START_LAYOUT {
                    if launcher
                        .manual(&root, message.lParam, message.wParam)
                        .is_err()
                    {
                        self.warning("无法启动这套布局，请重新打开窗序。");
                    }
                    continue;
                }
                if message.message == space_protocol::window::RELOAD_LAYOUT {
                    if let Err(e) = placement.reload(self.frame.main, &root) {
                        self.warning(e);
                    }
                    continue;
                }
                if placement.handles(&message) {
                    continue;
                }
            }
            if message.hwnd == self.frame.main
                && message.message == space_protocol::window::OPEN_COLLECTION
            {
                crate::clip::legacy(message.wParam, message.lParam);
                continue;
            }
            if message.hwnd == self.frame.main && message.message == crate::clip::REPORT {
                if let Some(service) = self.service.as_ref() {
                    if let Err(err) = service.request(Request::Show {
                        visit: service::Visit::new(None),
                        checkpoint: false,
                        page: service::Page::Clipboard,
                    }) {
                        self.frame.alert(&err, true);
                    }
                }
                continue;
            }
            if message.hwnd == self.frame.main && message.message == crate::clip::WAKE {
                crate::clip::drain(|s| self.frame.alert(s, true));
                continue;
            }
            if crate::shortcuts::routing::filter(&message)
                || view::picker::editor::filter(&message)
                || crate::clip::filter(&message)
                || view::panel::launcher::filter(&message)
                || view::panel::edit_key(&message)
            {
                continue;
            }
            match self.dispatch(&message) {
                MessageResult::Exit => break,
                MessageResult::Handled => continue,
                MessageResult::Forward => unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                },
            }
        }
        Ok(self.finish_input(ExitReason::Ordinary))
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        view::picker::shutdown();
        unsafe {
            WTSUnRegisterSessionNotification(self.frame.main);
            RemovePropW(self.frame.main, native::wide(frame::DESKTOP_MARK).as_ptr());
        }
        self.stop_input();
        if let Some(handle) = self.selection_job.take() {
            let _ = handle.join();
        }
    }
}

pub fn run() -> Result<ExitCode, String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] if space_storage::installed() => {}
        [] => return Err("请完整解压程序包，保留 SpaceTome.exe 旁的 Modules 目录。".into()),
        [arg] if arg == "--readout-status" => {
            return Ok(if startup::readout_status().is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        [arg]
            if matches!(arg.as_str(), "--wenxia-preview" | "--desk-preview")
                && !space_storage::installed() =>
        {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let root = space_storage::prepare(exe.parent().unwrap()).map_err(|e| e.to_string())?;
            let desk = arg == "--desk-preview";
            let root = if desk { root.join("Desk") } else { root };
            view::panel::configure(&root);
            view::panel::launcher::preview(desk)?;
            return Ok(ExitCode::SUCCESS);
        }
        [a, flags @ ..]
            if a == "--daily"
                && space_storage::installed()
                && matches!(
                    flags
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .as_slice(),
                    ["--control-paused"]
                        | ["--recording-paused"]
                        | ["--control-paused", "--recording-paused"]
                ) =>
        {
            if flags.iter().any(|arg| arg == "--recording-paused") {
                crate::space_input::toggle();
            }
        }
        [arg] if arg == "--daily" && space_storage::installed() => {}
        _ => return Err("不支持此启动参数。请直接双击 SpaceTome.exe。".into()),
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if instance::activate_existing(&exe)? {
        return Ok(ExitCode::SUCCESS);
    }
    let _lock = instance::acquire_desktop()?;
    let base = exe.parent().unwrap();
    let manual = std::env::args_os().len() == 1;
    let first_run = startup::prepare(base, manual)?;
    let root = space_storage::workspace(base).map_err(|e| e.to_string())?;
    startup::check(base)?;
    let mut settings = HotkeySettings::open(&root)?;
    if let Err(error) = settings.reload() {
        native::notify(0, &format!("暂用默认设置。{error}"));
    }
    view::panel::configure(&root);
    let frame = Frame::new()?;
    let host_notices = service::HostNotices::listen(root.clone(), frame.main)
        .map_err(|_| frame.alert("机况提醒暂不可用。", true))
        .ok();
    let service = Service::new(root, frame.main).ok();
    if service.is_none() {
        frame.alert("统计管理暂不可用，快捷键仍可用。", true);
    }
    let mut host = Host {
        host_notices,
        service,
        frame,
        settings,
        shortcuts: ShortcutAvailability {
            disabled: std::env::args().any(|arg| arg == "--control-paused"),
            ..Default::default()
        },
        input: None,
        pending_save_error: None,
        input_epoch: Arc::new(AtomicU64::new(0)),
        selection_job: None,
    };
    host.listen(first_run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_while_locked_and_reconnect_do_not_override_manual_disable() {
        let mut state = ShortcutAvailability::default();
        assert!(state.active());
        for reason in [
            frame::SLEEPING,
            frame::LOCKED,
            frame::DISCONNECTED,
            frame::ENDING_SESSION,
        ] {
            state.set_suspended(reason, true);
            state.set_suspended(reason, true);
        }
        for reason in [frame::SLEEPING, frame::ENDING_SESSION, frame::DISCONNECTED] {
            state.set_suspended(reason, false);
            assert!(!state.active());
        }
        state.disabled = true;
        state.set_suspended(frame::LOCKED, false);
        assert!(!state.active());
        state.disabled = false;
        assert!(state.active());
    }
}
