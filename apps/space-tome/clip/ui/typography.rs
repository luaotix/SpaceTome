//! Clipboard text follows SpaceTome's committed typefaces, never the launcher zoom.
//! Both EDIT children and painted labels use the same logical sizes and window DPI.
use super::*;

#[derive(Clone, PartialEq)]
pub(super) struct Typography {
    pub face: String,
    pub digits: String,
    pub bold: bool,
    pub ui: i32,
    pub reading: i32,
}

impl Typography {
    pub fn read() -> Self {
        let fonts = view::panel::color_fonts();
        let prefs = super::super::settings();
        Self {
            face: fonts.ui,
            digits: fonts.digits,
            bold: fonts.bold,
            ui: prefs.ui_size,
            reading: prefs.reading_size,
        }
    }
    pub fn size(&self, base: i32) -> i32 {
        match base {
            0..=12 => (self.ui - 2).clamp(12, 17),
            13 => (self.ui - 1).clamp(13, 18),
            14..=23 => self.ui + base - 14,
            // A symbol tile has its own grid, unrelated to reading size.
            _ => base,
        }
    }
    pub fn font(&self, scale: f64, size: i32, bold: bool, digits: bool) -> Object {
        view::typeface::create(
            if digits { &self.digits } else { &self.face },
            (scale * size as f64).round().max(1.) as i32,
            if bold || self.bold { 700 } else { 400 },
        )
    }
}

// EDIT also uses this brush to erase the space after the last line. The
// erasing DC need not be the same DC on which WM_CTLCOLOR was received.
pub(super) fn edit_brush(color: u32) -> HBRUSH {
    thread_local! {
        static BRUSH:RefCell<Option<(u32,Object)>>=const{RefCell::new(None)};
    }
    BRUSH.with(|cell| {
        let mut current = cell.borrow_mut();
        if current.as_ref().is_none_or(|(old, _)| *old != color) {
            *current = Some((color, Object::solid(color)));
        }
        current.as_ref().unwrap().1.raw()
    })
}

impl State {
    pub(super) fn preview_scroll(&self) {
        unsafe {
            let mut rc: RECT = zeroed();
            SendMessageW(
                self.controls.body,
                EM_GETRECT,
                0,
                &mut rc as *mut RECT as isize,
            );
            if rc.bottom <= rc.top {
                return;
            }
            let lines = SendMessageW(self.controls.body, EM_GETLINECOUNT, 0, 0) as i32;
            let dc = space_platform::gdi::WindowDc::get(self.controls.body);
            let _font = space_platform::gdi::Selection::select(dc.raw(), self.controls.large.raw());
            let mut tm: TEXTMETRICW = zeroed();
            if GetTextMetricsW(dc.raw(), &mut tm) == 0 {
                return;
            }
            let overflow = lines.saturating_mul(tm.tmHeight) > rc.bottom - rc.top;
            let visible = GetWindowLongW(self.controls.body, GWL_STYLE) as u32 & WS_VSCROLL != 0;
            if visible != overflow {
                ShowScrollBar(self.controls.body, SB_VERT, i32::from(overflow));
            }
        }
    }
    pub(super) fn layout_type(&mut self, scale: f64) {
        let style = Typography::read();
        if (scale - self.s).abs() < 0.001 && self.style == style {
            return;
        }
        self.s = scale;
        self.style = style;
        let font = self.style.font(scale, self.style.ui, false, false);
        let reading = self.style.font(scale, self.style.reading, false, false);
        unsafe {
            // No SetWindowText: keep draft, undo buffer, caret and selection.
            SendMessageW(self.controls.search, WM_SETFONT, font.raw() as usize, 1);
            SendMessageW(self.controls.body, WM_SETFONT, reading.raw() as usize, 1);
        }
        self.controls.edit = font;
        self.controls.large = reading;
        self.field_type();
    }

    pub(super) fn field_type(&self) {
        let font = if matches!(self.editor.prompt, Some(Prompt::Phrase(_))) {
            &self.controls.large
        } else {
            &self.controls.edit
        };
        unsafe {
            SendMessageW(self.controls.field, WM_SETFONT, font.raw() as usize, 1);
        }
    }
}
