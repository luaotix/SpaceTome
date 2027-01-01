//! Thread-local GDI ownership. Borrowed stock objects and system brushes
//! never enter Object. Restore the selected object before dropping its owner.
use std::{marker::PhantomData, mem::zeroed};
use windows_sys::Win32::{Foundation::HWND, Graphics::Gdi::*};

#[derive(Default)]
pub struct Object(HGDIOBJ, PhantomData<*mut ()>);
impl Object {
    /// # Safety
    /// Transfer a newly created, exclusively owned DeleteObject-compatible
    /// handle, or zero on allocation failure. Do not pass stock objects.
    pub unsafe fn from_raw(handle: HGDIOBJ) -> Self {
        Self(handle, PhantomData)
    }
    pub fn solid(color: u32) -> Self {
        unsafe { Self::from_raw(CreateSolidBrush(color)) }
    }
    pub fn raw(&self) -> HGDIOBJ {
        self.0
    }
    pub fn into_raw(mut self) -> HGDIOBJ {
        std::mem::take(&mut self.0)
    }
}
impl Drop for Object {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

#[must_use]
pub struct WindowDc(HWND, HDC, PhantomData<*mut ()>);
impl WindowDc {
    pub fn get(window: HWND) -> Self {
        Self(window, unsafe { GetDC(window) }, PhantomData)
    }
    pub fn raw(&self) -> HDC {
        self.1
    }
}
impl Drop for WindowDc {
    fn drop(&mut self) {
        if self.1 != 0 {
            unsafe {
                ReleaseDC(self.0, self.1);
            }
        }
    }
}

/// A WM_PRINTCLIENT caller already owns its DC. WM_PAINT must acquire and
/// release one with the same PAINTSTRUCT, including on early returns.
#[must_use]
pub struct Paint {
    window: HWND,
    dc: HDC,
    state: Option<PAINTSTRUCT>,
    _thread: PhantomData<*mut ()>,
}
impl Paint {
    pub fn begin(window: HWND, external: HDC) -> Self {
        let mut paint = Self {
            window,
            dc: external,
            state: None,
            _thread: PhantomData,
        };
        if external == 0 {
            unsafe {
                let mut ps = zeroed();
                paint.dc = BeginPaint(window, &mut ps);
                if paint.dc != 0 {
                    paint.state = Some(ps);
                }
            }
        }
        paint
    }
    pub fn raw(&self) -> HDC {
        self.dc
    }
}
impl Drop for Paint {
    fn drop(&mut self) {
        if let Some(ps) = &self.state {
            unsafe {
                EndPaint(self.window, ps);
            }
        }
    }
}

pub struct MemoryDc(HDC, PhantomData<*mut ()>);
impl MemoryDc {
    pub fn new(source: HDC) -> Self {
        Self(unsafe { CreateCompatibleDC(source) }, PhantomData)
    }
    pub fn raw(&self) -> HDC {
        self.0
    }
}
impl Drop for MemoryDc {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
}

#[must_use]
pub struct Selection(HDC, HGDIOBJ, PhantomData<*mut ()>);
impl Selection {
    /// # Safety
    /// Both handles must stay valid until this guard is dropped. Use for
    /// fonts, bitmaps, brushes or pens only. Regions have different semantics.
    pub unsafe fn select(dc: HDC, object: HGDIOBJ) -> Self {
        Self(dc, SelectObject(dc, object), PhantomData)
    }
    pub fn valid(&self) -> bool {
        self.1 != 0 && self.1 != -1
    }
}
impl Drop for Selection {
    fn drop(&mut self) {
        if self.valid() {
            unsafe {
                SelectObject(self.0, self.1);
            }
        }
    }
}

/// Fields drop in order. Deselect the bitmap before freeing it and its DC.
pub struct Layer {
    _selected: Selection,
    _bitmap: Object,
    dc: MemoryDc,
}
impl Layer {
    pub fn new(source: HDC, width: i32, height: i32) -> Option<Self> {
        let dc = MemoryDc::new(source);
        if dc.raw() == 0 {
            return None;
        }
        let bitmap = unsafe { Object::from_raw(CreateCompatibleBitmap(source, width, height)) };
        if bitmap.raw() == 0 {
            return None;
        }
        let selected = unsafe { Selection::select(dc.raw(), bitmap.raw()) };
        selected.valid().then_some(Self {
            _selected: selected,
            _bitmap: bitmap,
            dc,
        })
    }
    pub fn raw(&self) -> HDC {
        self.dc.raw()
    }
}

mod bevel;
pub use bevel::bevel;
mod ice;
pub mod light;
mod mist;
pub mod motion;
/// Colour stops, light ribbon, mist and refracted light. Each decoration
/// is anchored to the entire surface, including on owner-drawn menus.
pub type Gradient = (
    &'static [(u16, [u32; 5])],
    Option<[u32; 3]>,
    Option<[u8; 3]>,
    Option<[u8; 3]>,
);

/// Register only a control's own surface when it shares a window-sized
/// gradient with paper, an editor or another intentionally static pane.
pub fn control_band(dc: HDC, bounds: windows_sys::Win32::Foundation::RECT, mesh: Gradient) {
    if let Some(peak) = mesh.2 {
        mist::paint(dc, bounds, peak);
    }
    if let Some(peak) = mesh.3 {
        ice::paint(dc, bounds, peak);
    }
}

/// Cover a rectangle with an opaque print. Crop at the centre so grain
/// stays in proportion on both a horizontal rail and a tall side panel.
pub fn texture(dc: HDC, r: windows_sys::Win32::Foundation::RECT, source: (usize, usize, &[u32])) {
    let (w, h, pixels) = source;
    let (dx, dy) = (r.right - r.left, r.bottom - r.top);
    if dc == 0
        || dx <= 0
        || dy <= 0
        || !(1..=16384).contains(&w)
        || !(1..=16384).contains(&h)
        || pixels.len() != w * h
    {
        return;
    }
    let factor = (w as f64 / dx as f64).min(h as f64 / dy as f64);
    let (w, h) = (w as i32, h as i32);
    let sw = (dx as f64 * factor).round().clamp(1., w as f64) as i32;
    let sh = (dy as f64 * factor).round().clamp(1., h as f64) as i32;
    unsafe {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as _;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
        StretchDIBits(
            dc,
            r.left,
            r.top,
            dx,
            dy,
            (w - sw) / 2,
            (h - sh) / 2,
            sw,
            sh,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        RestoreDC(dc, saved);
    }
}

/// Draw a two-dimensional colour mesh over an entire window. The same
/// rectangle may be translated into child coordinates for transparent labels.
/// Stops are supplied by the caller. A rounded clip preserves the outline.
pub fn gradient(dc: HDC, mut r: windows_sys::Win32::Foundation::RECT, mesh: Gradient, radius: i32) {
    let (stops, light, ..) = mesh;
    if dc == 0 || r.right - r.left < 5 || r.bottom - r.top < 5 || stops.len() < 2 {
        return;
    }
    let vertex = |x, y, rgb: u32| {
        let channel = |shift: u32| (((rgb >> shift) & 255) * 257) as u16;
        TRIVERTEX {
            x,
            y,
            Red: channel(16),
            Green: channel(8),
            Blue: channel(0),
            Alpha: 0xffff,
        }
    };
    unsafe {
        let clip = if radius > 0 {
            r.left += 1;
            r.top += 1;
            r.right -= 1;
            r.bottom -= 1;
            let saved = SaveDC(dc);
            if saved == 0 {
                return;
            }
            let d = (radius - 1).max(1) * 2;
            if BeginPath(dc) == 0
                || RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, d, d) == 0
                || EndPath(dc) == 0
                || SelectClipPath(dc, RGN_AND) == 0
            {
                AbortPath(dc);
                RestoreDC(dc, saved);
                return;
            }
            Some(saved)
        } else {
            None
        };
        let mut vertices = Vec::with_capacity(5 * stops.len());
        let mut triangles = Vec::with_capacity(8 * (stops.len() - 1));
        for (row, &(position, colors)) in stops.iter().enumerate() {
            let y = r.top + ((r.bottom - r.top) * i32::from(position) + 500) / 1000;
            for (col, color) in colors.into_iter().enumerate() {
                let x = r.left + (r.right - r.left) * col as i32 / 4;
                let i = vertices.len() as u32;
                vertices.push(vertex(x, y, color));
                if row > 0 && col > 0 {
                    triangles.push(GRADIENT_TRIANGLE {
                        Vertex1: i - 6,
                        Vertex2: i - 5,
                        Vertex3: i - 1,
                    });
                    triangles.push(GRADIENT_TRIANGLE {
                        Vertex1: i - 5,
                        Vertex2: i,
                        Vertex3: i - 1,
                    });
                }
            }
        }
        GdiGradientFill(
            dc,
            vertices.as_ptr(),
            vertices.len() as u32,
            triangles.as_ptr().cast(),
            triangles.len() as u32,
            GRADIENT_FILL_TRIANGLE,
        );
        if let Some(colors) = light {
            light::paint(dc, r, colors);
        }
        control_band(dc, r, mesh);
        if let Some(saved) = clip {
            RestoreDC(dc, saved);
        }
    }
}

/// Paint only the requested part of the shared surface. Owner-drawn menu
/// callbacks can arrive out of order, sometimes with an unclipped DC.
pub fn gradient_region(
    dc: HDC,
    bounds: windows_sys::Win32::Foundation::RECT,
    clip: windows_sys::Win32::Foundation::RECT,
    stops: Gradient,
) {
    unsafe {
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        if IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom) > 1 {
            gradient(dc, bounds, stops, 0);
        }
        RestoreDC(dc, saved);
    }
}

