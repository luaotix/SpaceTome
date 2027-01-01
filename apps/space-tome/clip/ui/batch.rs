//! Selections use immutable item IDs, even when new copies move the rows.
//! The window never fetches binary formats synchronously during a mouse move.
use super::*;
use crate::clip::transfer::Payload;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Selection {
    pub marked: BTreeSet<i64>,
    pub reverse: bool,
    pub pending: Option<(u64, bool)>,
    // The list may be refreshed while a confirmation or folder dialog is open.
    pub removal: Option<(Shelf, Vec<i64>)>,
    export: Option<(Query, Vec<i64>)>,
    pub(super) anchor: i64,
    pub(super) extend_page: bool,
    seq: u64,
    press: Option<(i32, i32, i64, bool)>,
    dragging: Option<u64>,
    lifted: bool,
    deferred: Option<i64>,
}

impl State {
    pub(super) fn clear_marks(&mut self) {
        self.cancel_collapse();
        self.batch.marked.clear();
        self.batch.reverse = false;
        self.batch.anchor = 0;
        self.batch.extend_page = false;
        self.batch.pending = None;
    }
    pub(super) fn batch_images(&self) -> (bool, bool) {
        let mut images = false;
        let mut count = 0;
        for e in self
            .history
            .page
            .items
            .iter()
            .filter(|e| self.batch.marked.contains(&e.id))
        {
            count += 1;
            images |= e.kind == Kind::Image;
        }
        (images, count == self.batch.marked.len())
    }
    pub(super) fn multiple(&self) -> bool {
        self.batch.marked.len() > 1
    }
    pub(super) fn ids(&self) -> Vec<i64> {
        if self.batch.marked.is_empty() {
            return (self.history.selected > 0)
                .then_some(self.history.selected)
                .into_iter()
                .collect();
        }
        self.batch.marked.iter().copied().collect()
    }
    fn select_one(&mut self, id: i64) {
        self.clear_marks();
        self.batch.anchor = id;
        self.choose(id);
    }
    pub(super) fn range(&mut self, ends: Option<(i64, i64)>, add: bool) {
        self.batch.seq += 1;
        let seq = self.batch.seq;
        if self.submit(Job::Selection(self.history.query.clone(), ends, seq)) {
            self.batch.pending = Some((seq, add));
        }
    }
    pub(super) fn accept_selection(&mut self, seq: u64, ids: Vec<i64>) {
        let Some((expected, add)) = self.batch.pending else {
            return;
        };
        if expected != seq {
            return;
        }
        self.batch.pending = None;
        if !add {
            self.batch.marked.clear();
        }
        self.batch.marked.extend(ids);
        if self.batch.marked.len() == 1 {
            let id = *self.batch.marked.first().unwrap();
            let visible = self.history.page.items.iter().any(|e| e.id == id);
            self.choose(if visible { id } else { 0 });
        } else {
            self.layout();
        }
    }
    pub(super) fn select_key(&mut self, id: i64, ctrl: bool, shift: bool) {
        self.batch.pending = None;
        if shift {
            let start = if self.batch.anchor > 0 {
                self.batch.anchor
            } else if self.history.selected > 0 {
                self.history.selected
            } else {
                // Deselecting the only local mark can leave no anchor. The
                // clicked card starts the range, regardless of database IDs.
                id
            };
            self.batch.anchor = start;
            let index = |id| self.history.page.items.iter().position(|e| e.id == id);
            if let (Some(a), Some(b)) = (index(start), index(id)) {
                if !ctrl {
                    self.batch.marked.clear();
                }
                self.batch.marked.extend(
                    self.history.page.items[a.min(b)..=a.max(b)]
                        .iter()
                        .map(|e| e.id),
                );
            } else {
                self.range(Some((start, id)), ctrl);
            }
        } else if ctrl {
            if self.batch.marked.is_empty() && self.history.selected > 0 {
                self.batch.marked.insert(self.history.selected);
            }
            if !self.batch.marked.insert(id) {
                self.batch.marked.remove(&id);
            }
            self.batch.anchor = id;
        } else {
            self.select_one(id);
            return;
        }
        let focus = if !self.batch.marked.contains(&id) && ctrl && !shift {
            self.batch
                .marked
                .iter()
                .find(|next| self.history.page.items.iter().any(|e| &e.id == *next))
                .copied()
                .unwrap_or(0)
        } else {
            id
        };
        self.choose(focus);
    }
    pub(super) fn press_row(&mut self, x: i32, y: i32, id: i64, flags: usize) {
        self.cancel_collapse();
        let ctrl = flags & 8 != 0;
        let shift = flags & 4 != 0;
        let collapse = !ctrl && !shift && self.multiple() && self.batch.marked.contains(&id);
        if !collapse {
            self.select_key(id, ctrl, shift);
        }
        self.batch.press = Some((x, y, id, collapse));
        unsafe {
            SetCapture(self.hwnd());
        }
    }
    pub(super) fn cancel_collapse(&mut self) {
        if self.batch.deferred.take().is_some() {
            unsafe {
                KillTimer(self.hwnd(), window::MULTI);
            }
        }
    }
    pub(super) fn collapse_selection(&mut self) {
        let id = self.batch.deferred;
        self.cancel_collapse();
        if let Some(id) = id
            .filter(|id| self.batch.marked.contains(id) && self.list_view() && self.menu.is_none())
        {
            self.select_one(id);
        }
    }
    pub(super) fn drop_at(&mut self, hit: Option<Op>) {
        let onto = if self.batch.lifted && self.batch.dragging.is_none() {
            match hit {
                Some(Op::Label(k)) => Some(Shelf::Label(k)),
                Some(Op::Favorites) => Some(Shelf::Favorites),
                Some(Op::Important) => Some(Shelf::Important),
                _ => None,
            }
        } else {
            None
        };
        self.end_pointer(true);
        if let Some(target) = onto {
            self.collect_to(target);
        }
    }
    pub(super) fn end_pointer(&mut self, click: bool) {
        let press = self.batch.press.take();
        let dragged = self.batch.dragging.take().is_some() | std::mem::take(&mut self.batch.lifted);
        unsafe {
            if GetCapture() == self.hwnd() {
                ReleaseCapture();
            }
        }
        if click && !dragged {
            if let Some((_, _, id, true)) = press {
                // Windows dispatches the first button-up before WM_LBUTTONDBLCLK.
                self.batch.deferred = Some(id);
                unsafe {
                    SetTimer(self.hwnd(), window::MULTI, GetDoubleClickTime(), None);
                }
            }
        }
    }
    pub(super) fn moving(&mut self, x: i32, y: i32, flags: usize) -> bool {
        let Some((px, py, _, _)) = self.batch.press else {
            return false;
        };
        if flags & 1 == 0 {
            self.end_pointer(false);
            return false;
        }
        if (x - px).abs().max((y - py).abs()) >= 5
            && self.batch.dragging.is_none()
            && self.batch.pending.is_none()
        {
            let over = self.hit(x, y);
            if !self.batch.lifted || self.hot != over {
                self.cards.hover = 0;
                self.hot = over;
                self.invalidate();
            }
            self.batch.lifted = true;
            if x >= 0 && y >= 0 && x < self.w && y < self.h {
                return true;
            }
            self.batch.seq += 1;
            self.batch.dragging = Some(self.batch.seq);
            self.transfer(Method::Drag(self.batch.seq));
        }
        true
    }
    pub(super) fn transfer(&mut self, method: Method) {
        if self.batch.pending.is_some() {
            self.note("正在选择，请稍后再试");
            return;
        }
        let ids = self.ids();
        if ids.is_empty() {
            return;
        }
        let paste = matches!(&method, Method::Paste(..));
        if paste && (!self.target.valid() || self.target.hwnd == self.hwnd()) {
            self.note("请先在目标应用中打开剪藏，或直接拖出所选内容");
            return;
        }
        if self.submit(Job::Transfer(
            self.history.query.clone(),
            ids,
            method,
            self.batch.reverse,
        )) && paste
        {
            self.return_to_target();
        }
    }
    pub(super) fn export(&mut self) {
        if self.batch.pending.is_some() {
            self.note("正在选择，请稍后再试");
            return;
        }
        let ids = self.ids();
        if self.busy || ids.is_empty() {
            return;
        }
        self.busy = unsafe { PostMessageW(self.hwnd(), CHOOSE_DIR, 0, 0) != 0 };
        if self.busy {
            self.batch.export = Some((self.history.query.clone(), ids));
        }
    }
    pub(super) fn gestures(&self) -> bool {
        self.busy || self.splitting.is_some() || self.batch.press.is_some()
    }
}

