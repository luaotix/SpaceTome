//! Keep the query an ordinary native EDIT. A passive, mouse-transparent DWM
//! surface contributes the frosted background only while the glass theme is
//! showing. Older systems retain the fully opaque gradient.
use super::*;
use crate::native::wide;
use windows_sys::Win32::{
    Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    },
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Controls::MARGINS,
    },
};

#[derive(Default)]
pub(super) struct Glass {
    surface: Option<Popup>,
    unavailable: bool,
    active: bool,
    radius: i32,
    shape: (i32, i32, i32),
    mask: (i32, i32, i32),
}

unsafe fn create_surface() -> Option<Popup> {
    let name = wide("SpaceTome.Launcher.Glass");
    let mut wc: WNDCLASSW = zeroed();
    wc.hInstance = GetModuleHandleW(null());
    wc.lpszClassName = name.as_ptr();
    wc.lpfnWndProc = Some(DefWindowProcW);
    let class = WindowClass::register(&wc).ok()?;
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
        name.as_ptr(),
        null(),
        WS_POPUP | WS_DISABLED,
        0,
        0,
        1,
        1,
        0,
        0,
        wc.hInstance,
        null(),
    );
    if h == 0 {
        return None;
    }
    let surface = Popup {
        _window: Window::from_raw(h),
        _class: class,
    };
    undecorated(h);
    Some(surface)
}
unsafe fn create() -> Option<Popup> {
    let surface = create_surface()?;
    let h = surface._window.raw();
    let frame = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let material = DWMSBT_TRANSIENTWINDOW;
    if DwmExtendFrameIntoClientArea(h, &frame) < 0
        || DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            std::ptr::addr_of!(material).cast(),
            size_of::<i32>() as _,
        ) < 0
    {
        return None;
    }
    Some(surface)
}
// Round the actual hit region of the native window. The system drop shadow
// and the DWM border each have their own corners; neither should outline it.
unsafe fn undecorated(h: HWND) {
    for (attr, value) in [
        (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE),
        (DWMWA_TRANSITIONS_FORCEDISABLED, 1),
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32),
    ] {
        DwmSetWindowAttribute(
            h,
            attr as u32,
            std::ptr::addr_of!(value).cast(),
            size_of::<u32>() as _,
        );
    }
}

