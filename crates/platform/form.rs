//! A native form keeps its original HWND, fonts, layout and dialog navigation.
//! Clients supply RGB values and a change message. The platform owns no file paths.
use std::{cell::RefCell, collections::BTreeMap, marker::PhantomData, rc::Rc};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    UI::{
        Controls::{
            DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_HOTLIGHT, ODS_SELECTED, ODT_BUTTON,
        },
        WindowsAndMessaging::*,
    },
};

pub type Finish = (super::gdi::Gradient, (u32, u32));
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub dark: bool,
    pub motion: u8,
    pub wash: Option<super::gdi::Gradient>,
    pub relief: Option<[Finish; 5]>,
    pub paper: u32,
    pub field: u32,
    pub card: u32,
    pub ink: u32,
    pub soft: u32,
    pub line: u32,
    pub strong: u32,
    pub selected: u32,
    pub hover: u32,
    pub danger: u32,
}
pub enum Label {
    Normal,
    Heading,
    Muted,
    Error,
}
struct State {
    change: u32,
    read: Box<dyn FnMut() -> Colors>,
    colors: Colors,
}
thread_local! {
    static WINDOWS:RefCell<BTreeMap<HWND,State>>=const{RefCell::new(BTreeMap::new())};
}
/// Drop on the window thread when the dialog closes.
pub struct Binding(HWND, PhantomData<Rc<()>>);
pub fn bind(h: HWND, change: u32, mut read: impl FnMut() -> Colors + 'static) -> Binding {
    let colors = read();
    WINDOWS.with_borrow_mut(|windows| {
        windows.insert(
            h,
            State {
                change,
                read: Box::new(read),
                colors,
            },
        )
    });
    Binding(h, PhantomData)
}
impl Drop for Binding {
    fn drop(&mut self) {
        WINDOWS.with_borrow_mut(|windows| windows.remove(&self.0));
    }
}
fn rgb(n: u32) -> u32 {
    n.swap_bytes() >> 8
}
unsafe fn brush(dc: HDC, color: u32) -> HBRUSH {
    SetDCBrushColor(dc, rgb(color));
    GetStockObject(DC_BRUSH)
}
unsafe fn cap(dc: HDC, area: RECT, (mesh, edges): Finish, radius: i32) {
    if !super::gdi::bevel(dc, area, mesh, edges, radius) {
        super::gdi::gradient(dc, area, mesh, radius);
    }
}
unsafe fn paper_edge(dc: HDC, r: RECT, wood: Finish, brass: Finish, unit: i32) {
    let band = (4 * unit).clamp(5, 10);
    for edge in [
        RECT {
            bottom: r.top + band,
            ..r
        },
        RECT {
            top: r.bottom - band,
            ..r
        },
        RECT {
            right: r.left + band,
            ..r
        },
        RECT {
            left: r.right - band,
            ..r
        },
    ] {
        super::gdi::gradient(dc, edge, wood.0, 0);
    }
    for n in 0..6 {
        let y = (r.bottom * (2 * n + 1)) / 12;
        let hole = RECT {
            left: 7 * unit,
            right: 15 * unit,
            top: y - 4 * unit,
            bottom: y + 4 * unit,
        };
        cap(dc, hole, wood, 4 * unit);
        let bar = RECT {
            left: 0,
            right: 13 * unit,
            top: y - 3 * unit,
            bottom: y + 3 * unit,
        };
        cap(dc, bar, brass, 3 * unit);
    }
}
unsafe fn button(item: &DRAWITEMSTRUCT, colors: Colors) {
    let h = item.hwndItem;
    let dc = item.hDC;
    let mut r = item.rcItem;
    let old = SaveDC(dc);
    if old == 0 {
        return;
    }
    let has = |flag| item.itemState & flag != 0;
    let fill = if has(ODS_SELECTED) {
        colors.selected
    } else if has(ODS_HOTLIGHT) {
        colors.hover
    } else {
        colors.card
    };
    if let Some([idle, hot, down, ..]) = colors.relief {
        FillRect(dc, &r, brush(dc, colors.paper));
        let unit = ((r.bottom - r.top) / 26).clamp(1, 4);
        let radius = ((r.bottom - r.top) / 4).clamp(3, 24);
        let face = if has(ODS_SELECTED) {
            down
        } else if has(ODS_HOTLIGHT) || has(ODS_FOCUS) {
            hot
        } else {
            idle
        };
        r.bottom -= 2 * unit;
        r.right -= unit;
        let mut shadow = r;
        OffsetRect(&mut shadow, unit, 2 * unit);
        let region = super::gdi::Object::from_raw(CreateRoundRectRgn(
            shadow.left,
            shadow.top,
            shadow.right + 1,
            shadow.bottom + 1,
            radius * 2,
            radius * 2,
        ));
        if region.raw() != 0 {
            FillRgn(dc, region.raw(), brush(dc, colors.line));
        }
        if has(ODS_SELECTED) {
            OffsetRect(&mut r, 0, unit);
        }
        cap(dc, r, face, radius);
        if has(ODS_FOCUS) {
            let mut focus = r;
            InflateRect(&mut focus, -4 * unit, -3 * unit);
            DrawFocusRect(dc, &focus);
        }
    } else {
        FillRect(dc, &r, brush(dc, fill));
        FrameRect(
            dc,
            &r,
            brush(
                dc,
                if has(ODS_FOCUS) {
                    colors.strong
                } else {
                    colors.line
                },
            ),
        );
    }
    let mut text = [0u16; 256];
    let n = GetWindowTextW(h, text.as_mut_ptr(), text.len() as i32);
    let font = SendMessageW(h, WM_GETFONT, 0, 0);
    if font != 0 {
        SelectObject(dc, font);
    }
    SetTextColor(
        dc,
        rgb(if has(ODS_DISABLED) {
            colors.soft
        } else {
            colors.ink
        }),
    );
    SetBkMode(dc, TRANSPARENT as i32);
    DrawTextW(
        dc,
        text.as_ptr(),
        n,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    RestoreDC(dc, old);
}
/// # Safety
/// Call from the dialog's own window procedure with its original message parameters.
pub unsafe fn handle(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    label: impl FnOnce(i32) -> Label,
) -> Option<LRESULT> {
    let (colors, refresh, change) = WINDOWS.with_borrow_mut(|windows| {
        let entry = windows.get_mut(&h)?;
        let change = m == entry.change;
        let show = m == WM_SHOWWINDOW && w != 0;
        let mut refresh = show;
        if show || change {
            let next = (entry.read)();
            refresh |= next != entry.colors;
            entry.colors = next;
        }
        Some((entry.colors, refresh, change))
    })?;
    if refresh {
        let dark = colors.dark as i32;
        DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
        RedrawWindow(
            h,
            std::ptr::null(),
            0,
            RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME,
        );
    }
    if change {
        return Some(0);
    }
    let dc = w as HDC;
    match m {
        WM_ERASEBKGND | WM_PRINTCLIENT => {
            let mut r = std::mem::zeroed();
            GetClientRect(h, &mut r);
            FillRect(dc, &r, brush(dc, colors.paper));
            if let Some(wash) = colors.wash {
                super::gdi::motion::dialog(
                    if m == WM_ERASEBKGND { h } else { 0 },
                    dc,
                    r,
                    wash,
                    colors.motion,
                );
            } else if m == WM_ERASEBKGND {
                super::gdi::motion::stop(h);
            }
            if let Some([_, _, _, wood, brass]) = colors.relief {
                let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h);
                paper_edge(dc, r, wood, brass, ((dpi as i32 + 48) / 96).clamp(1, 4));
            }
            Some(1)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let field = m != WM_CTLCOLORSTATIC;
            let bg = if field { colors.field } else { colors.paper };
            let fg = match label(GetDlgCtrlID(l)) {
                Label::Heading => colors.strong,
                Label::Muted => colors.soft,
                Label::Error => colors.danger,
                Label::Normal => colors.ink,
            };
            SetTextColor(dc, rgb(fg));
            SetBkColor(dc, rgb(bg));
            if let Some(wash) = colors.wash.filter(|_| !field) {
                // Redraw the portion behind each static label in the parent's
                // coordinates. Keep native text inputs on a solid field.
                let mut class = [0u16; 8];
                if GetClassNameW(l, class.as_mut_ptr(), 8) == 6
                    && String::from_utf16_lossy(&class[..6]).eq_ignore_ascii_case("static")
                {
                    let mut r: RECT = std::mem::zeroed();
                    GetClientRect(h, &mut r);
                    MapWindowPoints(h, l, std::ptr::addr_of_mut!(r).cast(), 2);
                    super::gdi::gradient(dc, r, wash, 0);
                    SetBkMode(dc, TRANSPARENT as i32);
                    return Some(GetStockObject(NULL_BRUSH));
                }
            }
            Some(brush(dc, bg))
        }
        WM_DRAWITEM if w != 0 && l != 0 => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            if item.CtlType != ODT_BUTTON {
                return None;
            }
            button(item, colors);
            Some(1)
        }
        _ => None,
    }
}
