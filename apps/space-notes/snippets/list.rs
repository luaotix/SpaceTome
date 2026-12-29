//! Derived data only. A successful library commit replaces this cache.
//! Filtering preserves tag counts. Resize and font changes only reflow rows.
use super::*;
use std::{cell::OnceCell, collections::HashMap};

#[derive(Default)]
pub(super) struct Cache {
    counts: OnceCell<Vec<usize>>,
    visible: OnceCell<Vec<usize>>,
    pub(super) rows: Option<Rows>,
    #[cfg(test)]
    pub(super) measurements: usize,
}
pub(super) struct Rows {
    key: (i32, i32, HFONT, i32),
    // Entry id, offset, full row height, preview clipped.
    pub(super) entries: Vec<(usize, i32, i32, bool)>,
    pub(super) total: i32,
}

pub(super) fn preview(text: &str) -> &str {
    // The preview is six lines high. Bound work even for a single enormous
    // unbroken line. Never split a surrogate or modify the underlying entry.
    const LIMIT: usize = 4096;
    if text.len() <= LIMIT {
        return text;
    }
    text.char_indices()
        .nth(LIMIT)
        .map_or(text, |(end, _)| &text[..end])
}

impl Cache {
    pub(super) fn count(&self, lib: &Library, tab: usize) -> usize {
        let counts = self.counts.get_or_init(|| {
            let mut by_tag = HashMap::new();
            let mut totals = vec![lib.rows.len(), 0, 0];
            for (id, e) in lib.rows.iter().enumerate() {
                totals[1] += usize::from(e.star);
                totals[2] += usize::from(e.tags.is_empty());
                for tag in &e.tags {
                    let (n, last) = by_tag.entry(tag.as_str()).or_insert((0, NONE));
                    if *last != id {
                        *n += 1;
                        *last = id;
                    }
                }
            }
            totals.extend(
                lib.tags
                    .iter()
                    .map(|name| by_tag.get(name.as_str()).map_or(0, |p| p.0)),
            );
            totals
        });
        counts.get(tab).copied().unwrap_or(0)
    }

    pub(super) fn visible(&self, lib: &Library, tab: usize, query: &str) -> &[usize] {
        self.visible.get_or_init(|| lib.search(tab, query))
    }

    pub(super) fn refilter(&mut self) {
        self.visible.take();
        self.rows = None;
    }
}

impl View {
    pub(super) unsafe fn measure_rows(&mut self, dc: HDC, width: i32, body: HFONT) {
        let key = (width, self.dpi, body, self.look.style.body);
        if self.cache.rows.as_ref().is_some_and(|m| m.key == key) {
            return;
        }
        let visible = self.visible();
        let mut entries = Vec::with_capacity(visible.len());
        let mut total = self.s(8);
        let prev = SelectObject(dc, body);
        let limit = self.s((self.look.style.body + 9) * 6);
        let mut utf16 = Vec::new();
        for &id in visible {
            let text = &self.lib.rows[id].text;
            let shown = preview(text);
            let mut tr = area(0, 0, width, 0);
            let flags = DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL | DT_EXPANDTABS;
            utf16.clear();
            utf16.extend(shown.encode_utf16().chain(Some(0)));
            let height = DrawTextW(dc, utf16.as_mut_ptr(), -1, &mut tr, flags | DT_CALCRECT);
            let ht = height.min(limit).max(self.s(26)) + self.s(40);
            entries.push((id, total, ht, height > limit || shown.len() < text.len()));
            total += ht;
        }
        SelectObject(dc, prev);
        #[cfg(test)]
        {
            self.cache.measurements += entries.len();
        }
        self.cache.rows = Some(Rows {
            key,
            entries,
            total,
        });
    }
}

#[test]
fn cached_counts_filters_and_preview_boundaries() {
    let mut lib = Library::sample();
    lib.rows.push(Entry {
        text: "首行".into(),
        tags: vec![lib.tags[0].clone(); 2],
        star: true,
    });
    let mut cache = Cache::default();
    for tab in 0..lib.tags.len() + 3 {
        assert_eq!(cache.count(&lib, tab), lib.search(tab, "").len());
    }
    assert_eq!(cache.visible(&lib, 0, ""), lib.search(0, ""));
    cache.refilter();
    assert_eq!(cache.visible(&lib, 1, "首行"), lib.search(1, "首行"));
    let text = "😀句".repeat(5000);
    assert_eq!(preview(&text).chars().count(), 4096);
    assert_eq!(text.chars().count(), 10000);
}

