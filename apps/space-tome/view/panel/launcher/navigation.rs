//! Visits belong to the current launcher session. Snapshot a destination,
//! never its actions, configuration, result set, or native editor draft.
use super::*;
use space_platform::navigation::Direction;

pub(super) enum Visit {
    Panel(Panel),
    Settings(Box<Settings>),
}

// The gear temporarily replaces a network window with the settings window.
// Move the trail with that window, so crossing the boundary is one step in
// either direction, even after visiting several settings pages.
pub(in super::super) struct NetworkTrail {
    visits: space_platform::navigation::History<Visit>,
    current: Box<Settings>,
}

pub(super) struct Panel {
    page: Page,
    expanded: Option<Tab>,
    scope: Scope,
    picker: Option<Picker>,
    query: String,
    history_from: Page,
    location: Rule,
    kind: Rule,
    tool_page: usize,
    cumulative: bool,
    position: resume::Position,
}

pub(super) struct Settings {
    options: Options,
    find_return: Option<FindReturn>,
    form: Option<[String; 3]>,
    revision: usize,
    tab: usize,
    native: Option<editor::Location>,
    finding: bool,
}

impl Visit {
    // The selected row, scroll offsets and a refined search term are state
    // within a page. A new scope, filter, results page or child is a visit.
    fn same_page(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Panel(a), Self::Panel(b)) => {
                a.page == b.page
                    && a.expanded == b.expanded
                    && a.scope == b.scope
                    && a.picker == b.picker
                    && a.query.is_empty() == b.query.is_empty()
                    && a.location == b.location
                    && a.kind == b.kind
                    && a.position.start == b.position.start
                    && a.tool_page == b.tool_page
            }
            (Self::Settings(a), Self::Settings(b)) => {
                let (left, right) = (&a.options, &b.options);
                a.finding == b.finding
                    && a.native == b.native
                    && left.section == right.section
                    && left.recovery.is_some() == right.recovery.is_some()
                    && left.about == right.about
                    && left.editor == right.editor
                    && left.appearance == right.appearance
                    && (a.finding
                        || !matches!(left.appearance, AppearancePage::Choose(_))
                        // Filtering can move a theme from a later page to
                        // the first. Only explicit paging is a new visit.
                        || left.find != right.find
                        || left.find_selected / THEMES_PER_PAGE
                            == right.find_selected / THEMES_PER_PAGE)
                    && left.module_page == right.module_page
                    && left.key_group == right.key_group
                    && left.key_filter == right.key_filter
                    && left.site_folder == right.site_folder
            }
            _ => false,
        }
    }
    fn term(&self) -> &str {
        match self {
            Self::Panel(p) => &p.query,
            Self::Settings(s) => &s.options.find,
        }
    }
}

impl State {
    pub(super) fn panel_visit(&self, position: resume::Position) -> Visit {
        Visit::Panel(Panel {
            page: self.page,
            expanded: self.expanded,
            scope: self.scope,
            picker: self.picker,
            query: self.query.clone(),
            history_from: self.history_from,
            location: self.location.clone(),
            kind: self.kind.clone(),
            tool_page: self.tool_page,
            cumulative: self.cumulative,
            position,
        })
    }

    fn visit(&self) -> Visit {
        if self.page != Page::Settings {
            return self.panel_visit(self.position());
        }
        let mut options = self.options.clone();
        options.confirm = None;
        options.held_space = None;
        options.recording = None;
        options.prefix = None;
        options.exchange = None;
        let form = matches!(
            options.editor,
            Editor::Site | Editor::Type | Editor::Folder | Editor::Alias
        )
        .then(|| std::array::from_fn(|i| window::text(self.edits[i + 2])));
        Visit::Settings(Box::new(Settings {
            options,
            form,
            find_return: self.find_return.clone(),
            revision: self.form_revision,
            tab: self.monitor_tab,
            native: self.native_page.map(|_| editor::location()),
            finding: self.finding(),
        }))
    }

    // A single click may dispatch multiple nested operations. Only its
    // endpoints are real pages, e.g. opening a search hit in a settings tab.
    pub(super) fn track(&mut self, returning: bool, work: impl FnOnce(&mut Self)) {
        if self.navigating || !self.visible {
            work(self);
            return;
        }
        let before = self.visit();
        self.navigating = true;
        work(self);
        self.navigating = false;
        if self.visible {
            self.arrived(before, returning);
        }
    }

    fn arrived(&mut self, before: Visit, returning: bool) {
        let here = self.visit();
        if before.same_page(&here) {
            if before.term() != here.term() {
                self.visits.branch();
            }
        } else if returning {
            self.visits
                .returned(before, |v| v.same_page(&here) && v.term() == here.term());
        } else {
            self.visits.visit(before);
        }
    }

