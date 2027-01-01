//! Settings owns both navigation and consent. History only remembers the
//! category. No preview data, checked rows or consent travels with a visit.
use super::*;
use space_storage::protection::recovery as wire;
use std::collections::BTreeSet;

pub(super) const ROWS: usize = 6;
pub(super) const SCOPES: [(BackupScope, &str); 4] = [
    (BackupScope::Wenxia, "文匣"),
    (BackupScope::Notes, "便笺"),
    (BackupScope::Settings, "个人设置"),
    (BackupScope::Stats, "迹录"),
];
pub(super) fn selective(scope: BackupScope) -> bool {
    matches!(scope, BackupScope::Wenxia | BackupScope::Notes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Leave,
    Category(BackupScope),
    Refresh,
    Version(usize),
    Check(usize),
    CheckMatches,
    Clear,
    Move(isize),
    Review,
    Apply,
    Folder,
}

#[derive(Default)]
pub(super) struct Browser {
    pub view: View,
    // Some(false) is always the initial keyboard focus: Cancel.
    pub review: Option<bool>,
    reading: Option<Receiver<wire::Reply>>,
    queued: Option<(BackupScope, Option<String>)>,
}
#[derive(Default)]
pub(super) enum View {
    #[default]
    Closed,
    Loading,
    Ready(Selection),
    // Only reads can be superseded. The apply result belongs to this view.
    Applying(Receiver<wire::Reply>),
    Failed {
        message: String,
        unseen: bool,
    },
    Finished(wire::Report),
}
pub(super) struct Selection {
    pub page: wire::Page,
    pub checked: BTreeSet<usize>,
    pub matches: Vec<usize>,
    pub cursor: usize,
}
impl Selection {
    pub fn new(page: wire::Page, query: &str) -> Self {
        let mut s = Self {
            page,
            checked: BTreeSet::new(),
            matches: Vec::new(),
            cursor: 0,
        };
        s.filter(query);
        s
    }
    pub fn items(&self) -> &[wire::Item] {
        self.page
            .preview
            .as_ref()
            .map_or(&[], |p| p.items.as_slice())
    }
    fn filter(&mut self, query: &str) {
        let term = query.trim().to_lowercase();
        self.matches = self
            .items()
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                (term.is_empty()
                    || item.title.to_lowercase().contains(&term)
                    || item.info.to_lowercase().contains(&term)
                    || item.detail.to_lowercase().contains(&term))
                .then_some(i)
            })
            .collect();
        self.cursor = 0;
    }
    pub fn overwrites(&self) -> impl Iterator<Item = usize> + '_ {
        let items = self.items();
        self.checked.iter().copied().filter(|&i| items[i].exists)
    }
    pub fn allowed(&self, scope: BackupScope) -> bool {
        self.page.preview.is_ok()
            && self.page.active < self.page.versions.len()
            && selective(scope) != self.checked.is_empty()
    }
    pub fn all_checked(&self) -> bool {
        !self.matches.is_empty() && self.matches.iter().all(|i| self.checked.contains(i))
    }
    fn change(&mut self, action: Action) {
        match action {
            Action::Move(step) => {
                self.cursor = self
                    .cursor
                    .saturating_add_signed(step)
                    .min(self.matches.len().saturating_sub(1))
            }
            Action::Check(index) if index < self.matches.len() => {
                self.cursor = index;
                let i = self.matches[index];
                if !self.checked.insert(i) {
                    self.checked.remove(&i);
                }
            }
            Action::CheckMatches => {
                if self.all_checked() {
                    for i in &self.matches {
                        self.checked.remove(i);
                    }
                } else {
                    self.checked.extend(&self.matches);
                }
            }
            Action::Clear => self.checked.clear(),
            _ => {}
        }
    }
}
impl Browser {
    pub fn applying(&self) -> bool {
        matches!(self.view, View::Applying(_))
    }
    pub fn busy(&self) -> bool {
        self.review.is_some() || self.applying()
    }
    pub fn keep_open(&self) -> bool {
        self.busy() || matches!(self.view, View::Failed { unseen: true, .. })
    }
    pub fn activated(&mut self) {
        if let View::Failed { unseen, .. } = &mut self.view {
            *unseen = false;
        }
    }
    pub fn close(&mut self) {
        if self.applying() {
            return;
        }
        self.review = None;
        self.queued = None;
        self.view = View::Closed;
    }
    fn request(&mut self, h: HWND, request: wire::Request) {
        if self.applying() {
            return;
        }
        self.review = None;
        // At most one child and the latest requested read. Old replies
        // cannot change a newer selection, even after leaving and returning.
        if self.reading.is_some() {
            if let wire::Action::Browse(token) = request.action {
                self.view = View::Loading;
                self.queued = Some((request.scope, token));
            }
            return;
        }
        let apply = matches!(request.action, wire::Action::Apply { .. });
        let profile = editor::root();
        let (tx, rx) = std::sync::mpsc::channel();
        if std::thread::Builder::new()
            .name("SpaceTome-backups".into())
            .spawn(move || {
                let reply = exchange(&profile, request)
                    .unwrap_or_else(|e| Err(format!("无法读取备份，请检查数据服务后重试。{e}")));
                if tx.send(reply).is_ok() {
                    unsafe {
                        PostMessageW(h, window::READY, 0, 0);
                    }
                }
            })
            .is_err()
        {
            self.view = View::Failed {
                message: "无法启动备份任务，请稍后重试。".into(),
                unseen: false,
            };
        } else if apply {
            self.view = View::Applying(rx);
        } else {
            self.view = View::Loading;
            self.reading = Some(rx);
        }
    }
    fn browse(&mut self, h: HWND, scope: BackupScope, token: Option<String>) {
        self.request(
            h,
            wire::Request {
                scope,
                action: wire::Action::Browse(token),
            },
        );
    }
}

