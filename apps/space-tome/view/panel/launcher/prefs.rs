//! Launcher preferences share the host's guarded Config/SpaceKeys directory.
//! Keep the original field names and stable lower-case IDs so a prior
//! configuration can be taken over without rewriting paths or site IDs.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, path::Path};

pub(super) use crate::shortcuts::{key, Shortcut, FILTERS, GLOBAL, GOOGLE, NONE, SPACE};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Rule {
    pub name: String,
    pub value: String,
}
impl Rule {
    pub fn new(name: &str, value: &str) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct Filters {
    pub folders: Vec<Rule>,
    pub types: Vec<Rule>,
    pub keys: [Shortcut; 3],
}
impl Default for Filters {
    fn default() -> Self {
        Self {
            folders: vec![],
            keys: FILTERS,
            types: vec![
                Rule::new("PDF", "pdf"),
                Rule::new("文档", "doc;docx;txt;rtf;md;odt;xls;xlsx;ppt;pptx;pdf"),
                Rule::new("图片", "jpg;jpeg;png;gif;webp;bmp;svg;avif;heic;tif;tiff"),
                Rule::new("视频", "mp4;mkv;mov;avi;wmv;flv;webm;m4v;ts"),
                Rule::new("音频", "mp3;flac;wav;ogg;opus;m4a;aac;wma"),
                Rule::new("压缩包", "zip;rar;7z;tar;gz;bz2;xz;zst"),
            ],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Site {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
}
impl Site {
    pub fn key(&self) -> String {
        format!("site:{}", self.id.replace('-', "").to_ascii_lowercase())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct Config {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub desk: Option<super::desk::Arrangement>,
    pub min_columns: usize,
    pub max_columns: usize,
    pub pin_rows: usize,
    pub summary: Vec<Metric>,
    pub featured: Vec<String>,
    pub app_rows: usize,
    pub file_rows: usize,
    pub history_rows: usize,
    pub show_summary: bool,
    pub show_recent: bool,
    pub show_pins: bool,
    pub filters: Filters,
    #[serde(default)]
    pub sites: Vec<Site>,
    #[serde(default)]
    pub(super) site_defaults_added: bool,
    pub file_pins: BTreeMap<String, bool>,
    pub theme: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub module_keys: BTreeMap<u8, Shortcut>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub panel_keys: BTreeMap<u8, Shortcut>,
    pub number_delay: u32,
    pub resume_seconds: u32,
    pub hotkey: Shortcut,
    pub pin_hotkey: Shortcut,
    pub google_hotkey: Shortcut,
    pub pins: Vec<String>,
    pub recent: Vec<String>,
    pub history: Vec<String>,
    pub panel_x: Option<i32>,
    pub panel_y: Option<i32>,
    pub extra: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub uses: BTreeMap<String, u32>,
    pub choices: BTreeMap<String, String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Metric {
    Typed,
    Keys,
    Clicks,
    Writing,
    Traffic,
    Download,
    Upload,
    Online,
    Cpu,
    Memory,
    DownRate,
    UpRate,
}
impl Metric {
    pub const ALL: [Self; 12] = [
        Self::Typed,
        Self::Keys,
        Self::Clicks,
        Self::Writing,
        Self::Traffic,
        Self::Download,
        Self::Upload,
        Self::Online,
        Self::Cpu,
        Self::Memory,
        Self::DownRate,
        Self::UpRate,
    ];
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Typed => ("打字", "pen"),
            Self::Keys => ("按键", "keys"),
            Self::Clicks => ("点击", "mouse"),
            Self::Writing => ("写作", "pen"),
            Self::Traffic => ("流量", "network"),
            Self::Download => ("下载", "network"),
            Self::Upload => ("上传", "network"),
            Self::Online => ("在线", "history"),
            Self::Cpu => ("CPU", "monitor"),
            Self::Memory => ("内存", "bars"),
            Self::DownRate => ("下行", "network"),
            Self::UpRate => ("上行", "network"),
        }
    }
    pub fn input(&self) -> bool {
        matches!(
            self,
            Self::Typed | Self::Keys | Self::Clicks | Self::Writing
        )
    }
    pub fn traffic(&self) -> bool {
        matches!(
            self,
            Self::Traffic | Self::Download | Self::Upload | Self::Online
        )
    }
    pub fn live(&self) -> bool {
        !self.input() && !self.traffic()
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            min_columns: 6,
            desk: None,
            max_columns: 12,
            pin_rows: 2,
            summary: vec![Metric::Keys, Metric::Clicks, Metric::Writing],
            featured: ["notes", "layout", "jilu", "guide"]
                .map(|id| format!("spacetome:{id}"))
                .into(),
            app_rows: 9,
            file_rows: 5,
            history_rows: 5,
            show_summary: true,
            show_recent: true,
            show_pins: true,
            filters: Filters::default(),
            sites: super::sites::defaults().collect(),
            site_defaults_added: true,
            file_pins: BTreeMap::new(),
            theme: space_theme::default_theme().id.into(),
            module_keys: BTreeMap::new(),
            panel_keys: BTreeMap::new(),
            number_delay: 180,
            resume_seconds: super::resume::DEFAULT_SECONDS,
            hotkey: GLOBAL,
            pin_hotkey: crate::shortcuts::PIN_WINDOW,
            google_hotkey: GOOGLE,
            pins: vec![],
            recent: vec![],
            history: vec![],
            panel_x: None,
            panel_y: None,
            extra: vec![],
            aliases: BTreeMap::new(),
            uses: BTreeMap::new(),
            choices: BTreeMap::new(),
        }
    }
}

// The validated bytes and the in-memory preferences advance together. Only an
// initially absent file can be created without a previous revision.
#[derive(PartialEq, Eq)]
pub(super) enum Revision {
    // Notices are transient. Keep the reason for write protection even
    // when the user closes the panel or navigates to another page.
    Blocked(String),
    Known(Option<Vec<u8>>),
}

impl Revision {
    pub fn blocked(&self) -> bool {
        self.block_reason().is_some()
    }

    pub fn block_reason(&self) -> Option<&str> {
        match self {
            Self::Blocked(message) => Some(message),
            Self::Known(_) => None,
        }
    }

    pub fn save(&mut self, path: &Path, cfg: &Config) -> io::Result<()> {
        let Self::Known(original) = self else {
            return Err(io::Error::other("面板配置需要重载"));
        };
        let bytes = serde_json::to_vec_pretty(cfg)?;
        if let Err(err) = space_storage::config::write_checked(path, &bytes, original.as_deref()) {
            // A transient write failure is retryable only while the file is unchanged.
            if !matches!(space_storage::config::read(path), Ok(current) if &current == original) {
                *self = Self::Blocked(super::RELOAD_CONFIG.into());
            }
            return Err(err);
        }
        *original = Some(bytes);
        Ok(())
    }
}

impl Config {
    pub fn shortcuts(&self) -> [Shortcut; 5] {
        [
            self.hotkey,
            self.google_hotkey,
            self.filters.keys[0],
            self.filters.keys[1],
            self.filters.keys[2],
        ]
    }
    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let mut c: Self = serde_json::from_slice(space_storage::config::json_bytes(bytes))?;
        if !c.site_defaults_added {
            for site in super::sites::defaults() {
                if super::sites::missing(&c.sites, &site) {
                    c.sites.push(site);
                }
            }
            c.site_defaults_added = true;
        }
        c.app_rows = c.app_rows.clamp(1, 10);
        c.number_delay = c.number_delay.clamp(80, 600);
        if !super::resume::DURATIONS
            .iter()
            .any(|&(seconds, _)| seconds == c.resume_seconds)
        {
            c.resume_seconds = super::resume::DEFAULT_SECONDS;
        }
        c.min_columns = c.min_columns.clamp(6, 12);
        c.max_columns = c.max_columns.clamp(c.min_columns, 12);
        c.pin_rows = c.pin_rows.clamp(1, 2);
        if c.desk.as_ref().is_some_and(|board| !board.valid()) {
            c.desk = None;
        }
        if !(1..=6).contains(&c.summary.len())
            || c.summary
                .iter()
                .enumerate()
                .any(|(i, v)| c.summary[..i].contains(v))
        {
            c.summary = Self::default().summary;
        }
        if c.featured.len() != 4
            || c.featured
                .iter()
                .enumerate()
                .any(|(i, v)| !v.starts_with("spacetome:") || c.featured[..i].contains(v))
        {
            c.featured = Self::default().featured;
        }
        c.file_rows = c.file_rows.clamp(1, 10);
        c.history_rows = c.history_rows.clamp(1, 10);
        // Old profiles persisted Ctrl+D even when the defaults were untouched.
        // Keep any other command that already owns the new location shortcut.
        if c.pin_hotkey == crate::shortcuts::PIN_WINDOW && c.filters.keys[0] == c.pin_hotkey {
            c.filters.keys[0] = if c.shortcuts().contains(&FILTERS[0])
                || c.module_keys.values().any(|&k| k == FILTERS[0])
            {
                NONE
            } else {
                FILTERS[0]
            };
        }
        if c.pin_hotkey == crate::shortcuts::PIN_WINDOW
            && (c.shortcuts().contains(&c.pin_hotkey)
                || c.module_keys.values().any(|&k| k == c.pin_hotkey))
        {
            c.pin_hotkey = NONE;
        }
        for (i, k) in c.shortcuts().into_iter().enumerate() {
            if i != 0 && k == NONE {
                continue;
            }
            let id = if i == 0 { 0 } else { 60 + i as u8 };
            if crate::shortcuts::check(id, k).is_err() || c.shortcuts()[..i].contains(&k) {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "快捷键无效"));
            }
        }
        if c.filters
            .folders
            .iter()
            .any(|r| r.value.contains(['"', '\0', '\n', '\r']))
        {
            return Err(io::Error::other("文件夹筛选条件无效"));
        }
        for rule in &mut c.filters.types {
            if !matches!(rule.value.as_str(), "file:" | "folder:") {
                rule.value = extensions(&rule.value)
                    .ok_or_else(|| io::Error::other("扩展名筛选条件无效"))?;
            }
        }
        if !c.module_keys.is_empty() {
            super::shortcuts::normalize(&mut c);
        }
        super::shortcuts::normalize_panel(&mut c);
        if !c.module_keys.is_empty() && !super::shortcuts::valid_config(&c) {
            return Err(io::Error::other("全局快捷键重复或无效"));
        }
        if space_theme::find(&c.theme).is_none() {
            c.theme = space_theme::default_theme().id.into();
        }
        Ok(c)
    }
    pub fn snapshot(path: &Path) -> io::Result<(Self, Revision)> {
        let data = space_storage::config::read(path)?;
        let cfg = data
            .as_deref()
            .map(Self::parse)
            .transpose()?
            .unwrap_or_default();
        Ok((cfg, Revision::Known(data)))
    }
    #[cfg(test)]
    pub fn load(path: &Path) -> io::Result<Self> {
        Self::snapshot(path).map(|(cfg, _)| cfg)
    }
    #[cfg(test)]
    pub fn save(&self, path: &Path) -> io::Result<()> {
        space_storage::config::write(path, &serde_json::to_vec_pretty(self)?)
    }
    pub fn remember(&mut self, text: &str) -> bool {
        let term = text.trim();
        if term.is_empty()
            || term.encode_utf16().count() > 100
            || self.history.first().is_some_and(|s| s == term)
        {
            return false;
        }
        let folded = term.to_lowercase();
        self.history.retain(|s| s.to_lowercase() != folded);
        self.history.insert(0, term.into());
        self.history.truncate(self.history_rows);
        true
    }
    pub fn opened(&mut self, id: &str, term: &str, tokens: &[String]) {
        self.recent.retain(|s| s != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(64);
        let count = self.uses.entry(id.to_string()).or_default();
        *count = count.saturating_add(1).min(10_000);
        let q = normalize(term);
        if (1..=12).contains(&q.chars().count()) && tokens.iter().any(|s| s.starts_with(&q)) {
            if self.choices.len() >= 200 && !self.choices.contains_key(&q) {
                self.choices.pop_first();
            }
            self.choices.insert(q, id.to_string());
        }
    }
    pub fn unpin(&mut self, id: &str) {
        self.pins.retain(|s| s != id);
        self.file_pins.retain(|path, _| path.to_lowercase() != id);
    }
    pub fn forget(&mut self, id: &str) {
        self.unpin(id);
        self.recent.retain(|s| s != id);
        self.choices.retain(|_, v| v != id);
        self.aliases.remove(id);
        self.uses.remove(id);
    }
    pub fn reorder(&mut self, id: &str, target: &str, after: bool) {
        if id != target
            && self.pins.iter().any(|s| s == target)
            && self.pins.iter().any(|s| s == id)
        {
            self.pins.retain(|s| s != id);
            if let Some(pos) = self.pins.iter().position(|s| s == target) {
                self.pins.insert(pos + usize::from(after), id.to_owned());
            }
        }
    }
}

pub(super) fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn extensions(value: &str) -> Option<String> {
    let mut parts = Vec::new();
    for token in value
        .split(|c: char| c.is_whitespace() || ";；,，、".contains(c))
        .filter(|s| !s.is_empty())
    {
        let word = token
            .strip_prefix("*.")
            .or_else(|| token.strip_prefix('.'))
            .unwrap_or(token)
            .to_ascii_lowercase();
        if word.is_empty()
            || word.len() > 24
            || !word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'))
        {
            return None;
        }
        if !parts.contains(&word) {
            parts.push(word);
        }
    }
    (!parts.is_empty() && parts.len() <= 64).then(|| parts.join(";"))
}

pub(super) fn url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty()
        || text.len() > 4096
        || text
            .chars()
            .any(|c| c.is_control() || c == '\\' || c == '"')
    {
        return None;
    }
    let (scheme, tail) = text.split_once("://").unwrap_or(("https", text));
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") {
        return None;
    }
    let n = tail.find(['/', '?', '#']).unwrap_or(tail.len());
    let authority = &tail[..n];
    if authority.is_empty() || authority.contains('@') || authority.chars().any(char::is_whitespace)
    {
        return None;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (ip, port) = rest.split_once(']')?;
        ip.parse::<std::net::Ipv6Addr>().ok()?;
        (ip, port)
    } else {
        let (host, port) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
        if (!host.contains('.') && !host.eq_ignore_ascii_case("localhost"))
            || !host.split('.').all(|s| {
                !s.is_empty()
                    && !s.starts_with('-')
                    && !s.ends_with('-')
                    && s.chars().all(|c| c.is_alphanumeric() || c == '-')
            })
        {
            return None;
        }
        (host, port)
    };
    if host.is_empty() || (!port.is_empty() && port.strip_prefix(':')?.parse::<u16>().ok()? == 0) {
        return None;
    }
    let suffix = if tail[n..].starts_with('/') { "" } else { "/" };
    Some(format!(
        "{scheme}://{authority}{suffix}{}",
        tail[n..].replace(' ', "%20")
    ))
}

