//! Editing history and navigation are independent. A drag is a single edit.
use super::color::{hex, Hsv};
use std::sync::OnceLock;

pub(super) const TONES: [&str; 10] = ["红", "橙", "黄", "绿", "青", "蓝", "紫", "白", "灰", "黑"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Entry {
    pub rgb: u32,
    pub book: usize,
    pub group: &'static str,
    pub name: &'static str,
    pub reading: &'static str,
    pub tone: usize,
}
pub(super) fn catalog() -> &'static [Entry] {
    static COLORS: OnceLock<Vec<Entry>> = OnceLock::new();
    COLORS.get_or_init(|| {
        include_str!("colors.tsv")
            .lines()
            .map(|line| {
                let mut v = line.split('\t');
                let book = v.next().unwrap().parse().unwrap();
                let group = v.next().unwrap();
                let name = v.next().unwrap();
                let rgb = u32::from_str_radix(v.next().unwrap(), 16).unwrap();
                let reading = v.next().unwrap_or_default();
                let tone = Hsv::from(rgb).family();
                Entry {
                    book,
                    group: if group.is_empty() { TONES[tone] } else { group },
                    name,
                    rgb,
                    reading,
                    tone,
                }
            })
            .collect()
    })
}
fn named(rgb: u32) -> Entry {
    catalog()
        .iter()
        .find(|x| x.rgb == rgb)
        .copied()
        .unwrap_or_else(|| Entry {
            rgb,
            book: 3,
            group: "",
            name: "",
            reading: "",
            tone: Hsv::from(rgb).family(),
        })
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    #[default]
    Edit,
    Library,
    Saved,
}
#[derive(Default, Clone)]
pub(super) struct Visit {
    pub page: Page,
    pub book: usize,
    pub tone: Option<usize>,
    pub group: &'static str,
    pub query: String,
    pub scroll: i32,
}
impl Visit {
    pub fn groups(&self, saved: &[String]) -> Vec<(&'static str, Vec<Entry>)> {
        let mut groups: Vec<(&str, Vec<Entry>)> = vec![];
        let query = self.query.trim().to_uppercase();
        let mut include = |row: Entry| {
            let group = if self.page == Page::Saved {
                ""
            } else {
                row.group
            };
            if self.tone.is_some_and(|t| t != row.tone)
                || !self.group.is_empty() && self.group != group
            {
                return;
            }
            if !query.is_empty()
                && ![row.name, row.reading, group, &hex(row.rgb, true)]
                    .iter()
                    .any(|s| s.to_uppercase().contains(&query))
            {
                return;
            }
            if let Some((_, items)) = groups.iter_mut().find(|(g, _)| *g == group) {
                items.push(row)
            } else {
                groups.push((group, vec![row]))
            }
        };
        if self.page == Page::Saved {
            for s in saved {
                if let Ok(rgb) = u32::from_str_radix(s.trim_start_matches('#'), 16) {
                    include(named(rgb))
                }
            }
        } else {
            for row in catalog().iter().filter(|x| x.book == self.book) {
                include(*row)
            }
        }
        groups
    }
}
#[derive(Default)]
pub(super) struct State {
    pub original: u32,
    pub hsv: Hsv,
    pub past: Vec<Hsv>,
    pub future: Vec<Hsv>,
    pub prefix: bool,
    pub visit: Visit,
    back: Vec<Visit>,
    forward: Vec<Visit>,
    pub saved: Vec<String>,
    pub hint: &'static str,
    pub settings: bool,
}
fn push<T>(v: &mut Vec<T>, item: T) {
    if v.len() == 100 {
        v.remove(0);
    }
    v.push(item);
}
impl State {
    pub fn new(rgb: u32) -> Self {
        Self {
            original: rgb,
            hsv: Hsv::from(rgb),
            prefix: true,
            ..Self::default()
        }
    }
    pub fn change(&mut self, hsv: Hsv) {
        if self.hsv != hsv {
            push(&mut self.past, self.hsv);
            self.future.clear();
            self.hsv = hsv;
        }
    }
    pub fn undo(&mut self, redo: bool) {
        let (src, dst) = if redo {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        if let Some(prev) = src.pop() {
            push(dst, self.hsv);
            self.hsv = prev;
        }
    }
    pub fn goto(&mut self, page: Page, book: usize) {
        if page == self.visit.page && book == self.visit.book {
            return;
        }
        let old = std::mem::replace(
            &mut self.visit,
            Visit {
                page,
                book,
                ..Visit::default()
            },
        );
        push(&mut self.back, old);
        self.forward.clear();
    }
    pub fn navigate(&mut self, forward: bool) {
        let (src, dst) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        if let Some(prev) = src.pop() {
            push(dst, std::mem::replace(&mut self.visit, prev));
        }
    }
}

#[test]
fn collections_and_history() {
    let mut s = State::new(0);
    assert_eq!(catalog().len(), 795);
    for (i, n) in [384, 161, 250].into_iter().enumerate() {
        s.goto(Page::Library, i);
        assert_eq!(
            s.visit.groups(&[]).iter().map(|g| g.1.len()).sum::<usize>(),
            n
        );
    }
    s.goto(Page::Library, 0);
    s.visit.query = "黄白游".into();
    s.visit.scroll = 30;
    s.goto(Page::Saved, 0);
    s.change(Hsv::from(0xff00ff));
    s.navigate(false);
    assert_eq!(s.visit.scroll, 30);
    assert_eq!(s.visit.groups(&[])[0].1[0].rgb, 0xfff799);
    s.undo(false);
    assert_eq!(s.hsv.rgb(), 0);
    s.navigate(true);
    assert_eq!(s.visit.page, Page::Saved);
    s.undo(true);
    assert_eq!(s.hsv.rgb(), 0xff00ff);
}
