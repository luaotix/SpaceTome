//! Four commands for the resident host. Windows keeps focus, keyboard navigation,
//! dismissal, menu accessibility and placement. Only the rows are custom painted.
use super::*;
use space_platform::window::Menu;
use windows_sys::Win32::{
    Graphics::GdiPlus as gp,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Controls::*,
        HiDpi::*,
    },
};

const WIDTH: i32 = 244;
const ROW: i32 = 46;
const GAP: i32 = 10;
const COMMANDS: [u16; 4] = [PAUSE, KEY_PAUSE, RELOAD, EXIT];

#[derive(Clone, Copy)]
struct State {
    control_off: bool,
    recording_off: bool,
    scale: f64,
}
thread_local! {
    static ACTIVE: Cell<Option<State>> = const { Cell::new(None) };
    static RIM: Cell<HWND> = const {Cell::new(0)};
}

/// A themed menu can pass a buffered (memory) DC to WM_DRAWITEM.
/// Only accept an actual menu on this GUI thread, and only while the
/// single level, owner-drawn popup is being tracked.
unsafe fn menu_window(out: HDC, row: RECT) -> HWND {
    unsafe fn matches(h: HWND, r: RECT) -> bool {
        let mut rect = zeroed();
        let mut class = [0u16; 16];
        h != 0
            && GetClassNameW(h, class.as_mut_ptr(), 16) == 6
            && class[..6].iter().copied().eq("#32768".encode_utf16())
            && GetClientRect(h, &mut rect) != 0
            && rect.right >= r.right
            && rect.bottom >= r.bottom
            && rect.right - r.right < 24
            && rect.bottom - r.bottom < 24
    }
    let direct = WindowFromDC(out);
    if matches(direct, row) {
        return direct;
    }
    let mut data = (row, 0isize);
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let (r, result) = &mut *(l as *mut (RECT, HWND));
        if matches(h, *r) {
            *result = h;
            return 0;
        }
        1
    }
    EnumThreadWindows(
        windows_sys::Win32::System::Threading::GetCurrentThreadId(),
        Some(each),
        std::ptr::addr_of_mut!(data) as isize,
    );
    data.1
}

