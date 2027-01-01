//! Windows picker adapted from JFLib, lib/plat/win_screen.rs.
//! Copyright (c) 2026 Jakob Freund. See LICENSE-MIT and README.md here.
//! Keep ownership on the dispatching thread. No capture in the message loop.
use crate::{
    gdi::{Layer, MemoryDc, Object, Selection, WindowDc},
    window::WindowClass,
};
use std::{
    cell::{OnceCell, RefCell},
    mem::zeroed,
    ptr::null,
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{POINT as Point, RECT as Rect},
        Graphics::{Dwm::DwmFlush, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT},
            WindowsAndMessaging::*,
        },
    },
};
const MAG_CELLS: i32 = 9; // magnifier: source pixels per side
const MAG_GAP: i32 = 24; // px between the pointer and the magnifier (at 96 dpi)

fn screen_metrics() -> (i32, [i32; 4]) {
    // SAFETY: plain metrics.
    unsafe {
        (
            GetSystemMetrics(SM_CMONITORS),
            [
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            ],
        )
    }
}

fn virtual_rect() -> [i32; 4] {
    screen_metrics().1
}

/// a memory DC with a top-down 32-bit DIB section of w x h selected: (dc, bitmap, old, bits)
struct Dib {
    _selected: Selection,
    _bitmap: Object,
    dc: MemoryDc,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Option<Dib> {
        if w <= 0 || h <= 0 || (w as i64) * (h as i64) > isize::MAX as i64 / 4 {
            return None;
        }
        let mut bmi: BITMAPINFO = unsafe { zeroed() };
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: 40,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..unsafe { zeroed() }
        };
        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        // A DIB section exposes the pixel memory, unlike a compatible Layer.
        // Drop the selection before the bitmap and its memory DC.
        unsafe {
            let screen = WindowDc::get(0);
            let dc = MemoryDc::new(screen.raw());
            let bitmap = Object::from_raw(CreateDIBSection(screen.raw(), &bmi, 0, &mut bits, 0, 0));
            if dc.raw() == 0 || bitmap.raw() == 0 || bits.is_null() {
                return None;
            }
            let selected = Selection::select(dc.raw(), bitmap.raw());
            if !selected.valid() {
                return None;
            }
            Some(Dib {
                _selected: selected,
                _bitmap: bitmap,
                dc,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }

    /// copy the desktop rectangle x, y (w x h of the DIB) into it
    fn grab(&mut self, x: i32, y: i32) -> bool {
        // SAFETY: the screen DC (released again) into our memory DC.
        unsafe {
            let screen = WindowDc::get(0);
            let ok = BitBlt(
                self.dc.raw(),
                0,
                0,
                self.w,
                self.h,
                screen.raw(),
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            ) != 0;
            ok && GdiFlush() != 0
        }
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the DIB section holds w * h 32-bit pixels while it lives.
        unsafe { core::slice::from_raw_parts(self.bits, self.w as usize * self.h as usize * 4) }
    }

    /// 0xRRGGBB at x, y (0 outside)
    fn pixel(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return 0;
        }
        let o = (y as usize * self.w as usize + x as usize) * 4;
        let b = self.bytes();
        (b[o + 2] as u32) << 16 | (b[o + 1] as u32) << 8 | b[o] as u32
    }
}

// ---------------------------------------------------------------- the pick overlay

/// Committed host typography for one frozen-screen session.
pub struct Fonts {
    pub ui: String,
    pub digits: String,
    pub body: i32,
    pub secondary: i32,
    pub numbers: i32,
    pub bold: bool,
}
/// Only the readout is themed. The frozen bitmap and contrast grid stay untouched.
/// Components are Win32 COLORREF values.
#[derive(Clone, Copy)]
pub struct Readout {
    /// The host owns number formatting, including grouping for signed positions.
    pub coordinate: fn(i32) -> String,
    pub surface: u32,
    pub wash: Option<crate::gdi::Gradient>,
    pub motion: u8,
    pub text: u32,
    pub muted: u32,
}
pub fn set_readout(next: Readout) {
    if let Some((h, r)) = with_overlay(|o| {
        o.readout = next;
        (o.hwnd, o.mag)
    }) {
        unsafe {
            InvalidateRect(h, &r, 0);
        }
    }
}
struct Overlay {
    readout: Readout,
    fonts: Fonts,
    hwnd: isize,
    dib: Dib,
    /// the virtual desktop's origin (the window's and the picture's top left)
    vx: i32,
    vy: i32,
    /// the pointer (window px) and the magnifier's rectangle drawn last
    px: i32,
    py: i32,
    mag: Rect,
    monitor: Rect,
    scale: i32,
    step: usize,
    wheel: i32,
    format: usize,
    failed: Option<&'static str>,
    target: Target,
    fixture: bool,
    lens: Lens,
}

thread_local! {
    static OV: RefCell<Option<Overlay>> = const { RefCell::new(None) };
    static CLASS: OnceCell<WindowClass> = const { OnceCell::new() };
}

const NAME: *const u16 = w!("SpaceTome.Picker");
#[derive(Clone, Copy)]
pub enum Target {
    Quick {
        copy: fn(u32, usize) -> bool,
        edit: fn(u32),
    },
    // The editor can reclaim focus only if the overlay still owned it
    // when the user completed or explicitly cancelled the operation.
    Editor(fn(Option<u32>, bool)),
}

// Keep callbacks, user32 activation and destruction outside the borrow.
fn with_overlay<T>(f: impl FnOnce(&mut Overlay) -> T) -> Option<T> {
    OV.with(|slot| {
        let mut guard = slot.try_borrow_mut().ok()?;
        Some(f(guard.as_mut()?))
    })
}
fn take_overlay(hwnd: isize) -> Option<Overlay> {
    OV.with(|slot| {
        let mut guard = slot.try_borrow_mut().ok()?;
        (guard.as_ref()?.hwnd == hwnd)
            .then(|| guard.take())
            .flatten()
    })
}

pub fn active() -> bool {
    OV.with(|cell| cell.try_borrow().map_or(true, |slot| slot.is_some()))
}

pub fn cancel() {
    pick_end(None);
}

fn monitor_layout(pt: Point, fixture: bool, fallback: Rect) -> (Rect, i32) {
    unsafe {
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let bounds = if GetMonitorInfoW(monitor, &mut info) != 0 {
            info.rcMonitor
        } else {
            fallback
        };
        let (mut dx, mut dy) = (96, 96);
        if !fixture {
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        (bounds, dx.clamp(96, 480) as i32)
    }
}

pub fn pick_start(
    fixture: bool,
    fonts: Fonts,
    readout: Readout,
    target: Target,
    current: impl Fn() -> bool,
) -> Result<(), String> {
    if active() {
        pick_end(None);
        return Ok(());
    }
    let v = virtual_rect();
    let mut dib = Dib::new(v[2], v[3]).ok_or("取色画面内存不足")?;
    if fixture {
        if !crate::noninteractive_station() {
            return Err("取色测试只能在非交互窗口站运行".into());
        }
        unsafe {
            let brush = Object::solid(0x8e6a23);
            FillRect(
                dib.dc.raw(),
                &Rect {
                    left: 0,
                    top: 0,
                    right: dib.w,
                    bottom: dib.h,
                },
                brush.raw(),
            );
            SetPixel(dib.dc.raw(), 101, 100, 0xb1f200);
            GdiFlush();
        }
    } else {
        unsafe {
            DwmFlush();
        }
        if !dib.grab(v[0], v[1]) {
            return Err("无法读取屏幕画面".into());
        }
    }
    let inst = unsafe { GetModuleHandleW(core::ptr::null()) };

    CLASS.with(|slot| {
        if slot.get().is_none() {
            let wc = WNDCLASSW {
                hInstance: inst,
                lpfnWndProc: Some(pick_proc),
                lpszClassName: NAME,
                hIcon: unsafe { LoadIconW(inst, 3usize as _) },
                hCursor: unsafe { LoadCursorW(0, IDC_CROSS) },
                ..unsafe { zeroed() }
            };
            let owner = unsafe { WindowClass::register(&wc) }.map_err(|_| "取色窗口注册失败")?;
            let _ = slot.set(owner);
        }
        Ok::<(), String>(())
    })?;
    let mut p = Point { x: v[0], y: v[1] };
    if !fixture && unsafe { GetCursorPos(&mut p) } == 0 {
        return Err("无法定位鼠标".into());
    }
    let (monitor, scale) = monitor_layout(
        p,
        fixture,
        Rect {
            left: v[0],
            top: v[1],
            right: v[0] + v[2],
            bottom: v[1] + v[3],
        },
    );
    let mut o = Overlay {
        readout,
        hwnd: 0,
        dib,
        vx: v[0],
        vy: v[1],
        px: p.x - v[0],
        py: p.y - v[1],
        mag: unsafe { zeroed() },
        monitor,
        scale,
        step: 1,
        wheel: 0,
        format: 0,
        failed: None,
        target,
        fixture,
        lens: Lens::new(scale, px(ZOOM[1], scale), &fonts)?,
        fonts,
    };
    o.layout();
    OV.with(|cell| cell.replace(Some(o)));
    let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if fixture { WS_EX_NOACTIVATE } else { 0 };
    let h = unsafe {
        CreateWindowExW(
            ex,
            NAME,
            w!("SpaceColor · 屏幕取色"),
            WS_POPUP,
            v[0],
            v[1],
            v[2],
            v[3],
            0,
            0,
            inst,
            null(),
        )
    };
    if h == 0 {
        OV.take();
        return Err("无法创建取色窗口".into());
    }
    with_overlay(|o| o.hwnd = h);
    unsafe {
        if fixture {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        } else {
            use crate::activation::{self, Focus, Outcome};
            if !current() {
                take_overlay(h);
                DestroyWindow(h);
                return Ok(());
            }
            if activation::present(h, Focus::Control(h), false, || true).outcome != Outcome::Focused
            {
                // Never leave an inert topmost capture over another application.
                if take_overlay(h).is_some() {
                    DestroyWindow(h);
                }
                return Err("屏幕取色未获得键盘焦点，请重新打开。".into());
            }
            SetCursor(LoadCursorW(0, IDC_CROSS));
        }
        UpdateWindow(h);
    }
    Ok(())
}

fn pick_end(color: Option<u32>) {
    let Some((h, format, target)) = with_overlay(|o| (o.hwnd, o.format, o.target)) else {
        return;
    };
    if matches!((target,color), (Target::Quick{copy,..},Some(rgb)) if !copy(rgb,format)) {
        if let Some(mag) = with_overlay(|o| {
            o.failed = Some("复制失败");
            o.mag
        }) {
            unsafe {
                InvalidateRect(h, &mag, 0);
            }
        }
        return;
    }
    let Some(gone) = take_overlay(h) else {
        return;
    };
    let return_focus = gone.fixture || crate::activation::foreground() == h;
    unsafe {
        DestroyWindow(h);
    }
    drop(gone);
    if let Target::Editor(done) = target {
        done(color, return_focus);
    }
}

/// The label in the lens and the text sent to the clipboard must agree.
pub fn value(color: u32, format: usize) -> String {
    match format {
        1 => format!("{color:06X}"),
        2 => format!(
            "rgb({}, {}, {})",
            color >> 16,
            color >> 8 & 255,
            color & 255
        ),
        _ => format!("#{color:06X}"),
    }
}

const ZOOM: [i32; 4] = [15, 18, 22, 26];
fn px(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}

// The only inset outside the grid and readout is for the soft shadow.
struct Card {
    width: i32,
    height: i32,
    inset: i32,
    grid: Rect,
    bar: Rect,
    swatch: Rect,
    readout: Rect,
    split: i32,
}
impl Card {
    fn new(dpi: i32, zoom: i32, fonts: &Fonts) -> Self {
        let inset = px(7, dpi);
        let side = MAG_CELLS * zoom;
        let top = inset;
        let grid = Rect {
            left: inset,
            top,
            right: inset + side,
            bottom: top + side,
        };
        let top = grid.bottom;
        // Reserve space for two baselines independently. Never change
        // the zoom, the grid or the sampled source rectangle for text.
        let title_extra = (fonts.body - 20).max(fonts.numbers - 20).max(0);
        let coordinate_extra = (fonts.secondary - 17).max(0);
        let split = top + px(25 + title_extra, dpi);
        let bar = Rect {
            left: inset,
            top,
            right: inset + side,
            bottom: split + px(21 + coordinate_extra, dpi),
        };
        let small = zoom < px(18, dpi);
        let chip = px(if small { 21 } else { 28 }, dpi);
        let left = inset + px(if small { 6 } else { 10 }, dpi);
        let top = bar.top + (bar.bottom - bar.top - chip) / 2;
        Self {
            width: side + 2 * inset,
            height: bar.bottom + inset,
            split,
            inset,
            grid,
            bar,
            readout: Rect {
                left: left + chip + px(if small { 6 } else { 9 }, dpi),
                right: bar.right - px(5, dpi),
                ..bar
            },
            swatch: Rect {
                left,
                top,
                right: left + chip,
                bottom: top + chip,
            },
        }
    }
}

struct Lens {
    dpi: i32,
    zoom: i32,
    buffer: Layer,
    title: Object,
    error: Object,
    detail: Object,
    coords: Object,
    card: Card,
    shadow: Dib,
    clip: Object,
    edge: Object,
    light_edge: Object,
}
impl Lens {
    fn new(dpi: i32, zoom: i32, fonts: &Fonts) -> Result<Self, String> {
        let card = Card::new(dpi, zoom, fonts);
        let screen = crate::gdi::WindowDc::get(0);
        let buffer = Layer::new(screen.raw(), card.width, card.height).ok_or("放大镜初始化失败")?;
        let font = |height: i32, weight, family| unsafe {
            Object::from_raw(CreateFontW(
                -height, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, family,
            ))
        };
        // Fit once per lens size. Measuring each sample would make the text jump.
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let digits = wide(&fonts.digits);
        let ui = wide(&fonts.ui);
        let fit =
            |samples: &[&str], width: i32, max_height: i32, size: i32, weight, family: &[u16]| {
                let mut height = px(size, dpi);
                loop {
                    let face = font(
                        height,
                        if fonts.bold { 700 } else { weight },
                        family.as_ptr(),
                    );
                    if samples.iter().all(|s| {
                        let (w, h) = unsafe { text_extent(buffer.raw(), &face, s) };
                        w <= width && h <= max_height
                    }) || height <= px(6, dpi)
                    {
                        return face;
                    }
                    height -= 1;
                }
            };
        let available = card.readout.right - card.readout.left;
        let size = (fonts.numbers * 3 / 4).max(13);
        let title_height = card.split - card.bar.top - px(3, dpi);
        let title = fit(
            &["#888888", "#DDDDDD", "#FFFFFF"],
            available,
            title_height,
            size,
            600,
            &digits,
        );
        let error = fit(
            &["复制失败", "打开失败"],
            available,
            title_height,
            (fonts.body * 3 / 4).max(11),
            600,
            &ui,
        );
        let detail = fit(
            &["rgb(255, 255, 255)", "rgb(188, 188, 188)"],
            available,
            title_height,
            size - 2,
            600,
            &digits,
        );
        let coords = fit(
            &["X  -32,768", "Y  -32,768"],
            available / 2 - px(2, dpi),
            card.bar.bottom - px(4, dpi) - card.split,
            (fonts.secondary * 3 / 4).max(10),
            400,
            &digits,
        );
        let g = card.grid;
        let d = px(12, dpi);
        let clip = unsafe {
            Object::from_raw(CreateRoundRectRgn(
                g.left,
                g.top,
                g.right + 1,
                card.bar.bottom + 1,
                d,
                d,
            ))
        };
        let pen = |ink| unsafe { Object::from_raw(CreatePen(PS_SOLID, px(1, dpi), ink)) };
        let edge = pen(0x909090);
        let light_edge = pen(0xd4d4d4);
        if clip.raw() == 0 || edge.raw() == 0 || light_edge.raw() == 0 {
            return Err("放大镜边框初始化失败".into());
        }
        let shadow = Self::shadow(&card, dpi).ok_or("放大镜阴影初始化失败")?;
        Ok(Self {
            dpi,
            zoom,
            buffer,
            card,
            clip,
            edge,
            light_edge,
            shadow,
            title,
            error,
            detail,
            coords,
        })
    }

    // Cache the soft rounded silhouette. Only the outer strips need a falloff.
    fn shadow(card: &Card, dpi: i32) -> Option<Dib> {
        let (w, h, pad) = (card.width, card.height, card.inset);
        let shadow = Dib::new(w, h)?;
        // SAFETY: newly allocated 32-bit DIB, no queued draws or other views.
        let bits =
            unsafe { std::slice::from_raw_parts_mut(shadow.bits.cast::<u32>(), (w * h) as usize) };
        let radius = px(6, dpi) as f32;
        for y in 0..h {
            let dy = ((pad - y).max(y + 1 - h + pad) as f32 + radius).max(0.);
            for x in 0..w {
                let dx = ((pad - x).max(x + 1 - w + pad) as f32 + radius).max(0.);
                if dx == 0. && dy == 0. {
                    bits[(y * w + x) as usize] = 0;
                    continue;
                }
                let distance = (dx * dx + dy * dy).sqrt() - radius;
                let fade = (1. - distance / pad as f32).clamp(0., 1.);
                bits[(y * w + x) as usize] = ((95. * fade * fade) as u32) << 24;
            }
        }
        Some(shadow)
    }
}
impl Overlay {
    fn zoom_by(&mut self, delta: i16) -> bool {
        self.wheel += i32::from(delta);
        let ticks = self.wheel / WHEEL_DELTA as i32;
        self.wheel %= WHEEL_DELTA as i32;
        let next = (self.step as i32 + ticks).clamp(0, ZOOM.len() as i32 - 1) as usize;
        let changed = next != self.step;
        self.step = next;
        changed
    }

    fn layout(&mut self) {
        let pt = self.screen_point();
        unsafe {
            if PtInRect(&self.monitor, pt) == 0 {
                (self.monitor, self.scale) = monitor_layout(
                    pt,
                    self.fixture,
                    Rect {
                        left: self.vx,
                        top: self.vy,
                        right: self.vx + self.dib.w,
                        bottom: self.vy + self.dib.h,
                    },
                );
            }
            let b = self.monitor;
            let zoom = px(ZOOM[self.step], self.scale);
            if zoom != self.lens.zoom || self.lens.dpi != self.scale {
                if let Ok(lens) = Lens::new(self.scale, zoom, &self.fonts) {
                    self.lens = lens;
                }
            }
            self.mag = mag_rect(
                pt.x - b.left,
                pt.y - b.top,
                &self.lens.card,
                b.right - b.left,
                b.bottom - b.top,
                self.scale,
            );
            OffsetRect(&mut self.mag, b.left - self.vx, b.top - self.vy);
        }
    }
}
// the magnifier's rectangle for the pointer at x, y (window px), kept inside w x h
fn mag_rect(x: i32, y: i32, card: &Card, w: i32, h: i32, dpi: i32) -> Rect {
    let side = card.width;
    let gap = px(MAG_GAP, dpi);
    let tall = card.height;
    let mut l = x + gap;
    let mut t = y + gap;
    if l + side > w {
        l = x - gap - side;
    }
    if t + tall > h {
        t = y - gap - tall;
    }
    l = l.clamp(0, (w - side).max(0));
    t = t.clamp(0, (h - tall).max(0));
    Rect {
        left: l,
        top: t,
        right: l + side,
        bottom: t + tall,
    }
}

fn paint(hwnd: isize) {
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        with_overlay(|o| {
            let r = ps.rcPaint;
            let m = o.mag;
            // Copy only exposed desktop pixels and present the lens in one blit.
            let saved = SaveDC(dc);
            if saved != 0 {
                ExcludeClipRect(dc, m.left, m.top, m.right, m.bottom);
            }
            BitBlt(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                o.dib.dc.raw(),
                r.left,
                r.top,
                SRCCOPY,
            );

            if saved != 0 {
                RestoreDC(dc, saved);
            }
            // Keep the captured image immutable. Only the readout bar in
            // the independent lens buffer registers a moving background.
            let level = if o.readout.wash.and_then(|mesh| mesh.2).is_some() {
                o.readout.motion
            } else {
                0
            };
            let decoration = crate::gdi::motion::Frame::at(
                hwnd,
                o.lens.buffer.raw(),
                Rect {
                    left: 0,
                    top: 0,
                    right: m.right - m.left,
                    bottom: m.bottom - m.top,
                },
                level,
                [m.left, m.top],
            );
            draw_lens(o);
            drop(decoration);
            BitBlt(
                dc,
                m.left,
                m.top,
                m.right - m.left,
                m.bottom - m.top,
                o.lens.buffer.raw(),
                0,
                0,
                SRCCOPY,
            );
        });
        EndPaint(hwnd, &ps);
    }
}
/// A fixture never reads a real screen. Only expose the synthetic lens
/// from the private station, excluding the rest of its virtual display.
pub fn synthetic_lens() -> Option<(u32, Vec<u8>)> {
    if !crate::noninteractive_station() {
        return None;
    }
    with_overlay(|o| {
        if !o.fixture {
            return None;
        }
        unsafe {
            draw_lens(o);
            Some((o.dib.pixel(o.px, o.py), lens_bitmap(o)?))
        }
    })
    .flatten()
}
unsafe fn lens_bitmap(o: &Overlay) -> Option<Vec<u8>> {
    let (width, height) = (o.mag.right - o.mag.left, o.mag.bottom - o.mag.top);
    let output = Dib::new(width, height)?;
    BitBlt(
        output.dc.raw(),
        0,
        0,
        width,
        height,
        o.lens.buffer.raw(),
        0,
        0,
        SRCCOPY,
    );
    GdiFlush();
    let mut bmp = b"BM".to_vec();
    for n in [
        54 + width * height * 4,
        0,
        54,
        40,
        width,
        -height,
        0x200001,
        0,
        0,
        0,
        0,
        0,
        0,
    ] {
        bmp.extend(n.to_le_bytes());
    }
    bmp.extend(output.bytes());
    Some(bmp)
}
unsafe fn draw_lens(o: &Overlay) {
    let dc = o.lens.buffer.raw();
    let card = &o.lens.card;
    let (w, h) = (card.width, card.height);
    let g = card.grid;
    let rgb = o.dib.pixel(o.px, o.py);
    let color = ((rgb & 255) << 16) | (rgb & 0xff00) | (rgb >> 16);
    let z = o.lens.zoom;
    let line = px(1, o.lens.dpi);
    let round = px(12, o.lens.dpi);
    let brush = GetStockObject(DC_BRUSH);
    let _brush = Selection::select(dc, brush);
    let _pen = Selection::select(dc, GetStockObject(NULL_PEN));

    // Composite against the frozen screenshot so the corners follow the pointer.
    BitBlt(
        dc,
        0,
        0,
        w,
        h,
        o.dib.dc.raw(),
        o.mag.left,
        o.mag.top,
        SRCCOPY,
    );
    GdiAlphaBlend(
        dc,
        0,
        0,
        w,
        h,
        o.lens.shadow.dc.raw(),
        0,
        0,
        w,
        h,
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        },
    );
    SelectClipRgn(dc, o.lens.clip.raw());
    SetDCBrushColor(dc, o.readout.surface);
    FillRect(dc, &g, brush);
    SetStretchBltMode(dc, COLORONCOLOR);
    let half = MAG_CELLS / 2;