pub(super) fn google(text: &str) -> String {
    let mut s = String::from("https://www.google.com/search?q=");
    for b in text.trim().bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            s.push(b as char)
        } else {
            use std::fmt::Write as _;
            let _ = write!(s, "%{b:02X}");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desk_keeps_legacy_and_unrelated_settings_intact() {
        use super::super::desk::{Arrangement, Piece};
        let old =
            Config::parse(br#"{"Pins":["site:ab"],"ShowSummary":false,"MinColumns":9}"#).unwrap();
        assert!(old.desk.is_none());
        assert!(serde_json::to_value(&old).unwrap().get("Desk").is_none());
        let mut decorated = old.clone();
        let mut board = Arrangement::default();
        board.0.get_mut(&Piece::Star).unwrap().turn = -165;
        decorated.desk = Some(board);
        let load = |c: &Config| Config::parse(&serde_json::to_vec(c).unwrap()).unwrap();
        assert_eq!(load(&decorated), decorated);
        let board = decorated.desk.as_mut().unwrap();
        let calendar = board.0[&Piece::Calendar];
        board.0.insert(Piece::Recent, calendar);
        assert_eq!(load(&decorated), old);
    }

    #[test]
    fn resume_timeout_defaults_without_migrating_saved_keys() {
        let old = Config::parse(br#"{"Hotkey":{"Mods":2,"KeyCode":32}}"#).unwrap();
        assert_eq!(old.resume_seconds, 30);
        assert_eq!(old.hotkey, key(2, 32));
        for (value, expected) in [(0, 0), (10, 10), (30, 30), (60, 60), (120, 120), (600, 30)] {
            let mut cfg = old.clone();
            cfg.resume_seconds = value;
            let loaded = Config::parse(&serde_json::to_vec(&cfg).unwrap()).unwrap();
            cfg.resume_seconds = expected;
            assert_eq!(loaded, cfg);
        }
    }

    #[test]
    fn take_over_and_round_trip() {
        let raw = r#"{"AppRows":10,"Hotkey":{"Mods":4,"KeyCode":32},"Pins":["site:ab","spacetome:notes"],"Sites":[{"Id":"a-b","Name":"知乎","Url":"https://www.zhihu.com/"}],"Recent":["x"],"History":["33"],"Uses":{"x":7},"Choices":{"j":"x"},"PanelX":-820,"FilePins":{"C:\\sample.pdf":false}}"#;
        let mut c = Config::parse(raw.as_bytes()).unwrap();
        assert_eq!(c.pins[0], c.sites[0].key());
        assert_eq!(c.history, ["33"]);
        assert_eq!(c.uses["x"], 7);
        assert_eq!(c, Config::parse(&serde_json::to_vec(&c).unwrap()).unwrap());
        c.reorder("site:ab", "spacetome:notes", true);
        assert_eq!(c.pins, ["spacetome:notes", "site:ab"]);
        let mut custom = c.clone();
        custom.google_hotkey = c.hotkey;
        assert!(Config::parse(&serde_json::to_vec(&custom).unwrap()).is_err());
        custom.google_hotkey = key(0, 113);
        assert_eq!(
            Config::parse(&serde_json::to_vec(&custom).unwrap()).unwrap(),
            custom
        );
        for s in ["w", "a", "b", "c", "d", "B"] {
            c.remember(s);
        }
        assert_eq!(c.history, ["B", "d", "c", "a", "w"]);
    }
    #[test]
    fn old_shortcuts_take_precedence_and_layout_survives_reload() {
        use crate::shortcuts as hk;
        let raw = r#"{"Hotkey":{"Mods":2,"KeyCode":32},"ModuleKeys":{"54":{"Mods":18,"KeyCode":84},"40":{"Mods":2,"KeyCode":69}},"Summary":["Keys","Clicks","Traffic","Online"],"History":["abc"],"Pins":["spacetome:notes"]}"#;
        let mut c = Config::parse(raw.as_bytes()).unwrap();
        assert_eq!(c.hotkey, key(2, 32));
        assert_eq!(c.module_keys[&54], key(18, 84));
        assert_eq!(c.module_keys[&40], key(2, 69));
        assert_eq!(c.panel_keys.get(&hk::FILES), Some(&NONE));
        assert!(!c.panel_keys.contains_key(&hk::FIXED));
        assert_eq!(
            c.summary,
            [
                Metric::Keys,
                Metric::Clicks,
                Metric::Traffic,
                Metric::Online
            ]
        );
        assert_eq!(
            (c.min_columns, c.max_columns, c.pin_rows, c.number_delay),
            (6, 12, 2, 180)
        );
        c.panel_keys.insert(hk::FIXED, key(17, 0));
        c.panel_keys.insert(hk::RESULTS, NONE);
        c.panel_keys.insert(hk::NEXT, key(0, 118));
        c.min_columns = 8;
        c.max_columns = 8;
        c.number_delay = 240;
        c.show_summary = false;
        for n in 1..=6 {
            c.summary = Metric::ALL[3..3 + n].to_vec();
            let saved = Config::parse(&serde_json::to_vec(&c).unwrap()).unwrap();
            assert_eq!(saved, c);
        }
        assert_eq!(c.history, ["abc"]);
        assert_eq!(c.pins, ["spacetome:notes"]);
        let occupied = Config::parse(br#"{"ModuleKeys":{"54":{"Mods":18,"KeyCode":53}}}"#).unwrap();
        assert_eq!(occupied.panel_keys[&hk::FIXED], NONE);
        assert_eq!(occupied.module_keys[&54], key(18, 53));
    }

    #[test]
    fn seed_sites_once_without_clobbering_existing_links() {
        let raw = r#"{"Sites":[{"Id":"custom","Name":"我的问答","Url":"https://chatgpt.com"},{"Id":"custom2","Name":"GROK","Url":"https://example.com/"}]}"#;
        let mut cfg = Config::parse(raw.as_bytes()).unwrap();
        assert_eq!(cfg.sites.len(), 7);
        assert_eq!(cfg.sites[0].name, "我的问答");
        assert_eq!(cfg.sites[1].url, "https://example.com/");
        cfg.sites.clear();
        let saved = Config::parse(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert!(saved.sites.is_empty());
        assert_eq!(Config::parse(b"{}").unwrap().sites.len(), 7);
    }
    #[test]
    fn location_key_upgrade_keeps_custom_bindings() {
        let parse = |c: &Config| Config::parse(&serde_json::to_vec(c).unwrap()).unwrap();
        let mut c = Config::default();
        c.filters.keys[0] = key(2, 68);
        assert_eq!(parse(&c).filters.keys[0], key(6, 68));
        c.module_keys.insert(50, key(6, 68));
        let upgraded = parse(&c);
        assert_eq!(upgraded.filters.keys[0], NONE);
        assert_eq!(upgraded.module_keys[&50], key(6, 68));
        c.pin_hotkey = key(2, 75);
        assert_eq!(parse(&c).filters.keys[0], key(2, 68));
        c.pin_hotkey = crate::shortcuts::PIN_WINDOW;
        c.filters.keys[0] = key(2, 76);
        assert_eq!(parse(&c).filters.keys[0], key(2, 76));
    }
    #[test]
    fn forward_keys_and_guarded_filters() {
        let parse = |c: &Config| Config::parse(&serde_json::to_vec(c).unwrap());
        let mut c = Config::default();
        c.module_keys.insert(255, NONE);
        c.module_keys.insert(51, crate::shortcuts::default_key(50));
        let next = parse(&c).unwrap();
        assert_eq!(next.module_keys[&50], NONE);
        assert_eq!(next.module_keys[&51], crate::shortcuts::default_key(50));
        assert!(!next.module_keys.contains_key(&255));
        for k in [key(3, 119), key(3, 120), key(3, 121), key(3, 123)] {
            let mut released = next.clone();
            released.module_keys.insert(50, k);
            assert_eq!(parse(&released).unwrap().module_keys[&50], k);
        }
        for k in [key(2, 67), key(1, 32)] {
            let mut bad = next.clone();
            bad.module_keys.insert(50, k);
            assert!(parse(&bad).is_err());
        }
        c.filters.folders.push(Rule::new("docs", "C:\\list\"bad"));
        assert!(parse(&c).is_err());
        c.filters.folders.clear();
        c.filters.types.push(Rule::new("bad", "pdf\0exe"));
        assert!(parse(&c).is_err());
    }
    #[test]
    fn web_and_extensions() {
        assert_eq!(
            extensions(" *.epub，.MOBI;epub ").as_deref(),
            Some("epub;mobi")
        );
        assert!(extensions("pdf | folder:").is_none());
        for bad in [
            "file:///tmp",
            "javascript:alert(1)",
            r"C:\test.exe",
            "a@b.com",
            "foo bar",
            "https://",
            "https://host.tld:65536",
        ] {
            assert!(url(bad).is_none(), "{bad}");
        }
        assert_eq!(
            url("www.zhihu.com").as_deref(),
            Some("https://www.zhihu.com/")
        );
        assert_eq!(
            url("https://example.org/a?A=b&c=3#x").unwrap(),
            "https://example.org/a?A=b&c=3#x"
        );
        assert_eq!(
            google("中 33&?"),
            "https://www.google.com/search?q=%E4%B8%AD%2033%26%3F"
        );
    }
}
