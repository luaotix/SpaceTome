//! A list belongs to the open editor page. Never persist HWNDs or infer identity from titles.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mark {
    #[default]
    Free,
    Recorded(usize),
    Ambiguous {
        spare: usize,
    },
}

#[derive(Default)]
pub(super) struct WindowList {
    pub windows: Vec<Window>,
    pub picked: Vec<usize>,
    pub replacing: Option<usize>,
    pub marks: Vec<Mark>,
}

impl WindowList {
    pub fn new(replacing: Option<usize>) -> Self {
        Self {
            replacing,
            ..Default::default()
        }
    }

    fn update(&mut self, scheme: &Scheme, session: &Session, all: Vec<Window>) -> usize {
        let mut marks = vec![Mark::Free; all.len()];
        let known = session.get(&scheme.id);
        let mut unmatched = HashMap::new();
        for (row, entry) in scheme.entries.iter().enumerate() {
            if let Some(i) = known
                .and_then(|m| m.get(&entry.id))
                .and_then(|old| all.iter().position(|w| w.same(old)))
            {
                marks[i] = Mark::Recorded(row);
            } else {
                unmatched
                    .entry(identity(&entry.path, &entry.class))
                    .or_insert_with(Vec::new)
                    .push(row);
            }
        }
        // Count minimized/maximized windows too. A second Chrome window must not be
        // mistaken for the recorded one merely because the first is minimized.
        let mut groups = HashMap::new();
        for (i, w) in all.iter().enumerate() {
            if marks[i] == Mark::Free {
                groups
                    .entry(identity(&w.path, &w.class))
                    .or_insert_with(Vec::new)
                    .push(i);
            }
        }
        for (key, rows) in unmatched {
            let Some(candidates) = groups.get(&key) else {
                continue;
            };
            for &i in candidates {
                marks[i] = if rows.len() == 1 && candidates.len() == 1 {
                    Mark::Recorded(rows[0])
                } else {
                    Mark::Ambiguous {
                        spare: candidates.len().saturating_sub(rows.len()),
                    }
                };
            }
        }
        let (windows, marks): (Vec<_>, Vec<_>) =
            all.into_iter().zip(marks).filter(|(w, _)| w.normal).unzip();
        let prior = self.picked.len();
        self.picked = self
            .picked
            .iter()
            .filter_map(|&k| windows.iter().position(|w| w.same(&self.windows[k])))
            .collect();
        self.windows = windows;
        self.marks = marks;
        prior - self.picked.len()
    }

    pub fn blocked(&self, j: usize) -> bool {
        matches!(self.marks[j], Mark::Recorded(row) if Some(row) != self.replacing)
    }
}

impl App {
    pub(super) fn refresh_list(&mut self) -> usize {
        self.list.update(
            &self.lib.items[self.state.index],
            &self.cache,
            self.scope.inventory(),
        )
    }

    pub(super) fn check_window(&mut self, j: usize) {
        let list = &mut self.list;
        self.state.message.clear();
        if let Some(pos) = list.picked.iter().position(|&v| v == j) {
            list.picked.remove(pos);
        } else if list.blocked(j) {
            self.state
                .status("该窗口已记录，请在原窗口行选择「重新记录」。");
        } else {
            if list.replacing.is_some() {
                list.picked.clear()
            }
            list.picked.push(j);
        }
    }

