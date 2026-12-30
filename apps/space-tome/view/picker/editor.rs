//! One host-owned, per-monitor-aware window. All controller operations stay on
//! the Frame STA. Requests crossing the WebView callback boundary are posted,
//! so hiding, capturing and returning never nest the WebView message pump.
//! See EXCEPTIONS.md at the repository root for the WebView2 linking permission.
use super::LAST;
use crate::native;
use space_platform::{
    com::{self, Apartment},
    picker,
    window::{Window, WindowClass},
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    mem::zeroed,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null,
    rc::Rc,
};
use webview2_com::{
    CoTaskMemPWSTR, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, WebMessageReceivedEventHandler,
};
use windows::{
    core::{Interface, PCWSTR, PWSTR},
    Win32::Foundation::{HWND, RECT},
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{POINT, RECT as NativeRect},
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, COLOR_WINDOW, MONITORINFO,
            MONITOR_DEFAULTTONEAREST,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{GetDoubleClickTime, VK_ESCAPE},
            WindowsAndMessaging::*,
        },
    },
};

const CLASS: *const u16 = w!("SpaceTome.ColorStudio");
const PICK: u32 = WM_APP + 501;
const FAILED: u32 = WM_APP + 502;
const READY: u32 = WM_APP + 503;
const FIXTURE: u32 = WM_APP + 504;
const FONTS: u32 = WM_APP + 505;
const THEME: u32 = WM_APP + 506;
const START_TIMER: usize = 1;

// Reuse the native artist at high density. The WebView scales the width
// against the client, and derives height from the PNG's intrinsic ratio.
fn edge_png(colors: [u32; 3]) -> Option<String> {
    use base64::Engine;
    use space_platform::gdi::light::Light;
    thread_local! {
        static EDGE: RefCell<Option<([u32;3], String)>> = const { RefCell::new(None) };
    }
    EDGE.with_borrow_mut(|cache| {
        if let Some((_, data)) = cache.as_ref().filter(|(key, _)| *key == colors) {
            return Some(data.clone());
        }
        let layer = Light::new(1600, 1000, colors)?;
        let mut data = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut data, layer.width as u32, layer.height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder.write_header().ok()?;
            writer.write_image_data(&layer.rgba()).ok()?;
            writer.finish().ok()?;
        }
        let text = base64::engine::general_purpose::STANDARD.encode(data);
        *cache = Some((colors, text.clone()));
        Some(text)
    })
}

struct Studio {
    hwnd: isize,
    controller: OnceCell<ICoreWebView2Controller>,
    ready: Cell<bool>,
    motion: Cell<u8>,
    picking: Cell<bool>,
    pending: Cell<Option<u32>>,
    _sta: Apartment,
}
thread_local! {
    static CURRENT: RefCell<Option<Rc<Studio>>> = const { RefCell::new(None) };
    static REGISTERED: OnceCell<WindowClass> = const { OnceCell::new() };
}

fn current() -> Option<Rc<Studio>> {
    CURRENT.with_borrow(Clone::clone)
}

pub(crate) fn refresh_theme() {
    if let Some(state) = current() {
        state.post(THEME)
    }
}
pub(crate) fn refresh_fonts() {
    if let Some(state) = current() {
        state.post(FONTS);
    }
}
pub(crate) fn shutdown() {
    if let Some(window) = current() {
        unsafe {
            DestroyWindow(window.hwnd);
        }
    }
    picker::cancel();
}

