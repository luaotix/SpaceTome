//! Selections use immutable item IDs, even when new copies move the rows.
//! The window never fetches binary formats synchronously during a mouse move.
use super::*;
use crate::clip::transfer::Payload;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
struct Press {
    x: i32,
    y: i32,
    target: PressTarget,
}

#[derive(Clone, Copy)]
enum PressTarget {
    Card {
        id: i64,
        collapse: bool,
        source: bool,
    },
    Label(u32),
}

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
    press: Option<Press>,
    pub(super) order: reorder::Drag,
    dragging: Option<u64>,
    // Keep the identities from lift-off, even when a new history page
    // arrives or the mouse returns from outside before the payload is ready.
    pub(super) lifted: Vec<i64>,
    pub(super) lifted_label: Option<u32>,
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
    pub(super) fn press_row(&mut self, x: i32, y: i32, id: i64, flags: usize, source: bool) {
        self.cancel_collapse();
        let ctrl = flags & 8 != 0;
        let shift = flags & 4 != 0;
        let collapse = !ctrl && !shift && self.multiple() && self.batch.marked.contains(&id);
        if !source && !collapse {
            self.select_key(id, ctrl, shift);
        }
        self.batch.press = Some(Press {
            x,
            y,
            target: PressTarget::Card {
                id,
                collapse: collapse && !source,
                source,
            },
        });
        unsafe {
            SetCapture(self.hwnd());
        }
    }
    pub(super) fn press_label(&mut self, x: i32, y: i32, id: u32) {
        self.batch.press = Some(Press {
            x,
            y,
            target: PressTarget::Label(id),
        });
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
    pub(super) fn lifting(&self) -> bool {
        !self.batch.lifted.is_empty() || self.batch.lifted_label.is_some()
    }
    pub(super) fn drop_target(&self, op: Option<Op>) -> Option<Shelf> {
        if self.batch.lifted.is_empty() {
            return None;
        }
        match op? {
            Op::Label(k) => Some(Shelf::Label(k)),
            Op::Favorites | Op::NewLabel => Some(Shelf::Favorites),
            Op::Important => Some(Shelf::Important),
            // Never remove existing groups as a side effect of a drop.
            Op::Untagged
                if self.batch.lifted.iter().all(|id| {
                    self.history
                        .page
                        .items
                        .iter()
                        .any(|e| e.id == *id && e.labels.is_empty())
                }) =>
            {
                Some(Shelf::Favorites)
            }
            _ => None,
        }
    }
    pub(super) fn drag_tip(&self) -> Option<String> {
        if !self.lifting() {
            return None;
        }
        if self.batch.lifted_label.is_some() {
            return Some(
                if self.label_insertion().is_some() {
                    "松开鼠标移动分组    贴边滚动    Esc 取消"
                } else {
                    "上下拖动分组排序    收藏和未分类位置固定    Esc 取消"
                }
                .into(),
            );
        }
        Some(match self.drop_target(self.hot) {
            Some(Shelf::Label(k)) => format!("松开鼠标，加入文匣分组「{}」", self.label_name(k)),
            Some(Shelf::Favorites) => "松开鼠标，加入文匣".into(),
            Some(Shelf::Important) => "松开鼠标，加入文匣并收藏".into(),
            _ if self.batch.dragging.is_some() => "正在准备拖放，请保持按住鼠标…".into(),
            _ if self.hot == Some(Op::Untagged) => "已有分组会保留，请拖到文匣或具体分组".into(),
            _ if self.insertion().is_some() => {
                "松开鼠标移到插入线处    贴边滚动    Esc 取消".into()
            }
            _ if self.history.query.shelf.collection() => {
                "上下拖动排序，也可拖到其他分组或应用    Esc 取消".into()
            }
            _ if self.history.query.shelf == Shelf::History => {
                "上下拖动排序，也可拖到文匣或其他应用    Esc 取消".into()
            }
            _ => "拖到其他应用或左侧文匣分组    滚轮查找分组    Esc 取消".into(),
        })
    }
    pub(super) fn drop_at(&mut self, x: i32, y: i32) {
        let Some(press) = self.batch.press else {
            return;
        };
        let (id, source) = match press.target {
            PressTarget::Label(id) => {
                let dragging = self.batch.lifted_label.is_some();
                let gap = self.label_gap_at(x, y);
                let open = if dragging {
                    false
                } else {
                    self.rebuild_hits();
                    self.hit(x, y) == Some(Op::Label(id))
                };
                self.end_pointer(false);
                if let Some((target, after, _)) = gap {
                    self.update(Edit::ReorderLabel { id, target, after });
                } else if open {
                    self.run(Op::Label(id));
                }
                return;
            }
            PressTarget::Card { id, source, .. } => (id, source),
        };
        // A layout change can clear hits between two pointer messages.
        if self.lifting() || source {
            self.rebuild_hits();
        }
        let hit = self.hit(x, y);
        let onto = self.drop_target(hit);
        let gap = self.gap_at(x, y);
        let ids = std::mem::take(&mut self.batch.lifted);
        let click = ids.is_empty();
        self.end_pointer(click);
        if let Some(target) = onto {
            self.update(Edit::Collect(ids, target));
        } else if let Some(gap) = gap {
            self.update(Edit::Reorder {
                view: self.history.query.clone(),
                ids,
                target: gap.target,
                after: gap.after,
            });
        } else if click && source {
            let source = Op::Card(id, actions::CardOp::Source);
            if hit == Some(source) {
                self.run(source);
            }
        }
        if !click {
            self.hot = None;
            self.invalidate();
        }
    }
    pub(super) fn end_pointer(&mut self, click: bool) {
        self.stop_reorder();
        let press = self.batch.press.take();
        let dragged = self.lifting() || self.batch.dragging.is_some();
        self.batch.dragging = None;
        self.batch.lifted.clear();
        self.batch.lifted_label = None;
        if dragged {
            self.hot = None;
            self.invalidate();
        }
        unsafe {
            if press.is_some() && GetCapture() == self.hwnd() {
                ReleaseCapture();
            }
        }
        if click && !dragged {
            if let Some(Press {
                target:
                    PressTarget::Card {
                        id, collapse: true, ..
                    },
                ..
            }) = press
            {
                // Windows dispatches the first button-up before WM_LBUTTONDBLCLK.
                self.batch.deferred = Some(id);
                unsafe {
                    SetTimer(self.hwnd(), window::MULTI, GetDoubleClickTime(), None);
                }
            }
        }
    }
    pub(super) fn moving(&mut self, x: i32, y: i32, flags: usize) -> bool {
        let Some(Press {
            x: px,
            y: py,
            target,
        }) = self.batch.press
        else {
            return false;
        };
        if flags & 1 == 0 {
            self.end_pointer(false);
            return false;
        }
        let first = !self.lifting();
        if first && ((x - px).abs().max((y - py).abs()) < 5 || self.batch.pending.is_some()) {
            return true;
        }
        let (id, source) = match target {
            PressTarget::Label(id) => {
                if first {
                    self.batch.lifted_label = Some(id);
                    self.hot = None;
                    self.cards.hover = 0;
                    self.invalidate();
                }
                // Moving a label never selects it, changes group membership,
                // or starts an external transfer, even outside the window.
                self.track_reorder(x, y, py);
                return true;
            }
            PressTarget::Card { id, source, .. } => (id, source),
        };
        if first {
            if source && !self.batch.marked.contains(&id) {
                if !self.history.page.items.iter().any(|e| e.id == id) {
                    self.end_pointer(false);
                    return true;
                }
                self.select_one(id);
            }
            let ids = self.ids();
            if !ids.contains(&id) {
                self.end_pointer(false);
                return true;
            }
            self.batch.lifted = ids;
            self.close_preview();
            self.hint.cancel(self.hwnd(), HINT);
            self.cards.hover = 0;
            self.rebuild_hits();
        }
        self.track_reorder(x, y, py);
        let over = self.hit(x, y);
        let inside = (0..self.w).contains(&x) && (0..self.h).contains(&y);
        if first || self.hot != over || inside == self.batch.dragging.is_some() {
            self.hot = over;
            self.invalidate();
        }
        if inside {
            self.batch.dragging = None;
        } else if self.batch.dragging.is_none() {
            self.batch.seq += 1;
            let seq = self.batch.seq;
            if self.submit(Job::Transfer(
                self.history.query.clone(),
                self.batch.lifted.clone(),
                Method::Drag(seq),
                self.batch.reverse,
            )) {
                self.batch.dragging = Some(seq);
            } else {
                self.end_pointer(false);
            }
        }
        true
    }
    pub(super) fn transfer(&mut self, method: Method) {
        if self.batch.pending.is_some() {
            super::super::delivery_failed("正在选择，请稍后再试");
            return;
        }
        let ids = self.ids();
        if ids.is_empty() {
            return;
        }
        let paste = matches!(&method, Method::Paste(..));
        if paste && (!self.target.valid() || self.target.hwnd == self.hwnd()) {
            super::super::delivery_failed("请先在目标应用中打开剪藏，或直接拖出所选内容");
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
            super::super::delivery_failed("正在选择，请稍后再试");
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
        self.busy
            || self.splitting.is_some()
            || self.batch.press.is_some()
            || self.bar.dragging()
            || self.lens.bar.dragging()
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

pub(super) fn drag(seq: u64, result: Output<(Vec<i64>, Payload)>) {
    let Some((h, ids, data)) = with(|s| {
        if s.batch.dragging != Some(seq) || s.busy {
            return None;
        }
        let (ids, data) = match result {
            Ok(items) => items,
            Err(msg) => {
                s.end_pointer(false);
                super::super::delivery_failed(msg);
                return None;
            }
        };
        let holding = unsafe {
            let primary = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                VK_RBUTTON
            } else {
                VK_LBUTTON
            };
            GetCapture() == s.hwnd() && GetAsyncKeyState(primary as i32) < 0
        };
        s.end_pointer(false);
        s.busy = holding;
        holding.then_some((s.hwnd(), ids, data))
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
            Err(_) => super::super::delivery_failed("此处无法拖放，请改用粘贴或导出"),
        }
    });
}