    // Clip the source at desktop edges while keeping the target cell centred.
    let sx = o.px - half;
    let sy = o.py - half;
    let x = sx.max(0);
    let y = sy.max(0);
    let cols = (sx + MAG_CELLS).min(o.dib.w) - x;
    let rows = (sy + MAG_CELLS).min(o.dib.h) - y;
    StretchBlt(
        dc,
        g.left + (x - sx) * z,
        g.top + (y - sy) * z,
        cols * z,
        rows * z,
        o.dib.dc.raw(),
        x,
        y,
        cols,
        rows,
        SRCCOPY,
    );
    // Put lines on the pixel boundaries rather than scaling a raster grid.
    // Lift the grey on mid-tones where the normal stroke would disappear.
    let luma = (299 * (rgb >> 16) + 587 * ((rgb >> 8) & 255) + 114 * (rgb & 255)) / 1000;
    let light = (100..=183).contains(&luma)
        && [rgb >> 16, (rgb >> 8) & 255, rgb & 255]
            .iter()
            .all(|v| v.abs_diff(luma) < 64);
    SetDCBrushColor(dc, if light { 0xd4d4d4 } else { 0x909090 });
    for i in 1..MAG_CELLS {
        let x = g.left + i * z - line / 2;
        let y = g.top + i * z - line / 2;
        FillRect(
            dc,
            &Rect {
                left: x,
                right: x + line,
                ..g
            },
            brush,
        );
        FillRect(
            dc,
            &Rect {
                top: y,
                bottom: y + line,
                ..g
            },
            brush,
        );
    }
    let bar = card.bar;
    SetDCBrushColor(dc, o.readout.surface);
    FillRect(dc, &bar, brush);
    // Never tint the magnified image, sampled cell or the preview swatch.
    if let Some(stops) = o.readout.wash {
        crate::gdi::gradient(dc, bar, stops, 0);
    }
    SelectClipRgn(dc, 0);
    {
        let edge = if light {
            &o.lens.light_edge
        } else {
            &o.lens.edge
        };
        let _edge = Selection::select(dc, edge.raw());
        let _hollow = Selection::select(dc, GetStockObject(HOLLOW_BRUSH));
        RoundRect(dc, g.left, g.top, g.right, bar.bottom, round, round);
    }
    // The white frame straddles the centre cell, with a thin keyline on pale colours.
    let mut c = Rect {
        left: g.left + half * z,
        top: g.top + half * z,
        right: g.left + (half + 1) * z,
        bottom: g.top + (half + 1) * z,
    };
    let ring = px(3, o.lens.dpi);
    InflateRect(&mut c, ring / 2 + 1, ring / 2 + 1);
    SetDCBrushColor(dc, 0x656565);
    FrameRect(dc, &c, brush);
    for _ in 0..ring {
        InflateRect(&mut c, -1, -1);
        FrameRect(dc, &c, GetStockObject(WHITE_BRUSH));
    }