/// For popup menus the client DC is local to the current submenu. Using
/// these bounds also accounts for native separators and mixed row heights.
pub fn menu_background(dc: HDC, r: windows_sys::Win32::Foundation::RECT, stops: Gradient) {
    unsafe {
        let mut client = zeroed();
        let menu = WindowFromDC(dc);
        if menu != 0
            && windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(menu, &mut client) != 0
        {
            gradient_region(dc, client, r, stops);
        }
    }
}

/// Capture this thread's own paint handlers for an isolated UI test. The
/// destination is a private DIB, never a desktop or another process's DC.
pub fn print_client(h: HWND) -> Option<(Vec<u8>, u32)> {
    use windows_sys::Win32::{
        Foundation::*, System::Threading::GetCurrentThreadId, UI::WindowsAndMessaging::*,
    };
    unsafe {
        if GetWindowThreadProcessId(h, std::ptr::null_mut()) != GetCurrentThreadId() {
            return None;
        }
        let mut r: RECT = zeroed();
        GetClientRect(h, &mut r);
        let (width, height) = (r.right, r.bottom);
        if !(1..=4096).contains(&width) || !(6..=4096).contains(&height) {
            return None;
        }
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mem = MemoryDc::new(0);
        let dc = mem.raw();
        let mut data = std::ptr::null_mut();
        let bmp = Object::from_raw(CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, 0, 0));
        if bmp.raw() == 0 || data.is_null() {
            return None;
        }
        let selection = Selection::select(dc, bmp.raw());
        if !selection.valid() {
            return None;
        }
        let old = SaveDC(dc);
        SendMessageW(h, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
        RestoreDC(dc, old);
        let mut child = GetWindow(h, GW_CHILD);
        while child != 0 {
            // A private window station itself is invisible. Test the child
            // style so visible EDIT controls are still printed there.
            if GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0
                && GetWindowThreadProcessId(child, std::ptr::null_mut()) == GetCurrentThreadId()
            {
                let mut origin = POINT { x: 0, y: 0 };
                MapWindowPoints(child, h, &mut origin, 1);
                let mut area: RECT = zeroed();
                GetClientRect(child, &mut area);
                let old = SaveDC(dc);
                SetViewportOrgEx(dc, origin.x, origin.y, std::ptr::null_mut());
                IntersectClipRect(dc, 0, 0, area.right, area.bottom);
                SendMessageW(
                    child,
                    WM_PRINT,
                    dc as usize,
                    (PRF_CLIENT | PRF_ERASEBKGND) as isize,
                );
                RestoreDC(dc, old);
            }
            child = GetWindow(child, GW_HWNDNEXT);
        }
        GdiFlush();
        let pixels = std::slice::from_raw_parts(data.cast::<u8>(), (width * height * 4) as usize);
        let index = ((width * 5 + width / 2) * 4) as usize;
        let header = u32::from_le_bytes(pixels[index..index + 4].try_into().ok()?) & 0xffffff;
        let mut bytes = b"BM".to_vec();
        bytes.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0]);
        bytes.extend_from_slice(std::slice::from_raw_parts(
            (&info.bmiHeader as *const BITMAPINFOHEADER).cast(),
            40,
        ));
        bytes.extend_from_slice(pixels);
        Some((bytes, header))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_restores_stock_brush_before_owner_drops() {
        let dc = MemoryDc::new(0);
        let brush = Object::solid(0x003366);
        unsafe {
            let old = GetCurrentObject(dc.raw(), OBJ_BRUSH as u32);
            assert_ne!(old, 0);
            {
                let selected = Selection::select(dc.raw(), brush.raw());
                assert!(selected.valid());
                assert_eq!(GetCurrentObject(dc.raw(), OBJ_BRUSH as u32), brush.raw());
            }
            assert_eq!(GetCurrentObject(dc.raw(), OBJ_BRUSH as u32), old);
            let raw = brush.raw();
            drop(brush);
            GdiFlush();
            assert_eq!(GetObjectType(raw), 0);
        }
    }
}
