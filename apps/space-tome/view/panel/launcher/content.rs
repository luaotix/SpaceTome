use super::*;
use service::overview::Job;
use std::thread;

#[cfg(test)]
#[test]
fn snippets_refresh_pin_alias_and_removal() {
    let root = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join(space_platform::random_id().unwrap());
    let path = root.join(space_core::snippets::INDEX);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut s = State::new(0, [0; 5], None);
    s.scope = Scope::Apps;
    s.hotkey = 1;
    s.cfg.pins = vec!["wenxia:34".into()];
    s.cfg.aliases.insert("wenxia:34".into(), "trans".into());
    s.index.refresh_tags(&root, &s.cfg);
    assert!(s.index.resolve(&s.cfg.pins).is_empty());
    for (name, count) in [("翻译", 3), ("译文", 4)] {
        let data = vec![space_core::snippets::Tag {
            id: 34,
            name: name.into(),
            count,
        }];
        std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        s.index.refresh_tags(&root, &s.cfg);
        assert_eq!(s.index.resolve(&s.cfg.pins)[0].name, name);
        for q in [name, "trans", "文匣", "收藏"] {
            s.query = q.into();
            s.rebuild(0, false, false);
            assert!(s.results.rows.iter().any(|r| r.id == "wenxia:34"
                && r.name == name
                && r.hint().contains(&count.to_string())));
        }
    }
    // Styling alone can change between two reveals. Resolve by stable ID
    // and leave the catalog, the pinned command and any unrelated fields alone.
    use space_core::snippets::{Badge, STYLE};
    let style = root.join(STYLE);
    let current = |s: &State| {
        let item = &s.index.lookup["wenxia:34"];
        assert_eq!(item.hint(), "收藏标签 · 4 条");
        let Source::SnippetTag { badge, .. } = item.source else {
            panic!()
        };
        badge
    };
    assert_eq!(current(&s), Badge { color: 0, icon: 0 });
    let raw = br#"{"badges":{"34":{"color":5,"icon":8},"91":{"color":7,"icon":9}},"keys":{}}"#;
    let saved = [b"\xef\xbb\xbf".as_slice(), raw].concat();
    let catalog = std::fs::read(&path).unwrap();
    std::fs::write(&style, &saved).unwrap();
    s.index.refresh_tags(&root, &s.cfg);
    assert_eq!(current(&s), Badge { color: 5, icon: 8 });
    assert_eq!(s.index.resolve(&s.cfg.pins)[0].name, "译文");
    assert_eq!(std::fs::read(&style).unwrap(), saved);
    std::fs::write(
        &path,
        br#"[{"id":91,"name":"A","count":1},{"id":34,"name":"B","count":4}]"#,
    )
    .unwrap();
    s.index.refresh_tags(&root, &s.cfg);
    assert_eq!(current(&s), Badge { color: 5, icon: 8 });
    assert_eq!(s.index.resolve(&s.cfg.pins)[0].name, "B");
    let picked = Badge { color: 2, icon: 3 };
    let styles = crate::view::wenxia::save(&root, 34, Some(picked)).unwrap();
    assert_eq!(styles[&91], Badge { color: 7, icon: 9 });
    s.index.refresh_tags(&root, &s.cfg);
    assert_eq!(current(&s), picked);
    let data = std::fs::read(&style).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(value["keys"], serde_json::json!({}));
    assert!(crate::view::wenxia::save(
        &root,
        34,
        Some(Badge {
            color: 9,
            icon: space_core::snippets::ICONS.len()
        })
    )
    .is_err());
    assert_eq!(std::fs::read(&style).unwrap(), data);
    crate::view::wenxia::save(&root, 34, None).unwrap();
    s.index.refresh_tags(&root, &s.cfg);
    assert_eq!(current(&s), Badge { color: 1, icon: 0 });

    std::fs::write(&path, &catalog).unwrap();
    for bad in [
        br#"{"badges":{"34":{"color":0,"icon":99}}}"#.as_slice(),
        br#"{"badges":{"34":{"color":11,"icon":1}}}"#,
        b"broken",
    ] {
        std::fs::write(&style, bad).unwrap();
        s.index.refresh_tags(&root, &s.cfg);
        assert_eq!(current(&s), Badge { color: 0, icon: 0 });
        assert_eq!(std::fs::read(&style).unwrap(), bad);
        assert_eq!(std::fs::read(&path).unwrap(), catalog);
    }
    assert!(crate::view::wenxia::save(&root, 34, Some(picked)).is_err());
    assert_eq!(std::fs::read(&style).unwrap(), b"broken");
    let clip = root.join(space_core::clip::LABEL_INDEX);
    let valid = br#"[{"id":34,"name":"Clip","count":4}]"#;
    std::fs::write(&clip, [b"\xef\xbb\xbf".as_slice(), valid].concat()).unwrap();
    s.index.refresh_tags(&root, &s.cfg);
    let assert_clip = |s: &State| assert_eq!(s.index.resolve(&s.cfg.pins)[0].name, "Clip");
    assert_clip(&s);
    for bad in [
        b"[".as_slice(),
        br#"[{"id":1,"name":" ","count":1}]"#,
        br#"[{"id":1,"name":"a","count":1},{"id":1,"name":"b","count":2}]"#,
    ] {
        std::fs::write(&clip, bad).unwrap();
        s.index.refresh_tags(&root, &s.cfg);
        assert_clip(&s);
    }
    std::fs::remove_file(&clip).unwrap();
    s.index.refresh_tags(&root, &s.cfg);
    assert_clip(&s);
    std::fs::write(&clip, b"[]").unwrap();
    s.index.refresh_tags(&root, &s.cfg);
    assert!(s.index.resolve(&s.cfg.pins).is_empty());
    std::fs::remove_file(&clip).unwrap();
    s.index.refresh_tags(&root, &s.cfg);
    assert!(s.index.resolve(&s.cfg.pins).is_empty());
    s.query = "trans".into();
    s.rebuild(0, false, false);
    assert!(!s.results.rows.iter().any(|r| r.id == "wenxia:34"));
    std::fs::remove_dir_all(root).unwrap();
}

