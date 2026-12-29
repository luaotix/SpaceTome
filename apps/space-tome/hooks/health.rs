//! Only the input thread owns, replaces and releases hook handles. Like
//! KeyStats 1.57, require independent evidence of input during a silent spell.
//! Unlike polling the keyboard, raw headers tell us the device, never the key.
use super::{keyboard, mouse, reset_after_gap, HostSender};
use space_platform::hooks::Hook as HookHandle;
use std::{cell::Cell, mem::size_of};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64},
    UI::{Input::*, WindowsAndMessaging::*},
};
#[cfg(test)]
#[path = "../../../tests/SpaceInput/replay.rs"]
mod replay;
#[cfg(test)]
mod tests;

const ARM_MS: u64 = 1_500;
const SILENCE_MS: u64 = 5_000;
const GRACE_MS: u64 = 600;
const BACKOFF_MS: u64 = 30_000;
// Keep at most two keyboard pulses per check. We never need a key, scan
// code, device identifier or the order of input to corroborate a gap.
const MORE_KEYBOARD: u8 = 4;
thread_local! { static CALLBACKS: Cell<u8> = const { Cell::new(0) }; }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Device {
    Keyboard = 1,
    Mouse = 2,
}
impl Device {
    pub(super) fn pulse(self) {
        CALLBACKS.set(CALLBACKS.get() | self as u8);
    }
    fn label(self) -> &'static str {
        match self {
            Self::Keyboard => "键盘",
            Self::Mouse => "鼠标",
        }
    }
    fn install(self) -> HookHandle {
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            HookHandle::from_raw(match self {
                Self::Keyboard => SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0),
                Self::Mouse => SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0),
            })
        }
    }
    // No permanent second stream for high polling rate mice.
    fn registration(self, window: HWND, enable: bool) -> RAWINPUTDEVICE {
        let flags = if enable {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        };
        RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: if self == Self::Keyboard { 6 } else { 2 },
            dwFlags: flags,
            hwndTarget: if flags == RIDEV_REMOVE { 0 } else { window },
        }
    }
    fn probe(self, window: HWND, enable: bool) -> bool {
        let device = self.registration(window, enable);
        unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
    }
}

pub(super) fn merge_activity(previous: u8, incoming: u8) -> u8 {
    let repeated = previous & incoming & Device::Keyboard as u8 != 0;
    previous | incoming | if repeated { MORE_KEYBOARD } else { 0 }
}

pub(super) fn activity(message: &MSG) -> u8 {
    unsafe {
        if (GetTickCount64() as u32).wrapping_sub(message.time) > ARM_MS as u32 {
            return 0;
        }
        let mut header: RAWINPUTHEADER = std::mem::zeroed();
        let bytes = size_of::<RAWINPUTHEADER>() as u32;
        let mut len = bytes;
        if GetRawInputData(
            message.lParam,
            RID_HEADER,
            (&mut header as *mut RAWINPUTHEADER).cast(),
            &mut len,
            bytes,
        ) != bytes
        {
            return 0;
        }
        source(&header)
    }
}

fn source(header: &RAWINPUTHEADER) -> u8 {
    // Precision touchpads can report hDevice == 0. A valid mouse header still
    // identifies the channel, without inspecting the device or the payload.
    match header.dwType {
        RIM_TYPEKEYBOARD => Device::Keyboard as u8,
        RIM_TYPEMOUSE => Device::Mouse as u8,
        _ => 0,
    }
}

