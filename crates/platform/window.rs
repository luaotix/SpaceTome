//! Window resources are thread-affine. Keep a class registered until its
//! windows have been destroyed, and borrowed fonts alive until then too.
use crate::gdi::Object;
use std::{io, marker::PhantomData};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

/// Switch an existing module window between a temporary tool and an app window.
pub fn taskbar_window(h: HWND, on: bool) {
    unsafe {
        if !on && IsZoomed(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        // Explorer evaluates taskbar eligibility on visibility transitions.
        // Hide under the old style in BOTH directions. Keep activation, Z order
        // and child focus intact, and never reveal an already hidden window.
        let reshow = IsWindowVisible(h) != 0;
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        if reshow {
            SetWindowPos(h, 0, 0, 0, 0, 0, flags | SWP_HIDEWINDOW);
        }
        let style = GetWindowLongW(h, GWL_EXSTYLE) as u32 & !(WS_EX_APPWINDOW | WS_EX_TOOLWINDOW);
        let mode = if on {
            WS_EX_APPWINDOW
        } else {
            WS_EX_TOOLWINDOW
        };
        SetWindowLongW(h, GWL_EXSTYLE, (style | mode) as i32);
        let show = if reshow { SWP_SHOWWINDOW } else { 0 };
        SetWindowPos(h, 0, 0, 0, 0, 0, flags | SWP_FRAMECHANGED | show);
    }
}
type ThreadBound = PhantomData<*mut ()>;

/// Fully client-drawn resizable windows retain native sizing and activation
/// semantics, but USER32 must not repaint a second frame on focus transitions.
pub unsafe fn client_frame(h: HWND, msg: u32, w: WPARAM) -> Option<LRESULT> {
    match msg {
        WM_NCCALCSIZE | WM_NCPAINT => Some(0),
        WM_NCACTIVATE => Some(DefWindowProcW(h, msg, w, -1)),
        _ => None,
    }
}

#[must_use]
pub struct WindowClass(u16, HINSTANCE, ThreadBound);
impl WindowClass {
    /// # Safety
    /// All pointers and the callback in the class definition must be valid.
    /// hbrBackground must be null or system-owned. Use solid for owned brushes.
    pub unsafe fn register(wc: &WNDCLASSW) -> io::Result<Self> {
        let atom = RegisterClassW(wc);
        if atom == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(atom, wc.hInstance, PhantomData))
    }
    /// # Safety
    /// Same as register. Only the first registration owns the class.
    pub unsafe fn shared(wc: &WNDCLASSW) -> io::Result<Option<Self>> {
        match Self::register(wc) {
            Ok(class) => Ok(Some(class)),
            Err(e) if e.raw_os_error() == Some(ERROR_CLASS_ALREADY_EXISTS as i32) => Ok(None),
            Err(e) => Err(e),
        }
    }
    /// # Safety
    /// Same as register. The class takes sole ownership of the new background
    /// brush on success. On failure Object still owns and frees the brush.
    pub unsafe fn solid(mut wc: WNDCLASSW, color: u32) -> io::Result<Self> {
        let brush = Object::solid(color);
        if brush.raw() == 0 {
            return Err(io::Error::other("无法创建窗口背景画刷"));
        }
        wc.hbrBackground = brush.raw();
        let class = Self::register(&wc)?;
        brush.into_raw();
        Ok(class)
    }
}
impl Drop for WindowClass {
    fn drop(&mut self) {
        // MAKEINTATOM: no borrowed class-name buffer survives registration.
        unsafe {
            UnregisterClassW(self.0 as usize as *const u16, self.1);
        }
    }
}