impl Index {
    pub(super) fn new(cfg: &Config) -> Self {
        let mut index = Self {
            fixed: false,
            apps: vec![],
            tools: catalog::tools(crate::view::MODEL.with(|m| m.borrow().modes.split)),
            sites: vec![],
            tags: vec![],
            tag_index: vec![],
            clip_index_seen: false,
            tag_badges: Default::default(),
            lookup: HashMap::new(),
            pending: None,
            scanned: None,
        };
        index.sync(cfg);
        index
    }
    // Read only catalog and visual metadata on reveal. No access to the
    // document library, and no filesystem work while typing or drawing.
    pub(super) fn refresh_tags(&mut self, root: &Path, cfg: &Config) {
        use space_core::snippets::{Tag, INDEX};
        if root.as_os_str().is_empty() {
            return;
        }
        let read = |file: &str| space_storage::config::read(&root.join(file));
        // Disappearance is not a deletion. Once the new catalog has been
        // observed, a legacy index must never resurrect an old label.
        let bytes = match read(space_core::clip::LABEL_INDEX) {
            Ok(Some(data)) => {
                self.clip_index_seen = true;
                data
            }
            Ok(None) if !self.clip_index_seen => {
                let Ok(Some(data)) = read(INDEX) else { return };
                data
            }
            _ => return,
        };
        let Ok(tags) =
            serde_json::from_slice::<Vec<Tag>>(space_storage::config::json_bytes(&bytes))
        else {
            return;
        };
        let mut ids = std::collections::HashSet::new();
        if tags
            .iter()
            .any(|t| t.id == 0 || t.name.trim().is_empty() || !ids.insert(t.id))
        {
            return;
        }
        // An older or unreadable appearance file must never hide a tag.
        let badges = if tags.is_empty() {
            Default::default()
        } else {
            crate::view::wenxia::load(root)
        };
        if self.tag_index != tags || self.tag_badges != badges {
            self.tags = catalog::snippet_tags(&tags, &badges);
            self.tag_index = tags;
            self.tag_badges = badges;
            self.sync(cfg);
        }
    }
    pub(super) fn sync(&mut self, cfg: &Config) {
        self.sites = catalog::sites(&cfg.sites);
        self.lookup = self
            .apps
            .iter()
            .chain(&self.sites)
            .chain(&self.tags)
            .chain(&self.tools)
            .map(|r| (r.id.clone(), r.clone()))
            .collect();
        for (s, folder) in &cfg.file_pins {
            if Path::new(s).is_absolute() {
                let item = Item::disk(s, *folder);
                self.lookup.entry(item.id.clone()).or_insert(item);
            }
        }
    }
    pub(super) fn scan(&mut self, cfg: &Config, h: HWND, force: bool) {
        if self.fixed {
            return;
        }
        if !force
            && (self.pending.is_some()
                || self
                    .scanned
                    .is_some_and(|s| s.elapsed() < Duration::from_secs(600)))
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let extras = cfg.extra.clone();
        let kept = cfg
            .pins
            .iter()
            .chain(&cfg.recent)
            .cloned()
            .collect::<HashSet<_>>();
        self.pending = Some(rx);
        let _ = thread::Builder::new()
            .name("launcher-applications".into())
            .spawn(move || {
                let items = catalog::scan(&extras, kept, !space_storage::isolated_station());
                if tx.send(items).is_ok() {
                    unsafe {
                        PostMessageW(h, window::READY, 0, 0);
                    }
                }
            });
    }
    fn resolve(&self, ids: &[String]) -> Vec<Row> {
        ids.iter()
            .filter_map(|id| self.lookup.get(id).cloned())
            .collect()
    }
    fn initial(&self, cfg: &Config, cols: usize) -> Vec<Row> {
        let mut rows = self.resolve(&cfg.recent);
        if rows.is_empty() {
            let order = [
                "noi",
                "bcompare",
                "emeditor",
                "calibre",
                "localsend",
                "时钟",
                "potplayer",
                "qq",
                "powertoys",
                "计算器",
                "记事本",
                "画图",
                "照片",
                "终端",
            ];
            rows = self
                .apps
                .iter()
                .filter(|a| !cfg.pins.contains(&a.id))
                .cloned()
                .collect();
            rows.sort_by_cached_key(|e| {
                let name = e.name.to_lowercase();
                order
                    .iter()
                    .position(|s| name.starts_with(s))
                    .unwrap_or(100)
            });
        }
        rows.truncate(cols);
        rows
    }
}