pub(super) fn open(
    loader: &Path,
    folder: PathBuf,
    rgb: u32,
    sample: Option<u32>,
) -> Result<(), &'static str> {
    if let Some(window) = current() {
        if !window.picking.get() {
            window.present(sample, true);
        }
        return Ok(());
    }
    let sta = Apartment::new().map_err(|_| "无法初始化 SpaceColor 界面。")?;
    let cache = if space_storage::isolated_station() || !space_storage::daily_mode() {
        space_storage::profile().with_file_name("TrialColorView")
    } else {
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("无法定位本机缓存。")?)
            .join("SpaceTome/ColorView")
    };
    let window = unsafe { Window::from_raw(create_window()?) };
    let hwnd = window.raw();
    let state = Rc::new(Studio {
        hwnd,
        controller: OnceCell::new(),
        ready: Cell::new(false),
        motion: Cell::new(0),
        picking: Cell::new(false),
        pending: Cell::new(None),
        _sta: sta,
    });
    CURRENT.with(|slot| slot.replace(Some(state.clone())));
    let weak = Rc::downgrade(&state);
    let env_ready =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
            let Some(state) = weak.upgrade() else {
                return Ok(());
            };
            if let (Ok(()), Some(env)) = (status, env) {
                let controller_ready = CreateCoreWebView2ControllerCompletedHandler::create(
                    Box::new(move |status, controller| {
                        // The window may already be closed or replaced by another studio.
                        let Some(s) = weak
                            .upgrade()
                            .filter(|s| current().is_some_and(|w| Rc::ptr_eq(s, &w)))
                        else {
                            if let Some(controller) = controller {
                                unsafe {
                                    let _ = controller.Close();
                                }
                            }
                            return Ok(());
                        };
                        if let Some(controller) = controller {
                            let url = format!("https://spacecolor.invalid/index.html#{rgb:06X}");
                            if status.is_ok()
                                && unsafe { s.attach(&controller, &folder, url) }.is_ok()
                            {
                                return Ok(());
                            }
                            // Once attached, WM_DESTROY owns the controller.
                            if s.controller.get().is_none() {
                                unsafe {
                                    let _ = controller.Close();
                                }
                            }
                        }
                        s.post(FAILED);
                        Ok(())
                    }),
                );
                if unsafe { env.CreateCoreWebView2Controller(HWND(hwnd as _), &controller_ready) }
                    .is_ok()
                {
                    return Ok(());
                }
            }
            state.post(FAILED);
            Ok(())
        }));
    unsafe {
        com::webview::start(loader, &cache, env_ready.as_raw())?;
        // From here the window procedure owns teardown.
        let hwnd = window.into_raw();
        SetTimer(hwnd, START_TIMER, 20000, None);
        if !crate::activation::show(
            hwnd,
            crate::activation::View::Color,
            true,
            space_platform::activation::Focus::Managed,
        ) {
            DestroyWindow(hwnd);
            return Ok(());
        }
    }
    if let Some(rgb) = sample {
        LAST.set(Some(rgb));
    }
    Ok(())
}

const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;

// Size the client, not the frame. Scale both axes together on small work areas.
unsafe fn placement(
    monitor: isize,
    suggested: Option<(&NativeRect, u32)>,
) -> Option<(i32, i32, i32, i32)> {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return None;
    }
    let r = info.rcWork;
    let dpi = suggested.map(|(_, dpi)| dpi).unwrap_or_else(|| {
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        dx
    });
    let mut frame: NativeRect = zeroed();
    if AdjustWindowRectExForDpi(&mut frame, STYLE, 0, WS_EX_APPWINDOW, dpi) == 0 {
        return None;
    }
    let dx = frame.right - frame.left;
    let dy = frame.bottom - frame.top;
    fit_window(
        r,
        dx,
        dy,
        dpi,
        suggested.map(|(rect, _)| (rect.left, rect.top)),
    )
}

fn fit_window(
    r: NativeRect,
    dx: i32,
    dy: i32,
    dpi: u32,
    origin: Option<(i32, i32)>,
) -> Option<(i32, i32, i32, i32)> {
    let scale = (1.25 * dpi as f64 / 96.)
        .min(f64::from(r.right - r.left - dx) / 912.)
        .min(f64::from(r.bottom - r.top - dy) / 584.);
    if scale <= 0. {
        return None;
    }
    let w = ((912. * scale).round() as i32 + dx).min(r.right - r.left);
    let h = ((584. * scale).round() as i32 + dy).min(r.bottom - r.top);
    let (x, y) = origin.unwrap_or((
        r.left + (r.right - r.left - w) / 2,
        r.top + (r.bottom - r.top - h) / 2,
    ));
    Some((
        x.clamp(r.left, r.right - w),
        y.clamp(r.top, r.bottom - h),
        w,
        h,
    ))
}

