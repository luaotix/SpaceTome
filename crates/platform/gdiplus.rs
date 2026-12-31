//! GDI+ graphics, drawing tools and paths for a single drawing thread.
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::Graphics::{Gdi::HDC, GdiPlus as gp};

pub struct Startup(usize, std::marker::PhantomData<*mut ()>);
impl Startup {
    /// # Safety
    /// Finish all drawing and drop graphics resources before shutdown.
    pub unsafe fn new() -> Result<Self, String> {
        let mut token = 0;
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..zeroed()
        };
        if gp::GdiplusStartup(&mut token, &input, null_mut()) == gp::Ok {
            Ok(Self(token, std::marker::PhantomData))
        } else {
            Err("无法初始化 GDI+ 绘图组件。".into())
        }
    }
}
impl Drop for Startup {
    fn drop(&mut self) {
        unsafe { gp::GdiplusShutdown(self.0) }
    }
}

pub struct Graphics {
    g: *mut gp::GpGraphics,
    pen: *mut gp::GpPen,
    brush: *mut gp::GpSolidFill,
}
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            if !self.pen.is_null() {
                gp::GdipDeletePen(self.pen);
            }
            if !self.brush.is_null() {
                gp::GdipDeleteBrush(self.brush);
            }
            if !self.g.is_null() {
                gp::GdipDeleteGraphics(self.g);
            }
        }
    }
}
impl Graphics {
    /// Shared window pin. The caller supplies logical coordinates and theme ink.
    pub fn pin(&self, center: (f32, f32), s: f32, size: f32, pinned: bool, ink: u32) {
        let (x, y) = center;
        let color = 0xff000000 | ink;
        // The loose pin leans to the right. An upright, solid head marks a pinned window.
        let (cos, sin) = if pinned { (1., 0.) } else { (0.8, 0.6) };
        let point = |a: f32, b: f32| {
            (
                (x + size * (cos * a - sin * b)) * s,
                (y + size * (sin * a + cos * b)) * s,
            )
        };
        let outline = [
            (-4.5, -8.),
            (4.5, -8.),
            (4.5, -6.5),
            (3.3, -6.),
            (3.8, -0.8),
            (6.4, 1.6),
            (6.4, 2.6),
            (-6.4, 2.6),
            (-6.4, 1.6),
            (-3.8, -0.8),
            (-3.3, -6.),
            (-4.5, -6.5),
        ];
        unsafe {
            let Some(path) = Path::new() else {
                return;
            };
            gp::GdipSetPenWidth(self.pen(), 1.55 * s * size.sqrt());
            gp::GdipSetPenColor(self.pen(), color);
            for pair in outline.windows(2) {
                let (x, y) = point(pair[0].0, pair[0].1);
                let (u, w) = point(pair[1].0, pair[1].1);
                gp::GdipAddPathLine(path.raw(), x, y, u, w);
            }
            gp::GdipClosePathFigure(path.raw());
            if pinned {
                gp::GdipSetSolidFillColor(self.brush(), color);
                gp::GdipFillPath(self.graphics(), self.brush(), path.raw());
            }
            gp::GdipDrawPath(self.graphics(), self.pen(), path.raw());
            let (x, y) = point(0., 2.6);
            let (u, w) = point(0., 9.);
            gp::GdipDrawLine(self.graphics(), self.pen(), x, y, u, w);
        }
    }

    /// # Safety
    /// The DC and GDI+ session must outlive this graphics context.
    pub unsafe fn new(dc: HDC) -> Option<Self> {
        let mut v = Self {
            g: null_mut(),
            pen: null_mut(),
            brush: null_mut(),
        };
        if gp::GdipCreateFromHDC(dc, &mut v.g) != gp::Ok
            || gp::GdipCreatePen1(0, 1.5, gp::UnitWorld, &mut v.pen) != gp::Ok
            || gp::GdipCreateSolidFill(0, &mut v.brush) != gp::Ok
        {
            return None;
        }
        gp::GdipSetSmoothingMode(v.g, gp::SmoothingModeAntiAlias);
        gp::GdipSetPenStartCap(v.pen, gp::LineCapRound);
        gp::GdipSetPenEndCap(v.pen, gp::LineCapRound);
        gp::GdipSetPenLineJoin(v.pen, gp::LineJoinRound);
        Some(v)
    }

    /// Draw an in-memory square symbol with straight alpha. The temporary
    /// bitmap cannot outlive the borrowed pixels or change the caller's mode.
    pub fn symbol(
        &self,
        pixels: &mut [u32],
        side: i32,
        r: windows_sys::Win32::Foundation::RECT,
    ) -> bool {
        if !(1..=4096).contains(&side) || pixels.len() != (side * side) as usize {
            return false;
        }
        self.bitmap(pixels.as_ptr().cast(), side, side, 0x26200a, r)
    }

    /// Paint premultiplied BGRA over the existing background without copying
    /// the buffer or retaining a bitmap across calls.
    pub fn pargb(
        &self,
        pixels: &[u8],
        width: i32,
        height: i32,
        r: windows_sys::Win32::Foundation::RECT,
    ) -> bool {
        if !(1..=16384).contains(&width)
            || !(1..=16384).contains(&height)
            || pixels.len() != width as usize * height as usize * 4
        {
            return false;
        }
        self.bitmap(pixels.as_ptr(), width, height, 0xe200b, r)
    }
    fn bitmap(
        &self,
        pixels: *const u8,
        width: i32,
        height: i32,
        format: i32,
        r: windows_sys::Win32::Foundation::RECT,
    ) -> bool {
        unsafe {
            let mut image = null_mut();
            if gp::GdipCreateBitmapFromScan0(width, height, width * 4, format, pixels, &mut image)
                != gp::Ok
            {
                return false;
            }
            let mut state = 0;
            let mut drawn = false;
            if gp::GdipSaveGraphics(self.g, &mut state) == gp::Ok {
                gp::GdipSetInterpolationMode(self.g, gp::InterpolationModeHighQualityBicubic);
                gp::GdipSetPixelOffsetMode(self.g, gp::PixelOffsetModeHalf);
                drawn = gp::GdipDrawImageRectI(
                    self.g,
                    image.cast(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                ) == gp::Ok;
                gp::GdipRestoreGraphics(self.g, state);
            }
            gp::GdipDisposeImage(image.cast());
            drawn
        }
    }

    pub fn graphics(&self) -> *mut gp::GpGraphics {
        self.g
    }
    pub fn pen(&self) -> *mut gp::GpPen {
        self.pen
    }
    pub fn brush(&self) -> *mut gp::GpSolidFill {
        self.brush
    }
}

pub struct Path(*mut gp::GpPath);
impl Path {
    /// # Safety
    /// The GDI+ session must remain active for the lifetime of this path.
    pub unsafe fn new() -> Option<Self> {
        let mut path = null_mut();
        if gp::GdipCreatePath(gp::FillModeAlternate, &mut path) != gp::Ok {
            return None;
        }
        Some(Self(path))
    }
    pub fn raw(&self) -> *mut gp::GpPath {
        self.0
    }
}
impl Drop for Path {
    fn drop(&mut self) {
        unsafe {
            gp::GdipDeletePath(self.0);
        }
    }
}
