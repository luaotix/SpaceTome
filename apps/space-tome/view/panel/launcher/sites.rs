//! The folder belongs to the shortcut. Empty folders need no separate lifecycle.
use super::*;
use prefs::Site;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Menu {
    Assign,
    Filter,
    Restore,
}

pub(super) fn defaults() -> impl Iterator<Item = Site> {
    [
        ("gemini", "Gemini", "https://gemini.google.com/app", "AI"),
        ("chatgpt", "ChatGPT", "https://chatgpt.com/", "AI"),
        ("grok", "Grok", "https://grok.com/", "AI"),
        ("youtube", "YouTube", "https://www.youtube.com/", "常用"),
        ("gmail", "Gmail", "https://mail.google.com/", "常用"),
        (
            "wikipedia",
            "维基百科",
            "https://www.wikipedia.org/",
            "资料",
        ),
        ("github", "GitHub", "https://github.com/", "开发"),
    ]
    .into_iter()
    .map(|(id, name, url, folder)| Site {
        id: format!("builtin{id}"),
        name: name.into(),
        url: url.into(),
        folder: folder.into(),
    })
}

pub(super) fn host(url: &str) -> &str {
    let domain = url
        .split_once("://")
        .map_or(url, |(_, tail)| tail)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    domain.strip_prefix("www.").unwrap_or(domain)
}

pub(super) fn missing(saved: &[Site], site: &Site) -> bool {
    saved.iter().all(|s| {
        s.key() != site.key()
            && !s.name.eq_ignore_ascii_case(&site.name)
            && !s
                .url
                .trim_end_matches('/')
                .eq_ignore_ascii_case(site.url.trim_end_matches('/'))
    })
}

pub(super) fn matches_alias(url: &str, q: &str) -> bool {
    let domain = host(url).to_ascii_lowercase();
    let aliases = match domain.as_str() {
        "gemini.google.com" => "双子座 谷歌助手",
        "chatgpt.com" => "gpt openai",
        "grok.com" => "xai",
        "youtube.com" => "yt 油管 视频",
        "mail.google.com" => "邮箱 谷歌邮箱 邮件",
        "wikipedia.org" => "百科 wiki",
        "github.com" => "gh 代码",
        _ => "",
    };
    aliases.split_whitespace().any(|a| a == q) || (q.len() >= 3 && prefs::normalize(&domain) == q)
}

pub(super) fn folders(sites: &[Site]) -> Vec<&str> {
    let mut seen = HashSet::new();
    let mut names: Vec<_> = sites
        .iter()
        .map(|s| s.folder.as_str())
        .filter(|f| seen.insert(*f))
        .collect();
    names.sort_by_key(|f| f.is_empty());
    names
}

pub(super) fn label(folder: &str) -> &str {
    if folder.is_empty() {
        "未分类"
    } else {
        folder
    }
}

impl State {
    pub(super) fn visible_sites(&self) -> Vec<usize> {
        self.cfg
            .sites
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                self.options
                    .site_folder
                    .as_ref()
                    .is_none_or(|f| *f == s.folder)
                    .then_some(i)
            })
            .collect()
    }

    pub(super) fn filter_sites(&mut self, index: Option<usize>) {
        let folders = folders(&self.cfg.sites);
        self.options.site_folder = index.and_then(|i| folders.get(i)).map(|f| f.to_string());
        self.options.offset = 0;
        self.options.confirm = None;
        if self.options.at.is_none()
            && window::text(self.edits[2]).is_empty()
            && window::text(self.edits[3]).is_empty()
        {
            window::set(
                self.edits[4],
                self.options.site_folder.as_deref().unwrap_or(""),
            );
        }
    }

    pub(super) fn site_menu(&mut self, menu: Menu) {
        let labels: Vec<_> = match menu {
            Menu::Restore => defaults()
                .filter(|s| missing(&self.cfg.sites, s))
                .map(|s| s.name)
                .collect(),
            Menu::Filter => folders(&self.cfg.sites)
                .into_iter()
                .map(|f| label(f).replace('&', "&&"))
                .collect(),
            Menu::Assign => std::iter::once("未分类".to_string())
                .chain(
                    folders(&self.cfg.sites)
                        .into_iter()
                        .filter(|f| !f.is_empty())
                        .map(|f| f.replace('&', "&&")),
                )
                .collect(),
        };
        if !labels.is_empty() {
            self.ask(interaction::Prompt::Sites(menu, labels));
        }
    }

    pub(super) fn site_choice(&mut self, menu: Menu, index: usize) {
        if self.options.editor != Editor::Site || self.finding() {
            return;
        }
        match menu {
            Menu::Filter => self.filter_sites(Some(index)),
            Menu::Assign => {
                let names = folders(&self.cfg.sites);
                let name = index
                    .checked_sub(1)
                    .and_then(|i| names.get(i))
                    .copied()
                    .unwrap_or("");
                window::set(self.edits[4], name);
            }
            Menu::Restore => {
                let Some(site) = defaults()
                    .filter(|s| missing(&self.cfg.sites, s))
                    .nth(index)
                else {
                    return;
                };
                if self.update(|cfg| cfg.sites.push(site)) {
                    self.index.sync(&self.cfg);
                    self.options.site_folder = None;
                    self.options.offset =
                        (self.cfg.sites.len() - 1) / self.per_page() * self.per_page();
                }
            }
        }
        self.arrange(false);
    }
}

#[test]
fn delete_filtered_shortcut_and_restore_only_one() {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join(space_platform::random_id().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = State::new(0, [0; 5], None);
    s.path = dir.join("launcher.json");
    s.options.editor = Editor::Site;
    let id = s.cfg.sites[5].key();
    s.cfg.pins.push(id.clone());
    s.cfg.recent.push(id.clone());
    s.cfg.uses.insert(id.clone(), 7);
    s.cfg.aliases.insert(id.clone(), "查词".into());
    s.cfg.choices.insert("百科".into(), id.clone());
    s.options.site_folder = Some("资料".into());
    assert_eq!(s.visible_sites(), vec![5]);
    s.setting(Op::Remove(5));
    assert_eq!(s.options.confirm, Some(5));
    assert_eq!(s.cfg.sites.len(), 7);
    s.setting(Op::Remove(5));
    assert!(s.options.site_folder.is_none());
    let cfg = Config::load(&s.path).unwrap();
    assert_eq!(cfg.sites.len(), 6);
    assert!(!s.index.lookup.contains_key(&id));
    assert!(
        cfg.pins.is_empty()
            && cfg.recent.is_empty()
            && cfg.aliases.is_empty()
            && cfg.uses.is_empty()
            && cfg.choices.is_empty()
    );
    s.setting(Op::Remove(0));
    s.setting(Op::Remove(0));
    s.site_choice(Menu::Restore, 1);
    let cfg = Config::load(&s.path).unwrap();
    assert!(s.index.lookup.contains_key(&id));
    assert_eq!(cfg.sites.len(), 6);
    assert_eq!(cfg.sites.last().unwrap().folder, "资料");
    assert!(!cfg.sites.iter().any(|s| s.name == "Gemini"));
    std::fs::remove_dir_all(dir).unwrap();
}
