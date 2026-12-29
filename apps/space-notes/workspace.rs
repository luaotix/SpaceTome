//! Document identity is the file name. Tabs can share a document, but a tab
//! may contain it only once. All decisions here are independent of RichEdit.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const FIXED_TABS: usize = 2;
const MAX_PANES: usize = 3;
pub const MAX_TABS: usize = FIXED_TABS + 100;
pub const MAIN: &str = "main.md";
pub const LEFT: &str = "dual-left.md";
pub const RIGHT: &str = "dual-right.md";
pub fn fixed(name: &str) -> bool {
    [MAIN, LEFT, RIGHT]
        .iter()
        .any(|k| k.eq_ignore_ascii_case(name))
}
pub fn title(name: &str) -> &str {
    &name[..name.len() - 3]
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Prefs {
    pub size: i32,
    pub paper: usize,
    pub numbers: bool,
    pub gap: i32,
    pub marks: Vec<usize>,
    pub start: i32,
    pub end: i32,
    pub scroll: i32,
    /// Anchor in RichEdit UTF-16 coordinates plus a 96-dpi fractional offset.
    /// Portable profiles from 0.1 without an anchor fall back to scroll pixels.
    pub top_character: Option<i32>,
    pub top_offset: f64,
    pub fingerprint: u64,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            size: 16,
            paper: 0,
            numbers: true,
            gap: 25,
            marks: vec![],
            start: 0,
            end: 0,
            scroll: 0,
            top_character: None,
            top_offset: 0.0,
            fingerprint: 0,
        }
    }
}
// Multiple tabs can share the same document. The runtime identity survives
// pane rearrangement and renames, but is never written to the session file.
fn tab_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Tab {
    #[serde(skip, default = "tab_id")]
    pub id: u64,
    pub files: Vec<String>,
    #[serde(default, rename = "active")]
    pub active_pane: usize,
    #[serde(default)]
    pub edges: Vec<i32>,
}
impl Tab {
    pub fn new(files: Vec<String>) -> Self {
        let mut t = Self {
            id: tab_id(),
            files,
            active_pane: 0,
            edges: vec![],
        };
        t.balance();
        t
    }
    pub fn current_file(&self) -> String {
        self.files[self.active_pane].clone()
    }
    pub fn balance(&mut self) {
        let n = self.files.len();
        self.edges = (1..n).map(|i| (1000 * i / n) as i32).collect();
        self.active_pane = self.active_pane.min(n.saturating_sub(1));
    }
    pub fn name(&self) -> String {
        self.files
            .iter()
            .map(|s| title(s))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    #[serde(default = "session_format")]
    format: String,
    pub tabs: Vec<Tab>,
    #[serde(rename = "active")]
    pub active_tab: usize,
    pub docs: BTreeMap<String, Prefs>,
    pub bounds: [i32; 4],
    pub presets: BTreeMap<String, [i32; 4]>,
}
fn session_format() -> String {
    "SpaceNotes.Window.1".into()
}
impl Default for Session {
    fn default() -> Self {
        Self {
            format: session_format(),
            tabs: vec![
                Tab::new(vec![MAIN.into()]),
                Tab::new(vec![LEFT.into(), RIGHT.into()]),
            ],
            active_tab: 0,
            docs: BTreeMap::new(),
            bounds: [0; 4],
            presets: BTreeMap::new(),
        }
    }
}
impl Session {
    pub fn supported_format(&self) -> bool {
        self.format == session_format()
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }
    pub fn is_free_tab(&self) -> bool {
        self.active_tab >= FIXED_TABS
    }

    pub fn can_add_pane(&self) -> bool {
        self.is_free_tab() && self.tab().files.len() < MAX_PANES
    }

