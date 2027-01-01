use super::*;
use space_core::grouped;
pub(crate) struct Draft {
    pub(crate) entry: Entry,
    pub(crate) fields: [String; ARGS - WIDTH + 1],
    pub(crate) work: Bounds,
    pub(crate) screen: String,
}

pub struct Editor {
    pub entry: Entry,
    pub valid: bool,
    pub(crate) screen: String,
    pub(crate) areas: Vec<Bounds>,
    pub(crate) work: Bounds,
    original: Option<Window>,
    trial: Option<Entry>,
    retry: bool,
    pub scroll: i32,
}
impl Editor {
    pub(crate) fn trying_window(&self) -> bool {
        self.original.is_some()
    }
}
fn numbers(b: Bounds) -> [i32; 4] {
    [b.w, b.h, b.x, b.y]
}
impl App {
    pub(crate) unsafe fn begin_edit(&mut self, j: usize, draft: Option<Box<Draft>>) {
        let (screen, areas) = screens();
        let (entry, screen, work) = if let Some(draft) = draft {
            // Restore the raw text, including an unfinished number, before
            // choosing which controls should be enabled and focused.
            for (n, text) in draft.fields.iter().enumerate() {
                self.ui.value(WIDTH + n, text);
            }
            (draft.entry, draft.screen, draft.work)
        } else {
            let entry = self.lib.items[self.state.index].entries[j].clone();
            let Some(work) = entry.bounds.work(&areas).or_else(|| areas.first().copied()) else {
                return;
            };
            for (i, v) in numbers(entry.bounds).into_iter().enumerate() {
                self.ui.value(WIDTH + i, &v.to_string())
            }
            self.ui.value(ARGS, &entry.launch.args);
            (entry, screen, work)
        };
        self.state.row = Some(j);
        self.state.page = Page::Edit;
        self.state.message.clear();
        self.edit = Some(Editor {
            entry,
            screen,
            areas,
            work,
            original: None,
            trial: None,
            retry: false,
            valid: false,
            scroll: self.state.layout.scroll[1].at,
        });
        self.update_fields();
        self.focus_first_edit();
    }

    unsafe fn focus_first_edit(&mut self) {
        self.ui.next_focus =
            (WIDTH..=ARGS).find(|id| IsWindowEnabled(GetDlgItem(self.ui.h, *id as i32)) != 0);
    }

