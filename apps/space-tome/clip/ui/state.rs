//! UI-owned data. Each group has one lifetime. Hiding clears temporary work,
//! while switching to settings leaves the current search and selection intact.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Prompt {
    Start,
    Phrase(i64),
    Label(u32),
    RemoveLabel(u32),
    CollectNew,
    Delete,
    ClearRecent(Tab),
    Face(Manage, usize, Option<crate::clip::catalog::Choice>),
    Apps,
    Exclude,
    Slot(u8, i64),
}
impl Prompt {
    pub(super) fn has_field(self) -> bool {
        matches!(
            self,
            Self::Face(Manage::New | Manage::Rename | Manage::Add, ..)
                | Self::CollectNew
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
    pub(super) position: Option<resume::ListPosition>,
    pub(super) today: Option<[i64; 2]>,
    pub(super) page: Page,
    pub(super) badges: std::sync::Arc<view::wenxia::Badges>,
    pub(super) thumbs: Vec<(i64, Pixels)>,
    pub(super) selected: i64,
    pub(super) focus_saved: i64,
    pub(super) detail: Option<(Entry, Option<Pixels>)>,
    pub(super) formats: crate::clip::rich::Preview,
    pub(super) pending_edit: i64,
    pub(super) row: usize,
    pub(super) seek: Option<usize>,
    pub(super) group_row: usize,
    pub(super) loaded: bool,
    pub(super) load_failed: bool,
    pub(super) select_last: bool,
}

#[derive(Default)]
pub(super) struct Editor {
    pub(super) prompt: Option<Prompt>,
    pub(super) writing: bool,
    pub(super) badge: Option<space_core::snippets::Badge>,
    pub(super) collect_ids: Vec<i64>,
    pub(super) draft_labels: Vec<u32>,
    pub(super) label_page: usize,
}

pub(super) struct State {
    // The owned popup must be dropped before its window.
    pub(super) hint: space_platform::hint::Popup,
    pub(super) lens: preview::Lens,
    pub(super) bar: scroll::Bar,
    pub(super) cards: cards::Deck,
    pub(super) sidebar: i32,
    pub(super) category_width: i32,
    pub(super) splitting: Option<Op>,
    pub(super) controls: window::Controls,
    pub(super) style: Typography,
    pub(super) s: f64,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) pinned: bool,
    pub(super) opening: Option<open::Pending>,
    pub(super) busy: bool,
    pub(super) target: Target,
    pub(super) handoff: handoff::Handoff,

    pub(super) history: History,
    pub(super) bookmark: Option<resume::Bookmark>,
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
}
