//! Page state contains no system handles. Only one temporary operation
//! owns keyboard input above a page, and only one gesture owns capture.
use super::{Bounds, Layout, Show};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Rules,
    Edit,
    Add,
    Pick,
    Problems,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    New(Option<usize>),
    Plan(usize),
    NewGroup,
    Group(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Themes,
    Plan(usize),
    Group(usize),
    Entry(usize),
    Move(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Drag,
    Maximize,
    Theme(Option<usize>),
    Solo(bool),
    Handle(u8),
    Min,
    Pin,
    Close,
    ExitAfter,
    Run,
    LaunchPlan,
    Login,
    Mode(Show),
    Mix,
    Toggle(usize),
    Rules,
    Menu(Menu),
    Name(Name),
    Fold(usize),
    Plan(usize),
    Move(usize, Option<usize>),
    Reorder(usize, usize, bool),
    Dissolve(usize),
    Delete(usize),
    Remove(usize),
    Front(usize),
    Row(usize),
    Edit(usize),
    Edge(u8),
    Trial,
    Add(Option<usize>),
    Refresh,
    Check(usize),
    Candidate(usize),
    Skip,
    Ok,
    Cancel,
    Go(usize, Option<usize>),
    Scroll(usize),
    Dismiss,
    Blank,
}
impl Act {
    pub fn keeps_overlay(self) -> bool {
        matches!(self, Self::Min | Self::Maximize | Self::Pin | Self::Drag)
    }

    pub fn window_control(self) -> bool {
        self.keeps_overlay() || self == Self::Close
    }
}

// One owned gesture. Its starting bounds cannot outlive its capture.
#[derive(Clone, Copy)]
pub enum Press {
    Item {
        action: Act,
        x: i32,
        y: i32,
    },
    Handle {
        edge: u8,
        x: i32,
        y: i32,
        origin: Bounds,
    },
    Scroll {
        index: usize,
        grab: i32,
    },
}

impl Press {
    pub fn action(self) -> Act {
        match self {
            Self::Item { action, .. } => action,
            Self::Handle { edge, .. } => Act::Handle(edge),
            Self::Scroll { index, .. } => Act::Scroll(index),
        }
    }
}

pub struct Prompt {
    pub title: String,
    pub info: String,
    pub yes: Option<Act>,
}

#[derive(Default)]
pub enum Overlay {
    #[default]
    None,
    Naming(Name),
    Menu(Menu, i32, i32),
    Prompt(Prompt),
}

impl Overlay {
    pub fn allows(&self, action: Act) -> bool {
        if action.window_control() || action == Act::Cancel {
            return true;
        }
        match self {
            Self::Naming(_) => action == Act::Ok,
            Self::Prompt(p) => action == Act::Dismiss || p.yes == Some(action),
            Self::None | Self::Menu(..) => true,
        }
    }
}

pub struct State {
    pub desktop: bool,
    pub page: Page,
    pub index: usize,
    pub row: Option<usize>,
    pub exit: bool,
    pub pin: bool,
    pub theme: usize,
    pub hint_motion: u8,
    pub inherit: bool,
    pub solo: bool,
    pub overlay: Overlay,
    pub message: String,
    pub hover: Option<Act>,
    pub focus: Option<Act>,
    pub point: (i32, i32),
    pub press: Option<Press>,
    pub reveal: bool,
    pub layout: Layout,
}

impl State {
    pub fn new(desktop: bool) -> Self {
        Self {
            desktop,
            page: Page::Home,
            index: 0,
            row: None,
            exit: true,
            pin: false,
            theme: 0,
            hint_motion: 0,
            inherit: true,
            solo: false,
            overlay: Overlay::None,
            message: String::new(),
            hover: None,
            focus: None,
            point: (-1, -1),
            press: None,
            reveal: true,
            layout: Layout::default(),
        }
    }

    pub fn naming(&self) -> Option<Name> {
        match self.overlay {
            Overlay::Naming(name) => Some(name),
            _ => None,
        }
    }

    pub fn menu(&self) -> Option<(Menu, i32, i32)> {
        match self.overlay {
            Overlay::Menu(menu, x, y) => Some((menu, x, y)),
            _ => None,
        }
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        match &self.overlay {
            Overlay::Prompt(p) => Some(p),
            _ => None,
        }
    }

    pub fn tab_order(&self) -> Vec<Act> {
        // The safe default comes first. Title-bar operations still work by
        // mouse but are not part of the question or inline name editor.
        let actions = match &self.overlay {
            Overlay::Prompt(p) => std::iter::once(Act::Dismiss).chain(p.yes).collect(),
            Overlay::Naming(_) => vec![Act::Ok],
            _ => return self.layout.tab_order(),
        };
        actions
            .into_iter()
            .filter(|&a| self.overlay.allows(a) && self.layout.bounds(a).is_some())
            .collect()
    }

    pub fn close_overlay(&mut self) {
        self.overlay = Overlay::None;
        self.focus = None;
    }

    pub fn can_reorder(&self) -> bool {
        self.page == Page::Home && matches!(self.overlay, Overlay::None)
    }

    pub fn status(&mut self, s: &str) {
        self.message = s.into();
    }
}
