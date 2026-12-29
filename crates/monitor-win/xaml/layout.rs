use super::*;
use contract::*;
use std::cell::RefCell;
use std::ptr::null;
const TIMER: usize = 17;
const MESSAGE: Hwnd = -3;
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
struct WndClass {
    style: u32,
    proc: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cls_extra: i32,
    extra: i32,
    module: isize,
    icon: isize,
    cursor: isize,
    background: isize,
    menu: *const u16,
    name: *const u16,
}
#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: &WndClass) -> u16;
    fn CreateWindowExW(
        ex: u32,
        c: *const u16,
        n: *const u16,
        s: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: isize,
        instance: isize,
        data: Obj,
    ) -> Hwnd;
    fn DefWindowProcW(h: Hwnd, m: u32, wp: usize, lp: isize) -> isize;
    fn SetTimer(h: Hwnd, id: usize, t: u32, cb: Obj) -> usize;
    fn KillTimer(h: Hwnd, id: usize) -> i32;
    fn GetPropW(h: Hwnd, n: *const u16) -> isize;
    fn RemovePropW(h: Hwnd, n: *const u16) -> isize;
    fn SetPropW(h: Hwnd, n: *const u16, val: isize) -> i32;
    fn GetDpiForWindow(h: Hwnd) -> u32;
    fn GetWindowRect(h: Hwnd, r: *mut Rect) -> i32;
    fn GetSystemMetrics(k: i32) -> i32;
    fn IsWindowVisible(h: Hwnd) -> i32;
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Thickness {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}
impl Thickness {
    fn close(&self, o: Self) -> bool {
        (self.left - o.left).abs() < 0.02
            && (self.top - o.top).abs() < 0.02
            && (self.right - o.right).abs() < 0.02
            && (self.bottom - o.bottom).abs() < 0.02
    }
    fn requested(mut self, px: i32, dpi: u32) -> Self {
        let amount = px as f64 * 96. / dpi as f64;
        self.top += amount;
        self
    }
}
impl Com {
    unsafe fn margin(&self) -> Option<Thickness> {
        let get: unsafe extern "system" fn(Obj, *mut Thickness) -> Hr = slot(self.0, 31);
        let mut v = Thickness::default();
        (get(self.0, &mut v) >= 0).then_some(v)
    }
    unsafe fn set(&self, v: Thickness) -> bool {
        let set: unsafe extern "system" fn(Obj, Thickness) -> Hr = slot(self.0, 32);
        set(self.0, v) >= 0
    }
    unsafe fn size(&self, idx: usize) -> i32 {
        let get: unsafe extern "system" fn(Obj, *mut f64) -> Hr = slot(self.0, idx);
        let mut v = 0.;
        if get(self.0, &mut v) < 0 {
            0
        } else {
            v.round() as i32
        }
    }
}
unsafe fn matches_text(s: *const u16, a: &[u8]) -> bool {
    if s.is_null() {
        return false;
    }
    for (i, x) in a.iter().enumerate() {
        if *s.add(i) != *x as u16 {
            return false;
        }
    }
    *s.add(a.len()) == 0
}
pub(super) unsafe fn target(name: *const u16) -> bool {
    matches_text(name, b"SystemTrayFrameGrid")
}
pub(super) unsafe fn grid(k: *const u16) -> bool {
    k.is_null() || matches_text(k, b"Windows.UI.Xaml.Controls.Grid") || matches_text(k, b"Grid")
}
#[derive(Default)]
struct Layout {
    link: Hwnd,
    target: Option<Com>,
    changed: Option<(Thickness, Thickness)>,
    blocked: Option<isize>,
    retry: recovery::Retry,
}
thread_local! {static CONTEXT: RefCell<Layout> = RefCell::new(Layout::default());}
// Publish a control point on the taskbar thread even before its tray grid
// materializes. A later lease can then retry discovery without another attach.
pub(super) unsafe fn bind() {
    let _ = CONTEXT.try_with(|cell| {
        let Ok(mut ctx) = cell.try_borrow_mut() else {
            return;
        };
        if ctx.link == 0 {
            let module = MODULE.load(Ordering::Acquire);
            let wc = WndClass {
                style: 0,
                proc: window_proc,
                cls_extra: 0,
                extra: 0,
                module,
                icon: 0,
                cursor: 0,
                background: 0,
                menu: null(),
                name: LINK.as_ptr(),
            };
            if RegisterClassW(&wc) == 0 && GetLastError() != 1410 {
                // ERROR_CLASS_ALREADY_EXISTS
                return;
            }
            ctx.link = CreateWindowExW(
                0,
                LINK.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                MESSAGE,
                0,
                module,
                null_mut(),
            );
            if ctx.link != 0 {
                SetPropW(ctx.link, REVISION.as_ptr(), revision());
            }
        }
    });
}
pub(super) unsafe fn remember(weak: Com) {
    let _ = CONTEXT.try_with(|cell| {
        let Ok(mut ctx) = cell.try_borrow_mut() else {
            return;
        };
        if ctx.link != 0 && ctx.target.is_none() {
            ctx.target = Some(weak);
            ctx.retry.reset();
            SEARCH.found(recovery::TRAY);
        }
    });
}
unsafe fn right_dpi() -> Option<u32> {
    let (bar, tid) = primary()?;
    let mut r = Rect::default();
    let dpi = GetDpiForWindow(bar);
    if tid != GetCurrentThreadId()
        || IsWindowVisible(bar) == 0
        || GetWindowRect(bar, &mut r) == 0
        || r.height() < 600
        || r.height() <= r.right - r.left
        || (r.right - GetSystemMetrics(0)).abs() > 2
        || !(96..=480).contains(&dpi)
    {
        None
    } else {
        Some(dpi)
    }
}
impl Rect {
    fn height(self) -> i32 {
        self.bottom - self.top
    }
}
impl Layout {
    unsafe fn restore(&mut self) -> bool {
        let Some((orig, last)) = self.changed else {
            return true;
        };
        if let Some(fe) = self.target.as_ref().and_then(|v| v.resolve()) {
            let Some(now) = fe.margin() else { return false };
            // A different style owner may have replaced this value.
            if now.close(last) && !fe.set(orig) {
                return false;
            }
        }
        self.changed = None;
        true
    }
    unsafe fn tick(&mut self) {
        let h = self.link;
        let client = FindWindowExW(MESSAGE, 0, CONTROL.as_ptr(), null());
        let alive = client != 0
            && GetTickCount().wrapping_sub(GetPropW(client, BEAT.as_ptr()) as u32) < LEASE;
        let gap = if alive {
            GetPropW(client, GAP.as_ptr())
        } else {
            0
        };
        let dpi = right_dpi();
        let mut ack = -1;
        if !alive || gap == 0 || !(1..=MAX as isize).contains(&gap) || dpi.is_none() {
            if !self.restore() {
                return;
            }
            self.blocked = None;
            self.retry.reset();
            ack = 0;
            KillTimer(h, TIMER);
        } else if self.blocked.is_none() {
            if let Some(fe) = self
                .target
                .as_ref()
                .and_then(|v| v.resolve())
                .filter(|fe| fe.loaded())
            {
                let Some(now) = fe.margin() else { return };
                if fe.size(13) > 0 && fe.size(14) > 0 {
                    let (base, last) = self.changed.unwrap_or((now, now));
                    let next = base.requested(gap as i32, dpi.unwrap_or(96));
                    if !now.close(last) {
                        self.blocked = Some(MARGIN_CHANGED);
                    } else if now.close(next) || fe.set(next) {
                        self.changed = Some((base, next));
                        ack = gap;
                    } else {
                        self.blocked = Some(MARGIN_REFUSED);
                    }
                }
            } else {
                // The old grid was destroyed. Its original margin must never
                // be applied to the fresh grid. Only a live lease can rescan.
                if !self.restore() {
                    return;
                }
                self.target = None;
                self.retry.missing(|| rediscover(recovery::TRAY));
                ack = LOOKING;
            }
        }
        // A setter above may have pumped WM_DESTROY.
        if GetPropW(h, REVISION.as_ptr()) != revision() {
            return;
        }
        SetPropW(h, APPLIED.as_ptr(), self.blocked.unwrap_or(ack));
        SetPropW(h, PING.as_ptr(), GetTickCount() as isize);
    }
}
unsafe extern "system" fn window_proc(h: Hwnd, m: u32, wp: usize, lp: isize) -> isize {
    // Run cleanup on the owning UI thread while its apartment is alive.
    // A COM property setter can pump messages inside tick().
    thread_local! {static DESTROYING: std::cell::Cell<Hwnd> = const { std::cell::Cell::new(0) };}
    if m == 0x02 || m == 0x82 {
        // WM_DESTROY / WM_NCDESTROY
        KillTimer(h, TIMER);
        for key in [REVISION.as_ptr(), APPLIED.as_ptr(), PING.as_ptr()] {
            RemovePropW(h, key);
        }
        let _ = CONTEXT.try_with(|cell| {
            if let Ok(mut ctx) = cell.try_borrow_mut() {
                if ctx.link == h {
                    let mut retired = std::mem::take(&mut *ctx);
                    retired.restore();
                }
            } else {
                let _ = DESTROYING.try_with(|pending| pending.set(h));
            }
        });
    }
    if m == START || (m == 0x113 && wp == TIMER) {
        let _ = CONTEXT.try_with(|cell| {
            let Ok(mut ctx) = cell.try_borrow_mut() else {
                return;
            };
            if ctx.link != h {
                return;
            }
            if m == START && SetTimer(h, TIMER, CHECK_MS, null_mut()) == 0 {
                return;
            }
            ctx.tick();
            if DESTROYING
                .try_with(|pending| pending.replace(0) == h)
                .unwrap_or(false)
            {
                let mut retired = std::mem::take(&mut *ctx);
                retired.restore();
            }
        });
        return 0;
    }
    DefWindowProcW(h, m, wp, lp)
}