    // Derive every intermediate value from the original press to avoid accumulating rounding.
    pub unsafe fn preview_drag(&mut self, edge: u8, mut b: Bounds, dx: i32, dy: i32) {
        let Some(ed) = &self.edit else {
            return;
        };
        let flags = ed.entry.placement.edges;
        let scale = |v: i32| (v as f64 / self.state.layout.ratio).round() as i32;
        let dx = scale(dx);
        let dy = scale(dy);
        match edge {
            SNAP_LEFT => {
                let w = b.w.saturating_sub(dx).clamp(1, 65535);
                b.x = b.x.saturating_add(b.w - w);
                b.w = w;
            }
            SNAP_RIGHT => b.w = b.w.saturating_add(dx).clamp(1, 65535),
            SNAP_TOP => {
                let h = b.h.saturating_sub(dy).clamp(1, 65535);
                b.y = b.y.saturating_add(b.h - h);
                b.h = h;
            }
            SNAP_BOTTOM => b.h = b.h.saturating_add(dy).clamp(1, 65535),
            _ => {
                if flags & 3 == 0 {
                    b.x = b.x.saturating_add(dx)
                }
                if flags & 12 == 0 {
                    b.y = b.y.saturating_add(dy)
                }
            }
        }
        let Some(b) = ed.entry.placement.align(b, ed.work) else {
            return;
        };
        for (i, n) in numbers(b).into_iter().enumerate() {
            self.ui.value(WIDTH + i, &n.to_string())
        }
        self.update_fields();
    }
    pub unsafe fn update_fields(&mut self) {
        let Some(ed) = &mut self.edit else { return };
        let flags = ed.entry.placement.edges;
        let locked = layout::locked_fields(flags);
        let focused = GetDlgCtrlID(GetFocus()) as usize;
        let move_focus = (WIDTH..ARGS).contains(&focused) && locked[focused - WIDTH];
        if move_focus {
            SetFocus(self.ui.h);
        }
        let mut n = numbers(ed.entry.bounds);
        let mut valid = true;
        for i in 0..4 {
            let h = GetDlgItem(self.ui.h, (WIDTH + i) as i32);
            EnableWindow(h, (!locked[i]) as i32);
            if !locked[i] {
                if let Ok(value) = title(h).trim().parse() {
                    n[i] = value
                } else {
                    valid = false
                }
            }
        }
        let b = Bounds {
            w: n[0],
            h: n[1],
            x: n[2],
            y: n[3],
        };
        if flags == 0 {
            if let Some(a) = b.work(&ed.areas) {
                ed.work = a
            }
        }
        ed.entry.placement.precise = true;
        ed.valid = false;
        if valid && b.w <= 65535 && b.h <= 65535 {
            if let Some(b) = ed.entry.placement.align(b, ed.work) {
                ed.entry.bounds = b;
                for (i, v) in numbers(b).into_iter().enumerate() {
                    if locked[i] {
                        self.ui.value(WIDTH + i, &v.to_string())
                    }
                }
                ed.valid = ed.entry.target(&ed.areas) == Some(b);
            }
        }
        if !ed.valid {
            self.state.status("请检查尺寸、坐标和标题栏位置。")
        } else if self.state.message.starts_with("请检查") {
            self.state.message.clear()
        }
        if move_focus {
            self.focus_first_edit();
        }
    }
    pub unsafe fn cancel_edit(&mut self) {
        KillTimer(self.ui.h, VERIFY);
        if let Some(ed) = self.edit.take() {
            self.state.layout.scroll[1].at = ed.scroll;
            if let Some(old) = ed.original {
                if !self
                    .scope
                    .read(old.hwnd)
                    .filter(|w| w.same(&old) && w.normal)
                    .is_some_and(|w| self.scope.request(&w, old.bounds))
                {
                    self.state.status("窗口状态已改变，无法恢复试用前的位置。")
                }
            }
        }
    }
    pub unsafe fn end_edit(&mut self, save: bool, pick: Option<Window>) -> io::Result<()> {
        self.update_fields();
        let Some(ed) = &self.edit else { return Ok(()) };
        if !ed.valid {
            return Ok(());
        }
        if ed.screen != screens().0 {
            self.state.status("工作区已改变，请取消后重新打开。");
            return Ok(());
        }
        let i = self.state.index;
        let mut e = ed.entry.clone();
        if save {
            e.launch.args = title(GetDlgItem(self.ui.h, ARGS as i32));
            let mut next = self.lib.clone();
            next.items[i].entries[self.state.row.unwrap()] = e.clone();
            self.state.message.clear();
            self.save(next, i)?;
            let ed = self.edit.as_mut().unwrap();
            if ed.trial.as_ref().is_some_and(|t| t.bounds == e.bounds) {
                ed.original = None
            }
            self.cancel_edit();
            self.state.page = Page::Home;
            SetFocus(self.ui.h);
            return Ok(());
        }
        let p = &self.lib.items[i];
        let matches = |w: &Window| identity(&w.path, &w.class) == identity(&e.path, &e.class);
        let w = if let Some(w) = ed.original.as_ref().or(pick.as_ref()) {
            self.scope.read(w.hwnd).filter(|c| c.same(w))
        } else {
            let candidates: Vec<_> = self.scope.inventory().into_iter().filter(matches).collect();
            let known = self.cache.get(&p.id).and_then(|m| m.get(&e.id));
            if let Some(w) = candidates.iter().find(|w| known.is_some_and(|k| w.same(k))) {
                Some(w.clone())
            } else if candidates.is_empty() {
                None
            } else if candidates.len() == 1
                && p.entries
                    .iter()
                    .filter(|v| identity(&v.path, &v.class) == identity(&e.path, &e.class))
                    .count()
                    == 1
            {
                candidates.into_iter().next()
            } else {
                self.picker = Some(Picker {
                    label: e.exe.clone(),
                    windows: candidates,
                    trial: true,
                });
                self.state.page = Page::Pick;
                self.state.layout.scroll[1].at = 0;
                return Ok(());
            }
        };
        let Some(w) = w else {
            self.state.status("未找到目标窗口，仍可保存。");
            return Ok(());
        };
        if !w.normal || !e.request(&self.scope, &w) {
            self.state.status("无法试应用，请确认窗口为普通大小。");
            return Ok(());
        }
        let ed = self.edit.as_mut().unwrap();
        ed.original.get_or_insert(w);
        ed.trial = Some(e);
        ed.retry = true;
        self.state.status("正在核对窗口位置…");
        SetTimer(self.ui.h, VERIFY, 180, None);
        Ok(())
    }
    pub unsafe fn verify_trial(&mut self) {
        KillTimer(self.ui.h, VERIFY);
        let Some(ed) = &mut self.edit else { return };
        if let (Some(start), Some(target)) = (&ed.original, &ed.trial) {
            if let Some(w) = self
                .scope
                .read(start.hwnd)
                .filter(|w| w.same(start) && w.normal)
            {
                if target.reached(&w) {
                    self.state.status("已试应用，取消可恢复原位置。")
                } else if ed.retry && ed.screen == screens().0 && target.request(&self.scope, &w) {
                    ed.retry = false;
                    SetTimer(self.ui.h, VERIFY, 360, None);
                } else {
                    let b = w.visible;
                    self.state.status(&format!(
                        "实际 {} × {}  ({}, {})",
                        grouped(b.w),
                        grouped(b.h),
                        grouped(b.x),
                        grouped(b.y)
                    ))
                }
            } else {
                self.state.status("窗口已关闭或状态改变。")
            }
        }
    }
}