    let chip = card.swatch;
    let diameter = px(7, o.lens.dpi);
    SetDCBrushColor(dc, color);
    {
        // One small, unmagnified sample stays legible even over a busy grid.
        let _edge = Selection::select(dc, GetStockObject(DC_PEN));
        SetDCPenColor(dc, if luma < 90 { 0x978473 } else { color });
        RoundRect(
            dc,
            chip.left,
            chip.top,
            chip.right,
            chip.bottom,
            diameter,
            diameter,
        );
    }
    draw_readout(o, dc, rgb);
}

impl Overlay {
    fn screen_point(&self) -> Point {
        Point {
            x: self.vx + self.px,
            y: self.vy + self.py,
        }
    }
}

unsafe fn text_extent(dc: HDC, font: &Object, sample: &str) -> (i32, i32) {
    let _font = Selection::select(dc, font.raw());
    let text: Vec<u16> = sample.encode_utf16().collect();
    let mut r: Rect = zeroed();
    DrawTextW(
        dc,
        text.as_ptr(),
        text.len() as i32,
        &mut r,
        DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT,
    );
    (r.right - r.left, r.bottom - r.top)
}

unsafe fn draw_readout(o: &Overlay, dc: HDC, rgb: u32) {
    let lens = &o.lens;
    let bar = lens.card.bar;
    let Rect { left, right, .. } = lens.card.readout;
    let mid = lens.card.split;
    SetBkMode(dc, TRANSPARENT as i32);
    let label = |font: &Object, ink, text: &str, mut bounds: Rect| {
        #[cfg(test)]
        assert!(
            {
                let (w, h) = text_extent(dc, font, text);
                w <= bounds.right - bounds.left && h <= bounds.bottom - bounds.top
            },
            "{text} exceeds its column at {} dpi",
            lens.dpi
        );
        let _font = Selection::select(dc, font.raw());
        SetTextColor(dc, ink);
        let text: Vec<u16> = text.encode_utf16().collect();
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as i32,
            &mut bounds,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    };
    let text = if let Some(reason) = o.failed {
        reason.to_string()
    } else {
        value(rgb, o.format)
    };
    let font = if o.failed.is_some() {
        &lens.error
    } else if o.format == 2 {
        &lens.detail
    } else {
        &lens.title
    };
    label(
        font,
        o.readout.text,
        &text,
        Rect {
            left,
            top: bar.top + px(3, lens.dpi),
            right,
            bottom: mid,
        },
    );
    // Keep the axes stationary when a coordinate gains a digit or crosses zero.
    let point = o.screen_point();
    let split = (left + right) / 2;
    for (axis, n, x, end) in [('X', point.x, left, split), ('Y', point.y, split, right)] {
        label(
            &lens.coords,
            o.readout.muted,
            &format!("{axis}  {}", (o.readout.coordinate)(n)),
            Rect {
                left: x,
                top: mid,
                right: end,
                bottom: bar.bottom - px(4, lens.dpi),
            },
        );
    }
}
// the pointer moved to x, y (window px): the old and new magnifier repainted
fn moved(hwnd: isize, x: i32, y: i32) {
    let Some((old, new)) = with_overlay(|o| {
        o.px = x.clamp(0, o.dib.w - 1);
        o.py = y.clamp(0, o.dib.h - 1);
        let old = o.mag;
        o.layout();
        (old, o.mag)
    }) else {
        return;
    };
    // SAFETY: our window; InvalidateRect only marks (WM_PAINT comes later).
    unsafe {
        InvalidateRect(hwnd, &old, 0);
        InvalidateRect(hwnd, &new, 0);
    }
}

