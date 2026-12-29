//! The command catalog, desktop shell, websites and Everything all produce
//! the same kind of selectable result. Stable IDs also key pins and aliases.
use super::prefs::{normalize, Config, Site};
pub(super) use crate::commands::*;
use crate::native::wide;
use space_core::snippets::{Badge, Tag};
use space_platform::com::{shell, Apartment};
use std::{
    collections::HashSet,
    os::windows::fs::MetadataExt,
    path::Path,
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::Win32::{System::Registry::*, UI::Shell::*};

#[derive(Clone, Debug)]
pub(super) enum Source {
    App(&'static str),
    Tool(u16),
    SnippetTag { id: u32, count: usize, badge: Badge },
    Web { folder: String },
    Disk(bool),
}
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub name: String,
    pub id: String,
    pub path: String,
    pub source: Source,
    pub tokens: Vec<String>,
}
pub(super) type Row = Arc<Item>;
impl Item {
    pub fn disk(path: &str, folder: bool) -> Row {
        let name = Path::new(path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(path);
        Arc::new(Self {
            name: name.into(),
            id: path.to_lowercase(),
            path: path.into(),
            source: Source::Disk(folder),
            tokens: vec![],
        })
    }
    pub fn icon_path(&self) -> Option<&str> {
        matches!(self.source, Source::App(_) | Source::Disk(_)).then_some(&self.path)
    }
    pub fn hint(&self) -> String {
        match self.source {
            Source::SnippetTag { count, .. } => format!("收藏标签 · {count} 条"),
            Source::Tool(id) => {
                shortcut(id).map_or_else(|| "SpaceTome".into(), |k| format!("SpaceTome   ·   {k}"))
            }
            Source::Web { ref folder } => {
                let host = super::sites::host(&self.path);
                if folder.is_empty() {
                    format!("网页   ·   {host}")
                } else {
                    format!("{folder}   ·   {host}")
                }
            }
            Source::Disk(_) => self.path.clone(),
            Source::App(source) => source.into(),
        }
    }
}
pub(super) fn shortcut(id: u16) -> Option<String> {
    let action = u8::try_from(id).ok()?;
    if !GLOBALS.contains(&action) {
        return None;
    }
    let label = crate::shortcuts::binding_label(action);
    (!label.is_empty()).then_some(label)
}

#[derive(Default)]
struct Pinyin(space_platform::pinyin::Pinyin);
impl Pinyin {
    fn make(&mut self, name: &str, path: &str, source: Source, extra: &str) -> Item {
        let mut tokens = vec![normalize(name), normalize(extra)];
        if let Some(pinyin) = self
            .0
            .romanize(&name.replace("音乐", "音 yue ").replace("银行", "银 hang "))
        {
            tokens.push(normalize(&pinyin));
            tokens.push(normalize(
                &pinyin
                    .split_whitespace()
                    .filter_map(|s| s.chars().next())
                    .collect::<String>(),
            ));
        }
        tokens.retain(|s| !s.is_empty());
        tokens.dedup();
        Item {
            name: name.into(),
            path: path.into(),
            id: path.to_lowercase(),
            tokens,
            source,
        }
    }
}
pub(super) fn tools(split: bool) -> Vec<Row> {
    let mut py = Pinyin::default();
    ALL.iter()
        .filter(|command| split || command.id != THIRD)
        .map(
            |&Command {
                 id,
                 slug: key,
                 name,
                 aliases,
             }| {
                let mut item = py.make(
                    name,
                    &format!("spacetome:{key}"),
                    Source::Tool(id),
                    "SpaceTome",
                );
                item.tokens
                    .extend(aliases.split_whitespace().map(normalize));
                Arc::new(item)
            },
        )
        .collect()
}
pub(super) fn snippet_tags(
    tags: &[Tag],
    badges: &std::collections::BTreeMap<u32, Badge>,
) -> Vec<Row> {
    let mut py = Pinyin::default();
    tags.iter()
        .enumerate()
        .filter(|(_, t)| t.id != 0 && !t.name.trim().is_empty())
        .map(|(i, tag)| {
            let badge = badges
                .get(&tag.id)
                .copied()
                .filter(|b| b.valid())
                .unwrap_or_else(|| Badge::automatic(i, &tag.name));
            Arc::new(py.make(
                &tag.name,
                &tag.key(),
                Source::SnippetTag {
                    id: tag.id,
                    count: tag.count,
                    badge,
                },
                "",
            ))
        })
        .collect()
}
pub(super) fn sites(saved: &[Site]) -> Vec<Row> {
    let mut py = Pinyin::default();
    saved
        .iter()
        .map(|s| {
            let mut item = py.make(
                &s.name,
                &s.url,
                Source::Web {
                    folder: s.folder.clone(),
                },
                "",
            );
            item.id = s.key();
            Arc::new(item)
        })
        .collect()
}
fn rank(row: &Item, q: &str, exact: &str, cfg: &Config) -> i32 {
    if matches!(row.source, Source::SnippetTag { .. })
        && matches!(
            q,
            "文匣" | "wenxia" | "wx" | "收藏" | "我的收藏" | "收藏标签"
        )
    {
        return 350 + i32::from(cfg.pins.contains(&row.id));
    }
    if q.starts_with('f') && q.len() <= 3 {
        if let Source::Tool(id) = row.source {
            if shortcut(id).is_some_and(|s| s.ends_with(&format!(" + {}", q.to_ascii_uppercase())))
            {
                return 2400;
            }
        }
    }
    if matches!(row.source, Source::Tool(SNIPPETS))
        && matches!(q, "文匣" | "收藏" | "我的收藏" | "wenxia" | "wx")
    {
        return 2500;
    }
    let mut score = 0;
    if let Source::Web { .. } = &row.source {
        if row.name.to_lowercase() == exact {
            return 3000;
        }
        if super::sites::matches_alias(&row.path, q) {
            score = 1800;
        }
    }
    for token in &row.tokens {
        score = score.max(if token == q {
            800
        } else if token.starts_with(q) {
            600
        } else if token.contains(q) {
            400
        } else if score == 0 && q.chars().nth(1).is_some() && token.len() >= q.len() {
            let mut it = token.chars();
            if q.chars().all(|c| it.any(|ch| ch == c)) {
                200
            } else {
                0
            }
        } else {
            0
        });
    }
    if let Some(alias) = cfg.aliases.get(&row.id) {
        for s in alias.split([' ', ',', '，', '、']) {
            let a = normalize(s);
            if a == q {
                return 2000;
            }
            if a.starts_with(q) {
                score = score.max(650)
            }
        }
    }
    if score == 0 {
        return 0;
    }
    if cfg.choices.get(q) == Some(&row.id) {
        score += 700
    }
    if cfg.pins.contains(&row.id) {
        score += 30
    }
    if cfg.recent.iter().take(8).any(|k| k == &row.id) {
        score += 10
    }
    score
        + (cfg
            .uses
            .get(&row.id)
            .copied()
            .unwrap_or(0)
            .saturating_mul(4)
            .min(50)) as i32
}
pub(super) fn search<'a>(
    items: impl Iterator<Item = &'a Row>,
    query: &str,
    cfg: &Config,
) -> Vec<Row> {
    let q = normalize(query);
    if q.is_empty() {
        return vec![];
    }
    let exact = query.trim().to_lowercase();
    // Exact folder searches preserve the order chosen in settings. Keep
    // explicit aliases and exact titles, suppress stray fuzzy hits (AI / Gmail).
    let group = cfg
        .sites
        .iter()
        .any(|s| !s.folder.is_empty() && normalize(&s.folder) == q);
    let mut scored: Vec<_> = items
        .filter_map(|row| {
            let score = rank(row, &q, &exact, cfg);
            if group && score < 2000 {
                if matches!(&row.source, Source::Web{folder} if normalize(folder)==q) {
                    return Some((-1600, 0, row));
                }
                if normalize(&row.name) != q && score < 1800 {
                    return None;
                }
            }
            (score > 0).then(|| (-score, row.name.encode_utf16().count(), row))
        })
        .collect();
    // An exact romanized name should not pick up unrelated built-in
    // commands by sparse initials ("zhihu" in "zhongdianshoucang").
    // Keep explicit aliases, exact titles, prefixes and substring hits.
    if q.len() >= 4 && q.is_ascii() && scored.iter().any(|(_, _, r)| r.tokens.contains(&q)) {
        scored.retain(|(rank, _, row)| *rank <= -300 || !matches!(row.source, Source::Tool(_)));
    }
    scored.sort_by(|a, b| {
        a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then_with(|| {
            if a.1 == 0 {
                std::cmp::Ordering::Equal
            } else {
                a.2.name.cmp(&b.2.name)
            }
        })
    });
    scored.into_iter().map(|(_, _, row)| row.clone()).collect()
}

pub(super) fn local(s: &str) -> bool {
    matches!(
        s.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\' | b'/', ..]
    ) && !s.contains(['"', '\0'])
}
pub(super) fn supported(path: &str) -> bool {
    local(path)
        && matches!(
            Path::new(path)
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .as_deref(),
            Some("lnk" | "exe")
        )
}
fn noise(name: &str) -> bool {
    let low = name.to_lowercase();
    [
        "unins",
        "remove ",
        "repair ",
        "卸载",
        "解除安装",
        "帮助",
        "说明",
        "readme",
    ]
    .iter()
    .any(|p| low.starts_with(p))
        || low.contains("卸载")
        || low
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| matches!(t, "uninstall" | "help" | "readme"))
        || matches!(
            low.split(|c: char| !c.is_ascii_alphanumeric()).next(),
            Some("update" | "updater" | "install" | "installer" | "setup")
        )
}

