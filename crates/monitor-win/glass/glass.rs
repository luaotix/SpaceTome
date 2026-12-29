use super::glass_contract::*;
use super::*;
use std::cell::RefCell;
use std::ptr::null;
const TIMER: usize = 17;
const MESSAGE: Hwnd = -3;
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

// WinRT interfaces from Windows.UI.Xaml.winmd. Keep every XAML object on
// its owning thread. Keep the two shape references only for the active session.
const SHAPE: Guid = guid(0x786f2b75_9aa0_454d_ae06_a2466e37c832);
const BRUSH: Guid = guid(0x8806a321_1e06_422c_a1cc_01696559e021);
const SOLID: Guid = guid(0x9d850850_66f3_48df_9a8f_824bd5e070af);
const ACRYLIC: Guid = guid(0x79bbcf4e_cd66_4f1b_a8b6_cd6d2977c18d);
const HELPER: Guid = guid(0xe75758c4_d25d_4b1d_971f_596f17f12baa);
const DEPENDENCY: Guid = guid(0x5c526665_f60e_4912_af59_5fe0680f089d);
#[link(name = "combase", kind = "raw-dylib")]
extern "system" {
    fn WindowsCreateString(p: *const u16, size: u32, out: *mut Obj) -> Hr;
    fn RoActivateInstance(name: Obj, out: *mut Obj) -> Hr;
    fn RoGetActivationFactory(name: Obj, id: &Guid, out: *mut Obj) -> Hr;
}
unsafe fn runtime(name: &str, factory: Option<&Guid>) -> Option<Com> {
    let text: Vec<_> = name.encode_utf16().collect();
    let mut key = null_mut();
    if WindowsCreateString(text.as_ptr(), text.len() as u32, &mut key) < 0 {
        return None;
    }
    let mut out = null_mut();
    let hr = match factory {
        Some(iid) => RoGetActivationFactory(key, iid, &mut out),
        None => RoActivateInstance(key, &mut out),
    };
    WindowsDeleteString(key);
    #[cfg(test)]
    if hr < 0 {
        eprintln!("activate {name}: {hr:08x}");
    }
    Com::take(hr, out)
}
impl Com {
    unsafe fn read(&self, index: usize) -> Option<Com> {
        let get: unsafe extern "system" fn(Obj, *mut Obj) -> Hr = slot(self.0, index);
        let mut out = null_mut();
        let hr = get(self.0, &mut out);
        #[cfg(test)]
        if hr < 0 {
            eprintln!("read {index}: {hr:08x}");
        }
        Com::take(hr, out)
    }
    unsafe fn same(&self, other: &Com) -> bool {
        match (
            Self::query(self.0, &UNKNOWN),
            Self::query(other.0, &UNKNOWN),
        ) {
            (Some(a), Some(b)) => a.0 == b.0,
            _ => false,
        }
    }
    unsafe fn set_fill(&self, brush: &Com) -> bool {
        let put: unsafe extern "system" fn(Obj, Obj) -> Hr = slot(self.0, 7);
        put(self.0, brush.0) >= 0
    }
    unsafe fn name_is(&self, ident: &[u8]) -> bool {
        let get: unsafe extern "system" fn(Obj, *mut Obj) -> Hr = slot(self.0, 33);
        let mut name = null_mut();
        if get(self.0, &mut name) < 0 {
            return false;
        }
        let hit = matches_text(WindowsGetStringRawBuffer(name, null_mut()), ident);
        WindowsDeleteString(name);
        hit
    }
}
pub(super) unsafe fn is_frame(kind: *const u16, name: *const u16) -> bool {
    matches_text(kind, b"Taskbar.TaskbarFrame")
        || matches_text(kind, b"TaskbarFrame")
        || matches_text(name, b"TaskbarFrame")
}
// Only walk children of the taskbar frame. A same-named rectangle elsewhere
// in the shell is never a candidate. Limit work even on a new shell build.
unsafe fn locate(root: &Com) -> Option<[Com; 2]> {
    let helper = runtime("Windows.UI.Xaml.Media.VisualTreeHelper", Some(&HELPER))?;
    let child: unsafe extern "system" fn(Obj, Obj, i32, *mut Obj) -> Hr = slot(helper.0, 10);
    let count: unsafe extern "system" fn(Obj, Obj, *mut i32) -> Hr = slot(helper.0, 11);
    let mut queue = std::collections::VecDeque::from([Com::query(root.0, &DEPENDENCY)?]);
    let mut found: [Option<Com>; 2] = [None, None];
    let mut remaining = 512;
    while let Some(node) = queue.pop_front() {
        let mut n = 0;
        if count(helper.0, node.0, &mut n) < 0 {
            continue;
        }
        for i in 0..n.min(remaining) {
            remaining -= 1;
            let mut out = null_mut();
            let Some(obj) = Com::take(child(helper.0, node.0, i, &mut out), out) else {
                continue;
            };
            if let Some(fe) = Com::query(obj.0, &FRAMEWORK) {
                let index = if fe.name_is(b"BackgroundFill") {
                    Some(0)
                } else if fe.name_is(b"BackgroundStroke") {
                    Some(1)
                } else {
                    None
                };
                if let Some(idx) = index {
                    if Com::query(obj.0, &SHAPE).is_some() {
                        found[idx] = Some(fe);
                        if found.iter().all(Option::is_some) {
                            let [a, b] = found;
                            return Some([a?, b?]);
                        }
                    }
                }
            }
            queue.push_back(obj);
        }
    }
    None
}
pub(super) unsafe fn candidate(item: &Com) {
    let Some([background, line]) = locate(item) else {
        return;
    };
    let (Some(background), Some(line)) = (background.weak(), line.weak()) else {
        return;
    };
    let _ = CONTEXT.try_with(|cell| {
        let Ok(mut ctx) = cell.try_borrow_mut() else {
            return;
        };
        if ctx.link != 0 && !ctx.parts.iter().any(|p| p.changed.is_some()) {
            // Discovery can finish before the host has created its control
            // window. Only START owns the lease timer.
            ctx.parts[0].target = Some(background);
            ctx.parts[1].target = Some(line);
            SEARCH.found(recovery::BACKGROUND);
            ctx.retry.reset();
        }
    });
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum Paint {
    Original,
    Clear,
    Mint,
    Search,
}
fn paints(mode: isize) -> [Paint; 2] {
    use Paint::*;
    match mode {
        1 => [Clear, Clear],
        2 => [Mint, Clear],
        3 => [Search, Original],
        4 => [Clear, Original],
        _ => [Original, Original],
    }
}
unsafe fn brush(paint: Paint) -> Option<Com> {
    // Windows.UI.Color is a four byte struct in A,R,G,B memory order.
    let (object, index, color) = match paint {
        Paint::Original => return None,
        Paint::Clear => {
            let obj = runtime("Windows.UI.Xaml.Media.SolidColorBrush", None)?;
            (Com::query(obj.0, &SOLID)?, 7, 0u32)
        }
        Paint::Mint | Paint::Search => {
            let factory = runtime(
                "Windows.UI.Xaml.Media.AcrylicBrush",
                Some(&guid(0x81a32568_f6cc_4013_8363_928ae23b7a61)),
            )?;
            let create: unsafe extern "system" fn(Obj, Obj, *mut Obj, *mut Obj) -> Hr =
                slot(factory.0, 6);
            let (mut inner, mut instance) = (null_mut(), null_mut());
            let hr = create(factory.0, null_mut(), &mut inner, &mut instance);
            let _inner = Com::take(hr, inner);
            let obj = Com::take(hr, instance)?;
            let acrylic = Com::query(obj.0, &ACRYLIC)?;
            let source: unsafe extern "system" fn(Obj, i32) -> Hr = slot(acrylic.0, 7);
            if source(acrylic.0, 0) < 0 {
                return None;
            }
            let tint = if paint == Paint::Mint {
                u32::from_ne_bytes([0xb5, 0x8d, 0xe2, 0xdb])
            } else {
                0
            };
            (acrylic, 9, tint)
        }
    };
    let put: unsafe extern "system" fn(Obj, u32) -> Hr = slot(object.0, index);
    if put(object.0, color) < 0 {
        return None;
    }
    Com::query(object.0, &BRUSH)
}
#[derive(Default)]
struct Part {
    target: Option<Com>,
    changed: Option<(Com, Com, Paint)>,
}
impl Part {
    unsafe fn loaded(&self) -> bool {
        self.target
            .as_ref()
            .and_then(|v| v.resolve())
            .is_some_and(|fe| fe.loaded())
    }
    unsafe fn shape(&self) -> Option<Com> {
        let fe = self.target.as_ref()?.resolve()?;
        Com::query(fe.0, &SHAPE)
    }
    unsafe fn restore(&mut self) -> bool {
        if let Some((orig, last, _)) = &self.changed {
            if let Some(shape) = self.shape() {
                if let Some(now) = shape.read(6) {
                    if now.same(last) && !shape.set_fill(orig) {
                        return false;
                    }
                }
            }
            self.changed = None;
        }
        true
    }
    unsafe fn apply(&mut self, paint: Paint) -> bool {
        if paint == Paint::Original {
            return self.restore();
        }
        let Some(shape) = self.shape() else {
            return false;
        };
        let Some(now) = shape.read(6) else {
            return false;
        };
        if let Some((_, last, old)) = &self.changed {
            if !now.same(last) {
                return false;
            }
            if *old == paint {
                return true;
            }
        }
        let Some(next) = brush(paint) else {
            return false;
        };
        if !shape.set_fill(&next) {
            return false;
        }
        let orig = self.changed.take().map_or(now, |v| v.0);
        let confirmed = shape.read(6).is_some_and(|v| v.same(&next));
        self.changed = Some((orig, next, paint));
        confirmed
    }
}
#[derive(Default)]
struct Session {
    link: Hwnd,

    parts: [Part; 2],
    retry: recovery::Retry,
    blocked: bool,
}
thread_local! {static CONTEXT:RefCell<Session>=RefCell::new(Session::default());}
fn active(age: u32, mode: isize) -> bool {
    age < LEASE && (1..=5).contains(&mode)
}
impl Session {
    unsafe fn restore(&mut self) -> bool {
        self.parts[0].restore() & self.parts[1].restore()
    }
    unsafe fn tick(&mut self) {
        let h = self.link;
        let client = FindWindowExW(MESSAGE, 0, CONTROL.as_ptr(), null());
        let mode = GetPropW(client, MODE.as_ptr());
        let age = GetTickCount().wrapping_sub(GetPropW(client, BEAT.as_ptr()) as u32);
        let valid = client != 0
            && active(age, mode)
            && primary().map(|x| x.1) == Some(GetCurrentThreadId());
        let value = self.transition(if valid { mode } else { 0 });
        if value == 0 {
            KillTimer(h, TIMER);
        }
        // A setter above may have pumped WM_DESTROY.
        if GetPropW(h, REVISION.as_ptr()) != revision() {
            return;
        }
        SetPropW(h, APPLIED.as_ptr(), value);
        SetPropW(h, PING.as_ptr(), GetTickCount() as isize);
    }
    unsafe fn transition(&mut self, mode: isize) -> isize {
        if mode == 0 {
            if !self.restore() {
                return -2;
            }
            self.blocked = false;
            self.retry.reset();
            // Keep only weak references across an original-colour scene.
            0
        } else if self.parts.iter().any(|p| !p.loaded()) {
            // An expired target cannot be restored. Never transfer original
            // brushes (or a previous conflict) to a replacement tree.
            if !self.restore() {
                return -2;
            }
            self.parts = Default::default();
            self.blocked = false;
            self.retry.missing(|| rediscover(recovery::BACKGROUND));
            -1
        } else if self.blocked {
            -2
        } else {
            let desired = paints(mode);
            if self.parts[0].apply(desired[0]) && self.parts[1].apply(desired[1]) {
                mode
            } else {
                self.blocked = true;
                self.restore();
                -2
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rules() {
        use Paint::*;
        assert_eq!(paints(1), [Clear, Clear]);
        assert_eq!(paints(2), [Mint, Clear]);
        assert_eq!(paints(3), [Search, Original]);
        assert_eq!(paints(4), [Clear, Original]);
        assert_eq!(paints(5), [Original, Original]);
        assert!(!active(0, 0) && !active(0, 6) && !active(1800, 1) && active(1799, 2));
    }
    unsafe fn pump() {
        #[link(name = "user32")]
        extern "system" {
            fn PeekMessageW(msg: *mut usize, w: Hwnd, low: u32, high: u32, flags: u32) -> i32;
            fn DispatchMessageW(msg: *const usize) -> isize;
        }
        let mut msg = [0usize; 8];
        while PeekMessageW(msg.as_mut_ptr(), 0, 0, 0, 1) != 0 {
            DispatchMessageW(msg.as_ptr());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    #[test]
    fn local_xaml() {
        // A real XAML shape in this test process. No diagnostics or Explorer.
        unsafe {
            assert!(RoInitialize(0) >= 0);
            let _apt = Apartment;
            let factory = runtime(
                "Windows.UI.Xaml.Hosting.WindowsXamlManager",
                Some(&guid(0x28258a12_7d82_505b_b210_712b04a58882)),
            )
            .expect("XAML factory");
            let _manager = factory.read(6).expect("XAML manager");
            let reader = runtime(
                "Windows.UI.Xaml.Markup.XamlReader",
                Some(&guid(0x9891c6bd_534f_4955_b85a_8a8dc0dca602)),
            )
            .unwrap();
            let xml:Vec<_>=r#"<Grid xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Name="TaskbarFrame"><Grid><Rectangle Name="BackgroundFill" Fill="Red"/><Rectangle Name="BackgroundStroke" Fill="Green"/></Grid></Grid>"#.encode_utf16().collect();
            let mut key = null_mut();
            assert!(WindowsCreateString(xml.as_ptr(), xml.len() as u32, &mut key) >= 0);
            let load: unsafe extern "system" fn(Obj, Obj, *mut Obj) -> Hr = slot(reader.0, 6);
            let mut out = null_mut();
            let root = Com::take(load(reader.0, key, &mut out), out).unwrap();
            WindowsDeleteString(key);
            let hwnd = CreateWindowExW(
                0,
                glass_contract::w(b"STATIC\0").as_ptr(),
                null(),
                0,
                0,
                0,
                128,
                128,
                0,
                0,
                0,
                null_mut(),
            );
            assert!(hwnd != 0);
            let host = runtime("Windows.UI.Xaml.Hosting.DesktopWindowXamlSource", None).unwrap();
            let native = Com::query(host.0, &guid(0x3cbcf1bf_2f76_4e9c_96ab_e84b37972554)).unwrap();
            let attach: unsafe extern "system" fn(Obj, Hwnd) -> Hr = slot(native.0, 3);
            assert!(attach(native.0, hwnd) >= 0);
            let source = Com::query(host.0, &guid(0xd585bfe1_00ff_51be_ba1d_a1329956ea0a)).unwrap();
            let ui = Com::query(root.0, &guid(0x676d0be9_b65c_41c6_ba40_58cf87f201c1)).unwrap();
            let set: unsafe extern "system" fn(Obj, Obj) -> Hr = slot(source.0, 7);
            assert!(set(source.0, ui.0) >= 0);
            let [fill, line] = locate(&root).expect("both named shapes");
            let obj = fill;
            assert!(obj.name_is(b"BackgroundFill"));
            assert!(line.name_is(b"BackgroundStroke"));
            let mut edge = Part {
                target: line.weak(),
                changed: None,
            };
            for _ in 0..100 {
                if edge.loaded() {
                    break;
                }
                pump();
            }
            assert!(edge.loaded());
            let base = edge.shape().unwrap().read(6).unwrap();
            assert!(edge.apply(Paint::Clear));
            assert!(edge.restore());
            assert!(edge.shape().unwrap().read(6).unwrap().same(&base));
            let shape = Com::query(obj.0, &SHAPE).unwrap();
            let original = brush(Paint::Clear).expect("solid");
            assert!(shape.set_fill(&original));
            let mut part = Part {
                target: obj.weak(),
                changed: None,
            };
            assert!(part.apply(Paint::Clear));
            assert!(part.apply(Paint::Mint));
            let acrylic = Com::query(shape.read(6).unwrap().0, &ACRYLIC).unwrap();
            let get: unsafe extern "system" fn(Obj, *mut u32) -> Hr = slot(acrylic.0, 8);
            let mut color = 0;
            assert!(get(acrylic.0, &mut color) >= 0);
            assert_eq!(color.to_ne_bytes(), [0xb5, 0x8d, 0xe2, 0xdb]);
            assert!(part.apply(Paint::Search));
            assert!(part.restore());
            assert!(shape.read(6).unwrap().same(&original));
            assert!(part.apply(Paint::Mint));
            let other = brush(Paint::Clear).unwrap();
            assert!(shape.set_fill(&other));
            assert!(!part.apply(Paint::Clear));
            assert!(part.restore());
            assert!(shape.read(6).unwrap().same(&other));
            let line_shape = edge.shape().unwrap();
            let mut session = Session {
                parts: [part, edge],
                ..Session::default()
            };
            for mode in [1, 2, 3, 4, 5, 2] {
                assert_eq!(session.transition(mode), mode);
                assert_eq!(line_shape.read(6).unwrap().same(&base), mode >= 3);
                assert_eq!(shape.read(6).unwrap().same(&other), mode == 5);
            }
            assert_eq!(session.transition(0), 0);
            assert!(shape.read(6).unwrap().same(&other));
            assert!(line_shape.read(6).unwrap().same(&base));
            assert!(session
                .parts
                .iter()
                .all(|p| p.loaded() && p.changed.is_none()));
            assert_eq!(session.transition(2), 2);
            // Keep strong references in this test to exercise detach rather
            // than relying on GC, then check both original brushes.
            assert!(set(source.0, null_mut()) >= 0);
            for _ in 0..100 {
                if !session.parts[0].loaded() {
                    break;
                }
                pump();
            }
            assert!(!session.parts[0].loaded());
            session.retry.missing(|| true); // no external diagnostics in this test
            assert_eq!(session.transition(1), -1);
            assert!(session
                .parts
                .iter()
                .all(|p| p.target.is_none() && p.changed.is_none()));
            assert!(shape.read(6).unwrap().same(&other));
            assert!(line_shape.read(6).unwrap().same(&base));
        }
    }
}