impl State {
    fn title(self, id: u16) -> &'static str {
        match id {
            PAUSE if self.control_off => "恢复键控",
            PAUSE => "暂停键控",
            KEY_PAUSE if self.recording_off => "恢复键迹记录",
            KEY_PAUSE => "暂停键迹记录",
            RELOAD => "重载快捷键和设置",
            EXIT => "退出 SpaceTome",
            _ => "",
        }
    }

    fn size(self, id: u16) -> (i32, i32) {
        let width = WIDTH + preferences::leading().single() * 7;
        let r = Box2(0, 0, width, ROW + if id == RELOAD { GAP } else { 0 }).rect(self.scale);
        (r.right, r.bottom)
    }

    unsafe fn build(self, custom: bool) -> Option<Menu> {
        let menu = Menu::popup();
        if menu.raw() == 0 {
            return None;
        }
        if custom {
            let info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as _,
                fMask: MIM_STYLE,
                dwStyle: MNS_NOCHECK,
                ..zeroed()
            };
            SetMenuInfo(menu.raw(), &info);
        }
        for id in COMMANDS {
            let flags = MF_STRING;
            if AppendMenuW(
                menu.raw(),
                flags,
                id as usize,
                wide(self.title(id)).as_ptr(),
            ) == 0
            {
                return None;
            }
            if custom {
                // Retain the original command string for screen readers.
                let info = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as _,
                    fMask: MIIM_FTYPE,
                    fType: MFT_OWNERDRAW,
                    ..zeroed()
                };
                if SetMenuItemInfoW(menu.raw(), id as u32, 0, &info) == 0 {
                    return None;
                }
            }
        }
        Some(menu)
    }

    unsafe fn draw(self, out: HDC, r: RECT, id: u16, selected: bool) {
        let skin = crate::view::appearance::colors(space_theme::Module::Host);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let Some(layer) = Layer::new(out, w, h) else {
            return;
        };
        let dc = layer.raw();
        // Only the last row reaches the animated part of the rim.
        // Its owner-draw callback has an item-local buffer and a menu DC.
        let level = crate::view::appearance::resolved(space_theme::Module::Host)
            .rim()
            .level();
        let menu =
            if id == EXIT && ACTIVE.with(Cell::get).is_some() && (level > 0 || RIM.get() != 0) {
                menu_window(out, r)
            } else {
                0
            };
        let animation = (menu != 0).then(|| {
            RIM.set(menu);
            space_platform::gdi::motion::Frame::at(
                menu,
                dc,
                RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
                level,
                [r.left, r.top],
            )
        });
        let c = Canvas::new(dc, self.scale, false);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
        let width = (w as f64 / self.scale).round() as i32;
        let hot = selected;
        let (fg, bg) = match (id, hot) {
            (EXIT, true) => (skin.danger(0xa43e38), skin.danger_fill()),
            (_, true) => (skin.strong, skin.hover),

            _ => (skin.ink, skin.card),
        };
        c.block(Box2(0, 0, width + 2, ROW + GAP + 1), skin.card, 0);
        // Each owner-drawn row has a private DC. Project the *menu's*
        // background into it, including the separator above Reload.
        if let Some(stops) = skin.surface(4 * ROW + GAP) {
            let offset = match id {
                KEY_PAUSE => ROW,
                RELOAD => 2 * ROW,
                EXIT => 3 * ROW + GAP,
                _ => 0,
            };
            let rect = Box2(0, -offset, width + 2, 4 * ROW + GAP).rect(self.scale);
            space_platform::gdi::gradient(dc, rect, stops, 0);
        }
        let y = if id == RELOAD {
            c.block(Box2(17, 4, width - 34, 1), skin.line, 0);
            GAP
        } else {
            0
        };
        if hot {
            c.surface(Box2(5, y + 2, width - 10, ROW - 4), bg, 10);
        }
        if skin.tactile() {
            c.surface(Box2(8, 0, 1, ROW + GAP), 0xd09675, 0);
            c.surface(Box2(10, y + ROW - 2, width - 14, 1), skin.paper, 0);
            c.finish(
                Box2(4, y + ROW / 2 - 4, 9, 9),
                space_theme::Finish::Brass,
                4,
            );
        }
        let center = y + ROW / 2;
        let style = style();
        let mut title = self.title(id);
        let mut end = width - 12;
        if matches!(id, PAUSE | KEY_PAUSE) {
            let keys = id == KEY_PAUSE;
            title = if keys { "键迹记录" } else { "键控" };
            let resume = if keys {
                self.recording_off
            } else {
                self.control_off
            };
            symbol(
                &c,
                if keys { 3 } else { 4 },
                Box2(15, center - 13, 26, 26),
                bg,
            );
            let action = if resume { "恢复" } else { "暂停" };
            let (color, fill) = if resume {
                (skin.warning(0x925122), skin.warning_fill())
            } else {
                (skin.strong, skin.selected)
            };
            let right = width - 15;
            {
                let font = style.text_size(13);
                let width = (font * 2 + 35).max(65);
                let height = (font + 11).max(26);
                end = right - width;
                let button = Box2(end, center - height / 2, width, height);
                if skin.tactile() {
                    c.keycap(
                        button,
                        if resume {
                            space_theme::Finish::Amber
                        } else {
                            space_theme::Finish::Mint
                        },
                        8,
                    );
                } else {
                    c.surface(
                        Box2(end, center - height / 2, width, height),
                        if hot { skin.card } else { fill },
                        height / 2,
                    );
                }
                if resume {
                    c.solid(color, |brush| {
                        let _brush = Selection::select(dc, brush);
                        let _pen = Selection::select(dc, GetStockObject(NULL_PEN));
                        let points = [(13, -6), (13, 6), (22, 0)].map(|(x, t)| POINT {
                            x: ((end + x) as f64 * c.s).round() as _,
                            y: ((center + t) as f64 * c.s).round() as _,
                        });
                        Polygon(dc, points.as_ptr(), 3);
                    });
                } else {
                    for i in [12, 18] {
                        c.surface(Box2(end + i, center - 5, 3, 10), color, 1);
                    }
                }
                preferences::ink(
                    &c,
                    Box2(end + 23, y, width - 30, ROW),
                    action,
                    font,
                    color,
                    DT_CENTER,
                    true,
                    &style.font,
                );
            }
        } else {
            icon(&c, center, id, if hot { fg } else { skin.soft });
        }
        preferences::ink(
            &c,
            Box2(52, y, end - 54, ROW),
            title,
            style.body - 1,
            fg,
            DT_LEFT,
            style.bold,
            &style.font,
        );
        drop(c);
        drop(animation);
        BitBlt(out, r.left, r.top, w, h, dc, 0, 0, SRCCOPY);
    }
}

