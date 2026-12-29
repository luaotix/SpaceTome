//! Decoded once per asset. Positions, hit testing and text stay in the live panel.
use super::*;
use std::sync::OnceLock;

struct Image {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}
impl Image {
    fn load(bytes: &'static [u8]) -> Self {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .expect("embedded layout PNG");
        let mut data = vec![0; decoder.output_buffer_size().unwrap()];
        let info = decoder.next_frame(&mut data).expect("layout pixels");
        let channels = info.color_type.samples();
        assert!(matches!(channels, 3 | 4));
        let pixels = data[..info.buffer_size()]
            .chunks_exact(channels)
            .map(|p| u32::from_be_bytes([p.get(3).copied().unwrap_or(255), p[0], p[1], p[2]]))
            .collect();
        Self {
            width: info.width as usize,
            height: info.height as usize,
            pixels,
        }
    }
}
impl Canvas<'_> {
    fn bitmap(&self, b: R, width: usize, height: usize, pixels: &[u32]) {
        assert_eq!(pixels.len(), width * height);
        let t = b.dip(self.d);
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
            info.bmiHeader.biWidth = width as i32;
            info.bmiHeader.biHeight = -(height as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let saved = SaveDC(self.dc);
            SetStretchBltMode(self.dc, HALFTONE);
            SetBrushOrgEx(self.dc, 0, 0, std::ptr::null_mut());
            StretchDIBits(
                self.dc,
                t.left,
                t.top,
                t.right - t.left,
                t.bottom - t.top,
                0,
                0,
                width as i32,
                height as i32,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            RestoreDC(self.dc, saved);
        }
    }
    pub(super) fn background(&self, b: R) {
        static REGULAR: OnceLock<Image> = OnceLock::new();
        static NIGHT: OnceLock<Image> = OnceLock::new();
        if self.p.continuous() {
            // The diagram itself is the detail. Keep a single ground under
            // the projected screens, work-area labels and alignment guides.
            self.fill(r(b.x, b.y, b.w, 1), self.p.line);
            self.fill(r(b.x, b.y + b.h - 1, b.w, 1), self.p.line);
            return;
        }
        self.tile(b, self.p.bar, self.p.line, 12);
        let area = r(b.x + 1, b.y + 1, b.w - 2, b.h - 2);
        let t = area.dip(self.d);
        unsafe {
            let saved = SaveDC(self.dc);
            let radius = self.px(22);
            let clip = Object::from_raw(CreateRoundRectRgn(
                t.left,
                t.top,
                t.right + 1,
                t.bottom + 1,
                radius,
                radius,
            ));
            ExtSelectClipRgn(self.dc, clip.raw(), RGN_AND);
            let img = if self.p.art == space_theme::Art::Aurora {
                NIGHT.get_or_init(|| Image::load(include_bytes!("../aurora.png")))
            } else {
                REGULAR.get_or_init(|| Image::load(include_bytes!("../hills.png")))
            };
            self.bitmap(area, img.width, img.height, &img.pixels);
            if self.p.frosted() {
                self.overlay(area, self.p.blue, 35)
            }
            RestoreDC(self.dc, saved);
        }
    }
    pub(super) fn glyph(&self, b: R, kind: Glyph, ink: u32, paper: u32) {
        static ICONS: OnceLock<Image> = OnceLock::new();
        let image = ICONS.get_or_init(|| Image::load(include_bytes!("../symbols.png")));
        let n = image.height;
        let x = kind as usize * n;
        let mut out = Vec::with_capacity(n * n);
        for row in image.pixels.chunks_exact(image.width) {
            for &pixel in &row[x..x + n] {
                let a = pixel >> 24;
                let source = if kind as usize >= Glyph::Note as usize {
                    pixel
                } else {
                    ink
                };
                let blend = |shift: u32| {
                    ((((source >> shift) & 255) * a + ((paper >> shift) & 255) * (255 - a) + 127)
                        / 255)
                        << shift
                };
                out.push(blend(16) | blend(8) | blend(0));
            }
        }
        self.bitmap(b, n, n, &out)
    }
}