impl Icons {
    pub(super) fn new(window: HWND) -> Self {
        let (tx, rx) = mpsc::sync_channel::<IconKey>(36);
        let (send, reply) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("launcher-icons".into())
            .spawn(move || {
                let sta = space_platform::com::Apartment::new().ok();
                while let Ok((path, px)) = rx.recv() {
                    let icon = if catalog::local(&path) || path.starts_with(r"shell:AppsFolder\") {
                        sta.as_ref().and_then(|apartment| {
                            FileIcon::shell(apartment, &path, px).or_else(|| {
                                Path::new(&path)
                                    .extension()
                                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                                    .then(|| FileIcon::load(Path::new(&path)))
                                    .flatten()
                            })
                        })
                    } else {
                        None
                    };
                    if send.send(((path, px), icon)).is_err() {
                        break;
                    }
                    unsafe {
                        PostMessageW(window, window::READY, 0, 0);
                    }
                }
            });
        Self {
            images: HashMap::new(),
            queue: Some(tx),
            reply,
        }
    }
    fn want(&mut self, rows: &[Row], px: i32) {
        if self.images.len() > 224 {
            self.images.retain(|(path, size), _| {
                *size == px && rows.iter().any(|item| item.icon_path() == Some(path))
            });
        }
        let Some(tx) = &self.queue else { return };
        for item in rows {
            let Some(path) = item.icon_path() else {
                continue;
            };
            let key = (path.to_owned(), px);
            if !self.images.contains_key(&key) && tx.try_send(key.clone()).is_ok() {
                self.images.insert(key, None);
            }
        }
    }
    fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok((key, icon)) = self.reply.try_recv() {
            if let Some(slot) = self.images.get_mut(&key) {
                *slot = icon;
                changed = true;
            }
        }
        changed
    }
}

