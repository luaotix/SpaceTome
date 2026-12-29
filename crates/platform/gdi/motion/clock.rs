//! A window-local, low-priority timer. It never polls a data source and
//! does not request a finer system timer resolution.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{Power::*, SystemInformation::GetTickCount64, Threading::GetCurrentThreadId},
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Input::KeyboardAndMouse::GetCapture,
        Shell::*,
    },
};

pub const TIMER: usize = 0x534d4f54;
thread_local! {
    static POLICY: Cell<Option<(u64,bool)>> = const{Cell::new(None)};
}
pub(super) fn now() -> u64 {
    unsafe { GetTickCount64() }
}
fn read_policy() -> bool {
    unsafe {
        let mut animate: i32 = 1;
        let mut hc: HIGHCONTRASTW = zeroed();
        hc.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as _;
        let mut power: SYSTEM_POWER_STATUS = zeroed();
        !(SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut animate as *mut i32).cast(),
            0,
        ) != 0
            && animate == 0
            || SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                hc.cbSize,
                (&mut hc as *mut HIGHCONTRASTW).cast(),
                0,
            ) != 0
                && hc.dwFlags & HCF_HIGHCONTRASTON != 0
            || GetSystemPowerStatus(&mut power) != 0 && power.SystemStatusFlag == 1)
    }
}

pub fn invalidate_policy() {
    POLICY.with(|c| c.set(None));
}
pub fn allowed() -> bool {
    let ms = now();
    POLICY.with(|slot| {
        if let Some((last, ok)) = slot.get() {
            if ms.saturating_sub(last) < 2500 {
                return ok;
            }
        }
        let ok = read_policy();
        slot.set(Some((ms, ok)));
        ok
    })
}

// The legacy common-controls runtime available to utility processes
// does not export GetWindowSubclass by name. Keep the current interval
// on the HWND, so the lifetime, including handle reuse, is unambiguous.
const PRESENTED: *const u16 = windows_sys::w!("SpaceTome.Motion.Presented");
const STATUS: *const u16 = windows_sys::w!("SpaceTome.Motion.Interval");
pub(super) fn watch(h: HWND) -> bool {
    unsafe {
        if GetPropW(h, STATUS) != 0 {
            return true;
        }
        if GetWindowThreadProcessId(h, std::ptr::null_mut()) != GetCurrentThreadId()
            || SetWindowSubclass(h, Some(window), TIMER, 0) == 0
        {
            return false;
        }
        if SetPropW(h, STATUS, 1) == 0 {
            RemoveWindowSubclass(h, Some(window), TIMER);
            return false;
        }
        true
    }
}
pub(super) fn interval(h: HWND) -> u32 {
    (unsafe { GetPropW(h, STATUS) } as u32).saturating_sub(1)
}
pub(super) fn disarm(h: HWND) {
    unsafe {
        if interval(h) != 0 {
            KillTimer(h, TIMER);
            RemovePropW(h, PRESENTED);
            SetPropW(h, STATUS, 1);
        }
    }
}
fn visible(h: HWND) -> bool {
    unsafe { IsWindowVisible(h) != 0 && IsIconic(GetAncestor(h, GA_ROOT)) == 0 }
}
pub(super) fn arm(h: HWND, delay: u32) {
    unsafe {
        if !visible(h) || !allowed() {
            disarm(h);
            return;
        }
        // Showing a retained window and creating a new scene both start
        // here. Timer changes, dirty rectangles and hover do not rewind it.
        if interval(h) == 0 {
            SCENES.with_borrow_mut(|windows| {
                if let Some(scene) = windows.get_mut(&h) {
                    scene.time = 0;
                    scene.last_tick = now();
                }
            });
        }
        if SetTimer(h, TIMER, delay, None) != 0 {
            if SetPropW(h, STATUS, delay as isize + 1) == 0 {
                KillTimer(h, TIMER);
            }
        }
    }
}

fn advance(h: HWND) {
    if !visible(h) {
        disarm(h);
        return;
    }
    unsafe {
        if (GetCapture() != 0
            && !SCENES.with_borrow(|m| m.get(&h).is_some_and(|s| s.offset[1] > 0)))
            || GetUpdateRect(h, std::ptr::null_mut(), 0) != 0
        {
            return;
        }
        if !allowed() {
            disarm(h);
            InvalidateRect(h, std::ptr::null(), 0);
            return;
        }
        let dc = GetDCEx(h, 0, DCX_CACHE | DCX_CLIPCHILDREN | DCX_CLIPSIBLINGS);
        if dc == 0 {
            return;
        }
        let ms = now();
        let active = interval(h);
        let mut delay = active;
        SCENES.with_borrow_mut(|map| {
            let Some(s) = map.get_mut(&h) else { return };
            let step = ms.saturating_sub(s.last_tick);
            let period = u64::from(active.max(1));
            if step < period * 3 / 4 {
                return;
            }
            // After a drag or a blocked queue, continue from the previous
            // image instead of skipping the entire entry in a single frame.
            let next = s.time + step.min(period * 3 / 2);
            let mut drew = false;
            for p in &mut s.patches {
                let mut r = p.rect;
                OffsetRect(&mut r, s.offset[0], s.offset[1]);
                if RectVisible(dc, &r) != 0 {
                    p.paint(dc, s.offset, next, s.level);
                    drew = true;
                }
            }
            if drew {
                s.last_tick = ms;
                if s.time == 0 || s.offset[1] > 0 {
                    SetPropW(h, PRESENTED, (s.frames + 1) as isize);
                }
                s.time = next;
                s.frames += 1;
                delay = s.delay(next);
            }
        });
        ReleaseDC(h, dc);
        if active != 0 && active != delay {
            arm(h, delay);
        }
    }
}
unsafe extern "system" fn window(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_TIMER if w == TIMER => {
            advance(h);
            return 0;
        }
        WM_WINDOWPOSCHANGED | WM_SIZE | WM_SHOWWINDOW => {
            if (msg == WM_SHOWWINDOW && w == 0) || !visible(h) {
                disarm(h);
            } else if interval(h) == 0 {
                if let Some(ms) = SCENES.with_borrow(|s| s.get(&h).map(|v| v.delay(0))) {
                    arm(h, ms);
                }
            }
        }
        WM_SETTINGCHANGE | WM_POWERBROADCAST => {
            invalidate_policy();
            if !allowed() {
                disarm(h);
            }
            if visible(h) {
                InvalidateRect(h, std::ptr::null(), 0);
            }
        }
        WM_NCDESTROY => {
            stop(h);
            RemovePropW(h, STATUS);
            RemoveWindowSubclass(h, Some(window), TIMER);
        }
        _ => {}
    }
    DefSubclassProc(h, msg, w, l)
}