pub(super) const SCROLL_TIMER: usize = 24;

pub(super) struct ItemDrag {
    source: Hit,
    x: i32,
    y: i32,
    moving: bool,
}

impl ItemDrag {
    pub(super) fn new(source: Hit, x: i32, y: i32) -> Self {
        Self {
            source,
            x,
            y,
            moving: false,
        }
    }

    pub(super) fn track(&mut self, x: i32, y: i32, threshold: i32) {
        if self.moving || (x - self.x).abs().max((y - self.y).abs()) >= threshold {
            self.moving = true;
            self.x = x;
            self.y = y;
        }
    }

    fn in_list(&self, side: i32, bar: i32, frame: RECT) -> bool {
        self.x >= side && self.x < frame.right && self.y >= bar && self.y < frame.bottom
    }
}

impl Rows {
    // The midpoint of each measured preview separates its two drop targets.
    fn insertion(&self, y: i32) -> (usize, i32) {
        let slot = self
            .entries
            .partition_point(|&(_, top, height, _)| top + height / 2 <= y);
        (slot, self.entries.get(slot).map_or(self.total, |row| row.1))
    }
}

impl Library {
    fn reorder_tag(&self, tab: usize, slot: usize) -> Option<Self> {
        let from = tab.checked_sub(SYSTEM.len())?;
        let to = slot - usize::from(slot > from);
        if from == to || from >= self.tags.len() || to >= self.tags.len() {
            return None;
        }
        let mut next = self.clone();
        let name = next.tags.remove(from);
        let id = next.tag_ids.remove(from);
        next.tags.insert(to, name);
        next.tag_ids.insert(to, id);
        Some(next)
    }

    // Rotate only the visible slots. Other tags and non-matching results stay put.
    fn reordered(&self, visible: &[usize], id: usize, slot: usize) -> Option<(Self, usize)> {
        let from = visible.binary_search(&id).ok()?;
        let to = slot.checked_sub(usize::from(slot > from))?;
        if from == to || to >= visible.len() {
            return None;
        }
        let mut next = self.clone();
        let pairs = visible[from.min(to)..=from.max(to)].windows(2);
        if from < to {
            for p in pairs {
                next.rows.swap(p[0], p[1]);
            }
        } else {
            for p in pairs.rev() {
                next.rows.swap(p[0], p[1]);
            }
        }
        Some((next, to))
    }
}

impl View {
    pub(super) fn moving_item(&self) -> Option<Hit> {
        self.flow
            .reorder
            .as_ref()
            .filter(|d| d.moving)
            .map(|d| d.source)
    }

    pub(super) fn drop_target(&self, frame: RECT) -> Option<(usize, i32)> {
        let drag = self.flow.reorder.as_ref()?;
        let side = self.s(self.sidebar(frame.right));
        let bar = self.s(64);
        match self.moving_item()? {
            Hit::Tag(_) => {
                let start = self.first_tag_y();
                if drag.x < 0
                    || drag.x >= side - self.s(5)
                    || drag.y < start - self.s(10)
                    || drag.y >= frame.bottom - self.s(56)
                {
                    return None;
                }
                let step = self.s(ROW_STEP);
                let shown = self
                    .tag_capacity_at(frame.bottom)
                    .min(self.lib.tags.len() as i32 - self.side);
                let offset = ((drag.y - start + step - self.s(49) / 2) / step).clamp(0, shown);
                let marker = (start + offset * step - self.s(3)).min(frame.bottom - self.s(55));
                return Some(((self.side + offset) as usize, marker));
            }
            Hit::Row(_) if drag.in_list(side + self.s(6), bar, frame) => {}
            _ => return None,
        }
        let (slot, top) = self
            .cache
            .rows
            .as_ref()?
            .insertion(drag.y - bar + self.scroll);
        Some((slot, bar + top - self.scroll))
    }

    pub(super) unsafe fn move_item(&mut self, x: i32, y: i32) {
        let threshold = self.s(5);
        let Some(d) = self.flow.reorder.as_mut() else {
            return;
        };
        let started = d.moving;
        d.track(x, y, threshold);
        if !d.moving {
            return;
        }
        if !started {
            let tags = matches!(d.source, Hit::Tag(_));
            if !tags {
                self.selected = NONE;
                self.copied = NONE;
            } else if self.settings {
                self.stop_recording();
            }
            self.hot = Hit::Blank;
            SetTimer(self.h, SCROLL_TIMER, if tags { 150 } else { 45 }, None);
        }
        SetCursor(LoadCursorW(
            0,
            if self.drop_target(client(self.h)).is_some() {
                IDC_SIZENS
            } else {
                IDC_NO
            },
        ));
        self.update();
    }

