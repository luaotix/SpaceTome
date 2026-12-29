//! One command path for keyboard, mouse, menus and confirmation.
use super::ui::{Menu as Tools, Name as Naming};
use super::*;
use std::result::Result::Ok;
use Act::*;

impl App {
    unsafe fn cancel(&mut self) {
        if !matches!(self.state.overlay, Overlay::None) {
            if self.state.naming().is_some() {
                self.state.message.clear();
                SetFocus(self.ui.h);
            }
            self.state.close_overlay();
            return;
        }
        if self.state.page == Page::Pick && self.picker.as_ref().is_some_and(|pick| pick.trial) {
            self.picker = None;
            self.state.page = Page::Edit;
            return;
        }
        if self.state.page == Page::Home {
            self.quitting = true;
            return;
        }
        self.home();
        self.cancel_edit();
        SetFocus(self.ui.h);
    }
    pub(super) unsafe fn act(&mut self, action: Act, double: bool) -> io::Result<()> {
        let from = matches!(
            action,
            Plan(_) | Go(..) | Row(_) | Edit(_) | Rules | Add(_) | Cancel
        )
        .then(|| self.location(false))
        .flatten();
        self.apply(action, double)?;
        if let Some(previous) = from {
            self.arrived(
                previous,
                matches!(action, Cancel) || action == Rules && self.state.page == Page::Home,
            );
        }
        Ok(())
    }
    unsafe fn apply(&mut self, action: Act, double: bool) -> io::Result<()> {
        if self.pending.is_some() || !self.state.overlay.allows(action) {
            return Ok(());
        }
        if action == Cancel {
            self.cancel();
            return Ok(());
        }
        if self.state.menu().is_some() {
            self.state.close_overlay();
            if action == Blank {
                return Ok(());
            }
        }
        if let (Some(name), Act::Ok) = (self.state.naming(), action) {
            self.name(name)?;
            return Ok(());
        }
        let confirmed = self.state.prompt().and_then(|p| p.yes) == Some(action);
        if !action.keeps_overlay() {
            self.state.close_overlay();
        }
        let h = self.ui.h;
        let i = self.state.index;
        self.state.focus = None;
        match action {
            Blank | Scroll(_) | Dismiss | Handle(_) => {}
            Maximize => {
                ShowWindow(
                    h,
                    if IsZoomed(h) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            }
            Theme(t) => self.choose_theme(t)?,
            Solo(v) => self.state.solo = v,
            Close => self.quitting = true,
            Drag => {
                ReleaseCapture();
                SendMessageW(
                    h,
                    WM_NCLBUTTONDOWN,
                    HTCAPTION as usize,
                    GetMessagePos() as isize,
                );
            }
            Min => {
                ShowWindow(h, SW_MINIMIZE);
            }
            Pin => {
                self.state.pin = !self.state.pin;
                SetWindowPos(
                    h,
                    if self.state.pin {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            ExitAfter => self.state.exit = !self.state.exit,
            Mix => self.mix(),
            Menu(kind) => {
                if !matches!(kind, Tools::Themes | Tools::Entry(_)) && self.state.page != Page::Home
                {
                    self.home();
                    self.cancel_edit();
                }
                self.state.layout.scroll[2].at = 0;
                self.state.overlay = Overlay::Menu(kind, self.state.point.0, self.state.point.1);
            }
            Toggle(j) => self.toggle(j)?,
            Mode(show) => {
                if let Some(ed) = &mut self.edit {
                    ed.entry.launch.show = show;
                }
            }
            Login | LaunchPlan if self.state.desktop => {
                use space_protocol::window::{LAYOUT_REQUEST, START_LAYOUT};
                let s = &self.lib.items[i];
                if !(action == Login && s.login) && !s.launchable() {
                    self.state
                        .status("启动布局需要至少一个窗口，每款软件只能出现一次。");
                    return Ok(());
                }
                if action == Login {
                    if !s.login && !confirmed {
                        let note = self
                            .lib
                            .items
                            .iter()
                            .find(|v| v.login)
                            .map(|v| format!("将替换「{}」的登录设置。", v.name))
                            .unwrap_or_default();
                        self.state.overlay = Overlay::Prompt(Prompt {
                            title:format!("登录时启动「{}」？",s.name),
                            info:format!("{note}下次登录时启动缺少的软件，并调整已有窗口。请确认程序和参数可信。其他计划任务不会自动停用。"),
                            yes:Some(Login),
                        });
                        return Ok(());
                    }
                    let on = !s.login;
                    let mut next = self.lib.clone();
                    for (j, p) in next.items.iter_mut().enumerate() {
                        p.login = on && j == i;
                    }
                    self.save(next, i)?;
                    self.state.status(if on {
                        "已设置为下次登录时启动。"
                    } else {
                        "已关闭登录时启动。"
                    });
                } else {
                    if !confirmed && s.screen != screens().0 {
                        self.state.overlay = Overlay::Prompt(Prompt {
                            title: "工作区已改变".into(),
                            info: "将启动缺少的软件，按当前工作区贴边，跳过不可见位置。".into(),
                            yes: Some(LaunchPlan),
                        });
                        return Ok(());
                    }
                    let mut next = self.lib.clone();
                    next.last = s.id.clone();
                    let key = s.fingerprint();
                    self.save(next, i)?;
                    let prop = wide(LAYOUT_REQUEST);
                    if SetPropW(h, prop.as_ptr(), key as isize) == 0
                        || !post_host(START_LAYOUT, key, h)
                    {
                        RemovePropW(h, prop.as_ptr());
                        self.state.status("请先启动同目录的 SpaceTome 本体。");
                    } else {
                        self.report = Default::default();
                        self.state.status("正在启动布局，关闭面板后仍会继续。");
                    }
                }
            }
            Login | LaunchPlan => {}
            Rules => {
                let open = self.state.page != Page::Rules;
                self.home();
                self.cancel_edit();
                self.state.layout.scroll[1].at = 0;
                if open {
                    self.state.page = Page::Rules
                }
            }
            Plan(j) => {
                self.select(j, None);
                if double {
                    self.run(false)?
                }
            }
            Go(j, row) => self.select(j, row),
            Row(j) => {
                self.state.row = Some(j);
                self.state.reveal = true;
                if double {
                    self.begin_edit(j, None)
                }
            }
            Edit(j) => self.begin_edit(j, None),
            Edge(bit) => {
                if let Some(ed) = self.edit.as_mut() {
                    ed.entry.placement.edges ^= bit;
                    self.update_fields()
                }
            }
            Trial => self.end_edit(false, None)?,
            Name(kind) => {
                self.home();
                self.cancel_edit();
                if let Naming::New(Some(j)) = kind {
                    self.lib.groups[j].folded = false;
                }
                let value = match kind {
                    Naming::Group(j) => self.lib.groups[j].name.as_str(),
                    Naming::Plan(j) => self.lib.items[j].name.as_str(),
                    _ => "",
                };
                self.state.overlay = Overlay::Naming(kind);
                self.ui.value(INPUT, value);
                self.state.reveal = true;
                self.refresh_ui();
                self.ui.focus_input(INPUT);
            }
            Fold(j) => {
                let mut next = self.lib.clone();
                next.groups[j].folded = !next.groups[j].folded;
                self.save(next, i)?
            }
            Dissolve(j) => {
                let mut next = self.lib.clone();
                let group = next.groups.remove(j);
                for s in &mut next.items {
                    if s.group == group.name {
                        s.group.clear()
                    }
                }
                self.save(next, i)?;
            }
            Move(j, g) => self.move_to(j, g, None)?,
            Reorder(from, to, below) => {
                let group = self
                    .lib
                    .groups
                    .iter()
                    .position(|g| g.name == self.lib.items[to].group);
                self.move_to(from, group, Some((to, below)))?;
            }
            Delete(j) => {
                let p = &self.lib.items[j];
                if !confirmed {
                    self.state.overlay = Overlay::Prompt(Prompt {
                        title: format!("删除方案「{}」？", p.name),
                        info: if p.login {
                            "同时停用该方案的登录启动和自动归位。"
                        } else if p.enabled() {
                            "同时停用这套方案的自动归位。"
                        } else {
                            "其他方案和已打开的窗口不受影响。"
                        }
                        .into(),
                        yes: Some(action),
                    })
                } else {
                    let mut next = self.lib.clone();
                    let old = next.items.remove(j);
                    if next.last == old.id {
                        next.last.clear()
                    }
                    self.save(next, if j < i { i - 1 } else { i })?;
                    self.cache.remove(&old.id);
                    self.select(self.state.index, None)
                }
            }
            Remove(j) => {
                let p = &self.lib.items[i];
                if !confirmed {
                    let note = if p.entries[j].placement.auto {
                        "此窗口也将停止自动归位。"
                    } else {
                        "不会关闭真实窗口。"
                    };
                    self.state.overlay = Overlay::Prompt(Prompt {
                        title: format!("移除「{}」？", p.entries[j].exe),
                        info: note.into(),
                        yes: Some(action),
                    })
                } else {
                    let mut next = self.lib.clone();
                    let p = &mut next.items[i];
                    let e = p.entries.remove(j);
                    if p.entries.is_empty() {
                        p.login = false;
                    }
                    if p.front == e.id {
                        p.front.clear()
                    }
                    self.save(next, i)?;
                    self.state.row = None;
                    if let Some(map) = self.cache.get_mut(&self.lib.items[i].id) {
                        map.remove(&e.id);
                    }
                }
            }
            Front(j) => {
                let mut next = self.lib.clone();
                let p = &mut next.items[i];
                let id = &p.entries[j].id;
                p.front = if p.front == *id {
                    String::new()
                } else {
                    id.clone()
                };
                self.save(next, i)?;
            }
            Run => self.run(confirmed)?,
            Add(target) => {
                self.list = selection::WindowList::new(target);
                self.refresh_list();
                self.state.page = Page::Add;
                self.state.layout.scroll[1].at = 0;
                self.state.message.clear();
            }
            Refresh => {
                let lost = self.refresh_list();
                self.state.message = if lost > 0 {
                    format!("已刷新，移除 {lost} 个已关闭或不可用的窗口。")
                } else {
                    format!("已刷新，共 {} 个普通窗口。", self.list.windows.len())
                };
            }
            Check(j) => self.check_window(j),
            Act::Ok => match self.state.page {
                Page::Edit => self.end_edit(true, None)?,
                Page::Add => self.save_selection(confirmed)?,
                Page::Home => self.run(false)?,
                _ => self.cancel(),
            },
            Candidate(_) | Skip => {
                let picker = self.picker.take().unwrap();
                let chosen = if let Candidate(j) = action {
                    Some(j)
                } else {
                    None
                };
                if picker.trial {
                    self.state.page = Page::Edit;
                    if let Some(j) = chosen {
                        self.end_edit(false, Some(picker.windows[j].clone()))?
                    }
                } else {
                    self.restore.as_mut().unwrap().answers.push(chosen);
                    self.resolve_next()?
                }
            }
            Cancel => unreachable!(),
        }
        Ok(())
    }
}
