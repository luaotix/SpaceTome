//! Restore workflow, result notification and readiness timer.
use super::*;
use space_core::grouped;

impl App {
    pub(super) fn read_report(&mut self) {
        let Ok(Some(bytes)) = space_storage::config::read(&self.report_path) else {
            return;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return;
        };
        let mut lines = text.lines();
        if let Some(key) = lines.next().and_then(|v| v.parse().ok()) {
            self.report = (key, lines.take(200).map(str::to_owned).collect());
        }
    }
    pub(super) unsafe fn run(&mut self, confirmed: bool) -> io::Result<()> {
        let Some(i) = self.current() else {
            return Ok(());
        };
        let p = &self.lib.items[i];
        if p.entries.is_empty() {
            self.state.status("请先添加窗口。");
            return Ok(());
        }
        let screen = screens().0;
        if !confirmed && p.screen != screen {
            self.state.overlay = Overlay::Prompt(Prompt {
                title: "显示器布局或工作区已改变".into(),
                info: "按原坐标恢复？不可见的位置会跳过。".into(),
                yes: Some(Act::Run),
            });
            return Ok(());
        }
        self.restore = Some(Restoring {
            screen,
            windows: self.scope.inventory(),
            answers: vec![],
        });
        self.resolve_next()
    }
    pub(super) unsafe fn resolve_next(&mut self) -> io::Result<()> {
        let i = self.state.index;
        let p = &self.lib.items[i];
        let state = self.restore.as_ref().unwrap();
        let mut answers = state.answers.iter();
        let mut question = None;
        let plan = resolve(p, &state.windows, &self.cache, |e, ws| {
            match answers.next() {
                Some(Some(i)) => Choice::Pick(*i),
                Some(None) => Choice::Skip,
                None => {
                    question = Some(Picker {
                        label: format!("{} · {}", e.exe, e.title),
                        windows: ws.iter().map(|w| (*w).clone()).collect(),
                        trial: false,
                    });
                    Choice::Cancel
                }
            }
        });
        let Some(plan) = plan else {
            self.picker = question;
            self.state.page = Page::Pick;
            self.state.layout.scroll[1].at = 0;
            return Ok(());
        };
        let (screen, areas) = screens();
        if state.screen != screen || areas.is_empty() {
            self.home();
            self.state.status("工作区已变化，请重新恢复。");
            return Ok(());
        }
        let mut next = self.lib.clone();
        next.last = p.id.clone();
        self.home();
        self.save(next, i)?;
        if SetTimer(self.ui.h, TIMER, 16, None) == 0 {
            return Err(io::Error::last_os_error());
        }
        ShowWindow(self.ui.h, SW_HIDE);
        self.pending = Some(Pending::start(plan, &self.scope, &areas));
        Ok(())
    }
    pub(super) unsafe fn poll(&mut self) {
        let Some(state) = self.pending.as_mut() else {
            return;
        };
        if !state.poll(&self.scope, &mut self.cache) {
            return;
        }
        KillTimer(self.ui.h, TIMER);
        let state = self.pending.take().unwrap();
        let total = self.lib.items[self.state.index].entries.len();
        self.state.status(&format!(
            "已恢复 {} / {} 个窗口。",
            grouped(state.done),
            grouped(total)
        ));
        if !state.errors().is_empty() {
            self.problems = state.errors().to_vec();
            self.state.page = Page::Problems;
            self.state.layout.scroll[1].at = 0;
            self.show_panel();
        } else if self.state.exit && !self.state.pin {
            self.quitting = true
        } else {
            ShowWindow(self.ui.h, SW_SHOWNOACTIVATE);
        }
    }
}