struct Watch {
    last_callback: u64,
    first_keyboard: Option<u64>,
    unmatched: Option<u64>,
    retry_at: u64,
    failures: u32,
}
impl Watch {
    fn new(now: u64) -> Self {
        Self {
            last_callback: now,
            first_keyboard: None,
            unmatched: None,
            retry_at: 0,
            failures: 0,
        }
    }
    // A single raw header need not correspond to a legacy key event.
    // A tap can corroborate itself (two headers in the same interval);
    // adjacent checks also count. A callback clears both observations.
    fn evidence(&mut self, device: Device, now: u64, activity: u8) -> bool {
        if activity & device as u8 == 0 || now < self.retry_at {
            return false;
        }
        if device == Device::Mouse || activity & MORE_KEYBOARD != 0 {
            return true;
        }
        self.first_keyboard
            .replace(now)
            .is_some_and(|at| now.saturating_sub(at) <= SILENCE_MS)
    }
    fn due(&mut self, now: u64, callback: bool, activity: bool) -> bool {
        if callback {
            *self = Self::new(now);
            return false;
        }
        if self.failures != 0 {
            return now >= self.retry_at;
        }
        if now < self.retry_at {
            return false;
        }
        if activity {
            self.unmatched.get_or_insert(now);
        }
        now.saturating_sub(self.last_callback) >= SILENCE_MS
            && self
                .unmatched
                .is_some_and(|t| now.saturating_sub(t) >= GRACE_MS)
    }
    fn result(&mut self, now: u64, success: bool) {
        if success {
            *self = Self::new(now);
            // Do not churn on a device whose raw stream generates no legacy
            // events. A real callback immediately clears the cooldown.
            self.retry_at = now + BACKOFF_MS;
        } else {
            self.failures = self.failures.saturating_add(1);
            self.retry_at = now + if self.failures < 3 { 750 } else { BACKOFF_MS };
        }
    }
}

struct Hook {
    device: Device,
    handle: HookHandle,
    watch: Watch,
    probing: bool,
    probe_retry: u64,
}
impl Hook {
    fn new(device: Device) -> Self {
        Self {
            device,
            handle: device.install(),
            watch: Watch::new(unsafe { GetTickCount64() }),
            probing: false,
            probe_retry: 0,
        }
    }
    fn repair(&mut self) -> Option<super::Event> {
        let live = if self.handle.has_handle() {
            let removed = self.handle.remove().ok()?;
            reset_after_gap(self.device);
            removed
        } else {
            false
        };
        self.handle = self.device.install();
        self.handle.has_handle().then(|| {
            if live && self.device == Device::Keyboard {
                super::Event::KeyboardRefreshed
            } else {
                super::Event::Restored(self.device.label())
            }
        })
    }
    fn check(&mut self, host: &HostSender, now: u64, callbacks: u8, activity: u8) {
        let callback = callbacks & self.device as u8 != 0;
        let pulse = self.probing && self.watch.evidence(self.device, now, activity);
        if self.watch.due(now, callback, pulse) {
            let notice = self.repair();
            self.watch.result(now, notice.is_some());
            if let Some(event) = notice {
                host.send(event);
            } else if self.watch.failures == 3 {
                host.alert(&format!(
                    "{}监听恢复失败，将继续重试。可从托盘重载快捷键。",
                    self.device.label()
                ));
            }
        }
        let probe = self.handle.has_handle()
            && now >= self.watch.retry_at
            && now.saturating_sub(self.watch.last_callback) >= ARM_MS;
        if probe != self.probing && now >= self.probe_retry {
            if self.device.probe(host.main, probe) {
                self.probing = probe;
                self.probe_retry = 0;
            } else {
                if self.probe_retry == 0 && !space_storage::isolated_station() {
                    host.alert(&format!(
                        "{}监听自检暂不可用，将自动重试。",
                        self.device.label()
                    ));
                }
                self.probe_retry = now + BACKOFF_MS;
            }
        }
    }
}

pub(super) struct Hooks {
    host: HostSender,
    entries: [Hook; 2],
}
impl Hooks {
    pub(super) fn install(host: HostSender) -> Result<Self, String> {
        CALLBACKS.set(0);
        let hooks = Self {
            host,
            entries: [Hook::new(Device::Keyboard), Hook::new(Device::Mouse)],
        };
        if hooks.entries.iter().any(|h| !h.handle.has_handle()) {
            return Err("无法启用桌面快捷键。".into());
        }
        Ok(hooks)
    }
    pub(super) fn check(&mut self, activity: u8) {
        self.check_at(unsafe { GetTickCount64() }, activity);
    }
    fn check_at(&mut self, now: u64, activity: u8) {
        let callbacks = CALLBACKS.replace(0);
        for hook in &mut self.entries {
            hook.check(&self.host, now, callbacks, activity);
        }
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in &self.entries {
            if hook.probing {
                hook.device.probe(self.host.main, false);
            }
        }
    }
}
