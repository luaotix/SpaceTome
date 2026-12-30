//! Main-thread work requested by a global shortcut. The input thread never
//! waits for selection automation, IME inspection or a settings write.
use super::{CommandSource, Host};
use crate::{
    hooks::{Event, InputThread},
    native,
};
use space_keys::{output, pairs};
use std::sync::atomic::Ordering;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetForegroundWindow};

impl Host {
    pub(super) fn handle_input_events(&mut self) {
        // A failed settings write may replace the input thread and its queue.
        while let Some(event) = self.input.as_ref().and_then(InputThread::next_event) {
            let result = match event {
                Event::Command {
                    tool,
                    modes,
                    request,
                } => {
                    let mut run = || self.handle_tool(tool, modes, CommandSource::GlobalShortcut);
                    match request {
                        Some(request) => request
                            .deliver(|| {
                                if crate::shortcuts::routing::allowed(request.origin.target, None) {
                                    run()
                                } else {
                                    crate::activation::finish("当前操作占用");
                                    Ok(())
                                }
                            })
                            .unwrap_or(Ok(())),
                        None => run(),
                    }
                }
                Event::Candidate {
                    target,
                    input_epoch,
                } => self.select_candidate(target, input_epoch),
                Event::WrapSelection {
                    target,
                    input_epoch,
                    symbols,
                } => self.wrap_selection(target, input_epoch, symbols),
                Event::Notice(message) => Err(message),
                Event::KeyboardRefreshed => {
                    self.sync_status();
                    Ok(())
                }
                Event::Restored(device) => {
                    let message = format!("已重新启用{device}监听，期间的输入可能未计入。");
                    self.sync_status();
                    self.frame.alert(&message, false);
                    Ok(())
                }
            };
            if let Err(error) = result {
                self.warning(error);
            }
        }
    }

    fn select_candidate(&self, target: HWND, input_epoch: u64) -> Result<(), String> {
        let composing = native::is_composing(target);
        if target == 0
            || self.input_epoch.load(Ordering::Relaxed) != input_epoch
            || unsafe { GetForegroundWindow() } != target
        {
            return Ok(());
        }
        output::chord(if composing { "3" } else { "Space" })
    }

    fn wrap_selection(
        &mut self,
        target: HWND,
        input_epoch: u64,
        symbols: &'static str,
    ) -> Result<(), String> {
        self.report_selection_result();
        if self.selection_job.is_some() {
            return Ok(());
        }
        let latest = self.input_epoch.clone();
        let job = std::thread::Builder::new()
            .name("selection".into())
            .spawn(move || {
                pairs::wrap(target, symbols, || {
                    latest.load(Ordering::SeqCst) == input_epoch
                })
            })
            .map_err(|e| e.to_string())?;
        self.selection_job = Some(job);
        Ok(())
    }

    fn report_selection_result(&mut self) {
        if self
            .selection_job
            .as_ref()
            .is_some_and(|job| job.is_finished())
        {
            match self.selection_job.take().unwrap().join() {
                Ok(Err(e)) => self.warning(e),
                Err(_) => self.warning("成对符号操作异常结束。"),
                _ => {}
            }
        }
    }

    pub(super) fn check_desktop(&mut self) {
        self.report_selection_result();
        if let Some(input) = &mut self.input {
            if !self.shortcuts.disabled && input.check_companions() {
                self.shortcuts.disabled = true;
                if let Err(e) = self.restart_input() {
                    self.warning(e);
                }
                self.warning("发现另一套空格键操作，已自动暂停键控。");
            } else if input.finished() {
                if let Err(reason) = self.restart_input() {
                    self.warning(reason);
                } else {
                    self.frame
                        .alert("输入线程已恢复，期间的输入可能未计入。", false);
                }
            } else {
                input.check_health();
            }
        }
    }
}