unsafe fn icon(c: &Canvas, center: i32, id: u16, color: u32) {
    let Some(g) = c.graphics() else {
        return;
    };
    let s = c.s as f32;
    let (x, y) = (28. * s, center as f32 * s);
    let (dc, pen) = (g.graphics(), g.pen());
    gp::GdipSetPenWidth(pen, 1.9 * s);
    gp::GdipSetPenColor(pen, 0xff000000 | color);
    let line = |a: f32, b: f32, u: f32, v: f32| {
        gp::GdipDrawLine(dc, pen, x + a * s, y + b * s, x + u * s, y + v * s);
    };
    if id == RELOAD {
        gp::GdipDrawArc(
            dc,
            pen,
            x - 8.5 * s,
            y - 8.5 * s,
            17. * s,
            17. * s,
            12.,
            299.,
        );
        line(6.6, -10., 6.6, -5.);
        line(6.6, -5., 1.6, -5.);
    } else {
        gp::GdipDrawArc(
            dc,
            pen,
            x - 8.5 * s,
            y - 7.5 * s,
            17. * s,
            17. * s,
            -52.,
            284.,
        );
        line(0., -10., 0., 0.);
    }
}

pub(crate) fn show(pt: POINT, track: impl FnOnce(Menu) -> u16) -> u16 {
    unsafe {
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut x, mut y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let state = State {
            control_off: MODEL.with(|m| m.borrow().disabled),
            recording_off: crate::space_input::paused(),
            scale: style().scale() * x.max(96) as f64 / 96.,
        };
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as _,
            ..zeroed()
        };
        let custom = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && hc.dwFlags & HCF_HIGHCONTRASTON == 0;
        let Some(menu) = state.build(custom).or_else(|| state.build(false)) else {
            return 0;
        };
        let background = Object::solid(rgb(crate::view::appearance::host().card));
        if custom {
            let info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as _,
                fMask: MIM_BACKGROUND,
                hbrBack: background.raw(),
                ..zeroed()
            };
            SetMenuInfo(menu.raw(), &info);
        }
        ACTIVE.with(|slot| {
            let previous = slot.replace(Some(state));
            let previous_rim = RIM.replace(0);
            let command = track(menu);
            space_platform::gdi::motion::stop(RIM.replace(previous_rim));
            slot.set(previous);
            command
        })
    }
}

pub(crate) unsafe fn handle(msg: u32, lp: LPARAM) -> bool {
    let Some(state) = ACTIVE.with(Cell::get) else {
        return false;
    };
    if lp == 0 {
        return false;
    }
    if msg == WM_MEASUREITEM {
        let item = &mut *(lp as *mut MEASUREITEMSTRUCT);
        if item.CtlType != ODT_MENU || !COMMANDS.contains(&(item.itemID as u16)) {
            return false;
        }
        let (w, h) = state.size(item.itemID as u16);
        item.itemWidth = w as u32;
        item.itemHeight = h as u32;
    } else {
        let item = &*(lp as *const DRAWITEMSTRUCT);
        if item.CtlType != ODT_MENU || !COMMANDS.contains(&(item.itemID as u16)) {
            return false;
        }
        state.draw(
            item.hDC,
            item.rcItem,
            item.itemID as u16,
            item.itemState & ODS_SELECTED != 0,
        );
    }
    true
}

#[cfg(test)]
pub(crate) unsafe fn samples(capture: unsafe fn(&str, i32, i32, &dyn Fn(HDC))) {
    let original = style();
    let mut sample = original.clone();
    sample.font = "文渊黑体 VF".into();
    sample.bold = true;
    sample.secondary = 16;
    preferences::apply(sample);
    for (name, control_off, recording_off, selected, dpi) in [
        ("tray-normal", false, false, 0, 144),
        ("tray-recording", false, true, KEY_PAUSE, 144),
        ("tray-paused", true, false, PAUSE, 144),
        ("tray-exit", false, false, EXIT, 96),
        ("tray-reload", false, false, RELOAD, 120),
    ] {
        let state = State {
            control_off,
            recording_off,
            scale: style().scale() * dpi as f64 / 96.,
        };
        let w = state.size(PAUSE).0;
        let h = COMMANDS.iter().map(|&id| state.size(id).1).sum();
        let draw = |dc| {
            let mut top = 0;
            for id in COMMANDS {
                let bottom = top + state.size(id).1;
                state.draw(
                    dc,
                    RECT {
                        top,
                        bottom,
                        left: 0,
                        right: w,
                    },
                    id,
                    id == selected,
                );
                top = bottom;
            }
        };
        {
            let variant = if name == "tray-normal" { "tray" } else { name };
            for sample in space_theme::available() {
                crate::view::appearance::install(&space_theme::Settings {
                    theme: sample.id.into(),
                    ..Default::default()
                });
                capture(&format!("suite-{}-{variant}", sample.id), w, h, &draw);
            }
            crate::view::appearance::install(&space_theme::Settings::default());
        }
        capture(name, w, h, &draw);
    }
    preferences::apply(original);
}