unsafe fn create_window() -> Result<isize, &'static str> {
    let instance = GetModuleHandleW(null());
    REGISTERED.with(|slot| {
        if slot.get().is_none() {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: CLASS,
                hIcon: LoadIconW(instance, 3usize as _),
                hCursor: LoadCursorW(0, IDC_ARROW),
                hbrBackground: (COLOR_WINDOW + 1) as isize,
                ..zeroed()
            };
            let _ = slot.set(WindowClass::register(&wc).map_err(|_| "SpaceColor 窗口注册失败。")?);
        }
        Ok::<_, &'static str>(())
    })?;
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let (x, y, width, height) = placement(monitor, None).ok_or("无法定位当前显示器。")?;
    let hwnd = CreateWindowExW(
        WS_EX_APPWINDOW,
        CLASS,
        w!("SpaceColor"),
        STYLE,
        x,
        y,
        width,
        height,
        0,
        0,
        instance,
        null(),
    );
    if hwnd == 0 {
        Err("无法创建 SpaceColor 窗口。")
    } else {
        Ok(hwnd)
    }
}

impl Studio {
    fn post(&self, msg: u32) {
        unsafe {
            PostMessageW(self.hwnd, msg, 0, 0);
        }
    }

    unsafe fn attach(
        self: &Rc<Self>,
        controller: &ICoreWebView2Controller,
        folder: &Path,
        url: String,
    ) -> windows::core::Result<()> {
        let view = controller.CoreWebView2()?;
        let _ = self.controller.set(controller.clone());
        // Keep the bridge on one exact, offline origin regardless of installation path.
        let path = folder
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        view.cast::<ICoreWebView2_3>()?
            .SetVirtualHostNameToFolderMapping(
                PCWSTR(w!("spacecolor.invalid")),
                PCWSTR(path.as_ptr()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY,
            )?;
        let settings = view.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        let mut token = 0;
        // Neither links nor redirects may give another page the eyedropper bridge.
        let local = url.clone();
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = CoTaskMemPWSTR::from(uri).to_string();
                    args.SetCancel(!uri.eq_ignore_ascii_case(&local))?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        let weak = Rc::downgrade(self);
        let local = url.clone();
        view.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let (Some(state), Some(args)) = (weak.upgrade(), args) else {
                    return Ok(());
                };
                let mut source = PWSTR::null();
                args.Source(&mut source)?;
                if !CoTaskMemPWSTR::from(source)
                    .to_string()
                    .eq_ignore_ascii_case(&local)
                {
                    return Ok(());
                }
                let mut raw = PWSTR::null();
                args.TryGetWebMessageAsString(&mut raw)?;
                let message = CoTaskMemPWSTR::from(raw).to_string();
                match message.as_str() {
                    "ready" => {
                        state.post(READY);
                        state.send_fonts();
                        state.send_theme();
                        state.send(&format!("interval:{}", GetDoubleClickTime()));
                        state.favorites(None);
                    }
                    _ if state.ready.get() && message.starts_with("toggle:") => {
                        state.favorites(message.strip_prefix("toggle:"));
                    }
                    "pick" if state.ready.get() => state.post(PICK),
                    "close" if !state.picking.get() => state.post(WM_CLOSE),
                    _ if space_storage::isolated_station()
                        && message.starts_with("font-probe:") =>
                    {
                        let fonts = crate::view::panel::color_fonts();
                        let result =
                            serde_json::from_str::<[String; 3]>(&message["font-probe:".len()..]);
                        let valid = result.is_ok_and(|[ui, digits, weight]| {
                            ui.split(',').next().unwrap_or("").trim_matches('"') == fonts.ui
                                && digits.split(',').next().unwrap_or("").trim_matches('"')
                                    == fonts.digits
                                && weight == if fonts.bold { "700" } else { "400" }
                        });
                        SetPropW(
                            state.hwnd,
                            w!("SpaceTome.Color.Fonts"),
                            if valid { 1 + fonts.bold as isize } else { 0 },
                        );
                    }
                    _ if space_storage::isolated_station()
                        && message.starts_with("motion-probe:") =>
                    {
                        if let Some(level) = message
                            .strip_prefix("motion-probe:")
                            .and_then(|s| s.parse::<u8>().ok())
                            .filter(|v| *v <= 2)
                        {
                            SetPropW(
                                state.hwnd,
                                w!("SpaceTome.Color.Motion"),
                                isize::from(level) + 1,
                            );
                        }
                    }
                    _ if space_storage::isolated_station()
                        && message.starts_with("theme-probe:") =>
                    {
                        if let Some(value) = message
                            .strip_prefix("theme-probe:")
                            .and_then(|s| u32::from_str_radix(s, 16).ok())
                            .filter(|v| *v <= 0xffffff)
                        {
                            SetPropW(
                                state.hwnd,
                                w!("SpaceTome.Color.Surface"),
                                value as isize + 1,
                            );
                        }
                    }
                    _ if space_storage::isolated_station() && message.starts_with("page:") => {
                        let id = match message.as_str() {
                            "page:edit" => 1,
                            "page:heritage" => 2,
                            "page:saved" => 3,
                            _ => 0,
                        };
                        SetPropW(state.hwnd, w!("SpaceTome.Color.Page"), id);
                    }
                    _ if space_storage::isolated_station() => {
                        if let Some(rgb) = message
                            .strip_prefix("rendered:")
                            .and_then(|s| u32::from_str_radix(s, 16).ok())
                            .filter(|v| *v <= 0xffffff)
                        {
                            SetPropW(state.hwnd, w!("SpaceTome.Color.Sample"), rgb as isize + 1);
                        }
                    }
                    _ => {}
                }
                Ok(())
            })),
            &mut token,
        )?;
        self.resize();
        view.Navigate(PCWSTR(native::wide(&url).as_ptr()))
    }

    fn resize(&self) {
        let Some(controller) = self.controller.get() else {
            return;
        };
        unsafe {
            let mut rect: NativeRect = zeroed();
            GetClientRect(self.hwnd, &mut rect);
            if rect.right > 0 && rect.bottom > 0 {
                let _ = controller.SetBounds(RECT {
                    left: 0,
                    top: 0,
                    right: rect.right,
                    bottom: rect.bottom,
                });
            }
            let _ = controller.SetIsVisible(self.displayed());
            self.sync_motion();
        }
    }
    fn present(&self, rgb: Option<u32>, activate: bool) {
        if let Some(value) = rgb {
            self.pending.set(Some(value));
            LAST.set(Some(value));
        }
        unsafe {
            let hidden = IsWindowVisible(self.hwnd) == 0;
            if activate {
                crate::activation::show(
                    self.hwnd,
                    crate::activation::View::Color,
                    true,
                    space_platform::activation::Focus::Managed,
                );
            } else if hidden {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            if hidden {
                let off = 0i32;
                DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                    (&off as *const i32).cast(),
                    4,
                );
            }
        }
        self.sync_page(activate);
    }

    // Loading a page is never a request to restore or foreground the window.
    fn sync_page(&self, move_focus: bool) {
        self.resize();
        unsafe {
            if self.ready.get() {
                if let Some(controller) = self.controller.get() {
                    if let Some(value) = self.pending.take() {
                        let text = native::wide(&format!("#{value:06X}"));
                        if controller
                            .CoreWebView2()
                            .and_then(|view| view.PostWebMessageAsString(PCWSTR(text.as_ptr())))
                            .is_err()
                        {
                            self.post(FAILED);
                        }
                    }
                    if move_focus
                        && !self.picking.get()
                        && space_platform::activation::can_focus(
                            self.hwnd,
                            space_storage::isolated_station(),
                        )
                    {
                        let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                    }
                }
            }
        }
    }
    // WebView surfaces do not participate in WM_PRINTCLIENT. Capture only
    // the local fixture through the controller's own asynchronous renderer.
    unsafe fn fixture_preview(&self, seq: usize) -> windows::core::Result<()> {
        use std::io::Write;
        use windows::Win32::System::Com::{
            StructuredStorage::CreateStreamOnHGlobal, STREAM_SEEK_END, STREAM_SEEK_SET,
        };
        let Some(path) = space_storage::fixture::target(space_theme::Module::Color, seq) else {
            return Ok(());
        };
        let Some(controller) = self.controller.get() else {
            return Ok(());
        };
        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let copy = stream.clone();
        let handler =
            webview2_com::CapturePreviewCompletedHandler::create(Box::new(move |result| {
                result?;
                let mut length = 0;
                copy.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
                if !(8..=32 * 1024 * 1024).contains(&length) {
                    return Ok(());
                }
                copy.Seek(0, STREAM_SEEK_SET, None)?;
                let mut bytes = vec![0; length as usize];
                let mut read = 0;
                copy.Read(bytes.as_mut_ptr().cast(), length as u32, Some(&mut read))
                    .ok()?;
                if read as u64 == length && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    let _ = std::fs::File::create_new(&path).and_then(|mut f| f.write_all(&bytes));
                }
                Ok(())
            }));
        controller.CoreWebView2()?.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        )
    }
    fn displayed(&self) -> bool {
        space_platform::activation::visible(self.hwnd)
    }
    fn motion_level(&self) -> u8 {
        if !self.displayed() || self.picking.get() || !space_platform::gdi::motion::allowed() {
            return 0;
        }
        crate::view::appearance::resolved(space_theme::Module::Color)
            .rim()
            .level()
    }
    fn sync_motion(&self) {
        if self.ready.get() {
            let level = self.motion_level();
            if self.motion.replace(level) != level {
                self.send(&format!("motion:{level}"));
            }
        }
    }
    fn send_theme(&self) {
        let p = crate::view::appearance::colors(space_theme::Module::Color);
        let mut frame = p.web();
        self.motion.set(self.motion_level());
        frame["motion"] = self.motion.get().into();
        if let Some((_, Some(colors), ..)) = p.surface(i32::MAX) {
            // One transparent, aspect-preserving layer. Never mix it into
            // the captured screen, the measured sample or the color wheel.
            if let Some(data) = edge_png(colors) {
                frame["edge"] = data.into();
            }
        }
        self.send(&format!("theme:{frame}"));
        // Use the native title bar that corresponds to the actual module palette.
        unsafe {
            let dark = i32::from(p.dark);
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                self.hwnd,
                20,
                (&dark as *const i32).cast(),
                4,
            );
        }
    }
    fn send_fonts(&self) {
        let fonts = crate::view::panel::color_fonts();
        let data = serde_json::json!({
            "ui": fonts.ui, "digits": fonts.digits, "bold": fonts.bold,
            "body": fonts.body, "secondary": fonts.secondary, "numbers": fonts.numbers,
        });
        self.send(&format!("fonts:{data}"));
    }
    fn favorites(&self, toggle: Option<&str>) {
        let reply = match super::favorites::update(&space_storage::profile(), toggle) {
            Ok(list) => format!("favorites:{}", list.join(",")),
            Err(_) => "favorites-error".to_owned(),
        };
        self.send(&reply);
    }
    fn send(&self, reply: &str) {
        if let Some(controller) = self.controller.get() {
            unsafe {
                let text = native::wide(reply);
                let _ = controller
                    .CoreWebView2()
                    .and_then(|v| v.PostWebMessageAsString(PCWSTR(text.as_ptr())));
            }
        }
    }
    fn sample(&self) {
        if !self.ready.get() || self.picking.get() || picker::active() {
            return;
        }
        self.picking.set(true);
        unsafe {
            // Exclude the studio's hide transition from the next DWM frame.
            let off = 1i32;
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                (&off as *const i32).cast(),
                4,
            );
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.resize();
        let origin = crate::activation::Stamp::at(space_platform::activation::foreground());
        if let Err(error) = picker::pick_start(
            space_storage::isolated_station(),
            crate::view::panel::color_fonts(),
            super::readout(),
            picker::Target::Editor(return_to_editor),
            || origin.current(),
        ) {
            return_to_editor(None, origin.current());
            native::notify(self.hwnd, &error);
        } else if !picker::active() {
            return_to_editor(None, false);
        }
    }
}