struct Registrar(HKEY);
impl Drop for Registrar {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
impl Registrar {
    fn open(root: HKEY, name: &str) -> Option<Self> {
        let mut h = 0;
        (unsafe { RegOpenKeyExW(root, wide(name).as_ptr(), 0, KEY_READ, &mut h) } == 0)
            .then(|| Self(h))
    }
    fn value(&self, sub: &str, name: &str) -> Option<String> {
        let mut data = [0u16; 4096];
        let mut len = 8192;
        if unsafe {
            RegGetValueW(
                self.0,
                wide(sub).as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut len,
            )
        } != 0
        {
            return None;
        }
        let n = data.iter().position(|x| *x == 0)?;
        String::from_utf16(&data[..n]).ok()
    }
}
fn exe(line: &str) -> Option<&str> {
    let name = line.trim().trim_start_matches('"');
    name.get(..name.to_ascii_lowercase().find(".exe")? + 4)
        .filter(|s| local(s))
}
pub(super) fn everything() -> Option<String> {
    let candidate = Registrar::open(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Services\Everything",
    )
    .and_then(|s| s.value("", "ImagePath"))
    .and_then(|t| exe(&t).map(str::to_owned));
    candidate
        .into_iter()
        .chain(
            ["ProgramFiles", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(|var| std::env::var(var).ok())
                .map(|base| format!(r"{base}\Everything\Everything.exe")),
        )
        .find(|s| {
            Path::new(s)
                .file_name()
                .is_some_and(|v| v.eq_ignore_ascii_case("Everything.exe"))
                && Path::new(s).is_file()
        })
}

fn stem(s: &str) -> &str {
    Path::new(s)
        .file_stem()
        .and_then(|p| p.to_str())
        .unwrap_or("")
}
#[derive(Default)]
struct Scan {
    sta: Option<Apartment>,
    py: Pinyin,
    items: Vec<Row>,
    paths: HashSet<String>,
    targets: HashSet<String>,
    links: HashSet<String>,
    kept: HashSet<String>,
}
impl Scan {
    fn add(&mut self, s: &str, source: &'static str, manual: bool) {
        if !supported(s) || !Path::new(s).is_file() {
            return;
        }
        let id = s.to_lowercase();
        if !self.paths.insert(id.clone()) {
            return;
        }
        let name = stem(s);
        let keep = manual || self.kept.contains(&id);
        if name.is_empty() || (!keep && noise(name)) {
            return;
        }
        let mut extra = String::new();
        if id.ends_with(".lnk") {
            if let Some((target, args)) = self.sta.as_ref().and_then(|a| shell::shortcut(a, s).ok())
            {
                if !keep && !target.is_empty() && !target.to_ascii_lowercase().ends_with(".exe") {
                    return;
                }
                if local(&target) {
                    let target = target.to_lowercase();
                    let link = format!("{target}\n{args}\n{name}");
                    extra = stem(&target).into();
                    if (!self.links.insert(link) || noise(&extra)) && !keep {
                        return;
                    }
                    self.targets.insert(target);
                }
            }
        } else if !self.targets.insert(id) && !keep {
            return;
        }
        self.items
            .push(Arc::new(self.py.make(name, s, Source::App(source), &extra)));
    }
    fn directory(&mut self, root: &Path, depth: usize, portable: bool, source: &'static str) {
        if !root.to_str().is_some_and(local) {
            return;
        }
        let Ok(dir) = root.read_dir() else { return };
        for entry in dir.flatten() {
            let Ok(m) = entry.metadata() else { continue };
            if m.file_attributes() & (0x400 | 2 | 4) != 0 {
                continue;
            }
            let path = entry.path();
            if m.is_dir() {
                if depth > 0 {
                    self.directory(&path, depth - 1, portable, source)
                }
            } else if portable
                || path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                if let Some(s) = path.to_str() {
                    self.add(s, source, false);
                }
            }
        }
    }
    fn registered(&mut self, hive: HKEY, path: &str, command: bool) {
        let Some(parent) = Registrar::open(hive, path) else {
            return;
        };
        let sys = std::env::var("SystemRoot")
            .unwrap_or_else(|_| r"C:\Windows".into())
            .to_lowercase()
            + r"\";
        for i in 0..65536 {
            let mut name = [0u16; 512];
            let mut len = name.len() as u32;
            if unsafe {
                RegEnumKeyExW(
                    parent.0,
                    i,
                    name.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            } != 0
            {
                break;
            }
            let name = String::from_utf16_lossy(&name[..len as usize]);
            if !name.to_ascii_lowercase().ends_with(".exe")
                || parent.value(&name, "NoOpenWith").is_some()
            {
                continue;
            }
            let sub = if command {
                format!(r"{name}\shell\open\command")
            } else {
                name.clone()
            };
            let Some(line) = parent.value(&sub, "") else {
                continue;
            };
            let Some(exe) = exe(&line) else { continue };
            if !exe.to_lowercase().starts_with(&sys)
                && Path::new(exe)
                    .file_name()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&name))
            {
                self.add(exe, "注册应用", false);
            }
        }
    }
}
pub(super) fn scan(extra: &[String], kept: HashSet<String>, system: bool) -> Vec<Row> {
    let mut scan = Scan {
        sta: Apartment::new().ok(),
        kept,
        ..Scan::default()
    };
    for file in extra {
        scan.add(file, "手动添加", true)
    }
    if system {
        for (index, depth) in [
            (CSIDL_PROGRAMS, 8),
            (CSIDL_COMMON_PROGRAMS, 8),
            (CSIDL_DESKTOPDIRECTORY, 0),
            (CSIDL_COMMON_DESKTOPDIRECTORY, 0),
        ] {
            let mut buf = [0u16; 260];
            if unsafe { SHGetSpecialFolderPathW(0, buf.as_mut_ptr(), index as i32, 0) } != 0 {
                let s = String::from_utf16_lossy(
                    &buf[..buf.iter().position(|x| *x == 0).unwrap_or(260)],
                );
                scan.directory(
                    Path::new(&s),
                    depth,
                    false,
                    if depth == 0 { "桌面" } else { "开始菜单" },
                );
            }
        }
    }
    for folder in extra.iter().filter(|s| local(s) && Path::new(s).is_dir()) {
        scan.directory(Path::new(folder), 2, true, "自选目录");
    }
    if system {
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            scan.registered(
                hive,
                r"Software\Microsoft\Windows\CurrentVersion\App Paths",
                false,
            );
        }
        scan.registered(HKEY_CLASSES_ROOT, "Applications", true);
        if let Some(store) = scan.sta.as_ref().and_then(|a| shell::applications(a).ok()) {
            for (name, id) in store {
                let path = format!(r"shell:AppsFolder\{id}");
                if scan.paths.insert(path.to_lowercase()) {
                    scan.items.push(Arc::new(scan.py.make(
                        &name,
                        &path,
                        Source::App("Windows 应用"),
                        "",
                    )));
                }
            }
        }
    }
    scan.items.sort_by_cached_key(|r| r.name.to_lowercase());
    scan.items
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_command_is_only_available_with_an_imported_board() {
        for split in [false, true] {
            assert_eq!(
                tools(split)
                    .iter()
                    .any(|t| matches!(t.source, Source::Tool(THIRD))),
                split
            );
        }
    }
    #[test]
    fn snippets_are_addressable_and_do_not_replace_sites() {
        let mut cfg = Config::default();
        let mut rows = tools(false);
        rows.extend(snippet_tags(
            &[Tag {
                id: 19,
                name: "翻译".into(),
                count: 5,
            }],
            &Default::default(),
        ));
        let hit = |s: &str| search(rows.iter(), s, &cfg)[0].id.clone();
        assert_eq!(hit("文匣"), "spacetome:snippets");
        assert_eq!(hit("收藏"), "spacetome:snippets");
        assert_eq!(hit("剪藏"), "spacetome:clip");
        assert!(search(rows.iter(), "收藏", &cfg)
            .iter()
            .any(|r| r.id == "spacetome:snippets.new"));
        assert_eq!(hit("wenxia"), "spacetome:snippets");
        assert_eq!(hit("翻译"), "wenxia:19");
        if space_platform::pinyin::Pinyin::available() {
            assert_eq!(hit("fanyi"), "wenxia:19");
            assert_eq!(hit("fy"), "wenxia:19");
        }
        assert!(search(rows.iter(), "文匣", &cfg)
            .iter()
            .any(|r| r.hint().contains("5 条")));
        cfg.aliases.insert("wenxia:19".into(), "tr".into());
        assert_eq!(search(rows.iter(), "tr", &cfg)[0].id, "wenxia:19");
        rows.extend(sites(&[Site {
            folder: String::new(),
            id: "xy".into(),
            name: "翻译".into(),
            url: "https://example.org".into(),
        }]));
        assert!(matches!(
            search(rows.iter(), "翻译", &cfg)[0].source,
            Source::Web { .. }
        ));
    }
    #[test]
    fn site_folder_order_and_short_names() {
        let mut cfg = Config::default();
        cfg.sites.swap(0, 1);
        let rows = sites(&cfg.sites);
        let matches = search(rows.iter(), "ai", &cfg);
        assert_eq!(
            matches.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["ChatGPT", "Gemini", "Grok"]
        );
        for (term, name) in [
            ("GPT", "ChatGPT"),
            ("yt", "YouTube"),
            ("邮箱", "Gmail"),
            ("百科", "维基百科"),
            ("gh", "GitHub"),
            ("xai", "Grok"),
            ("双子座", "Gemini"),
        ] {
            assert_eq!(search(rows.iter(), term, &cfg)[0].name, name);
        }
    }
    #[test]
    fn identity_aliases_pinyin_and_preference() {
        let mut c = Config::default();
        let mut list = tools(false);
        assert_eq!(search(list.iter(), "便笺", &c)[0].id, "spacetome:notes");
        assert!(list.iter().any(|s| s.id == "spacetome:monitorsettings"));
        assert!(shortcut(crate::frame::JILU_ACTION).unwrap().contains("F6"));
        c.aliases
            .insert("spacetome:notes".into(), "zxc 便签".into());
        assert_eq!(search(list.iter(), "zxc", &c)[0].id, "spacetome:notes");
        c.sites.push(Site {
            folder: String::new(),
            id: "123-123".into(),
            name: "知乎".into(),
            url: "https://www.zhihu.com/".into(),
        });
        list.extend(sites(&c.sites));
        let mut py = Pinyin::default();
        list.push(Arc::new(py.make(
            "知乎",
            "test.exe",
            Source::App("样例"),
            "",
        )));
        c.choices.insert("知乎".into(), "test.exe".into());
        assert_eq!(search(list.iter(), "知乎", &c)[0].id, "site:123123");
        if space_platform::pinyin::Pinyin::available() {
            assert_eq!(search(list.iter(), "zhihu", &c).len(), 2);
            assert!(search(list.iter(), "zh", &c)
                .iter()
                .take(2)
                .all(|r| r.name == "知乎"));
        }
        for i in 0..13 {
            list.push(Arc::new(py.make(
                &format!("网盘 33 {i}"),
                &format!("app{i}"),
                Source::App("样例"),
                "",
            )))
        }
        assert_eq!(search(list.iter(), "网盘", &c).len(), 13);
        assert_eq!(search(list.iter(), "33", &c).len(), 13);
        c.choices.insert("网盘".into(), "app8".into());
        assert_eq!(search(list.iter(), "网盘", &c)[0].id, "app8");
    }
}
