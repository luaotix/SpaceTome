//! Paragraph metrics in RichEdit twips. Session gaps are in half points.
//! Keep original Markdown characters in the editor even when a list uses
//! native numbering or a fence is collapsed into the edge of a code block.
use super::*;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Plain,
    Empty,
    Heading(usize),
    List(markdown::List),
    Code(usize),
}
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Block {
    pub first: usize,
    pub last: usize,
    pub language: std::rc::Rc<str>,
    pub closed: bool,
}
impl Block {
    pub fn editing(&self, selection: Option<(usize, usize)>) -> bool {
        selection.is_some_and(|(a, b)| a <= self.last && b >= self.first)
    }
    pub fn fence_height(&self, line: usize, dpi: i32) -> Option<i32> {
        let units = if line == self.first {
            if self.language.is_empty() {
                6
            } else {
                16
            }
        } else if self.closed && line == self.last {
            6
        } else {
            return None;
        };
        Some((units as f32 * dpi as f32 / 96.).round_ties_even() as i32)
    }
}

impl Paragraph {
    pub fn normal(p: &Prefs) -> Self {
        // PFM_STARTINDENT | RIGHTINDENT | OFFSET | ALIGNMENT | NUMBERING |
        // SPACEBEFORE | SPACEAFTER | LINESPACING | NUMBERINGSTYLE | TAB | START
        Self {
            len: size_of::<Self>() as u32,
            mask: 0xe1ef,
            align: 1,
            after: p.gap * 10,
            numbering_start: 1,
            ..unsafe { zeroed() }
        }
    }
    pub unsafe fn send(&self, h: HWND) {
        SendMessageW(h, 0x447, 0, self as *const _ as isize);
    }
    pub unsafe fn special(
        &self,
        h: HWND,
        index: usize,
        view: &Projection,
        p: &Prefs,
        selection: Option<(usize, usize)>,
        dpi: i32,
    ) {
        let mut para = *self;
        match view.rows[index] {
            Kind::Plain => return,
            Kind::Empty => para.after = 0,
            Kind::Heading(_) => {
                if index > 0 {
                    para.before = p.gap * 12;
                }
                para.after = p.gap * 8;
            }
            Kind::List(markdown::List {
                depth,
                ordered,
                number,
                parenthesis,
            }) => {
                let gap = p.size * 30;
                para.left = depth as i32 * gap;
                para.offset = gap;
                if selection.is_none_or(|(first, _)| first != index) {
                    para.numbering = if ordered { 2 } else { 1 };
                }
                para.numbering_start = number;
                para.numbering_style = 0x8000 | if parenthesis { 0 } else { 0x200 };
                para.numbering_tab = gap as u16;
                para.after = p.gap * 4;
            }
            Kind::Code(block) => {
                let block = &view.blocks[block];
                para.left = p.size * 12;
                para.right = para.left;
                let first = index == block.first;
                let last = index == block.last;
                if first && index > 0 {
                    para.before = p.gap * 4;
                }
                para.after = if last || first && !block.closed {
                    p.gap * 8
                } else {
                    40
                };
                if !block.editing(selection) {
                    if let Some(px) = block.fence_height(index, dpi) {
                        para.rule = 4;
                        para.spacing =
                            ((px as f64 * 1440. / dpi as f64).round_ties_even() as i32).max(20);
                        if first {
                            para.after = 0;
                        }
                    }
                }
            }
        }
        let pos = view.lines[index];
        select(h, pos, pos);
        para.send(h);
    }
}
