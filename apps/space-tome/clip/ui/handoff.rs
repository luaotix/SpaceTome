//! Direct text return to an editor on our UI thread. No synthetic input,
//! clipboard swap or remembered "last external application" on this path.
use super::*;
use crate::{popup, shortcuts::routing::Window};
use std::cell::Cell;

#[derive(Clone)]
pub(super) struct Field {
    root: HWND,
    edit: HWND,
    start: u32,
    end: u32,
    // A view can update a field while the chooser owns focus. The previous
    // selection is unsafe even if the replacement has the same UTF-16 length.
    // This snapshot stays on the UI thread and dies with the pairing.
    original: Vec<u16>,
}

pub(super) fn active() -> HWND {
    let fg = unsafe { GetForegroundWindow() };
    if fg == 0 && (cfg!(test) || space_storage::isolated_station()) {
        unsafe { GetActiveWindow() }
    } else {
        fg
    }
}

fn editable(root: HWND, edit: HWND) -> bool {
    unsafe {
        edit != root
            && space_platform::activation::Focus::Control(edit).valid(root)
            && GetWindowLongW(edit, GWL_STYLE) & (ES_READONLY | ES_PASSWORD | ES_MULTILINE) == 0
            && crate::native::class(edit).eq_ignore_ascii_case("edit")
    }
}

impl Field {
    pub(super) fn capture(root: HWND) -> Option<Self> {
        if !Window::at(root).accepts_text() {
            return None;
        }
        let edit = unsafe { GetFocus() };
        if !space_platform::activation::can_focus(
            root,
            cfg!(test) || space_storage::isolated_station(),
        ) || !editable(root, edit)
        {
            return None;
        }
        let mut start = 0u32;
        let mut end = 0u32;
        unsafe {
            SendMessageW(
                edit,
                EM_GETSEL,
                (&mut start as *mut u32) as usize,
                (&mut end as *mut u32) as isize,
            );
            let original = window::read_utf16(edit);
            let length = original.len();
            if start > end || end as usize > length || length != GetWindowTextLengthW(edit) as usize
            {
                return None;
            }
            Some(Self {
                root,
                edit,
                start,
                end,
                original,
            })
        }
    }

    fn valid(&self) -> bool {
        Window::at(self.root).accepts_text()
            && editable(self.root, self.edit)
            && window::read_utf16(self.edit) == self.original
    }

    fn accepts(&self, text: &str) -> bool {
        let limit = unsafe { SendMessageW(self.edit, EM_GETLIMITTEXT, 0, 0) } as usize;
        !text.is_empty()
            && !text.contains(['\r', '\n', '\0'])
            && self.original.len() - (self.end - self.start) as usize + text.encode_utf16().count()
                <= limit
    }

    fn restore(&self) -> bool {
        if active() != self.root || !self.valid() {
            return false;
        }
        unsafe {
            SetFocus(self.edit);
            if GetFocus() != self.edit || active() != self.root || !self.valid() {
                return false;
            }
            SendMessageW(self.edit, EM_SETSEL, self.start as usize, self.end as isize);
            true
        }
    }
}

pub(super) fn leave(
    h: HWND,
    hide: bool,
    restore: bool,
    field: Option<&Field>,
    target: Option<HWND>,
) {
    let return_focus = restore && active() == h;
    let root = field.map(|f| f.root).or(target);
    space_platform::activation::leave(h, root.filter(|_| return_focus), hide);
    if return_focus {
        if let Some(field) = field {
            if (cfg!(test) || space_storage::isolated_station())
                && unsafe { GetForegroundWindow() } == 0
                && field.valid()
            {
                unsafe {
                    SetActiveWindow(field.root);
                }
            }
            field.restore();
        }
    }
}

#[derive(Default)]
pub(super) struct Handoff {
    field: Option<Field>,
    pending: Option<usize>,
    awaiting_focus: Option<HWND>,
}

thread_local! { static SEQUENCE: Cell<usize> = const { Cell::new(0) }; }

impl State {
    pub(super) fn set_destination(&mut self, root: HWND, field: Option<Field>) {
        self.take_editor();
        self.handoff.awaiting_focus = None;
        let kind = Window::at(root);
        self.target = if kind == Window::External {
            Target::new(root)
        } else {
            Target::default()
        };
        if let Some(field) = field.filter(|f| f.root == root && f.valid()) {
            popup::pair(root, self.hwnd());
            self.handoff.field = Some(field);
        }
    }