// Pixel centres on opposite corners use identical insets. One rounded mask
// is reused across WM_PAINT and hover changes, not reapplied until resize.
unsafe fn clip(h: HWND, w: i32, height: i32, radius: i32) -> bool {
    let r = radius.min(w / 2).min(height / 2).max(0);
    let region = Object::from_raw(CreateRectRgn(0, r, w, height - r));
    let strip = Object::from_raw(CreateRectRgn(0, 0, 0, 0));
    if region.raw() == 0 || strip.raw() == 0 {
        return false;
    }
    for y in 0..r {
        let dy = r as f64 - y as f64 - 0.5;
        let inset = (r as f64 - ((r * r) as f64 - dy * dy).sqrt()).round() as i32;
        for row in [y, height - 1 - y] {
            if SetRectRgn(strip.raw(), inset, row, w - inset, row + 1) == 0
                || CombineRgn(region.raw(), region.raw(), strip.raw(), RGN_OR) == 0
            {
                return false;
            }
        }
    }
    if SetWindowRgn(h, region.raw(), 0) == 0 {
        return false;
    }
    region.into_raw();
    true
}
unsafe fn allowed() -> bool {
    let mut info: HIGHCONTRASTW = zeroed();
    info.cbSize = size_of::<HIGHCONTRASTW>() as u32;
    SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        info.cbSize,
        std::ptr::addr_of_mut!(info).cast(),
        0,
    ) != 0
        && (info.dwFlags & HCF_HIGHCONTRASTON) == 0
}
impl Glass {
    pub(super) unsafe fn outline(&mut self, h: HWND, w: i32, height: i32, r: i32) {
        if self.mask == (w, height, r) {
            return;
        }
        if self.mask.0 == 0 {
            undecorated(h);
        }
        if clip(h, w, height, r) {
            self.mask = (w, height, r);
        } else {
            round_popup(h, w, height, 2 * r);
        }
    }
    #[cfg(test)]
    pub(super) unsafe fn check_backdrop(&mut self, owner: HWND) {
        // Noninteractive stations may decline DWM material. Exercise the
        // exact same second HWND, masks, following and Z-order in that case.
        let composed = self.active;
        if self.surface.is_none() {
            self.surface = Some(create_surface().expect("passive window"));
        }
        self.active = true;
        let h = self.surface.as_ref().unwrap()._window.raw();
        for (w, height, scale) in [
            (828, 434, 1.),
            (828, 640, 1.25),
            (896, 724, 1.5),
            (828, 96, 2.),
        ] {
            let unit = |v: i32| (v as f64 * scale).round() as i32;
            let (w, height, r) = (unit(w), unit(height), unit(19));
            self.radius = r;
            self.outline(owner, w, height, r);
            for (x, y) in [(10, 20), (120, 75)] {
                assert_ne!(
                    SetWindowPos(owner, 0, x, y, w, height, SWP_NOACTIVATE | SWP_NOZORDER),
                    0
                );
                self.follow(owner);
                assert_ne!(IsWindowVisible(h), 0);
                assert_eq!(GetWindow(owner, GW_HWNDNEXT), h);
                let mut bounds: RECT = zeroed();
                assert_ne!(GetWindowRect(h, &mut bounds), 0);
                let inset = (r / 6).clamp(2, 5);
                assert_eq!(
                    (bounds.left, bounds.top, bounds.right, bounds.bottom),
                    (x + inset, y + inset, x + w - inset, y + height - inset)
                );
                let mask = || Object::from_raw(CreateRectRgn(0, 0, 0, 0));
                let (a, b) = (mask(), mask());
                assert_ne!(GetWindowRgn(owner, a.raw()), 0);
                assert_ne!(GetWindowRgn(h, b.raw()), 0);
                assert_ne!(OffsetRgn(b.raw(), inset, inset), 0);
                assert_eq!(CombineRgn(b.raw(), b.raw(), a.raw(), RGN_DIFF), NULLREGION);
            }
        }
        self.hide();
        assert_eq!(IsWindowVisible(h), 0);
        self.active = composed;
        println!("PASS backdrop geometry and movement, system material active: {composed}");
    }
    pub(super) unsafe fn hide(&self) {
        if let Some(popup) = &self.surface {
            ShowWindow(popup._window.raw(), SW_HIDE);
        }
    }
    pub(super) unsafe fn style(&mut self, owner: HWND, glass: bool, radius: i32) {
        self.radius = radius;
        let mut enable = glass && !self.unavailable && allowed();
        if enable && self.surface.is_none() {
            self.surface = create();
            self.unavailable = self.surface.is_none();
            enable = !self.unavailable;
        }
        if self.active != enable {
            self.active = enable;
            let style = GetWindowLongW(owner, GWL_EXSTYLE);
            if enable {
                SetWindowLongW(owner, GWL_EXSTYLE, style | WS_EX_LAYERED as i32);
                if SetLayeredWindowAttributes(owner, 0, 230, LWA_ALPHA) == 0 {
                    SetWindowLongW(owner, GWL_EXSTYLE, style);
                    self.active = false;
                    self.unavailable = true;
                }
            } else {
                self.hide();
                SetWindowLongW(owner, GWL_EXSTYLE, style & !(WS_EX_LAYERED as i32));
            }
            RedrawWindow(
                owner,
                null(),
                0,
                RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN,
            );
        }
        self.follow(owner);
    }
    pub(super) unsafe fn follow(&mut self, owner: HWND) {
        if !self.active || IsWindowVisible(owner) == 0 {
            return;
        }
        let Some(popup) = &self.surface else { return };
        let h = popup._window.raw();
        let mut r: RECT = zeroed();
        if GetWindowRect(owner, &mut r) == 0 {
            return;
        }
        // Keep every frosted pixel strictly inside the foreground silhouette,
        // even when DWM samples outside its client area during a transition.
        let inset = (self.radius / 6).clamp(2, 5);
        let (w, height) = (r.right - r.left - 2 * inset, r.bottom - r.top - 2 * inset);
        let radius = (self.radius - inset).max(1);
        if w <= 0 || height <= 0 {
            self.hide();
            return;
        }
        if self.shape != (w, height, radius) {
            if !clip(h, w, height, radius) {
                self.unavailable = true;
                self.style(owner, false, self.radius);
                return;
            }
            self.shape = (w, height, radius);
        } else if IsWindowVisible(h) != 0 {
            let mut current: RECT = zeroed();
            if GetWindowRect(h, &mut current) != 0
                && current.left == r.left + inset
                && current.top == r.top + inset
                && current.right == r.right - inset
                && current.bottom == r.bottom - inset
                && GetWindow(owner, GW_HWNDNEXT) == h
            {
                return;
            }
        }
        if SetWindowPos(
            h,
            owner,
            r.left + inset,
            r.top + inset,
            w,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS | SWP_DEFERERASE,
        ) == 0
        {
            self.unavailable = true;
            self.style(owner, false, self.radius);
        }
    }
}
