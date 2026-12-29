//! A reading surface keeps its own paper until Whole is explicitly selected.
//! Menu and RichEdit callbacks may run while the view is already borrowed.
use super::*;
use space_storage::theme::Source;
use space_theme::{Module, Palette, Resolved};
use std::cell::Cell;

thread_local! {
    static SOURCE:RefCell<Option<(Source,Module)>>=const{RefCell::new(None)};
    static CURRENT:Cell<Option<Resolved>>=const{Cell::new(None)};
    static CHANGE_PAPER:Cell<bool>=const{Cell::new(false)};
}
pub struct Session;
impl Session {
    pub fn open(root: &std::path::Path, h: HWND, module: Module) -> Self {
        let source = Source::open(root, h);
        CURRENT.set(Some(source.resolve(module)));
        SOURCE.set(Some((source, module)));
        CHANGE_PAPER.set(false);
        Self
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        SOURCE.take();
        CURRENT.set(None);
        CHANGE_PAPER.set(false);
    }
}
pub fn motion() -> u8 {
    CURRENT.get().map_or(0, |v| v.rim().level())
}
pub fn controls() -> Option<Palette> {
    CURRENT.get()?.controls()
}
pub fn reading() -> Option<Palette> {
    CURRENT.get()?.paper()
}
pub fn paper(index: usize) -> u32 {
    reading().map_or(PAPERS[index].1, |p| p.paper)
}
pub fn take_change() -> bool {
    CHANGE_PAPER.replace(false)
}
pub unsafe fn refresh(h: HWND) -> bool {
    let next = SOURCE.with_borrow_mut(|slot| {
        let (source, module) = slot.as_mut()?;
        source.refresh().then(|| source.resolve(*module))
    });
    if let Some(next) = next {
        let previous = (controls(), reading(), motion());
        CURRENT.set(Some(next));
        if previous == (controls(), reading(), motion()) {
            return false;
        }
        if previous.1 != reading() {
            CHANGE_PAPER.set(true)
        }
        RedrawWindow(h, null(), 0, RDW_INVALIDATE | RDW_ALLCHILDREN);
        let popup = GetWindow(h, GW_ENABLEDPOPUP);
        if popup != 0 && popup != h {
            RedrawWindow(
                popup,
                null(),
                0,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
        return true;
    }
    false
}
#[derive(Clone, Copy)]
pub struct Colors {
    pub sheet: u32,
    pub tile: u32,
    pub hover: u32,
    pub ink: u32,
    pub frost: u32,
    pub line: u32,
    pub accent: u32,
    pub muted: u32,
    pub danger: u32,
    pub text: u32,
    pub blue: u32,
    pub card: u32,
    pub on: u32,
    #[cfg(test)]
    pub selected: u32,
}
fn colors(p: Option<Palette>) -> Colors {
    match p {
        Some(p) => Colors {
            sheet: p.bar,
            tile: p.selected,
            hover: p.hover,
            ink: p.ink,
            frost: p.field,
            line: p.rim,
            accent: p.strong,
            muted: p.soft,
            danger: p.danger(0xb13d49),
            text: p.ink,
            blue: p.blue,
            card: p.card,
            on: p.on_accent(),
            #[cfg(test)]
            selected: p.selected,
        },
        None => Colors {
            sheet: chrome::SHEET,
            tile: chrome::TILE,
            hover: chrome::HOVER,
            ink: chrome::INK,
            frost: chrome::FROST,
            line: chrome::LINE,
            accent: chrome::ACCENT,
            muted: chrome::MUTED,
            danger: chrome::DANGER,
            text: chrome::TEXT,
            blue: chrome::BLUE,
            card: PAPERS[0].1,
            on: 0xffffff,
            #[cfg(test)]
            selected: 0xc9e1e1,
        },
    }
}
pub fn ui() -> Colors {
    colors(controls())
}
pub fn page() -> Colors {
    colors(reading())
}
pub fn mark() -> u32 {
    reading().map_or(canvas::MARK, |p| p.strong)
}
pub fn page_color(original: u32) -> u32 {
    match reading() {
        Some(p) if p.dark => space_theme::mix(original, p.ink, 0.62),
        Some(p) if p.continuous() => space_theme::mix(original, p.strong, 0.43),
        _ => original,
    }
}
#[cfg(test)]
pub fn preview(s: Option<Resolved>) {
    CURRENT.set(s);
}
#[cfg(test)]
pub fn applied() -> Option<Resolved> {
    CURRENT.get()
}