    pub(super) fn cancel_insert(&mut self) {
        self.handoff.pending = None;
    }
    pub(super) fn take_editor(&mut self) -> Option<Field> {
        self.cancel_insert();
        let field = self
            .handoff
            .field
            .take()
            .filter(|f| popup::paired(f.root, self.hwnd()) && f.valid());
        popup::unpair(self.hwnd());
        field
    }
    // The initiating destination decides the route even when it went stale.
    // A stale field must never fall through to the external paste path.
    pub(super) fn has_editor(&self) -> bool {
        self.handoff.field.is_some()
    }
    fn editor_target(&mut self) -> Option<&Field> {
        if !self
            .handoff
            .field
            .as_ref()
            .is_some_and(|f| popup::paired(f.root, self.hwnd()) && f.valid())
        {
            self.take_editor();
            super::super::delivery_failed("原输入框已关闭或内容已改变，请重新唤出剪藏");
            return None;
        }
        self.handoff.field.as_ref()
    }
    pub(super) fn request_insert(&mut self, plain: bool) {
        let ids = self.ids();
        if ids.is_empty() || active() != self.hwnd() || self.editor_target().is_none() {
            return;
        }
        let token = SEQUENCE.get().wrapping_add(1).max(1);
        SEQUENCE.set(token);
        if self.submit(Job::Transfer(
            self.history.query.clone(),
            ids,
            Method::Insert(token, plain),
            self.batch.reverse,
        )) {
            self.handoff.pending = Some(token);
        }
    }
    pub(super) fn complete_insert(
        &mut self,
        token: usize,
        selection: super::super::worker::Inserted,
        text: String,
    ) {
        if self.handoff.pending != Some(token) {
            return;
        }
        self.cancel_insert();
        // insert() releases the pairing, so save the actual destination first.
        let target = self
            .handoff
            .field
            .as_ref()
            .and_then(|f| native::source::module(Window::at(f.root)))
            .unwrap_or("SpaceTome");
        if !self.protected() && self.picker.is_none() && !self.settings && self.insert(&text) {
            self.submit(Job::inserted(selection, target));
        }
    }
    pub(super) fn return_to_target(&mut self) {
        if !self.pinned {
            self.hide(true);
        } else if self.target.valid() {
            let receiver = self.target.hwnd;
            space_platform::activation::leave(self.hwnd(), Some(receiver), false);
            // Cross-thread activation may be asynchronous. If focus is still
            // in flight, the successful worker reply is our one retry.
            self.handoff.awaiting_focus = (!self.keep_in_view(receiver)).then_some(receiver);
        }
    }
    pub(super) fn returned(&mut self, receiver: Target) {
        if self.handoff.awaiting_focus == Some(receiver.hwnd) {
            self.handoff.awaiting_focus = None;
            if self.target.hwnd == receiver.hwnd && receiver.valid() {
                self.keep_in_view(receiver.hwnd);
            }
        }
    }
    // A normal activation raises the editor over the chooser. Raise the
    // pinned chooser once after a confirmed handoff, without taking focus,
    // making it always-on-top or resurfacing it over an unrelated window.
    fn keep_in_view(&self, receiver: HWND) -> bool {
        let h = self.hwnd();
        if self.pinned && space_platform::activation::visible(h) && active() == receiver {
            unsafe {
                SetWindowPos(
                    h,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                ) != 0
            }
        } else {
            false
        }
    }
    pub(super) fn insert(&mut self, text: &str) -> bool {
        let Some(field) = self.editor_target().cloned() else {
            return false;
        };
        if active() != self.hwnd() {
            return false;
        }
        if !field.accepts(text) {
            super::super::delivery_failed("原输入框只接受长度合适的单行文字");
            return false;
        }
        if self.pinned {
            self.take_editor();
            leave(self.hwnd(), false, true, Some(&field), None);
        } else {
            self.hide(true);
        }
        // Activation may re-enter the owner. Revalidate the actual receiver
        // immediately before replacing its selection. No fallback to Ctrl+V.
        unsafe {
            if !field.restore() {
                return false;
            }
            SendMessageW(field.edit, EM_REPLACESEL, 1, wide(text).as_ptr() as isize);
        }
        if self.pinned && active() == field.root {
            // Use the new caret on the next click, never the replaced selection.
            if let Some(next) = Field::capture(field.root).filter(|f| f.edit == field.edit) {
                self.set_destination(field.root, Some(next));
            }
            self.keep_in_view(field.root);
        }
        true
    }
}
