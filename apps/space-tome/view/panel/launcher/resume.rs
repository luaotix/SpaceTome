//! A dismissed panel keeps its controls, navigation stack and filters in memory.
//! Remember only what would be lost during the next refresh. Never persist a
//! live window, a query snapshot or a key recording as a restore point.
use super::*;

pub(super) const DEFAULT_SECONDS: u32 = 30;
pub(super) const DURATIONS: [(u32, &str); 5] = [
    (0, "关闭"),
    (10, "10 秒"),
    (30, "30 秒"),
    (60, "1 分钟"),
    (120, "2 分钟"),
];

pub(super) struct Closed {
    pub at: Instant,
    pub position: Position,
    pub edit: Option<usize>,
}

impl Closed {
    pub(super) fn within(&self, seconds: u32, now: Instant) -> bool {
        now.saturating_duration_since(self.at) < Duration::from_secs(seconds.into())
    }
}

#[derive(Clone, Default)]
pub(super) struct Position {
    pub(super) start: usize,
    selected: usize,
    id: Option<String>,
    dashboard: Option<Op>,
}

impl State {
    pub(super) fn position(&self) -> Position {
        // A second close before Everything replied must keep the original row.
        if let Some(pending) = &self.results.restore {
            return pending.clone();
        }
        let selected = self.results.selected;
        let start = self.results.start;
        let id = if self.page == Page::History {
            self.cfg.history.get(start + selected).cloned()
        } else {
            self.results.rows.get(selected).map(|r| r.id.clone())
        };
        Position {
            start,
            selected,
            id,
            dashboard: self.dashboard_key,
        }
    }

    pub(super) fn restore_position(&mut self, position: Position) {
        self.rebuild(position.start, false, false);
        if self.file_mode && self.picker.is_none() {
            self.results.restore = Some(position);
        } else {
            self.restore_selection(position);
        }
    }

    pub(super) fn restore_selection(&mut self, position: Position) {
        let selected = position.selected;
        self.results.selected = position
            .id
            .as_ref()
            .and_then(|id| {
                if self.page == Page::History {
                    self.cfg
                        .history
                        .iter()
                        .skip(self.results.start)
                        .take(self.count())
                        .position(|entry| entry == id)
                } else if self
                    .results
                    .rows
                    .get(selected)
                    .is_some_and(|row| &row.id == id)
                {
                    // An app can be both recent and pinned. Keep the same occurrence.
                    Some(selected)
                } else {
                    self.results.rows.iter().position(|row| &row.id == id)
                }
            })
            .unwrap_or_else(|| selected.min(self.count().saturating_sub(1)));
        self.dashboard_key = position.dashboard;
        if self.visible {
            self.invalidate();
        }
    }

    pub(super) fn dismiss(&mut self, return_focus: bool) {
        if !self.visible || self.recovery.applying() {
            return;
        }
        // Launching can take foreground before ShellExecute returns.
        // Never turn that focus change into a suspended search.
        if self.cfg.resume_seconds != 0 && !self.results.dispatched {
            let focus = unsafe { GetFocus() };
            self.closed = Some(Closed {
                at: Instant::now(),
                position: self.position(),
                edit: self.edits.iter().position(|&h| h == focus),
            });
        }
        self.hide(return_focus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reopen_during_the_selected_interval() {
        let at = Instant::now();
        let closed = Closed {
            at,
            position: Position {
                start: 0,
                selected: 0,
                id: None,
                dashboard: None,
            },
            edit: None,
        };
        assert!(!closed.within(0, at));
        for seconds in [10u32, 30, 60, 120] {
            let limit = at + Duration::from_secs(seconds.into());
            assert!(closed.within(seconds, limit - Duration::from_millis(1)));
            assert!(!closed.within(seconds, limit));
            assert!(!closed.within(seconds, limit + Duration::from_secs(1)));
        }
    }
}
