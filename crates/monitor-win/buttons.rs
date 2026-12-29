//! Cache only button geometry. The legacy ReBarWindow32 can end many icons too early.
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    System::{Com::*, Ole::*, Variant::*},
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

unsafe fn tracking(tid: u32) -> bool {
    let mut state: GUITHREADINFO = zeroed();
    state.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    tid != 0
        && GetGUIThreadInfo(tid, &mut state) != 0
        && state.flags & (GUI_INMENUMODE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE) != 0
}

/// Limit layout freezes to the shell. Other applications must not stop reflow.
/// # Safety
/// The window handle must be a taskbar on the caller's desktop.
pub unsafe fn menu_open(hwnd: HWND) -> bool {
    let mut shell = 0;
    let taskbar = GetWindowThreadProcessId(hwnd, &mut shell);
    let mut foreground_pid = 0;
    let foreground = GetWindowThreadProcessId(GetForegroundWindow(), &mut foreground_pid);
    tracking(taskbar) || (foreground_pid == shell && foreground != taskbar && tracking(foreground))
}

/// Tray menus may belong to SpaceTome or another process. A non-activating
/// popup may also leave the previous app in the foreground.
/// # Safety
/// The handle must be a local taskbar and the area in screen pixels.
pub unsafe fn color_menu_open(bar: HWND, area: RECT) -> bool {
    if tracking(GetWindowThreadProcessId(bar, null_mut()))
        || tracking(GetWindowThreadProcessId(GetForegroundWindow(), null_mut()))
    {
        return true;
    }
    let pad = (area.right - area.left).clamp(16, 96);
    let mut popup = 0;
    for _ in 0..32 {
        popup = FindWindowExW(0, popup, windows_sys::w!("#32768"), std::ptr::null());
        if popup == 0 {
            break;
        }
        let mut rect = zeroed();
        // Top-level menu windows have no parent to traverse. Inspect their
        // own show state even on a desktop that has no foreground window.
        if GetWindowLongW(popup, GWL_STYLE) as u32 & WS_VISIBLE != 0
            && GetWindowRect(popup, &mut rect) != 0
            && rect.left < area.right + pad
            && rect.right > area.left - pad
            && rect.top < area.bottom + pad
            && rect.bottom > area.top - pad
        {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buttons {
    /// Screen coordinates of the last application edge and the first
    /// notification button. The tray frame itself moves with the margin.
    pub end: i32,
    pub icons: Option<i32>,
}
unsafe fn button_bounds(data: *mut SAFEARRAY, bar: RECT, tray: i32) -> Option<Buttons> {
    if data.is_null() {
        return None;
    }
    let mut kind = 0;
    if SafeArrayGetVartype(data, &mut kind) < 0
        || kind != VT_VARIANT
        || SafeArrayGetElemsize(data) as usize != std::mem::size_of::<VARIANT>()
    {
        return None;
    }
    // UIA returns an N x 2 SAFEARRAY. Its contiguous storage is column
    // major: node placeholders followed by N rectangles.
    if SafeArrayGetDim(data) != 2 {
        return None;
    }
    let size = |d| {
        let (mut lo, mut hi) = (0, 0);
        if SafeArrayGetLBound(data, d, &mut lo) < 0 || SafeArrayGetUBound(data, d, &mut hi) < 0 {
            return None;
        }
        usize::try_from(i64::from(hi) - i64::from(lo) + 1).ok()
    };
    let rows = size(1)?;
    if size(2)? != 2 {
        return None;
    }
    let len = rows.checked_mul(2)?;
    let mut raw = null_mut();
    if len == 0 || len > 16384 || SafeArrayAccessData(data, &mut raw) < 0 {
        return None;
    }
    let mut result = Buttons {
        end: bar.top,
        icons: None,
    };
    let values = std::slice::from_raw_parts(raw.cast::<VARIANT>(), len);
    for v in &values[rows..] {
        if v.Anonymous.Anonymous.vt != (VT_ARRAY | VT_R8) {
            continue;
        }
        let mut rect = [0.0; 4];
        if rect
            .iter_mut()
            .enumerate()
            .any(|(i, n)| VariantGetDoubleElem(v, i as u32, n) < 0)
        {
            continue;
        }
        let [x, y, w, h] = rect;
        let edge = (y + h).ceil() as i32;
        if x < bar.right as f64
            && x + w > bar.left as f64
            && w > 0.
            && h > 0.
            && y >= bar.top as f64
            && edge <= bar.bottom
        {
            if y >= tray as f64 {
                let top = y.floor() as i32;
                result.icons = Some(result.icons.map_or(top, |old| old.min(top)));
            } else {
                result.end = result.end.max(edge);
            }
        }
    }
    SafeArrayUnaccessData(data);
    (result.end > bar.top && result.end <= tray).then_some(result)
}

/// # Safety
/// The calling thread holds a COM apartment while the UIA cache is in use.
pub unsafe fn measure(hwnd: HWND, bar: RECT, tray: i32) -> Option<Buttons> {
    let mut node = 0;
    if UiaNodeFromHandle(hwnd, &mut node) < 0 {
        return None;
    }
    let mut button: UiaPropertyCondition = zeroed();
    button.ConditionType = ConditionType_Property;
    button.PropertyId = UIA_ControlTypePropertyId;
    button.Value.Anonymous.Anonymous.vt = VT_I4;
    button.Value.Anonymous.Anonymous.Anonymous.lVal = UIA_ButtonControlTypeId as i32;
    let mut filter = UiaCondition {
        ConditionType: ConditionType_True,
    };
    let mut properties = [UIA_BoundingRectanglePropertyId as i32];
    let mut req: UiaCacheRequest = zeroed();
    req.pViewCondition = &mut filter;
    req.Scope = TreeScope_Element;
    req.pProperties = properties.as_mut_ptr();
    req.cProperties = properties.len() as i32;
    req.automationElementMode = AutomationElementMode_None;
    let mut params: UiaFindParams = zeroed();
    params.MaxDepth = -1;
    params.ExcludeRoot = 1;
    params.pFindCondition = (&mut button as *mut UiaPropertyCondition).cast();
    let (mut data, mut offsets, mut trees) = (null_mut(), null_mut(), null_mut());
    let hr = UiaFind(
        node,
        &mut params,
        &mut req,
        &mut data,
        &mut offsets,
        &mut trees,
    );
    UiaNodeRelease(node);
    let result = if hr >= 0 {
        button_bounds(data, bar, tray)
    } else {
        None
    };
    for arr in [data, offsets, trees] {
        if !arr.is_null() {
            SafeArrayDestroy(arr);
        }
    }
    result
}

#[test]
#[ignore = "Read-only check on a real vertical taskbar"]
fn desktop_gap() {
    use std::ptr::null;
    use windows_sys::Win32::UI::{HiDpi::*, WindowsAndMessaging::*};
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _apartment = space_platform::com::Apartment::multithreaded().unwrap();
        let b = FindWindowW(super::wide("Shell_TrayWnd").as_ptr(), null());
        let t = FindWindowExW(b, 0, super::wide("TrayNotifyWnd").as_ptr(), null());
        let (mut r, mut tr) = (zeroed::<RECT>(), zeroed::<RECT>());
        assert_ne!(GetWindowRect(b, &mut r), 0);
        assert_ne!(GetWindowRect(t, &mut tr), 0);
        let bottom = measure(b, r, tr.top).unwrap().end;
        println!(
            "last button {bottom}, tray {}, space {}",
            tr.top,
            tr.top - bottom
        );
        assert!(bottom > r.top && bottom <= tr.top);
    }
}