#[must_use]
pub struct Icon(HICON, ThreadBound);
/// Read-only executable icon shared between a loader and a drawing thread.
/// ExtractIconExW gives the caller a private HICON independent of the shell.
pub struct FileIcon(HICON);
impl FileIcon {
    /// Convert the shell's transparent color bitmap to a private icon before
    /// transferring it to a UI thread. Keep all GDI handles on this thread.
    pub fn shell(sta: &crate::com::Apartment, path: &str, target: i32) -> Option<Self> {
        use windows_sys::Win32::{
            Graphics::Gdi::*,
            UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO},
        };
        let target = target.clamp(1, 256);
        let source = if target <= 128 { 128 } else { 256 };
        let bitmap = crate::com::shell::icon(sta, path, source)
            .or_else(|_| crate::com::shell::icon(sta, path, 64))
            .ok()?;
        unsafe {
            let mut info: BITMAP = std::mem::zeroed();
            if GetObjectW(
                bitmap.raw(),
                std::mem::size_of::<BITMAP>() as _,
                (&mut info as *mut BITMAP).cast(),
            ) == 0
                || !(1..=256).contains(&info.bmWidth)
                || !(1..=256).contains(&info.bmHeight)
            {
                return None;
            }
            let scaled =
                if info.bmWidth == info.bmHeight && info.bmWidth > target && info.bmBitsPixel == 32
                {
                    icon_image(bitmap.raw(), info.bmWidth, target)
                } else {
                    None
                };
            let bitmap = if let Some(smaller) = scaled.as_ref() {
                info.bmWidth = target;
                info.bmHeight = target;
                smaller
            } else {
                &bitmap
            };
            let mask = Object::from_raw(CreateBitmap(
                info.bmWidth,
                info.bmHeight,
                1,
                1,
                std::ptr::null(),
            ));
            if mask.raw() == 0 {
                return None;
            }
            let icon = CreateIconIndirect(&ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask.raw(),
                hbmColor: bitmap.raw(),
            });
            (icon != 0).then(|| Self(icon))
        }
    }
    pub fn load(path: &std::path::Path) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut icon = 0;
        unsafe {
            windows_sys::Win32::UI::Shell::ExtractIconExW(
                path.as_ptr(),
                0,
                &mut icon,
                std::ptr::null_mut(),
                1,
            );
        }
        (icon != 0).then(|| Self(icon))
    }
    pub fn raw(&self) -> HICON {
        self.0
    }
}
// Bitmap processing stays on the shell worker, before the icon crosses threads.
unsafe fn icon_image(bitmap: isize, side: i32, target: i32) -> Option<Object> {
    use windows_sys::Win32::Graphics::Gdi::*;
    let dc = crate::gdi::MemoryDc::new(0);
    let mut info: BITMAPINFO = std::mem::zeroed();
    let hdr = &mut info.bmiHeader;
    hdr.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    hdr.biWidth = side;
    hdr.biHeight = -side;
    hdr.biPlanes = 1;
    hdr.biBitCount = 32;
    let mut source = vec![[0u8; 4]; (side * side) as usize];
    if GetDIBits(
        dc.raw(),
        bitmap,
        0,
        side as u32,
        source.as_mut_ptr().cast(),
        &mut info,
        DIB_RGB_COLORS,
    ) != side
        || source.iter().all(|p| p[3] == 0)
    {
        return None;
    }
    info.bmiHeader.biWidth = target;
    info.bmiHeader.biHeight = -target;
    info.bmiHeader.biSizeImage = 0;
    let mut bits = std::ptr::null_mut();
    let image = Object::from_raw(CreateDIBSection(
        dc.raw(),
        &info,
        DIB_RGB_COLORS,
        &mut bits,
        0,
        0,
    ));
    if image.raw() == 0 || bits.is_null() {
        return None;
    }
    let out = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (target * target) as usize);
    downsample(&source, out, side as usize, target as usize);
    Some(image)
}
fn downsample(src: &[[u8; 4]], dst: &mut [[u8; 4]], n: usize, m: usize) {
    // Exact pixel coverage of premultiplied channels, including fractional edges.
    let weight = |a: usize, b: usize| ((a + n).min(b + m) - a.max(b)) as u32;
    let area = (n * n) as u32;
    for y in 0..m {
        for x in 0..m {
            let mut sum = [area / 2; 4];
            for sy in y * n / m..((y + 1) * n).div_ceil(m) {
                let dy = weight(y * n, sy * m);
                for sx in x * n / m..((x + 1) * n).div_ceil(m) {
                    let w = dy * weight(x * n, sx * m);
                    for (a, v) in sum.iter_mut().zip(src[sy * n + sx]) {
                        *a += w * v as u32;
                    }
                }
            }
            dst[y * m + x] = sum.map(|s| (s / area) as u8);
        }
    }
}
#[test]
fn fractional_icon_coverage() {
    let mut src = [[0; 4]; 9];
    src[4] = [0, 0, 255, 255];
    let mut out = [[0; 4]; 4];
    downsample(&src, &mut out, 3, 2);
    assert_eq!(out, [[0, 0, 28, 28]; 4]);
    let mut large = vec![[0; 4]; 78 * 78];
    downsample(&vec![[4, 50, 63, 168]; 256 * 256], &mut large, 256, 78);
    assert!(large.iter().all(|p| *p == [4, 50, 63, 168]));
}
impl Drop for FileIcon {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.0);
        }
    }
}
impl Icon {
    /// # Safety
    /// The caller transfers one non-shared icon (or zero) to this guard.
    pub unsafe fn from_raw(icon: HICON) -> Self {
        Self(icon, PhantomData)
    }
    pub fn raw(&self) -> HICON {
        self.0
    }
}
impl Drop for Icon {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

#[must_use]
pub struct Menu(HMENU, ThreadBound);
impl Menu {
    pub fn popup() -> Self {
        Self(unsafe { CreatePopupMenu() }, PhantomData)
    }
    pub fn raw(&self) -> HMENU {
        self.0
    }
    pub fn into_raw(mut self) -> HMENU {
        std::mem::take(&mut self.0)
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DestroyMenu(self.0);
            }
        }
    }
}

/// Owns a top-level window on this UI thread. WM_CLOSE may already have
/// destroyed it. Never pass a parent-owned child or a borrowed HWND.
#[must_use]
pub struct Window(HWND, ThreadBound);
impl Window {
    /// # Safety
    /// Transfer a newly created window on this thread. Do not let its HWND
    /// be reused for another window before this guard drops.
    pub unsafe fn from_raw(window: HWND) -> Self {
        Self(window, PhantomData)
    }
    pub fn raw(&self) -> HWND {
        self.0
    }
    pub fn into_raw(mut self) -> HWND {
        std::mem::take(&mut self.0)
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if self.0 != 0 && IsWindow(self.0) != 0 {
                DestroyWindow(self.0);
            }
        }
    }
}