fn return_to_editor(rgb: Option<u32>, activate: bool) {
    if let Some(state) = current() {
        if state.picking.replace(false) {
            state.present(rgb, activate);
        }
    }
}

unsafe extern "system" fn proc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    if crate::activation::message(hwnd, msg, wp) {
        return 0;
    }
    let Some(s) = current().filter(|s| s.hwnd == hwnd) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    // Client clicks stay in WebView2. The frame uses the same local route.
    if space_platform::navigation::handle(msg, wp, lp, |direction| {
        if !s.picking.get() {
            s.send(match direction {
                space_platform::navigation::Direction::Back => "back",
                space_platform::navigation::Direction::Forward => "forward",
            });
        }
    }) {
        return 1;
    }
    match msg {
        READY if !s.ready.replace(true) => {
            KillTimer(hwnd, START_TIMER);
            s.sync_page(true);
            if space_storage::isolated_station() {
                SetPropW(hwnd, w!("SpaceTome.Test.ColorReady"), 1);
            }
        }
        FONTS if s.ready.get() => s.send_fonts(),
        THEME if s.ready.get() => s.send_theme(),
        PICK => s.sample(),
        WM_KEYDOWN if wp == VK_ESCAPE as usize && !s.picking.get() => s.post(WM_CLOSE),
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            if s.picking.get() {
                use std::io::Write;
                let Some(path) = space_storage::fixture::target(space_theme::Module::Color, wp)
                else {
                    return 0;
                };
                if let Some((rgb, bytes)) = space_platform::picker::synthetic_lens() {
                    if std::fs::File::create_new(path.with_extension("bmp"))
                        .and_then(|mut f| f.write_all(&bytes))
                        .is_ok()
                    {
                        return rgb as isize + 1;
                    }
                }
                return 0;
            }
            return s.fixture_preview(wp).is_ok() as isize;
        }
        FIXTURE if space_storage::isolated_station() => {
            if let Some(controller) = s.controller.get() {
                let js = match wp {
                    1 => w!("document.querySelector('#sample').click()"),
                    2 => w!("document.querySelector('#back').click()"),
                    3 => w!("document.querySelector('#favorite').click()"),
                    4 => w!("document.querySelector('[data-page=heritage]').click()"),
                    8 => w!("document.querySelector('[data-page=edit]').click()"),
                    9 => w!("document.querySelector('[data-page=saved]').click()"),
                    5 => w!("document.querySelector('.chip').click()"),
                    6 => w!("document.querySelector('#query').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))"),
                    7 => w!("(()=>{const style=s=>getComputedStyle(document.querySelector(s));window.chrome.webview.postMessage('font-probe:'+JSON.stringify([style('.name').fontFamily,style('.chip small').fontFamily,style('.name').fontWeight]))})()"),
                    _ => return 0,
                };
                if let Ok(view) = controller.CoreWebView2() {
                    let _ = view.ExecuteScript(PCWSTR(js), None);
                }
            }
        }
        WM_TIMER if wp == START_TIMER && !s.ready.get() => s.post(FAILED),
        FAILED => {
            DestroyWindow(hwnd);
            if !space_storage::isolated_station() {
                native::notify(0, "SpaceColor 加载失败，请检查本地组件和 WebView2 运行时。");
            }
        }
        WM_SIZE => s.resize(),
        WM_POWERBROADCAST | WM_SETTINGCHANGE
            if msg == WM_POWERBROADCAST || wp != SPI_SETWORKAREA as usize =>
        {
            space_platform::gdi::motion::invalidate_policy();
            s.sync_motion();
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_MOVE => {
            if let Some(controller) = s.controller.get() {
                let _ = controller.NotifyParentWindowPositionChanged();
            }
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE
            if (msg != WM_SETTINGCHANGE || wp == SPI_SETWORKAREA as usize)
                && IsIconic(hwnd) == 0 =>
        {
            let mut old: NativeRect = zeroed();
            GetWindowRect(hwnd, &mut old);
            let (r, dpi) = if msg == WM_DPICHANGED {
                (&*(lp as *const NativeRect), (wp & 0xffff) as u32)
            } else {
                (&old, GetDpiForWindow(hwnd))
            };
            if let Some((x, y, w, h)) =
                placement(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), Some((r, dpi)))
            {
                SetWindowPos(hwnd, 0, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
        WM_DESTROY => {
            CURRENT.take();
            if s.picking.replace(false) {
                picker::cancel();
            }
            KillTimer(hwnd, START_TIMER);
            if space_storage::isolated_station() {
                RemovePropW(hwnd, w!("SpaceTome.Test.ColorReady"));
            }
            RemovePropW(hwnd, w!("SpaceTome.Color.Sample"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Page"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Surface"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Motion"));
            RemovePropW(hwnd, w!("SpaceTome.Color.Fonts"));
            if let Some(controller) = s.controller.get() {
                let _ = controller.Close();
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[test]
fn studio_fits_small_and_negative_work_areas() {
    for dpi in [96, 120, 144, 192, 288, 480] {
        for width in 40..=2400 {
            let r = NativeRect {
                left: -2400,
                top: -70,
                right: -2400 + width,
                bottom: 651,
            };
            let (x, y, w, h) = fit_window(r, 16, 48, dpi, Some((2900, -250))).unwrap();
            assert!(
                w > 16
                    && h > 48
                    && x >= r.left
                    && y >= r.top
                    && x + w <= r.right
                    && y + h <= r.bottom
            );
        }
    }
}
