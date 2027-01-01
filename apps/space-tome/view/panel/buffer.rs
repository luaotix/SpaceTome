//! Reuse a top-down 32-bit surface for visible pages. Drawing GDI+ paths on
//! a display bitmap incurs conversions and a new allocation on every hover.
use super::*;
use space_platform::gdi::MemoryDc;

#[derive(Default)]
pub(super) struct Buffer {
    image: Option<Dib>,
}

pub(super) struct Dib {
    // Deselect before releasing the bitmap, then release the memory DC.
    _selected: Selection,
    _bitmap: Object,
    dc: MemoryDc,
    bits: *mut u32,
    pub(super) width: i32,
    pub(super) height: i32,
}
impl Dib {
    pub(super) fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        unsafe {
            let dc = MemoryDc::new(0);
            if dc.raw() == 0 {
                return None;
            }
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut data = std::ptr::null_mut();
            let bitmap = Object::from_raw(CreateDIBSection(
                dc.raw(),
                &info,
                DIB_RGB_COLORS,
                &mut data,
                0,
                0,
            ));
            if bitmap.raw() == 0 || data.is_null() {
                return None;
            }
            let selected = Selection::select(dc.raw(), bitmap.raw());
            selected.valid().then_some(Self {
                _selected: selected,
                _bitmap: bitmap,
                dc,
                width,
                height,
                bits: data.cast(),
            })
        }
    }
    // Only write a newly-created DIB before submitting it to GDI.
    pub(super) fn pixels(w: i32, h: i32, fill: impl FnOnce(&mut [u32])) -> Option<Self> {
        let n = (w as usize).checked_mul(h as usize)?;
        if n > isize::MAX as usize / 4 {
            return None;
        }
        let dib = Self::new(w, h)?;
        unsafe {
            fill(std::slice::from_raw_parts_mut(dib.bits, n));
        }
        Some(dib)
    }
    pub(super) fn raw(&self) -> HDC {
        self.dc.raw()
    }
    pub(super) fn copy(&self, target: HDC, x: i32, y: i32) {
        unsafe {
            BitBlt(
                target,
                x,
                y,
                self.width,
                self.height,
                self.raw(),
                0,
                0,
                SRCCOPY,
            );
        }
    }
    pub(super) fn halftone(&self) {
        unsafe {
            SetStretchBltMode(self.raw(), HALFTONE);
            SetBrushOrgEx(self.raw(), 0, 0, std::ptr::null_mut());
        }
    }
    /// Resample an immutable premultiplied tile for a smaller view.
    /// Only unlabelled object tiles created by pixels() are used here.
    pub(super) fn thumbnail(
        &self,
        renderer: space_platform::gdiplus::TileRenderer<'_>,
        width: i32,
        height: i32,
    ) -> Option<Self> {
        let src = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(
                self.bits.cast::<u8>(),
                self.width as usize * self.height as usize * 4,
            )
        };
        let mut drawn = false;
        let result = Self::pixels(width, height, |out| {
            drawn = renderer.render_tile(
                out,
                width,
                (src, self.width, self.height),
                RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
                0.,
            );
        });
        result.filter(|_| drawn)
    }
    pub(super) fn composite(&self, target: HDC, x: i32, y: i32) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as _,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
        };
        unsafe {
            GdiAlphaBlend(
                target,
                x,
                y,
                self.width,
                self.height,
                self.raw(),
                0,
                0,
                self.width,
                self.height,
                blend,
            );
        }
    }
}

impl Buffer {
    pub(super) fn clear(&mut self) {
        self.image = None;
    }
    #[cfg(test)]
    pub(super) fn snapshot(&self) -> (usize, Vec<u32>) {
        let image = self.image.as_ref().expect("panel painted");
        unsafe {
            GdiFlush();
            let data = std::slice::from_raw_parts(
                image.bits,
                (image.width as usize) * (image.height as usize),
            );
            (image.width as usize, data.to_vec())
        }
    }
    pub(super) unsafe fn draw(
        &mut self,
        h: HWND,
        external: HDC,
        s: f64,
        level: u8,
        draw: impl FnOnce(&Canvas),
    ) {
        if external != 0 {
            space_platform::gdi::motion::report_level(h, level);
        }
        let paint = Paint::begin(h, external);
        let out = paint.raw();
        if out == 0 {
            return;
        }
        let mut size: RECT = zeroed();
        GetClientRect(h, &mut size);
        let (w, height) = (size.right, size.bottom);
        if w <= 0 || height <= 0 {
            return;
        }
        let mut dirty = size;
        if external == 0 {
            let mut clip: RECT = zeroed();
            if GetClipBox(out, &mut clip) > 0 && IntersectRect(&mut dirty, &size, &clip) == 0 {
                return;
            }
        }
        if self
            .image
            .as_ref()
            .is_none_or(|d| d.width < w || d.height < height)
        {
            self.image = Dib::new(w, height);
        }
        let dc = self.image.as_ref().map_or(out, Dib::raw);
        let save = SaveDC(dc);
        if save == 0 {
            return;
        }
        IntersectClipRect(dc, dirty.left, dirty.top, dirty.right, dirty.bottom);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
        let animation = (external == 0 && dc != out)
            .then(|| space_platform::gdi::motion::Frame::begin(h, dc, dirty, level));
        draw(&Canvas::new(dc, s, false));
        drop(animation);
        RestoreDC(dc, save);
        if dc != out {
            BitBlt(
                out,
                dirty.left,
                dirty.top,
                dirty.right - dirty.left,
                dirty.bottom - dirty.top,
                dc,
                dirty.left,
                dirty.top,
                SRCCOPY,
            );
        }
    }
}

thread_local! { static PAGE:RefCell<Buffer>=RefCell::new(Buffer::default()); }

pub(super) unsafe fn page(h: HWND, external: HDC, s: f64) {
    PAGE.with(|page| page.borrow_mut().draw(h, external, s, 0, editor::draw))
}
pub(super) fn release_page() {
    PAGE.with(|page| page.borrow_mut().clear())
}

// One surface per popup. Leave tracking is one-shot, so only register again
// after receiving WM_MOUSELEAVE or after the window has been hidden.
#[derive(Default)]
pub(super) struct PopupFrame {
    buffer: RefCell<Buffer>,
    tracking: Cell<bool>,
}
impl PopupFrame {
    pub(super) unsafe fn track(&self, h: HWND) {
        if !self.tracking.get() {
            self.tracking.set(
                TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                }) != 0,
            );
        }
    }
    pub(super) fn leave(&self) {
        self.tracking.set(false);
    }
    pub(super) fn clear(&self) {
        self.leave();
        if let Ok(mut b) = self.buffer.try_borrow_mut() {
            b.clear();
        }
    }
    pub(super) unsafe fn draw(
        &self,
        h: HWND,
        external: HDC,
        s: f64,
        module: space_theme::Module,
        draw: impl FnOnce(&Canvas),
    ) {
        if let Ok(mut buffer) = self.buffer.try_borrow_mut() {
            buffer.draw(
                h,
                external,
                s,
                crate::view::appearance::resolved(module).rim().level(),
                draw,
            );
        } else {
            let _paint = Paint::begin(h, external);
        }
    }
}
