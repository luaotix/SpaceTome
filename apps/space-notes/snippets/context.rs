//! Keep Windows menu tracking, arrow keys, escape, and monitor-edge placement.
use super::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU};

#[derive(Clone, Copy)]
pub(super) struct Choice(pub &'static str, pub &'static str, pub Option<Cmd>);
pub(super) const TAG_MENU: [Choice; 2] = [
    Choice("\u{e70f}", "名称、颜色与图标", Some(Cmd::Rename)),
    Choice("\u{e74d}", "删除标签", None),
];
pub(super) fn entries(star: bool) -> [Choice; 4] {
    [
        Choice("\u{e70f}", "编辑短语", Some(Cmd::Edit)),
        Choice(
            if star { "\u{e735}" } else { "\u{e734}" },
            if star { "取消收藏" } else { "加入收藏" },
            None,
        ),
        Choice("\u{e74a}", "移到最前", None),
        Choice("\u{e74d}", "删除短语", None),
    ]
}
pub(super) struct Painter {
    _fonts: std::rc::Rc<Fonts>,
    items: Vec<Choice>,
    bindings: Vec<String>,
    width: i32,
    dpi: i32,
    label: HFONT,
    icon: HFONT,
    keys: HFONT,
    accent: u32,
    paper: u32,
}
thread_local! {static MENU: RefCell<Option<Painter>>=const{RefCell::new(None)};}
impl Painter {
    fn s(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    pub(super) fn new(view: &View, items: &[Choice], accent: u32) -> Self {
        let bindings: Vec<String> = items
            .iter()
            .map(|item| item.2.map_or_else(String::new, |cmd| view.binding(cmd)))
            .collect();
        let width = bindings
            .iter()
            .map(|s| s.len() as i32 * 12 + 216)
            .max()
            .unwrap_or(236)
            .max(236);
        Self {
            _fonts: view.fonts.clone(),
            bindings,
            width,
            items: items.to_vec(),
            dpi: view.dpi,
            label: view.fonts.hint.raw(),
            icon: view.fonts.icon.raw(),
            keys: view.fonts.small.raw(),
            accent,
            paper: canvas::blend(view.paper(), 0xffffff, 0.42),
        }
    }
    unsafe fn draw(&self, dc: HDC, r: RECT, i: usize, hot: bool) {
        let Some(&Choice(glyph, name, _)) = self.items.get(i) else {
            return;
        };
        let s = |n| self.s(n);
        let danger = i + 1 == self.items.len();
        let ink = if danger {
            skin::ui().danger
        } else {
            skin::controls().map_or(self.accent, |p| p.strong)
        };
        let paper = skin::controls().map_or(self.paper, |p| p.card);
        let saved = SaveDC(dc);
        SetBkMode(dc, TRANSPARENT as _);
        fill(
            dc,
            r,
            if hot {
                canvas::blend(paper, ink, 0.14)
            } else {
                paper
            },
        );
        if let Some(stops) = skin::controls()
            .and_then(|p| p.surface(self.items.len() as i32 * 43))
            .filter(|_| !hot)
        {
            let height = r.bottom - r.top;
            let top = r.top - i as i32 * height;
            let full = area(r.left, top, r.right, top + height * self.items.len() as i32);
            space_platform::gdi::gradient_region(dc, full, r, stops);
        }
        crate::chrome::paper_menu(dc, r, hot && !danger, s);
        let color = if danger || hot { ink } else { skin::ui().text };
        let a = area(r.left + s(9), r.top, r.left + s(47), r.bottom);
        center(
            dc,
            self.icon,
            a,
            glyph,
            if i == 1 && !danger {
                skin::controls().map_or(0x996214, |p| p.warning(0x996214))
            } else {
                ink
            },
        );
        let b = area(a.right + s(4), r.top, r.right - s(17), r.bottom);
        words(dc, self.label, b, name, color, DT_SINGLELINE | DT_VCENTER);
        words(
            dc,
            self.keys,
            b,
            &self.bindings[i],
            skin::ui().muted,
            DT_SINGLELINE | DT_RIGHT | DT_VCENTER,
        );
        RestoreDC(dc, saved);
    }
}
// The menu owns its drawing snapshot, including fonts from before any DPI change.
pub(super) unsafe fn owner_draw(m: u32, l: isize) -> Option<isize> {
    if l == 0 {
        return None;
    }
    MENU.with(|slot| {
        let borrow = slot.try_borrow().ok()?;
        let p = borrow.as_ref()?;
        if m == WM_MEASUREITEM {
            let item = &mut *(l as *mut MEASUREITEMSTRUCT);
            if item.CtlType != ODT_MENU {
                return None;
            }
            item.itemWidth = p.s(p.width) as u32;
            item.itemHeight = p.s(43) as u32;
        } else {
            let item = &*(l as *const DRAWITEMSTRUCT);
            if item.CtlType != ODT_MENU {
                return None;
            }
            p.draw(
                item.hDC,
                item.rcItem,
                item.itemData.checked_sub(1)?,
                item.itemState & ODS_SELECTED != 0,
            );
        }
        Some(1)
    })
}
impl Painter {
    pub(super) unsafe fn menu(self, h: HWND) -> usize {
        let painter = self;
        let brush = space_platform::gdi::Object::solid(rgb(painter.paper));
        let menu = Menu::popup();
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND,
            hbrBack: brush.raw(),
            ..zeroed()
        };
        SetMenuInfo(menu.raw(), &info);
        for i in 1..=painter.items.len() {
            if AppendMenuW(menu.raw(), MF_OWNERDRAW, i, i as *const u16) == 0 {
                return 0;
            }
        }
        let mut point = zeroed();
        GetCursorPos(&mut point);
        MENU.with(|slot| slot.replace(Some(painter)));
        let command = TrackPopupMenu(
            menu.raw(),
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            h,
            null(),
        ) as usize;
        MENU.with(|slot| slot.take());
        command
    }
}
impl View {
    #[cfg(test)]
    pub(super) unsafe fn preview_menu(&self, dc: HDC) {
        let p = Painter::new(self, &entries(false), self.ink(self.tab));
        for i in 0..4 {
            let top = self.s(133 + i * 43);
            p.draw(
                dc,
                area(self.s(572), top, self.s(834), top + self.s(43)),
                i as usize,
                i == 0,
            );
        }
    }
}