fn exchange(profile: &Path, request: wire::Request) -> std::io::Result<wire::Reply> {
    use std::{
        io::Error,
        process::{Command, Stdio},
    };
    let root = profile
        .parent()
        .ok_or_else(|| Error::other("资料目录无效"))?;
    let exe = space_storage::install::Module::SpaceData.checked(root)?;
    let mut child = Command::new(&exe)
        .current_dir(exe.parent().unwrap())
        .args(["--daily", wire::WORKER])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = wire::send(child.stdin.take().unwrap(), &request, wire::REQUEST_LIMIT);
    let result = sent.and_then(|()| wire::receive(child.stdout.take().unwrap(), wire::REPLY_LIMIT));
    let status = child.wait()?;
    if !status.success() {
        return Err(Error::other("数据服务未能处理请求。"));
    }
    result.map_err(Error::other)
}

impl State {
    pub(super) fn filters_backups(&self) -> bool {
        self.options.section == Section::Data
            && self.options.recovery.is_some_and(selective)
            && !matches!(self.recovery.view, View::Finished(_))
    }
    pub(super) fn filter_recovery(&mut self) {
        self.recovery.review = None;
        if self.filters_backups() {
            if let View::Ready(s) = &mut self.recovery.view {
                s.filter(&self.options.find);
            }
        }
    }
    pub(super) fn poll_recovery(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let rx = match &self.recovery.view {
            View::Applying(rx) => rx,
            _ => match &self.recovery.reading {
                Some(rx) => rx,
                None => return,
            },
        };
        let result = match rx.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("备份任务已中断，请重新查看。".into()),
        };
        let applied = self.recovery.applying();
        self.recovery.reading = None;
        if let Some((scope, token)) = self.recovery.queued.take().filter(|_| !applied) {
            self.recovery.browse(self.h, scope, token);
        } else if !matches!(self.recovery.view, View::Closed) {
            self.recovery.view = match result {
                Ok(page) => View::Ready(Selection::new(page, &self.options.find)),
                // A preflight failure can arrive between an outside click and
                // the next tray command. Recall it once, without taking focus.
                Err(message) => View::Failed {
                    message,
                    unseen: applied && unsafe { GetActiveWindow() } != self.h,
                },
            };
        }
        if self.visible && self.page == Page::Settings && self.options.recovery.is_some() {
            self.hover = None;
            if applied {
                window::set(self.edits[1], &self.options.find);
            }
            self.arrange(false);
            if applied && unsafe { GetActiveWindow() } == self.h {
                self.focus();
            }
            self.invalidate();
        }
    }
    pub(super) fn resume_recovery(&mut self) {
        self.recovery.close();
        if let Some(scope) = self.options.recovery {
            self.recovery.browse(self.h, scope, None);
        }
    }
    pub(super) fn open_backups(&mut self) {
        if self.page != Page::Settings
            || self.options.section != Section::Data
            || self.options.editor != Editor::None
        {
            self.enter_settings(Section::Data, 0);
        }
        self.leave_find();
        self.options.recovery = Some(BackupScope::Wenxia);
        self.resume_recovery();
        self.changed_recovery();
    }
    fn changed_recovery(&mut self) {
        self.hover = None;
        self.arrange(false);
        self.focus();
        self.invalidate();
    }
    fn leave_backups(&mut self) {
        self.leave_find();
        self.options.recovery = None;
        self.recovery.close();
    }
    pub(super) fn back_from_recovery(&mut self) {
        if self.recovery.review.take().is_none() {
            if !self.options.find.is_empty() {
                self.leave_find();
                self.filter_recovery();
            } else {
                self.leave_backups();
            }
        }
        self.changed_recovery();
    }
    pub(super) fn recovery_action(&mut self, action: Action) {
        use Action::*;
        let Some(scope) = self.options.recovery else {
            return;
        };
        if self.page != Page::Settings
            || self.finding()
            || self.options.section != Section::Data
            || self.recovery.applying()
        {
            return;
        }
        match action {
            Leave => self.leave_backups(),
            Folder => {
                if let View::Finished(report) = &self.recovery.view {
                    if let Some(path) = report.saved_folder(&editor::root()) {
                        self.dispatch(
                            path.to_string_lossy().into_owned(),
                            false,
                            None,
                            "无法打开恢复前副本。",
                        );
                    } else {
                        self.error("未找到恢复前副本。");
                    }
                }
                return;
            }
            Category(next) if next != scope && SCOPES.iter().any(|x| x.0 == next) => {
                self.leave_find();
                self.options.recovery = Some(next);
                self.recovery.browse(self.h, next, None);
            }
            Refresh if self.recovery.review.is_none() => {
                self.recovery.browse(self.h, scope, None);
            }
            _ => {
                let View::Ready(s) = &mut self.recovery.view else {
                    return;
                };
                if self.recovery.review.is_some() {
                    if action != Apply || !s.allowed(scope) {
                        return;
                    }
                    let request = wire::Request {
                        scope,
                        action: wire::Action::Apply {
                            token: s.page.versions[s.page.active].token.clone(),
                            selected: s.checked.iter().copied().collect(),
                            overwrites: s.overwrites().collect(),
                        },
                    };
                    self.recovery.request(self.h, request);
                } else {
                    match action {
                        Version(i) if i != s.page.active && i < s.page.versions.len() => {
                            let token = s.page.versions[i].token.clone();
                            self.recovery.browse(self.h, scope, Some(token));
                        }
                        Review if s.allowed(scope) => self.recovery.review = Some(false),
                        _ if selective(scope) => s.change(action),
                        _ => return,
                    }
                }
            }
        }
        self.changed_recovery();
    }
    pub(super) fn recovery_scroll(&mut self, next: bool) {
        if self.recovery.review.is_some() {
            return;
        }
        let View::Ready(s) = &self.recovery.view else {
            return;
        };
        let delta = if next { 1 } else { -1 };
        let action = if self.filters_backups() && !s.matches.is_empty() {
            Action::Move(delta * ROWS as isize)
        } else {
            Action::Version(s.page.active.saturating_add_signed(delta))
        };
        self.perform(Op::Recovery(action));
    }
    pub(super) fn recovery_key(&mut self, vk: u16, mods: u32, repeat: bool) -> bool {
        if self.recovery.applying() {
            return true;
        }
        if vk == VK_ESCAPE {
            return false;
        }
        if let Some(yes) = self.recovery.review {
            match (vk, mods) {
                (VK_F, 2) => {
                    self.perform(Op::Back);
                    return false;
                }
                (VK_TAB, 0 | 4) | (VK_LEFT | VK_RIGHT, 0) if !repeat => {
                    self.recovery.review = Some(match vk {
                        VK_LEFT => false,
                        VK_RIGHT => true,
                        _ => !yes,
                    });
                    self.invalidate();
                }
                (VK_RETURN | VK_SPACE, 0) if !repeat => self.perform(if yes {
                    Op::Recovery(Action::Apply)
                } else {
                    Op::Back
                }),
                _ => {}
            }
            return true;
        }
        let View::Ready(s) = &self.recovery.view else {
            return false;
        };
        let empty = self.options.find.is_empty();
        let action = match (vk, mods) {
            (VK_LEFT | VK_RIGHT, 0) if empty => {
                Action::Version(s.page.active.saturating_add_signed(if vk == VK_LEFT {
                    -1
                } else {
                    1
                }))
            }
            (VK_UP | VK_DOWN, 0) if self.filters_backups() => {
                Action::Move(if vk == VK_UP { -1 } else { 1 })
            }
            (VK_PRIOR | VK_NEXT, 0) => {
                self.recovery_scroll(vk == VK_NEXT);
                return true;
            }
            (VK_A, 2) if empty && self.filters_backups() => Action::CheckMatches,
            (VK_RETURN, 2) => Action::Review,
            (VK_RETURN, 0) if !self.filters_backups() => Action::Review,
            (VK_SPACE | VK_RETURN, 0) if (empty || vk == VK_RETURN) && self.filters_backups() => {
                Action::Check(s.cursor)
            }
            _ => return false,
        };
        if !repeat || matches!(action, Action::Move(_)) {
            self.perform(Op::Recovery(action));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Selection {
        let items = (0..ROWS * 2 + 1)
            .map(|n| wire::Item {
                info: String::new(),
                title: format!("便笺{n}.md"),
                detail: if n % 2 == 0 {
                    "旅行".into()
                } else {
                    "Draft".into()
                },
                exists: n == 1,
                id: 0,
            })
            .collect();
        Selection::new(
            wire::Page {
                active: 0,
                versions: vec![wire::Version {
                    token: "1".into(),
                    day: "今天".into(),
                    time: String::new(),
                    info: String::new(),
                }],
                preview: Ok(wire::Preview {
                    items,
                    summary: String::new(),
                }),
            },
            "",
        )
    }
    #[test]
    fn selection_uses_original_rows_even_across_filters_and_pages() {
        let mut s = example();
        assert!(!s.allowed(BackupScope::Notes));
        s.filter("draft");
        s.change(Action::Check(0));
        assert_eq!(s.overwrites().collect::<Vec<_>>(), vec![1]);
        s.filter("旅行");
        s.change(Action::Move(ROWS as isize));
        assert_eq!(s.cursor, ROWS);
        s.change(Action::Check(s.cursor));
        assert_eq!(s.checked, BTreeSet::from([1, ROWS * 2]));
        assert!(s.allowed(BackupScope::Notes));
        s.change(Action::CheckMatches);
        assert!(s.all_checked());
        s.change(Action::CheckMatches);
        assert_eq!(s.checked, BTreeSet::from([1]));
        s.filter("不存在");
        s.change(Action::Check(0));
        assert!(s.matches.is_empty() && !s.all_checked());
        s.change(Action::Clear);
        assert!(!s.allowed(BackupScope::Notes));
    }
    #[test]
    fn reentering_cannot_replace_an_apply_with_a_read() {
        let (_reply, rx) = std::sync::mpsc::channel();
        let mut browser = Browser {
            view: View::Applying(rx),
            ..Default::default()
        };
        browser.close();
        browser.browse(0, BackupScope::Stats, None);
        assert!(browser.applying() && browser.reading.is_none() && browser.queued.is_none());
    }
    #[test]
    fn only_loaded_versions_allow_review_and_consent_never_survives_exit() {
        let mut s = example();
        s.change(Action::CheckMatches);
        assert!(s.allowed(BackupScope::Wenxia));
        assert!(!s.allowed(BackupScope::Settings));
        s.change(Action::Clear);
        assert!(s.allowed(BackupScope::Stats));
        s.page.preview = Err("校验失败".into());
        assert!(!s.allowed(BackupScope::Stats));
        let mut browser = Browser {
            view: View::Ready(s),
            review: Some(true),
            ..Default::default()
        };
        browser.close();
        assert!(browser.review.is_none() && matches!(browser.view, View::Closed));
    }
}