    pub(super) fn interaction_busy(&self) -> bool {
        self.decorating()
            || self.modal
            || self.recovery.busy()
            || self.composing
            || self.drag
            || self.down.is_some()
            || self.page == Page::Settings
                && (self.options.recording.is_some()
                    || self.options.prefix.is_some()
                    || self.options.exchange.is_some()
                    || self.options.confirm.is_some())
            || self.native_page.is_some() && !editor::can_navigate()
            || unsafe { GetCapture() != 0 }
    }

    pub(super) fn travel(&mut self, direction: Direction) {
        if !self.visible || self.interaction_busy() {
            return;
        }
        let Some(target) = self.visits.travel_if(direction, self.visit(), |v, here| {
            !v.same_page(here) || v.term() != here.term()
        }) else {
            if direction == Direction::Back && matches!(self.origin, Origin::Network(_)) {
                self.settings_back();
            }
            return;
        };
        self.notice.clear();
        self.find_return = None;
        match target {
            Visit::Panel(p) => self.restore_panel(p),
            Visit::Settings(s) => self.restore_settings(*s),
        }
        self.focus();
        self.invalidate();
    }

    fn restore_panel(&mut self, p: Panel) {
        self.recovery.close();
        let Panel {
            page,
            expanded,
            scope,
            picker,
            query,
            history_from,
            location,
            kind,
            tool_page,
            cumulative,
            position,
        } = p;
        self.origin = Origin::External;
        self.page = page;
        self.expanded = expanded;
        self.scope = scope;
        self.picker = picker;
        self.history_from = history_from;
        self.location = location;
        self.kind = kind;
        self.tool_page = tool_page;
        self.cumulative = cumulative;
        if self.query != query {
            self.query = query;
            self.pending_query = false;
            window::set(self.edits[0], &self.query);
        }
        if let Some(picker) = picker {
            self.choices = match picker {
                Picker::Location => files::locations(&self.cfg.filters),
                Picker::Kind => files::kinds(&self.cfg.filters),
            };
        }
        self.restore_position(position);
    }

    pub(super) fn park_network_settings(&mut self) -> Option<NetworkTrail> {
        let Visit::Settings(current) = self.visit() else {
            return None;
        };
        Some(NetworkTrail {
            visits: std::mem::take(&mut self.visits),
            current,
        })
    }

    pub(super) fn resume_network_settings(&mut self, trail: NetworkTrail) {
        self.visits = trail.visits;
        self.restore_settings(*trail.current);
    }

    fn restore_settings(&mut self, s: Settings) {
        let native = s.native;
        if self.page != Page::Settings {
            self.origin = Origin::Panel {
                page: self.page,
                position: self.position(),
                picker: self.picker.take(),
            };
            self.page = Page::Settings;
        }
        self.options = s.options;
        self.resume_recovery();
        // A saved or reordered form must never reopen an old row index.
        if self.form_revision == s.revision {
            self.find_return = s.find_return;
            if let Some(fields) = s.form {
                for (&h, field) in self.edits[2..].iter().zip(fields) {
                    if window::text(h) != field {
                        window::set(h, &field);
                    }
                }
            }
        } else {
            self.form(None);
        }
        if matches!(self.options.appearance, AppearancePage::Choose(_)) && self.gallery().is_none()
        {
            self.options.find.clear();
        }
        if window::text(self.edits[1]) != self.options.find {
            window::set(self.edits[1], &self.options.find);
        }
        self.monitor_tab = native.map_or(s.tab, |p| p.tab);
        // Reuse the running child for a different tab, including its
        // in-flight reads. Never re-open by issuing a save or click.
        if let (Some((old, _)), Some((page, tab))) = (self.native_page, self.native_target()) {
            if old == page {
                self.native_page = Some((page, tab));
            }
        }
        self.rebuild(0, false, false);
        if let Some(at) = native.filter(|_| self.native_page.is_some()) {
            unsafe {
                editor::restore(at);
            }
        }
    }
}

pub(in super::super) fn native_moved(
    before: editor::Location,
    after: editor::Location,
    returning: bool,
) {
    window::use_state(|s| {
        let Some((page, _)) = s.native_page else {
            return;
        };
        if !s.visible {
            return;
        }
        let mut from = s.visit();
        if let Visit::Settings(old) = &mut from {
            old.native = Some(before);
        }
        s.native_page = Some((page, after.tab));
        s.monitor_tab = after.tab;
        s.arrived(from, returning);
    });
}

pub(in super::super) fn buttons(msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    space_platform::navigation::handle(msg, wp, lp, |direction| {
        window::use_state(|s| s.travel(direction));
    })
}