    pub(super) unsafe fn scroll_drag(&mut self) {
        let Some(d) = self.flow.reorder.as_ref().filter(|d| d.moving) else {
            return;
        };
        let frame = client(self.h);
        if self.drop_target(frame).is_none() {
            return;
        }
        if matches!(d.source, Hit::Tag(_)) {
            let capacity = self.tag_capacity_at(frame.bottom);
            let max = (self.lib.tags.len() as i32 - capacity).max(0);
            let first = self.first_tag_y();
            let last = first + capacity * self.s(ROW_STEP);
            let dir = if d.y < first + self.s(13) {
                -1
            } else if d.y >= last - self.s(20) {
                1
            } else {
                0
            };
            let side = (self.side + dir).clamp(0, max);
            if side != self.side {
                self.side = side;
                self.pulse_bar(0);
            }
            return;
        }
        let bar = self.s(64);
        let edge = self.s(42);
        let delta = (d.y - frame.bottom + edge).max(0) - (bar + edge - d.y).max(0);
        let pos = (self.scroll + delta * 2 / 3).clamp(0, self.max);
        if pos != self.scroll {
            self.scroll = pos;
            self.pulse_bar(1);
        }
    }

    pub(super) unsafe fn release_item(&mut self, x: i32, y: i32, op: Hit) {
        self.move_item(x, y);
        let click = self.moving_item().is_none() && self.down == op;
        let target = self.drop_target(client(self.h));
        let moving = self.moving_item();
        self.end_drag(false);
        if click {
            self.action(op);
            return;
        }
        let Some((slot, _)) = target else {
            return;
        };
        match moving {
            Some(Hit::Row(id)) => {
                if let Some((next, to)) = self.lib.reordered(self.visible(), id, slot) {
                    if self.commit(next) {
                        self.selected = to;
                    }
                }
            }
            Some(Hit::Tag(tab)) => {
                let Some(next) = self.lib.reorder_tag(tab, slot) else {
                    return;
                };
                let active = self
                    .tab
                    .checked_sub(SYSTEM.len())
                    .and_then(|i| next.tab_for(self.lib.tag_ids[i]))
                    .unwrap_or(self.tab);
                let selected = self.selected;
                if !self.look.preserve_badges() {
                    self.warning("无法保存标签外观，未调整标签顺序。");
                    return;
                }
                if self.commit(next) {
                    self.tab = active;
                    self.selected = selected;
                }
            }
            _ => {}
        }
    }
}

#[test]
fn tag_drag_keeps_ids_and_text() {
    let lib = Library::sample();
    assert!(lib.reorder_tag(2, 0).is_none());
    assert!(lib.reorder_tag(3, 1).is_none());
    assert!(lib.reorder_tag(4, 1).is_none());
    let next = lib.reorder_tag(3, lib.tags.len()).unwrap();
    let mut catalog = lib.catalog();
    catalog.rotate_left(1);
    assert_eq!(next.catalog(), catalog);
    assert_eq!(next.tab_for(lib.tag_ids[0]), Some(7));
    assert_eq!(next.tab_for(lib.tag_ids[1]), Some(3));
    assert_eq!(
        serde_json::to_vec(&next.rows).unwrap(),
        serde_json::to_vec(&lib.rows).unwrap()
    );
    let restored = next.reorder_tag(7, 0).unwrap();
    assert_eq!(restored.catalog(), lib.catalog());
}

#[test]
fn filtered_drag_preserves_hidden_positions_and_metadata() {
    let mut lib = Library::sample();
    lib.rows.truncate(5);
    for (i, row) in lib.rows.iter_mut().enumerate() {
        row.text = format!("item-{i}");
        row.star = i % 2 == 0;
    }
    let visible = lib.search(1, "item");
    assert_eq!(visible, [0, 2, 4]);
    for slot in [1, 2] {
        assert!(lib.reordered(&visible, 2, slot).is_none());
    }
    let (next, to) = lib.reordered(&visible, 0, 3).unwrap();
    assert_eq!(to, 2);
    assert_eq!(
        next.rows
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>(),
        ["item-2", "item-1", "item-4", "item-3", "item-0"]
    );
    let (back, to) = next.reordered(&visible, 4, 0).unwrap();
    assert_eq!(to, 0);
    assert_eq!(
        serde_json::to_vec(&lib).unwrap(),
        serde_json::to_vec(&back).unwrap()
    );
}
