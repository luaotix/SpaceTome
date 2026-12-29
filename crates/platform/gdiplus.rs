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
        const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x26200a;
        unsafe {
            let mut image = null_mut();
            if gp::GdipCreateBitmapFromScan0(
                side,
                side,
                side * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                pixels.as_mut_ptr().cast(),
                &mut image,
            ) != gp::Ok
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
