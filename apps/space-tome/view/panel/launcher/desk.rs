//! The desk is another presentation of the launcher's current rows. A box
//! does not navigate or rebuild the index. Holding a numeric prefix only
//! changes which box is visible, never its keyboard selection.
use super::*;
pub(super) mod art;
mod layout;
pub(super) use layout::{Arrangement, Piece, Pose, COLLECTION, HEIGHT, OBJECTS, WIDTH};
use std::sync::OnceLock;

pub(super) fn width(layout: home::HomeLayout) -> i32 {
    (layout.width + 66).clamp(WIDTH, 1200)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Open(usize),
    Close,
    Interior,
    Arrange,
    Pick(Piece),
    Shelf,
    Add(Piece),
    Turn(i16),
    Remove,
    Reset,
    Save,
    Cancel,
}
#[derive(Default)]
pub(super) struct Scene {
    pub opened: Option<usize>,
    pub draft: Option<Arrangement>,
    pub selection: Option<Piece>,
    pub shelf: bool,
    pub browsing: Option<usize>,
    pub dragging: Option<(Piece, Pose)>,
    pub animation: Option<Motion>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Open(usize),
    Page,
    Land(Piece),
}
pub(super) struct Motion {
    pub event: Event,
    start: Instant,
    length: f64,
    pub progress: f64,
}
impl Scene {
    pub fn advance(&mut self, now: Instant) -> bool {
        let Some(m) = &mut self.animation else {
            return false;
        };
        m.progress = (now.saturating_duration_since(m.start).as_secs_f64() / m.length).min(1.);
        if m.progress >= 1. {
            self.animation = None
        }
        true
    }
    pub fn progress(&self, event: Event) -> f64 {
        self.animation
            .as_ref()
            .filter(|m| m.event == event)
            .map_or(1., |m| m.progress)
    }
}