// the colour under the pointer
fn current() -> Option<u32> {
    with_overlay(|o| o.dib.pixel(o.px, o.py))
}

unsafe extern "system" fn pick_proc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR => {
            // SAFETY: a system cursor.
            unsafe { SetCursor(LoadCursorW(0, IDC_CROSS)) };
            return 1;
        }
        WM_MOUSEMOVE => {
            moved(
                hwnd,
                (lp & 0xFFFF) as i16 as i32,
                ((lp >> 16) & 0xFFFF) as i16 as i32,
            );
            return 0;
        }
        WM_LBUTTONDOWN => {
            moved(
                hwnd,
                (lp & 0xFFFF) as i16 as i32,
                ((lp >> 16) & 0xFFFF) as i16 as i32,
            );
            if let Some(c) = current() {
                pick_end(Some(c));
            }
            return 0;
        }
        WM_CLOSE | WM_RBUTTONDOWN | WM_DISPLAYCHANGE | WM_CANCELMODE => {
            pick_end(None);
            return 0;
        }
        WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            return 0;
        }
        WM_MOUSEWHEEL | WM_KEYDOWN if msg == WM_MOUSEWHEEL || wp == 9 => {
            if let Some((x, y)) = with_overlay(|o| {
                if msg == WM_MOUSEWHEEL {
                    if !o.zoom_by((wp >> 16) as i16) {
                        return None;
                    }
                } else {
                    o.format = (o.format + 1) % 3;
                }
                o.failed = None;
                Some((o.px, o.py))
            })
            .flatten()
            {
                moved(hwnd, x, y);
            }
            return 0;
        }
        WM_KEYDOWN => {
            // SAFETY: the key state of this thread's input.
            let step = if unsafe { GetKeyState(VK_SHIFT as i32) } < 0 {
                10
            } else {
                1
            };
            let (dx, dy) = match wp {
                0x25 => (-step, 0),
                0x27 => (step, 0),
                0x26 => (0, -step),
                0x28 => (0, step),
                _ => (0, 0),
            };
            if dx | dy != 0 {
                if let Some((x, y, vx, vy, fixture)) =
                    with_overlay(|o| (o.px + dx, o.py + dy, o.vx, o.vy, o.fixture))
                {
                    let pt = Point {
                        x: x + vx,
                        y: y + vy,
                    };
                    if fixture
                        || (MonitorFromPoint(pt, MONITOR_DEFAULTTONULL) != 0
                            && SetCursorPos(pt.x, pt.y) != 0)
                    {
                        moved(hwnd, x, y);
                    }
                }
            } else if wp == 0x45 && lp & (1 << 30) == 0 {
                // E opens the editor with this exact pixel, without a clipboard round trip.
                if let Some((target, rgb)) = with_overlay(|o| (o.target, o.dib.pixel(o.px, o.py))) {
                    match target {
                        Target::Editor(_) => pick_end(Some(rgb)),
                        Target::Quick { edit, .. } => {
                            pick_end(None);
                            edit(rgb);
                        }
                    }
                }
            } else if wp == 0x1B {
                pick_end(None);
            } else if wp == 0x0D {
                if let Some(c) = current() {
                    pick_end(Some(c));
                }
            }
            return 0;
        }
        WM_DESTROY => {
            // closed from outside (Alt+F4, the system): the pick ends as cancelled -- it stayed
            // open for good and every later pick_start was refused.  pick_end took the overlay
            // before it destroyed the window, so this finds none then
            let gone = take_overlay(hwnd);
            if let Some(Target::Editor(done)) = gone.map(|o| o.target) {
                done(None, false);
            }
        }
        _ => {}
    }
    // SAFETY: the default handling of every other message.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

#[cfg(test)]
mod tests;
