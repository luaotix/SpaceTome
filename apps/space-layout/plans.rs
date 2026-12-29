//! Scheme selection, naming and persistence. Publish a change only after save.
use super::*;

impl App {
    pub(super) unsafe fn save(&mut self, next: Library, select: usize) -> io::Result<()> {
        let refresh = matches!(self.scope, Scope::Desktop) && !self.lib.auto().eq(next.auto());
        self.store.save(&next)?;
        self.visits.branch();
        self.lib = next;
        self.state.index = select.min(self.lib.items.len().saturating_sub(1));
        if refresh && !reload_host() {
            self.state
                .status("已保存。请启动或重启同一目录的 SpaceTome 本体以加载自动归位设置。");
        }
        Ok(())
    }

    pub(super) unsafe fn record_pair(&mut self) -> io::Result<()> {
        let Scope::Examples(_) = self.scope else {
            return Ok(());
        };
        let pair = self.scope.inventory();
        if pair.len() != 2 || pair.iter().any(|w| !w.normal) {
            self.state
                .status("请将两个示例窗口还原为普通大小后再记录。");
            return Ok(());
        }
        let mut next = self.lib.clone();
        if next.items.is_empty() {
            next.items.push(Scheme {
                id: id(),
                name: "双窗示例".into(),
                ..Default::default()
            });
        }
        let i = self.state.index;
        let p = &mut next.items[i];
        p.screen = screens().0;
        p.entries = pair.into_iter().map(|w| w.entry(w.class.clone())).collect();
        self.save(next, i)
    }

    pub(super) unsafe fn mix(&mut self) {
        let Scope::Examples(_) = self.scope else {
            return;
        };
        let a = area(self.ui.h);
        for (i, w) in self.scope.inventory().iter().enumerate() {
            let b = Bounds {
                x: a.x + if i == 0 { a.w / 2 } else { a.w / 10 },
                y: a.y + a.h / 8 + i as i32 * a.h / 3,
                w: a.w / 3,
                h: a.h / 3,
            };
            self.scope.request(w, b);
            SetWindowPos(
                w.hwnd,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.state
            .status("示例窗口已移开。按 Enter 恢复刚才的方案。");

        SetFocus(self.ui.h);
    }
    pub(super) fn current(&self) -> Option<usize> {
        self.lib
            .items
            .get(self.state.index)
            .map(|_| self.state.index)
    }
    pub(super) fn home(&mut self) {
        self.list = Default::default();
        self.state.page = Page::Home;
        self.state.close_overlay();
        self.state.message.clear();
        self.picker = None;
        self.restore = None;
    }
    pub(super) unsafe fn select(&mut self, i: usize, row: Option<usize>) {
        self.cancel_edit();
        self.home();
        self.state.index = i;
        self.state.row = row;
        self.state.reveal = true;
        self.state.layout.scroll[1].at = 0;
        if let Some(p) = self.lib.items.get(i) {
            if let Some(g) = self.lib.groups.iter_mut().find(|g| g.name == p.group) {
                g.folded = false;
            }
        }
        SetFocus(self.ui.h);
    }
    pub(super) fn block(&mut self, conflicts: Vec<(String, Option<usize>)>, adding: bool) {
        let first = conflicts.iter().find_map(|c| c.1);
        let info = conflicts
            .iter()
            .map(|(name, owner)| match owner {
                Some(i) => format!("{} 已在「{}」中自动归位。", name, self.lib.items[*i].name),
                None => format!("{name} 在同一方案中出现多次。"),
            })
            .collect::<Vec<_>>()
            .join("  ");
        self.state.overlay = Overlay::Prompt(Prompt {
            title: if adding {
                "无法保存更改，原方案保持不变".into()
            } else {
                format!(
                    "「{}」未开启自动归位",
                    self.lib.items[self.state.index].name
                )
            },
            info: format!("{info} 请先移除重复项或关闭原方案的自动归位。"),
            yes: first.map(|i| Act::Go(i, None)),
        });
    }
    pub(super) unsafe fn toggle(&mut self, i: usize) -> io::Result<()> {
        if !self.state.desktop {
            return Ok(());
        }
        let mut next = self.lib.clone();
        if next.items[i].entries.is_empty() {
            self.state.status("请先添加窗口。");
            return Ok(());
        }
        if let Err(conflicts) = next.set_auto(i, !next.items[i].enabled()) {
            self.block(conflicts, false);
            return Ok(());
        }
        self.save(next, self.state.index)
    }
    pub(super) unsafe fn name(&mut self, kind: Name) -> io::Result<()> {
        let text = title(GetDlgItem(self.ui.h, INPUT as i32)).trim().to_owned();
        let i = self.state.index;
        let mut next = self.lib.clone();
        let group = matches!(kind, Name::NewGroup | Name::Group(_));
        let duplicate = if group {
            next.groups.iter().enumerate().any(|(j, g)| {
                kind != Name::Group(j) && g.name.to_lowercase() == text.to_lowercase()
            })
        } else {
            next.items
                .iter()
                .enumerate()
                .any(|(j, p)| kind != Name::Plan(j) && p.name.to_lowercase() == text.to_lowercase())
        };
        if text.is_empty() || duplicate {
            self.state.status("请输入未使用过的名称。");
            return Ok(());
        }
        let mut new = i;
        match kind {
            Name::Group(j) => {
                let old = std::mem::replace(&mut next.groups[j].name, text.clone());
                for p in &mut next.items {
                    if p.group == old {
                        p.group = text.clone()
                    }
                }
            }
            Name::NewGroup => next.groups.push(Group {
                name: text,
                folded: false,
            }),
            Name::Plan(j) => next.items[j].name = text,
            Name::New(g) => {
                new = next.items.len();
                next.items.push(Scheme {
                    id: id(),
                    name: text,
                    group: g.map(|j| next.groups[j].name.clone()).unwrap_or_default(),
                    screen: screens().0,
                    ..Default::default()
                })
            }
        }
        self.save(next, new)?;
        self.state.close_overlay();
        self.state.message.clear();
        SetFocus(self.ui.h);
        if matches!(kind, Name::New(_)) {
            self.select(new, None)
        }
        Ok(())
    }
    pub(super) unsafe fn move_to(
        &mut self,
        from: usize,
        group: Option<usize>,
        target: Option<(usize, bool)>,
    ) -> io::Result<()> {
        let mut next = self.lib.clone();
        let mut item = next.items.remove(from);
        item.group = group
            .map(|j| {
                next.groups[j].folded = false;
                next.groups[j].name.clone()
            })
            .unwrap_or_default();
        let dest = target
            .map(|(j, below)| j - usize::from(from < j) + usize::from(below))
            .unwrap_or(next.items.len())
            .min(next.items.len());
        next.items.insert(dest, item);
        self.save(next, dest)?;
        self.select(dest, None);
        Ok(())
    }
}