    pub(super) unsafe fn save_selection(&mut self, confirmed: bool) -> io::Result<()> {
        let Some(i) = self.current() else {
            return Ok(());
        };
        let mut next = self.lib.clone();
        let p = &mut next.items[i];
        if p.mixed() {
            self.state
                .status("只有部分窗口开启了自动归位，请先关闭本方案的自动归位再修改窗口。");
            return Ok(());
        }
        let (now, areas) = screens();
        if !p.entries.is_empty() && p.screen != now {
            self.state.status("工作区已改变，请新建方案。");
            return Ok(());
        }
        if self.list.picked.is_empty() {
            self.state.status("请至少选择一个窗口。");
            return Ok(());
        }
        // Re-enumerate on commit, retaining checkbox order by live identity.
        let previous: Vec<_> = self
            .list
            .picked
            .iter()
            .map(|&k| self.list.windows[k].visible)
            .collect();
        if self.refresh_list() != 0 {
            self.state
                .status("有窗口已关闭或状态已变化，已保留其余选择，请核对。");
            return Ok(());
        }
        let list = &self.list;
        if list
            .picked
            .iter()
            .map(|&j| list.windows[j].visible)
            .ne(previous)
        {
            self.state
                .status("窗口位置或尺寸有变化，列表已刷新，请核对后再确认。");
            return Ok(());
        }
        let automatic = p.enabled();
        p.screen = now;
        let pid = p.id.clone();
        let mut cache = self.cache.get(&pid).cloned().unwrap_or_default();
        let mut last = 0;
        let mut warnings = Vec::new();
        for &j in &list.picked {
            let w = &list.windows[j];
            if list.blocked(j) {
                self.state
                    .status("所选窗口已记录，请取消勾选或在原窗口行重新记录。");
                return Ok(());
            }
            last = list.replacing.unwrap_or(p.entries.len());
            let key = p.entries.get(last).map(|e| e.id.clone()).unwrap_or_else(id);
            let mut e = w.entry(key.clone());
            if p.login
                && p.entries.iter().enumerate().any(|(k, other)| {
                    k != last && other.path.to_lowercase() == e.path.to_lowercase()
                })
            {
                self.state.status(&format!(
                    "登录方案只能记录一个 {} 窗口，请取消重复选择。",
                    e.exe
                ));
                return Ok(());
            }
            if let Mark::Ambiguous { spare } = list.marks[j] {
                let identity_key = identity(&w.path, &w.class);
                if list.replacing.is_none()
                    && list
                        .picked
                        .iter()
                        .filter(|&&k| {
                            let other = &list.windows[k];
                            identity(&other.path, &other.class) == identity_key
                        })
                        .count()
                        > spare
                {
                    self.state.status(&format!(
                        "{} 已有记录，最多还可添加 {spare} 个窗口。",
                        e.exe
                    ));
                    return Ok(());
                }
                if !warnings.contains(&e.exe) {
                    warnings.push(e.exe.clone())
                }
            }
            if let Some(old) = p.entries.get_mut(last) {
                e.placement.edges = old.placement.edges;
                e.launch.show = old.launch.show;
                if old.path.to_lowercase() == e.path.to_lowercase() {
                    e.launch.args = old.launch.args.clone();
                } else if !old.launch.args.is_empty() && !confirmed {
                    self.state.overlay = Overlay::Prompt(Prompt {
                        title: format!("改为记录「{}」？", e.exe),
                        info: format!(
                            "将保留贴边和启动状态，不会把 {} 的启动参数传给另一款软件。",
                            old.exe
                        ),
                        yes: Some(Act::Ok),
                    });
                    return Ok(());
                }
                if e.placement.edges != 0 {
                    let Some(aligned) = e.target(&areas) else {
                        self.state
                            .status("无法按原贴边方向放置，请调整窗口后刷新。");
                        return Ok(());
                    };
                    e.bounds = aligned;
                }
                *old = e;
            } else {
                if p.entries.is_empty() {
                    p.front = key.clone();
                }
                p.entries.push(e);
            }
            cache.insert(key, w.clone());
        }
        if automatic {
            if let Err(conflicts) = next.set_auto(i, true) {
                self.block(conflicts, true);
                return Ok(());
            }
        }
        if !warnings.is_empty() && !confirmed {
            self.state.overlay = Overlay::Prompt(Prompt {
                title: "请确认所选窗口".into(),
                info: format!(
                    "无法确定「{}」的旧记录对应哪个窗口。请确认没有选中其他行已记录的窗口。",
                    warnings.join("、")
                ),
                yes: Some(Act::Ok),
            });
            return Ok(());
        }
        self.state.message.clear();
        self.save(next, i)?;
        self.cache.insert(pid, cache);
        let message = std::mem::take(&mut self.state.message);
        self.home();
        self.state.message = message;
        self.state.row = Some(last);
        self.state.reveal = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(hwnd: isize) -> Window {
        let bounds = Bounds {
            x: 10,
            y: 30,
            w: 800,
            h: 600,
        };
        Window {
            hwnd,
            pid: 23,
            path: "test.exe".into(),
            class: "Browser".into(),
            title: "Same title".into(),
            normal: true,
            bounds,
            visible: bounds,
        }
    }

    #[test]
    fn refresh_tracks_the_window_not_title_or_index() {
        let mut list = WindowList::default();
        let scheme = Scheme::default();
        let session = Session::new();
        list.update(&scheme, &session, vec![sample(1), sample(2), sample(3)]);
        list.picked = vec![1, 0, 2];
        let mut second = sample(2);
        second.title = "Changed title".into();
        second.visible.w = 920;
        let mut reused = sample(3);
        reused.pid += 1;
        assert_eq!(
            list.update(
                &scheme,
                &session,
                vec![reused, sample(4), second, sample(1)]
            ),
            1
        );
        assert_eq!(list.picked, vec![2, 3]);
        assert_eq!(list.windows[list.picked[0]].visible.w, 920);
        let mut minimized = sample(1);
        minimized.normal = false;
        assert_eq!(list.update(&scheme, &session, vec![minimized]), 2);
        assert!(list.picked.is_empty());
    }

    #[test]
    fn duplicate_and_ambiguous_windows_after_reopen() {
        let first = sample(1);
        let second = sample(2);
        let scheme = Scheme {
            id: "test".into(),
            entries: vec![first.entry("A".into())],
            ..Default::default()
        };
        let mut list = WindowList::default();
        let mut session = Session::new();
        list.update(&scheme, &session, vec![first.clone()]);
        assert!(list.blocked(0));
        list.update(&scheme, &session, vec![first.clone(), second.clone()]);
        assert_eq!(list.marks, vec![Mark::Ambiguous { spare: 1 }; 2]);
        session
            .entry(scheme.id.clone())
            .or_default()
            .insert("A".into(), first.clone());
        list.update(&scheme, &session, vec![second.clone(), first.clone()]);
        assert_eq!(list.marks, vec![Mark::Free, Mark::Recorded(0)]);
        let mut hidden = first;
        hidden.normal = false;
        list.update(&scheme, &session, vec![hidden.clone(), second.clone()]);
        assert_eq!(list.marks, vec![Mark::Free]);
        list.update(&scheme, &Session::new(), vec![hidden, second]);
        assert_eq!(list.marks, vec![Mark::Ambiguous { spare: 1 }]);
    }
}
