//! A single visible preview owns at most one reusable backing bitmap.
//! Commit origin, extent and pixels together. Without that, USER first copies
//! the old client pixels into the resized window and WM_PAINT arrives later.
use super::*;
use space_platform::gdi::{Layer, WindowDc};

pub(super) struct Surface {
    layer: Layer,
    capacity: (i32, i32),
}

impl Surface {
    pub fn prepare(slot: &mut Option<Self>, size: SIZE) -> Option<HDC> {
        if size.cx <= 0 || size.cy <= 0 {
            return None;
        }
        let (w, h) = slot.as_ref().map_or((0, 0), |s| s.capacity);
        if size.cx > w || size.cy > h {
            let round = |v: i32| (v + 127) & !127;
            let capacity = (w.max(round(size.cx)), h.max(round(size.cy)));
            let screen = WindowDc::get(0);
            let layer = Layer::new(screen.raw(), capacity.0, capacity.1)?;
            *slot = Some(Self { layer, capacity });
        }
        slot.as_ref().map(|s| s.layer.raw())
    }

    pub fn present(hwnd: HWND, origin: (i32, i32), size: SIZE, dc: HDC) -> bool {
        unsafe {
            let pt = POINT {
                x: origin.0,
                y: origin.1,
            };
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_LAYERED != 0 {
                if UpdateLayeredWindow(
                    hwnd,
                    0,
                    &pt,
                    &size,
                    dc,
                    &POINT { x: 0, y: 0 },
                    0,
                    null(),
                    ULW_OPAQUE,
                ) != 0
                {
                    return GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0
                        || SetWindowPos(
                            hwnd,
                            HWND_TOP,
                            0,
                            0,
                            0,
                            0,
                            flags | SWP_NOMOVE | SWP_NOSIZE,
                        ) != 0;
                }
                // A display driver can refuse a layered surface. The normal
                // window still has a complete frame for its first paint.
                SetWindowLongW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_LAYERED) as i32);
            }
            SetWindowPos(
                hwnd,
                HWND_TOP,
                pt.x,
                pt.y,
                size.cx,
                size.cy,
                flags | SWP_NOCOPYBITS,
            ) != 0
                && InvalidateRect(hwnd, null(), 0) != 0
        }
    }

    pub fn copy_to(&self, output: HDC, size: SIZE) {
        unsafe {
            BitBlt(
                output,
                0,
                0,
                size.cx,
                size.cy,
                self.layer.raw(),
                0,
                0,
                SRCCOPY,
            );
        }
    }
}