    pub fn tabs_using<'a>(&'a self, file: &'a str) -> impl Iterator<Item = (usize, &'a Tab)> + 'a {
        self.tabs
            .iter()
            .enumerate()
            .filter(move |(_, tab)| tab.files.iter().any(|name| name == file))
    }

    pub fn is_last_reference(&self, file: &str) -> bool {
        self.tabs_using(file).count() == 1
    }

    /// Plan before prompting. Cancel or failure to open the destination tab
    /// must leave every editor, tab and undo stack in place.
    pub fn plan_tab_close(&self, index: usize) -> Option<TabClose> {
        if index < FIXED_TABS {
            return None;
        }
        let tab = self.tabs.get(index)?;
        let last_files = tab
            .files
            .iter()
            .filter(|file| self.is_last_reference(file))
            .cloned()
            .collect();
        let remaining = self.tabs.len() - 1;
        let next_tab = (self.active_tab - usize::from(index < self.active_tab)).min(remaining - 1);
        Some(TabClose {
            last_files,
            next_tab,
        })
    }

    pub fn rename_document(&mut self, old: &str, new: &str) {
        self.docs.remove(old);
        for tab in &mut self.tabs {
            for file in &mut tab.files {
                if file.as_str() == old {
                    *file = new.to_owned();
                }
            }
        }
    }

    pub fn remove_document(&mut self, file: &str) {
        self.docs.remove(file);
        for tab in &mut self.tabs {
            let before = tab.files.len();
            tab.files.retain(|name| name != file);
            if tab.files.len() != before {
                tab.balance();
            }
        }
        let removed_before = self.tabs[..self.active_tab]
            .iter()
            .filter(|t| t.files.is_empty())
            .count();
        self.tabs.retain(|t| !t.files.is_empty());
        self.active_tab = (self.active_tab - removed_before).min(self.tabs.len() - 1);
    }

    pub fn prune(&mut self, files: &[String]) {
        if self.tabs.first().map(|t| t.files.as_slice()) != Some(&[MAIN.to_string()])
            || self.tabs.get(1).is_none_or(|t| {
                t.files.len() != 2
                    || !t.files.iter().any(|x| x == LEFT)
                    || !t.files.iter().any(|x| x == RIGHT)
            })
        {
            self.tabs = Session::default().tabs;
            self.active_tab = 0;
        }
        let mut cursor = self.active_tab;
        let mut i = 0;
        self.tabs.retain_mut(|tab| {
            let mut seen = HashSet::new();
            if i >= FIXED_TABS {
                tab.files
                    .retain(|f| !fixed(f) && files.contains(f) && seen.insert(f.clone()));
            }
            let valid = (1..=MAX_PANES).contains(&tab.files.len());
            if !valid && i < self.active_tab {
                cursor -= 1;
            }
            if tab.edges.len() + 1 != tab.files.len()
                || tab.edges.iter().any(|e| !(70..930).contains(e))
                || tab.edges.windows(2).any(|e| e[1] - e[0] < 70)
            {
                tab.balance();
            }
            tab.active_pane = tab.active_pane.min(tab.files.len().saturating_sub(1));
            i += 1;
            valid
        });
        self.active_tab = cursor.min(self.tabs.len() - 1);
        self.docs.retain(|s, _| fixed(s) || files.contains(s));
        for p in self.docs.values_mut() {
            p.size = p.size.clamp(12, 30);
            p.gap = p.gap.clamp(0, 60);
            p.paper = p.paper.min(4);
            p.scroll = p.scroll.max(0);
        }
    }
}

pub struct TabClose {
    pub last_files: Vec<String>,
    /// Index after removing the tab.
    pub next_tab: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CloseChoice {
    Save,
    Discard,
    Cancel,
}

impl CloseChoice {
    pub fn allows_close(self, unsaved: bool) -> bool {
        match self {
            Self::Save => !unsaved,
            Self::Discard => true,
            Self::Cancel => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session_with(tabs: &[&[&str]]) -> Session {
        let mut session = Session::default();
        for files in tabs {
            session
                .tabs
                .push(Tab::new(files.iter().map(|s| s.to_string()).collect()));
        }
        session.active_tab = session.tabs.len() - 1;
        session
    }

    #[test]
    fn close_plan_only_prompts_for_last_references_and_keeps_the_tab_until_confirmed() {
        let session = session_with(&[&["one.md", "shared.md"], &["shared.md"]]);
        for fixed_or_missing in [0, 1, 4] {
            assert!(session.plan_tab_close(fixed_or_missing).is_none());
        }
        let earlier = session.plan_tab_close(2).unwrap();
        assert_eq!(earlier.last_files, ["one.md"]);
        assert_eq!(earlier.next_tab, 2);
        let current = session.plan_tab_close(3).unwrap();
        assert!(current.last_files.is_empty());
        assert_eq!(current.next_tab, 2);
        assert_eq!(session.active_tab, 3);
        assert_eq!(session.tabs.len(), 4);
        assert!(!session.is_last_reference("shared.md"));
    }

    #[test]
    fn closing_active_tab_prefers_its_successor_and_closing_later_keeps_focus() {
        let mut session = session_with(&[&["a.md"], &["b.md"], &["c.md"]]);
        session.active_tab = 3;
        assert_eq!(session.plan_tab_close(3).unwrap().next_tab, 3);
        assert_eq!(session.plan_tab_close(4).unwrap().next_tab, 3);
    }

    #[test]
    fn save_must_finish_before_close_and_cancel_never_discards() {
        assert!(!CloseChoice::Save.allows_close(true));
        assert!(CloseChoice::Save.allows_close(false));
        assert!(CloseChoice::Discard.allows_close(true));
        assert!(!CloseChoice::Cancel.allows_close(true));
        assert!(!CloseChoice::Cancel.allows_close(false));
    }

    #[test]
    fn rename_then_recycle_updates_every_tab_and_removes_empty_tabs() {
        let mut session = session_with(&[&["old.md"], &["a.md", "old.md", "b.md"], &["old.md"]]);
        session.active_tab = 3;
        session.tab_mut().active_pane = 2;
        session.rename_document("old.md", "new.md");
        assert_eq!(session.tabs_using("new.md").count(), 3);
        assert_eq!(session.tabs_using("old.md").count(), 0);
        session.remove_document("new.md");
        assert_eq!(session.tabs.len(), 3);
        assert_eq!(session.active_tab, 2);
        assert_eq!(session.tab().files, ["a.md", "b.md"]);
        assert_eq!(session.tab().edges, [500]);
        assert_eq!(session.tab().current_file(), "b.md");
    }

    #[test]
    fn session_keeps_the_existing_active_keys_for_tab_and_pane() {
        let mut session = session_with(&[&["a.md", "b.md"]]);
        session.tab_mut().active_pane = 1;
        let json = serde_json::to_value(&session).unwrap();
        assert_eq!(json["active"], 2);
        assert_eq!(json["tabs"][2]["active"], 1);
        let loaded: Session = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.tab().current_file(), "b.md");
    }
}
