//! One modal operation at a time. Only the window thread reads or writes controls.
use super::*;
use std::{sync::mpsc, thread};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};

const WAKE: u32 = WM_APP + 23;

pub(super) unsafe fn busy(h: HWND) -> bool {
    GetWindowLongPtrW(h, GWLP_USERDATA) != 0
}

struct Controls {
    h: HWND,
    enabled: Vec<HWND>,
    hint: String,
}

impl Controls {
    unsafe fn lock(h: HWND, label: &str) -> Self {
        let hint = get(h, HINT);
        SetWindowLongPtrW(h, GWLP_USERDATA, 1);
        let mut enabled = Vec::new();
        for id in [
            FROM, TO, LOCATION, LIST, INPUT, ACTION, EXPORT, IMPORT, LOG, ISSUES, PREPARE, BROWSE,
            REVIEW, APPLY, NAME, CANCEL, QUICK, OPEN_NOTES, SETTINGS,
        ] {
            let control = GetDlgItem(h, id);
            if IsWindowEnabled(control) != 0 {
                EnableWindow(control, 0);
                enabled.push(control);
            }
        }
        set(h, HINT, label);
        Self { h, enabled, hint }
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        unsafe {
            for &control in &self.enabled {
                EnableWindow(control, 1);
            }
            set(self.h, HINT, &self.hint);
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
        }
    }
}

enum Update<T> {
    Stage(&'static str),
    Done(Result<T>),
}

pub(super) unsafe fn run<T: Send>(
    h: HWND,
    label: &str,
    work: impl FnOnce(&dyn Fn(&'static str)) -> Result<T> + Send,
) -> Result<T> {
    ensure!(!busy(h), "请等待当前操作完成");
    let _controls = Controls::lock(h, label);
    thread::scope(|scope| {
        let (tx, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("device-transfer".into())
            .spawn_scoped(scope, move || {
                let send = |update| {
                    let _ = tx.send(update);
                    // The channel owns all data. The window message only wakes the UI.
                    PostMessageW(h, WAKE, 0, 0);
                };
                let result = work(&|stage| send(Update::Stage(stage)));
                send(Update::Done(result));
            })?;
        let mut msg: MSG = zeroed();
        let mut quit = None;
        let result = 'wait: loop {
            // Keep paint, move, accessibility and cross-thread queries responsive.
            // Discard queued actions, including the second click of a double-click.
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                match msg.message {
                    WM_QUIT => quit = Some(msg.wParam as i32),
                    MSG_ACTION | WAKE | WM_KEYDOWN | WM_CHAR => {}
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
            loop {
                match rx.try_recv() {
                    Ok(Update::Stage(text)) => set(h, HINT, text),
                    Ok(Update::Done(result)) => break 'wait result,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        break 'wait Err(anyhow!("迁移线程意外结束"))
                    }
                }
            }
            // Also poll if a full queue prevented posting the wake-up or the worker panicked.
            MsgWaitForMultipleObjectsEx(0, null(), 100, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        };
        if let Some(code) = quit {
            PostQuitMessage(code);
        }
        worker
            .join()
            .map_err(|_| anyhow!("迁移线程意外结束，请检查常驻程序是否已恢复"))?;
        result
    })
}
