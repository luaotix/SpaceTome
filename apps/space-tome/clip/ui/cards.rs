//! Page geometry and a small, disposable cache of visible formatted cards.
//! Only one enrichment request may be outstanding. Scrolling cancels obsolete work.
use super::*;
use crate::clip::rich::{card_preview, Document};
use flow::{Flow, Typesetter};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Deck {
    pub flows: BTreeMap<i64, Flow>,
    pub(super) destinations: BTreeMap<i64, open::Destination>,
    pub ready: BTreeMap<i64, (Option<Pixels>, Option<Document>)>,
    pub heights: Vec<i32>,
    pub hover: i64,
    pub waiting: Option<(i64, u64)>,
    pub expanded: i64,
    key: Option<(i32, i32, i32, usize, Typography, String, i64)>,
}
pub(super) const GAP: i32 = 8;
pub(super) const FRAME: i32 = 47;
pub(super) const ACTIONS: i32 = 25;
pub(super) const TITLE: i32 = 24;

/// Only photos copied from a file need a separate filename.
/// The default title already occurs in the content or in the measurements.
pub(super) fn caption(e: &Entry) -> bool {
    e.kind == Kind::Image
        && !e.title.is_empty()
        && e.title != format!("图片  {} × {}", e.width, e.height)
}
impl Deck {
    pub fn rows(&self, start: usize, h: i32) -> usize {
        let mut left = h;
        self.heights
            .iter()
            .skip(start)
            .take_while(|v| {
                left -= **v + GAP;
                left >= -GAP
            })
            .count()
            .max(1)
    }
    pub fn last(&self, h: i32) -> usize {
        let mut left = h;
        let n = self
            .heights
            .iter()
            .rev()
            .take_while(|v| {
                left -= **v + GAP;
                left >= -GAP
            })
            .count()
            .max(1);
        self.heights.len().saturating_sub(n)
    }
    /// Invalidate old hit geometry immediately. Keep the bounded picture
    /// and format cache until the next page tells us which ids survived.
    pub fn begin_query(&mut self) {
        self.heights.clear();
        self.flows.clear();
        self.destinations.clear();
        self.hover = 0;
        if self.waiting.take().is_some() {
            super::super::card(0);
        }
    }
    pub fn reset(&mut self, items: &[Entry]) {
        self.begin_query();
        // Resolve text just once for this page. Never use a previous copy of
        // a manual phrase, as its ID can survive edits to the destination.
        self.destinations.extend(
            items
                .iter()
                .filter_map(|e| open::Destination::for_item(e).map(|target| (e.id, target))),
        );
        self.ready
            .retain(|id, _| items.iter().any(|e| e.id == *id && !e.manual));
        if !items.iter().any(|e| e.id == self.expanded) {
            self.expanded = 0;
        }
    }
    pub fn picture(&self, id: i64) -> Option<&Pixels> {
        self.ready.get(&id).and_then(|v| v.0.as_ref())
    }
}
impl State {
    pub(super) fn last_row(&self) -> usize {
        self.cards.last(self.list_bottom() - self.list_top())
    }
    pub(super) fn reveal_card(&mut self, n: usize) {
        let mut first = self.history.row.min(n);
        let h = self.list_bottom() - self.list_top();
        while first < n && first + self.cards.rows(first, h) <= n {
            first += 1;
        }
        self.history.row = first.min(self.last_row());
    }
    pub(super) fn visible_cards(&self) -> impl Iterator<Item = (usize, B)> + '_ {
        let mut y = self.list_top();
        let end = self.list_bottom();
        let x = self.sides().0 + 12;
        let width = self.card_width();
        self.cards
            .heights
            .iter()
            .enumerate()
            .skip(self.history.row)
            .map_while(move |(i, h)| {
                if y >= end - 22 {
                    return None;
                }
                let b = B(x, y, width, *h);
                y += h + GAP;
                Some((i, b))
            })
    }
    pub(super) fn reflow(&mut self) {
        if !self.list_view() {
            return;
        }
        let prefs = super::super::settings();
        let w = self.card_width() - 28;
        let h = (self.list_bottom() - self.list_top() - GAP).max(96);
        let key = (
            w,
            h,
            (self.s * 1000.) as i32,
            prefs.lines,
            self.style.clone(),
            self.history.query.term.clone(),
            self.cards.expanded,
        );
        if self.cards.key.as_ref() != Some(&key) {
            self.cards.flows.clear();
            self.cards.key = Some(key);
        }
        let line = (self.style.reading + 8).max(1);
        let normal: [std::cell::OnceCell<Typesetter>; 2] = Default::default();
        self.cards.heights.clear();
        for e in &self.history.page.items {
            let titled = caption(e);
            let frame = FRAME + if titled { TITLE } else { 0 };
            let expanded = self.cards.expanded == e.id;
            let height = match e.kind {
                Kind::Image => {
                    let aspect = e.height as f64 / e.width.max(1) as f64;
                    let wanted = if expanded {
                        h - frame
                    } else {
                        prefs.picture_height
                    };
                    ((w as f64 * aspect) as i32)
                        .min(wanted)
                        .min(e.height.max(1) as i32)
                        .max(58)
                }
                Kind::Files => {
                    let limit = ((h - frame - ACTIONS) / 48).clamp(1, if expanded { 8 } else { 3 })
                        as usize;
                    (e.paths.clamp(1, limit) as i32) * 48
                        + if expanded || e.paths > limit {
                            ACTIONS
                        } else {
                            0
                        }
                }
                _ => {
                    if !self.cards.flows.contains_key(&e.id) {
                        let rich = self.cards.ready.get(&e.id).and_then(|v| v.1.as_ref());
                        let text = if e.body.is_empty() { &e.title } else { &e.body };
                        let max_lines = ((h - frame - ACTIONS) / line).max(1) as usize;
                        let full;
                        let layout = if expanded {
                            full = Typesetter::new(self, w, max_lines);
                            &full
                        } else {
                            normal[titled as usize].get_or_init(|| {
                                Typesetter::new(self, w, max_lines.min(prefs.lines))
                            })
                        };
                        let markdown = card_preview(e);
                        // Keep search hits visible even inside hidden link targets.
                        let display = match markdown.as_ref() {
                            Some(_) if !self.history.query.term.is_empty() => None,
                            other => other.or(rich),
                        };
                        let mut flow = layout.layout(
                            text,
                            display,
                            &self.history.query.term,
                            e.kind == Kind::Link,
                        );
                        flow.markdown = markdown.is_some();
                        let fits = ((h - frame - ACTIONS) / flow.height).max(1) as usize;
                        if flow.lines.len() > fits {
                            flow.lines.truncate(fits);
                            flow.more = true;
                        }
                        flow.more |= e.characters > e.body.chars().count();
                        self.cards.flows.insert(e.id, flow);
                    }
                    let flow = &self.cards.flows[&e.id];
                    flow.lines.len() as i32 * flow.height
                        + if expanded || flow.more { ACTIONS } else { 0 }
                }
            };
            self.cards.heights.push((height + frame).min(h));
        }
        self.history.row = self.history.row.min(self.last_row());
        self.request_card();
    }
    pub(super) fn request_card(&mut self) {
        if !self.list_view() || self.splitting.is_some() {
            return;
        }
        let ids = self
            .visible_cards()
            .map(|(i, _)| &self.history.page.items[i])
            .filter(|e| matches!(e.kind, Kind::Rich | Kind::Image | Kind::Link))
            .map(|e| e.id)
            .collect::<Vec<_>>();
        if let Some((id, _)) = self.cards.waiting {
            if ids.contains(&id) {
                return;
            }
            self.cards.waiting = None;
            super::super::card(0);
        }
        if self.cards.ready.len() >= 12 {
            self.cards.ready.retain(|id, _| ids.contains(id));
        }
        if let Some(id) = ids
            .into_iter()
            .find(|id| !self.cards.ready.contains_key(id))
        {
            self.cards.waiting = super::super::card(id).map(|n| (id, n));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtering_drops_geometry_but_reuses_unchanged_formats_only() {
        let mut deck = Deck {
            heights: vec![90, 115, 60],
            hover: 1,
            ..Default::default()
        };
        for id in 1..=3 {
            deck.ready.insert(id, (None, None));
        }
        deck.begin_query();
        assert!(deck.heights.is_empty());
        assert_eq!(deck.hover, 0);
        deck.reset(&[
            Entry {
                id: 1,
                ..Default::default()
            },
            Entry {
                id: 2,
                manual: true,
                ..Default::default()
            },
        ]);
        assert_eq!(deck.ready.keys().copied().collect::<Vec<_>>(), [1]);
        deck.reset(&[]);
        assert!(deck.ready.is_empty());
    }
    #[test]
    fn variable_rows_end_with_the_last_card_and_do_not_skip_tall_images() {
        let d = Deck {
            heights: vec![80, 239, 88, 80, 85],
            ..Default::default()
        };
        assert_eq!(d.rows(0, 244), 1);
        assert_eq!(d.rows(1, 244), 1);
        assert_eq!(d.rows(2, 244), 2);
        assert_eq!(d.last(244), 3);
        assert_eq!(d.last(603), 1);
        assert_eq!(d.last(604), 0);
    }
}