// The folder picker and the OLE source both drive a nested message loop.
// Release VIEW's RefCell borrow first, including before entering the shell.
pub(super) fn choose_dir(h: HWND) {
    if !with(|s| s.busy).unwrap_or(false) {
        return;
    }
    let folder =
        unsafe { space_platform::folder::choose_dir(h, "将所选图片导出到文件夹") };
    with(|s| {
        s.busy = false;
        if let (Some(path), Some((query, ids))) = (folder, s.batch.export.take()) {
            s.submit(Job::Transfer(
                query,
                ids,
                Method::Export(path.into()),
                false,
            ));
        }
        s.invalidate();
    });
}

pub(super) fn drag(seq: u64, ids: Vec<i64>, data: Payload) {
    let Some(h) = with(|s| {
        if s.batch.dragging != Some(seq) || s.busy {
            return None;
        }
        let holding =
            unsafe { GetCapture() == s.hwnd() && GetAsyncKeyState(VK_LBUTTON as i32) < 0 };
        s.end_pointer(false);
        s.busy = holding;
        holding.then_some(s.hwnd())
    })
    .flatten() else {
        return;
    };
    let result = space_platform::com::drag::copy(h, &data.formats);
    with(|s| {
        s.busy = false;
        match result {
            Ok(true) => {
                s.submit(Job::dragged(ids, data.scratch));
                if s.pinned {
                    s.note("已拖出所选内容");
                } else {
                    s.hide(false);
                }
            }
            Ok(false) => s.blur(),
            Err(_) => s.note("此处无法拖放，请改用粘贴或导出"),
        }
    });
}
