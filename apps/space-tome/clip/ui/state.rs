//! UI-owned data. Each group has one lifetime. Hiding clears temporary work,
//! while switching to settings leaves the current search and selection intact.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Prompt {
    Start,
    Phrase(i64),
    Label(u32),
    RemoveLabel(u32),
    NewGroup,
    Rename(i64),
    Delete,
    RemoveGroup(i64),
    ClearRecent(Tab),
    Apps,
    Exclude,
    Slot(u8, i64),
}
impl Prompt {
    pub(super) fn has_field(self) -> bool {
        matches!(
            self,
            Self::NewGroup
                | Self::Rename(_)
                | Self::Apps
                | Self::Exclude
                | Self::Phrase(_)
                | Self::Label(_)
        )
    }
}

#[derive(Default)]
pub(super) struct History {
    pub(super) query: Query,
    pub(super) page: Page,
    pub(super) thumbs: Vec<(i64, Pixels)>,
    pub(super) selected: i64,
    pub(super) focus_saved: i64,
    pub(super) detail: Option<(Entry, Option<Pixels>)>,
    pub(super) row: usize,
    pub(super) group_row: usize,
    pub(super) loaded: bool,
    pub(super) load_failed: bool,
    pub(super) select_last: bool,
}

#[derive(Default)]
pub(super) struct Editor {
    pub(super) prompt: Option<Prompt>,
    pub(super) writing: bool,
    pub(super) draft_labels: Vec<u32>,
    pub(super) label_page: usize,
}

pub(super) struct State {
    // The owned popup must be dropped before its window.
    pub(super) hint: space_platform::hint::Popup,
    pub(super) controls: window::Controls,
    pub(super) style: Typography,
    pub(super) s: f64,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) pinned: bool,
    pub(super) busy: bool,
    pub(super) target: Target,
    pub(super) handoff: handoff::Handoff,

    pub(super) history: History,
    pub(super) batch: batch::Selection,
    pub(super) editor: Editor,
    pub(super) picker: Option<Picker>,
    pub(super) settings: bool,
    pub(super) prefs: preferences::Page,
    pub(super) menu: Option<menu::Actions>,
    pub(super) hits: Vec<(B, Op)>,
    pub(super) hot: Option<Op>,
    pub(super) status: String,
}

impl State {
    pub(super) fn term(&self) -> &str {
        self.picker
            .as_ref()
            .map_or(self.history.query.term.as_str(), |p| p.term.as_str())
    }
    pub(super) fn item(&self) -> Option<&Entry> {
        self.history
            .page
            .items
            .iter()
            .find(|e| e.id == self.history.selected)
    }
    // A URL or the first line already fills the preview. Reserve a caption
    // only for a distinct title. Keep the pencil reachable in both layouts.
    pub(super) fn has_caption(&self, e: &Entry) -> bool {
        if e.kind == Kind::Image {
            return !e.title.is_empty() && e.title != format!("图片  {} × {}", e.width, e.height);
        }
        let Some((detail, _)) = &self.history.detail else {
            return false;
        };
        !e.title.is_empty()
            && !detail
                .body
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .is_some_and(|line| line.chars().take(150).eq(e.title.chars()))
            && !(e.manual
                && detail
                    .body
                    .chars()
                    .take(120)
                    .collect::<String>()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(80)
                    .eq(e.title.chars()))
    }
    pub(super) fn has_tags(&self, e: &Entry) -> bool {
        self.history.query.shelf.collection() || !e.groups.is_empty() || !e.slots.is_empty()
    }
}