impl State {
    /// A focus loss, a shortcut into another page or a live theme change
    /// may interrupt arranging. Only explicit Save/Cancel decides the draft.
    pub(super) fn put_desk_away(&mut self) {
        if let Some(draft) = self.desk.draft.take() {
            self.desk_draft = Some(draft);
            self.cancel_press();
        }
        self.desk = Scene::default();
    }
    pub(super) fn is_desk(&self) -> bool {
        space_theme::find(&self.theme).is_some_and(|t| t.effects.objects)
    }
    pub(super) fn on_desk(&self) -> bool {
        self.quick() && self.is_desk()
    }
    pub(super) fn decorating(&self) -> bool {
        self.desk.draft.is_some() && self.on_desk()
    }
    pub(super) fn desk_group(&self) -> Option<usize> {
        if self.decorating() || !self.on_desk() {
            return None;
        }
        self.feedback.active.or(self.desk.opened).filter(|&g| {
            if g == 0 {
                self.cfg.show_recent
            } else {
                self.cfg.show_pins
            }
        })
    }
    pub(super) fn desk_rows(&self, group: usize) -> std::ops::Range<usize> {
        if group == 0 {
            0..self.results.top
        } else {
            self.results.top..self.count()
        }
    }
    /// Rebuilding the live rows (e.g. after a reorder) must not silently
    /// make Enter launch an application in a closed container.
    pub(super) fn align_desk_selection(&mut self) {
        if let Some(group) = self.desk.opened {
            let rows = self.desk_rows(group);
            if !rows.is_empty() && !rows.contains(&self.results.selected) {
                self.results.selected = rows.start;
            }
        }
    }
    pub(super) fn board(&self) -> &Arrangement {
        static DEFAULT: OnceLock<Arrangement> = OnceLock::new();
        self.desk
            .draft
            .as_ref()
            .or(self.cfg.desk.as_ref())
            .unwrap_or_else(|| DEFAULT.get_or_init(Arrangement::default))
    }
    pub(super) fn desk_area(&self, id: Piece) -> Box2 {
        let pos = self
            .desk
            .dragging
            .filter(|(p, _)| *p == id)
            .map_or(self.board().0[&id], |(_, at)| at);
        pos.area(id, self.dimensions.0)
    }
    pub(super) fn animate_desk(&mut self, event: Event) {
        let motion = self.appearance.settings().motion;
        self.desk.animation = None;
        if self.h == 0
            || !self.visible
            || !self.is_desk()
            || motion == space_theme::Motion::Off
            || !space_platform::gdi::motion::allowed()
        {
            return;
        }
        self.desk.animation = Some(Motion {
            event,
            start: Instant::now(),
            progress: 0.,
            length: match (event, motion) {
                (Event::Land(_), space_theme::Motion::Natural) => 0.19,
                (Event::Land(_), _) => 0.11,
                (_, space_theme::Motion::Natural) => 0.30,
                _ => 0.16,
            },
        });
    }
    pub(super) fn desk_rehit(&mut self) {
        self.dismiss_tip();
        self.hover = None;
        self.hits = self.render(0);
        self.invalidate();
    }
    pub(super) fn desk_follow_selection(&mut self) {
        if self.on_desk() && !self.decorating() && self.count() != 0 {
            let group = usize::from(self.results.selected >= self.results.top);
            if self.desk.opened != Some(group) {
                self.desk.opened = Some(group);
                self.animate_desk(Event::Open(group));
                self.desk_rehit();
            }
        }
    }
    pub(super) fn desk_drag(&mut self, piece: Piece, delta: (i32, i32)) {
        let Some(&from) = self.board().0.get(&piece).filter(|_| self.decorating()) else {
            self.cancel_press();
            return;
        };
        let next = layout::drag(piece, from, delta, self.dimensions.0);
        if self.desk.dragging != Some((piece, next)) {
            let previous = self.desk.dragging;
            self.desk.selection = Some(piece);
            self.desk.dragging = Some((piece, next));
            self.desk.animation = None;
            if let Some((same, old)) = previous.filter(|(p, _)| *p == piece) {
                for pos in [old, next] {
                    self.damage_area(pos.area(same, self.dimensions.0), 40);
                }
            } else {
                // The first move can change selection and the edit toolbar.
                self.invalidate();
            }
        }
    }
    pub(super) fn desk_drop(&mut self) {
        if let Some((id, pose)) = self.desk.dragging.take() {
            if let Some(board) = &mut self.desk.draft {
                board.move_to(id, pose, &self.cfg);
                self.animate_desk(Event::Land(id));
                self.desk_rehit();
            }
        }
    }
    pub(super) fn desk_key(&mut self, vk: u16, repeat: bool) -> bool {
        use Action::*;
        // The press owns its target even before movement reaches the drag threshold.
        if self.down.is_some() || self.drag {
            if vk == VK_ESCAPE && !repeat {
                self.cancel_press();
            }
            return true;
        }
        if self.desk.shelf && vk != VK_ESCAPE {
            let current = self.desk.browsing;
            let delta = match vk {
                VK_TAB if modifiers() & 4 != 0 => -1,
                VK_TAB | VK_RIGHT => 1,
                VK_LEFT => -1,
                VK_UP | VK_DOWN => {
                    let cols = if current.unwrap_or(0) < 12 { 4 } else { 3 };
                    if vk == VK_UP {
                        -cols
                    } else {
                        cols
                    }
                }
                VK_RETURN | VK_SPACE if !repeat => {
                    if let Some(i) = current {
                        self.perform(Op::Desk(Add(COLLECTION[i].0)))
                    }
                    return true;
                }
                _ => return false,
            };
            let n = COLLECTION.len() as i32;
            self.desk.browsing = Some(current.map_or(if delta < 0 { n - 1 } else { 0 }, |i| {
                (i as i32 + delta).rem_euclid(n)
            }) as usize);
            self.hover = None;
            self.dismiss_tip();
            self.invalidate();
            return true;
        }
        let action = match vk {
            VK_ESCAPE if self.desk.shelf => Shelf,
            VK_ESCAPE => Cancel,
            VK_RETURN if !self.desk.shelf => Save,
            VK_DELETE => Remove,
            VK_LEFT => Turn(-15),
            VK_RIGHT => Turn(15),
            _ => return false,
        };
        if !repeat {
            self.perform(Op::Desk(action))
        }
        true
    }
    pub(super) fn desk_action(&mut self, action: Action) {
        if !self.on_desk() {
            return;
        }
        use Action::*;
        // Commands may also arrive outside the button-up path.
        if self.decorating() && !matches!(action, Pick(_) | Interior) {
            self.cancel_press();
        }
        let selection = self.desk.selection.filter(|p| p.decoration().is_some());
        match action {
            Open(g) if !self.decorating() => {
                self.desk.opened = Some(g);
                self.align_desk_selection();
                self.animate_desk(Event::Open(g));
            }
            Close => {
                self.desk.opened = None;
                self.desk.animation = None;
            }
            Arrange if !self.decorating() => {
                let draft = self
                    .desk_draft
                    .take()
                    .unwrap_or_else(|| self.board().clone());
                self.desk = Scene {
                    draft: Some(draft),
                    ..Scene::default()
                };
                self.change_generation();
                self.arrange(false);
                self.focus();
            }
            _ if !self.decorating() => return,
            Save | Cancel => {
                if action == Save {
                    let board = self.desk.draft.clone();
                    if !self.update(|c| c.desk = board) {
                        self.arrange(false);
                        return;
                    }
                }
                self.desk = Scene::default();
                self.desk_draft = None;
                self.change_generation();
                self.arrange(false);
                self.focus();
            }
            Pick(id) => self.desk.selection = Some(id),
            Shelf => {
                self.desk.shelf = !self.desk.shelf;
                self.desk.browsing = None;
                self.desk.animation = None;
            }
            Add(id) if id.decoration().is_some() => {
                let draft = self.desk.draft.as_mut().unwrap();
                let already = draft.0.contains_key(&id);
                let pose = Pose {
                    x: 420,
                    y: 260,
                    turn: 0,
                };
                if already || draft.place(id, pose) {
                    self.desk.shelf = false;
                    self.desk.browsing = None;
                    self.desk.selection = Some(id);
                    self.animate_desk(Event::Land(id));
                } else {
                    self.notice = "这里放不下了，请先移开一件摆件".into();
                    self.arrange(false);
                }
            }
            Turn(step) => {
                if let Some(id) = selection {
                    if let Some(pos) = self.desk.draft.as_mut().unwrap().0.get_mut(&id) {
                        pos.turn = (pos.turn + step + 180).rem_euclid(360) - 180;
                    }
                }
            }
            Remove => {
                if let Some(id) = selection {
                    self.desk.draft.as_mut().unwrap().0.remove(&id);
                    self.desk.selection = None;
                }
            }
            Reset => {
                self.desk = Scene {
                    draft: Some(Arrangement::default()),
                    ..Scene::default()
                }
            }
            _ => return,
        }
        if self.dimensions() != self.dimensions {
            self.arrange(false);
        }
        self.desk_rehit();
    }
}