impl State {
    fn grid_icons(&mut self, rows: &[Row], top: usize, scale: f64) {
        let layout = self.layout();
        for (pins, part) in [(false, &rows[..top]), (true, &rows[top..])] {
            self.icons
                .want(part, (layout.icon_size(pins) as f64 * scale).round() as i32);
        }
    }
    fn quick_rows(&self) -> (Vec<Row>, usize) {
        let layout = self.layout();
        let mut rows = if self.cfg.show_recent {
            self.index.initial(&self.cfg, layout.cols)
        } else {
            vec![]
        };
        let top = rows.len();
        if self.cfg.show_pins {
            rows.extend(
                self.cfg
                    .pins
                    .iter()
                    .filter_map(|id| self.index.lookup.get(id))
                    .take(layout.cols * layout.rows)
                    .cloned(),
            );
        }
        (rows, top)
    }
    pub(super) fn want_icons(&mut self) {
        if self.display().is_some() || cfg!(test) {
            return;
        }
        if self.quick() {
            let rows = std::mem::take(&mut self.results.rows);
            self.grid_icons(&rows, self.results.top, self.scale);
            self.results.rows = rows;
        } else {
            self.icons
                .want(&self.results.rows, (30. * self.scale).round() as i32);
        }
    }
    pub(super) fn term(&self) -> &str {
        self.query
            .trim_start()
            .strip_prefix('>')
            .map(str::trim_start)
            .unwrap_or(&self.query)
    }
    pub(super) fn clear_filters(&mut self) {
        self.picker = None;
        self.location = Rule::new("全部磁盘", "");
        self.kind = Rule::new("全部", "");
    }
    pub(super) fn rebuild(&mut self, offset: usize, last: bool, debounce: bool) {
        if let Some(client) = self.client.as_mut() {
            client.cancel()
        }
        self.file_mode = false;
        self.results = Results::new();
        self.hover = None;
        self.dashboard_key = None;
        self.down = None;
        self.hour = None;
        self.change_generation();
        let mut rows = match self.page {
            Page::Settings | Page::History => vec![],
            Page::Pins => self.index.resolve(&self.cfg.pins),
            Page::Recent => self.index.resolve(&self.cfg.recent),
            Page::All => self
                .index
                .apps
                .iter()
                .chain(&self.index.tools)
                .cloned()
                .collect(),
            Page::Main if self.home() => {
                if self.expanded.is_none() {
                    (self.results.rows, self.results.top) = self.quick_rows();
                    self.align_desk_selection();
                }
                self.arrange(false);
                return;
            }
            Page::Main if self.scope == Scope::Google => vec![],
            Page::Main => {
                let forced = self.scope == Scope::Files
                    || self.query.trim_start().starts_with('>')
                    || (self.scope == Scope::Auto
                        && self.query.contains(['*', '?', ':', '\\', '/']));
                let rows = if forced {
                    vec![]
                } else {
                    catalog::search(
                        self.index
                            .apps
                            .iter()
                            .chain(&self.index.sites)
                            .chain(&self.index.tags)
                            .chain(&self.index.tools),
                        &self.query,
                        &self.cfg,
                    )
                };
                if forced
                    || (rows.is_empty()
                        && self.scope == Scope::Auto
                        && self.index.pending.is_none()
                        && !self.query.trim().is_empty())
                {
                    self.file_mode = true;
                    if self.picker.is_none() {
                        let raw = self.term();
                        let term = files::term(raw, &self.location, &self.kind);
                        let match_path = raw.contains('\\');
                        self.results.start = offset;
                        self.results.last = last;
                        self.results.empty = if term.trim().is_empty() {
                            "输入文件名、路径或 Everything 表达式".into()
                        } else if self.preview.is_some() {
                            "试用中只搜索示例应用、网站和工具".into()
                        } else if self
                            .client
                            .get_or_insert_with(|| files::Client::start(self.h))
                            .query(term, offset, self.cfg.file_rows, match_path, debounce)
                        {
                            "正在搜索…".into()
                        } else {
                            self.results.failed = true;
                            "无法发起查询，点击重试".into()
                        };
                        self.arrange(false);
                        return;
                    }
                }
                rows
            }
        };
        let limit = self.limit();
        let total = if self.page == Page::History {
            self.cfg.history.len().min(limit)
        } else if self.picker.is_some() {
            self.choices.len()
        } else {
            rows.len()
        };
        self.results.total = total;
        let from = offset.min(total.saturating_sub(1)) / limit * limit;
        self.results.start = from;
        if !rows.is_empty() {
            rows.truncate((from + limit).min(total));
            self.results.rows = rows.split_off(from);
        }
        self.results.selected = if last {
            self.count().saturating_sub(1)
        } else {
            0
        };
        self.results.empty = match self.page {
            Page::Pins => "还没有固定项，右键应用、网页或工具即可固定",
            Page::Recent => "还没有最近使用的应用",
            Page::History => "还没有搜索记录",
            _ if self.index.pending.is_some() => "正在整理应用…",
            _ => "没有匹配的应用或网页",
        }
        .into();
        self.arrange(false);
    }
    pub(super) fn count(&self) -> usize {
        if self.picker.is_some() || self.page == Page::History {
            self.results
                .total
                .saturating_sub(self.results.start)
                .min(self.limit())
        } else {
            self.results.rows.len()
        }
    }
    pub(super) fn change_page(&mut self, forward: bool, last: bool) {
        let start = self.results.start;
        let step = self.limit();
        if forward && start + step < self.results.total {
            self.track(false, |s| s.rebuild(start + step, last, false));
        }
        if !forward && start >= step {
            self.track(false, |s| s.rebuild(start - step, last, false));
        }
    }
    pub(super) fn arrow(&mut self, next: bool) {
        if self.count() == 0 {
            return;
        }
        let n = self.results.selected;
        if self.home() {
            self.results.selected = self
                .layout()
                .vertical(self.results.top, self.count(), n, next);
            self.desk_follow_selection();
        } else if next && n + 1 == self.count() || !next && n == 0 {
            self.change_page(next, !next);
        } else if next {
            self.results.selected += 1
        } else {
            self.results.selected -= 1
        }
        self.invalidate();
    }
    pub(super) unsafe fn receive(&mut self, sender: HWND, data: isize) -> bool {
        let Some(reply) = self.client.as_mut().and_then(|c| c.receive(sender, data)) else {
            return false;
        };
        if !self.visible || !self.file_mode || self.picker.is_some() {
            return false;
        }
        self.change_generation();
        match reply {
            Ok((_, items)) if self.results.start > 0 && items.is_empty() => {
                self.rebuild(0, false, false);
                return true;
            }
            Ok((total, items)) => {
                self.results.total = total;
                self.results.selected = if self.results.last {
                    items.len().saturating_sub(1)
                } else {
                    0
                };
                self.results.rows = items;
                if let Some(position) = self.results.restore.take() {
                    self.restore_selection(position);
                }
                self.results.empty = "Everything 未找到匹配项".into();
            }
            Err(e) => {
                self.results.failed = true;
                self.results.empty = e.into();
            }
        }
        self.arrange(false);
        true
    }
    pub(super) fn sync_readout(&mut self) {
        if self.visible
            && self
                .native_target()
                .is_some_and(|(page, _)| page == editor::Page::SpaceMonitor)
        {
            if self.readout.refresh(self.h, window::READY) {
                self.hits = self.render(0);
                self.invalidate();
            }
        }
    }
    pub(super) fn events(&mut self) {
        self.poll_recovery();
        self.poll_launches();
        self.sync_readout();
        if let Some(ready) = self.index.pending.as_ref().map(Receiver::try_recv) {
            match ready {
                Ok(rows) => {
                    self.index.pending = None;
                    self.index.scanned = Some(Instant::now());
                    self.index.apps = rows;
                    self.index.sync(&self.cfg);
                    if !self.visible {
                        let (home, top) = self.quick_rows();
                        let scale = unsafe { GetDpiForWindow(self.h) }.max(96) as f64 / 96.
                            * style().zoom as f64
                            / 100.;
                        self.grid_icons(&home, top, scale);
                    } else if self.page == Page::Settings {
                        self.invalidate();
                    } else if self.picker.is_none()
                        && (!self.file_mode || self.scope == Scope::Auto)
                    {
                        self.restore_position(self.position());
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.index.pending = None;
                    self.notice = "未能完成扫描，可以在设置中重试".into();
                    self.arrange(false);
                }
                Err(_) => {}
            }
        }
        if self.icons.drain() && self.visible {
            self.want_icons();
            self.invalidate();
        }
        if let Some(e) = self.client.as_mut().and_then(files::Client::poll) {
            self.results.empty = e.into();
            self.results.failed = true;
            self.invalidate();
        }
        if self.stats.poll() && self.visible && self.home() {
            self.fetch(false);
            let r = match self.expanded {
                Some(Tab::Monitor) => Box2(15, 136, 798, 378),
                None if self.cfg.show_summary && self.on_desk() => {
                    self.desk_area(desk::Piece::Summary)
                }
                None if self.cfg.show_summary => self.layout().footer.unwrap(),
                _ => return,
            };
            unsafe {
                InvalidateRect(self.h, &r.rect(self.scale), 0);
            }
        }
    }
    pub(super) fn fetch(&mut self, force: bool) {
        if !self.visible || self.preview.is_some() {
            return;
        }
        // Replies, search results and icons post their own messages. Keep
        // one deadline for visible metrics and a slow lost-message fallback.
        let mut wait = Duration::from_secs(5);
        if self
            .native_target()
            .is_some_and(|(page, _)| page == editor::Page::SpaceMonitor)
        {
            wait = wait.min(self.readout.delay());
        }
        if let Some(deadline) = self.client.as_ref().and_then(files::Client::deadline) {
            wait = wait.min(deadline);
        }
        let h = self.h;
        let arm = |delay: Duration| {
            if h != 0 {
                unsafe {
                    SetTimer(h, window::TIMER, (delay.as_millis() as u32).max(10), None);
                }
            }
        };
        if !self.home() {
            return arm(wait);
        }
        let Some(tx) = self.service.as_ref() else {
            return arm(wait);
        };
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        if self.stats.day != today {
            self.stats = Stats {
                day: today,
                ..Default::default()
            };
            self.invalidate();
        }
        let needs = |kind: fn(&Metric) -> bool| {
            self.expanded.is_none() && self.cfg.show_summary && self.cfg.summary.iter().any(kind)
        };
        let input = self.expanded == Some(Tab::Today) || needs(Metric::input);
        let traffic = self.expanded == Some(Tab::Monitor) || needs(Metric::traffic);
        let live = self.expanded == Some(Tab::Monitor) || needs(Metric::live);
        let s = &mut self.stats;
        let due = |last: Option<Instant>, sec| {
            force || last.is_none_or(|at| at.elapsed() >= Duration::from_secs(sec))
        };
        if input && due(s.last_input, 30) {
            s.last_input = Some(Instant::now());
            super::request_tx(tx);
        }
        if traffic && s.traffic.is_none() && due(s.last_net, if s.net_error { 8 } else { 16 }) {
            s.last_net = Some(Instant::now());
            let (reply, rx) = mpsc::channel();
            s.traffic = Some(rx);
            let _ = tx.send(Request::Overview(Job {
                reply,
                wake: (self.h, window::READY),
            }));
        }
        let dashboard = self.expanded == Some(Tab::Monitor);
        s.select_readings(dashboard);
        if live && s.readings.is_none() && due(s.last_live, if s.live_error { 8 } else { 2 }) {
            s.last_live = Some(Instant::now());
            use space_monitor_core::config::Action;
            let action = if dashboard {
                Action::Dashboard
            } else {
                Action::Live
            };
            s.readings = Some(editor::query(&action, (self.h, window::READY)));
        }
        if input {
            wait = wait.min(remaining(s.last_input, 30));
        }
        if traffic && s.traffic.is_none() {
            wait = wait.min(remaining(s.last_net, if s.net_error { 8 } else { 16 }));
        }
        if live && s.readings.is_none() {
            wait = wait.min(remaining(s.last_live, if s.live_error { 8 } else { 2 }));
        }
        if s.readings.is_some() || s.traffic.is_some() {
            wait = wait.min(Duration::from_secs(1));
        }
        arm(wait);
    }
}
fn remaining(last: Option<Instant>, seconds: u64) -> Duration {
    last.map_or(Duration::ZERO, |at| {
        Duration::from_secs(seconds).saturating_sub(at.elapsed())
    })
}
impl Stats {
    fn select_readings(&mut self, dashboard: bool) {
        if dashboard && !self.dashboard_requested {
            // A recent or pending summary snapshot did not request hardware.
            // Discard its receiver so it cannot overwrite a new dashboard.
            self.readings = None;
            self.last_live = None;
        }
        self.dashboard_requested = dashboard;
    }
    pub(super) fn reading(&self, index: usize) -> &str {
        self.live
            .as_ref()
            .and_then(|snap| snap.values.get(index))
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("—")
    }
    fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(result) = self.traffic.as_ref().map(Receiver::try_recv) {
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                self.traffic = None;
                changed = true;
                self.monitor = result.ok().filter(|data| data.day == self.day);
                self.net_error = self.monitor.is_none();
            }
        }
        if let Some(result) = self.readings.as_ref().map(Receiver::try_recv) {
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                self.readings = None;
                changed = true;
                self.live = result.ok().and_then(Result::ok);
                self.live_error = self.live.is_none();
            }
        }
        changed
    }
}

#[test]
fn expanding_hardware_supersedes_only_the_summary_request() {
    let mut stats = Stats::default();
    let (summary, pending) = mpsc::channel();
    stats.readings = Some(pending);
    stats.last_live = Some(Instant::now());
    stats.select_readings(true);
    assert!(stats.readings.is_none() && stats.last_live.is_none());
    assert!(summary.send(Ok(Default::default())).is_err());

    let (dashboard, pending) = mpsc::channel();
    stats.readings = Some(pending);
    stats.last_live = Some(Instant::now());
    stats.select_readings(true);
    dashboard.send(Ok(Default::default())).unwrap();
    assert!(stats.poll() && stats.live.is_some() && stats.last_live.is_some());
}
