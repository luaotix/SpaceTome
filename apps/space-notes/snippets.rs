//! Open the snippet library without opening the document editor.
use super::*;
use chrome::{area, center, fill, inside, words, Font, Glyph, Vector};
use serde::{Deserialize, Serialize};
use space_core::snippets::{Tag, INDEX, TAG_PREFIX, WINDOW};
use space_platform::{
    clipboard,
    gdi::{Layer, Paint},
    window::Menu,
};
use std::path::PathBuf;

const ACCENT: u32 = 0x246b70;
const SIDEBAR: i32 = 226;
const ROW_STEP: i32 = 56;
const DEFAULT_SIZE: i32 = 27;
fn default_size() -> i32 {
    DEFAULT_SIZE
}
mod appearance;
mod context;
mod flow;
mod interaction;
mod keys;
mod list;
mod navigation;
mod paint;
mod startup;
use appearance::*;
use interaction::{with_view, Prompt};
use keys::Cmd;
const OPEN: u32 = WM_APP + 420;
const OPEN_NEW: isize = 2;
const OPEN_SETTINGS: isize = 3;
const REFRESH: u32 = OPEN + 1;
const EDITOR_MOVED: u32 = OPEN + 3;
const NAME_CHANGED: u32 = OPEN + 2;
const SYSTEM: [&str; 3] = ["全部", "收藏", "未分类"];
const NONE: usize = usize::MAX;
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    text: String,
    tags: Vec<String>,
    star: bool,
}
#[derive(Clone, Serialize, Deserialize)]
struct Library {
    tags: Vec<String>,
    #[serde(default)]
    tag_ids: Vec<u32>,
    rows: Vec<Entry>,
    paper: Option<usize>,
    // The first trial used a separate, body-only "size" setting.
    #[serde(default = "default_size", rename = "text_px")]
    size: i32,
}
impl Library {
    fn empty() -> Self {
        Self {
            tags: vec![],
            tag_ids: vec![],
            rows: vec![],
            paper: None,
            size: DEFAULT_SIZE,
        }
    }

    fn add_tag(&mut self, name: String) -> std::io::Result<()> {
        let id = loop {
            let hex = space_platform::random_id()?;
            let id = u32::from_str_radix(&hex[..8], 16).unwrap();
            if id > 0 && !self.tag_ids.contains(&id) {
                break id;
            }
        };
        self.tags.push(name);
        self.tag_ids.push(id);
        Ok(())
    }

    // Older trials have names only. Reserve their original ordinal once.
    fn prepare_ids(&mut self) -> Result<(), String> {
        if self.tag_ids.is_empty() {
            self.tag_ids = (1..=self.tags.len() as u32).collect();
        }
        let ids: std::collections::HashSet<_> = self.tag_ids.iter().copied().collect();
        if ids.contains(&0) || ids.len() != self.tags.len() || self.tag_ids.len() != self.tags.len()
        {
            return Err("文匣标签编号冲突，原文件已保留。".into());
        }
        Ok(())
    }

    fn catalog(&self) -> Vec<Tag> {
        let mut counts = BTreeMap::new();
        for row in &self.rows {
            for tag in &row.tags {
                *counts.entry(tag.as_str()).or_insert(0usize) += 1;
            }
        }
        self.tags
            .iter()
            .zip(&self.tag_ids)
            .map(|(name, &id)| Tag {
                id,
                name: name.clone(),
                count: counts.get(name.as_str()).copied().unwrap_or(0),
            })
            .collect()
    }
    fn publish_tags(&self, root: &std::path::Path) -> std::io::Result<()> {
        let path = root.join(INDEX);
        let old = bytes(&path)?;
        let data = serde_json::to_vec(&self.catalog())?;
        if old.as_ref() == Some(&data) || (old.is_none() && self.tags.is_empty()) {
            return Ok(());
        }
        match write_checked(&path, &old, data)? {
            Outcome::Saved(_) => Ok(()),
            _ => Err(std::io::Error::other("无法刷新文匣标签")),
        }
    }

    fn tab_for(&self, id: u32) -> Option<usize> {
        self.tag_ids
            .iter()
            .position(|&key| key == id)
            .map(|i| i + 3)
    }
    fn sample() -> Self {
        let tags = ["写作", "翻译", "提示词", "日常回复", "常用链接"].map(String::from);
        let rows=[
   (0,true,"保留原文的叙述视角和语气，只调整读起来不顺的地方。"),
   (1,false,"请将下文译成自然流畅的中文，保留原有分段。人名、地名和专有名词沿用前文的译法。"),
   (3,false,"收到，我先看一下，整理好后一起回复。"),
   (2,true,"请从第一次接触这个项目的读者视角审阅这份说明。哪些地方需要补充背景？哪些步骤可以省略？"),
   (0,false,"检查这一段里人物的动作、站位和视线，指出前后衔接不上的地方，并引用对应的原句。"),
   (4,false,"https://github.com/"),
   (0,false,"场景地点：\r\n出场人物：\r\n这一场发生了什么："),
   (2,false,"先列出已知条件，再给出两种可行方案，说明各自适合什么情况。"),
   (1,true,"请给出正式和口语两种英文表达，分别说明适用场合。"),
   (3,false,"时间可以，周五下午见。"),
   (4,false,"https://www.rust-lang.org/"),
   (5,false,"待确认的内容先保留原样。"),
   (0,false,"对照上下两段，标出重复表达，保留最能传达人物情绪的那一句。"),
   (2,false,"用一个具体例子说明，再概括其中的规律。"),
   (1,false,"仅输出译文，保留 Markdown 标记与代码块中的原文。")
  ].into_iter().map(|(i,star,s)|Entry{text:s.into(),tags:tags.get(i).cloned().into_iter().collect(),star}).collect();
        Self {
            tags: tags.to_vec(),
            tag_ids: (1..=tags.len() as u32).collect(),
            rows,
            paper: None,
            size: DEFAULT_SIZE,
        }
    }
    fn matches(&self, e: &Entry, tab: usize) -> bool {
        match tab {
            0 => true,
            1 => e.star,
            2 => e.tags.is_empty(),
            _ => e.tags.contains(&self.tags[tab - 3]),
        }
    }
    fn search(&self, tab: usize, query: &str) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                self.matches(e, tab) && (query.is_empty() || e.text.to_lowercase().contains(query))
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn resolve(&self, name: &str) -> Option<usize> {
        SYSTEM
            .iter()
            .position(|s| *s == name)
            .or_else(|| self.tags.iter().position(|n| n == name).map(|i| i + 3))
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Hit {
    Bind(Cmd),
    Reset(Cmd),
    ResetKeys,
    CancelReset,
    #[default]
    Blank,
    Tag(usize),
    Row(usize),
    Split,
    Scroll(usize),
    AddTag,
    EditTag,
    New,
    Settings,
    Resize(bool, i32),
    Paper(Option<usize>),
    Color(usize),
    Icon(usize),
    Pin,
    Close,
    Clear,
    Save,
    Cancel,
    Toggle(usize),
    Star,
}
struct View {
    h: HWND,
    search: HWND,
    editor: HWND,
    name_box: HWND,
    look: Appearance,
    flow: flow::Flow,
    settings: bool,
    tag_edit: Option<InlineTag>,
    previous: HWND,
    dpi: i32,
    root: PathBuf,
    path: PathBuf,
    raw: Option<Vec<u8>>,
    lib: Library,
    cache: list::Cache,
    inherited: usize,
    tab: usize,
    scroll: i32,
    max: i32,
    side: i32,
    selected: usize,
    query: String,
    pinned: bool,
    edit: Option<(usize, Entry)>,
    zones: Vec<(RECT, Hit)>,
    hot: Hit,
    down: Hit,
    copied: usize,
    fonts: std::rc::Rc<Fonts>,
}
struct Fonts {
    ui: Font,
    label: Font,
    hint: Font,
    title: Font,
    small: Font,
    icon: Font,
    search: Font,
    keycap: Font,
}
impl Fonts {
    unsafe fn new(d: i32, style: &Style) -> Self {
        let face = |px: i32, bold| Font::new("文渊黑体 VF", d, px as f32 * 0.75, bold);
        Self {
            ui: face(style.body, false),
            label: face(style.labels, false),
            hint: face(19, false),
            title: face(30, true),
            small: Font::new("Segoe UI", d, 14., false),
            icon: Font::new(space_core::snippets::ICON_FONT, d, 15., false),
            search: face(28, false),
            keycap: face(15, true),
        }
    }
}
impl View {
    fn s(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    fn hit(&self, x: i32, y: i32) -> Hit {
        self.zones
            .iter()
            .rev()
            .find(|(r, _)| inside(*r, x, y))
            .map_or(Hit::Blank, |p| p.1)
    }
    fn current(&self) -> &str {
        if self.tab < 3 {
            SYSTEM[self.tab]
        } else {
            &self.lib.tags[self.tab - 3]
        }
    }
    fn visible(&self) -> &[usize] {
        self.cache.visible(&self.lib, self.tab, &self.query)
    }
    unsafe fn update(&self) {
        InvalidateRect(self.h, null(), 0);
    }
    fn paper(&self) -> u32 {
        skin::paper(self.lib.paper.unwrap_or(self.inherited))
    }
    unsafe fn layout(&mut self) {
        let r = client(self.h);
        let s = |n| self.s(n);
        let (w, h) = (r.right, r.bottom);
        let eh = s(48);
        SendMessageW(
            self.name_box,
            WM_SETFONT,
            self.fonts.label.raw() as usize,
            0,
        );
        SendMessageW(self.search, WM_SETFONT, self.fonts.search.raw() as usize, 0);
        SendMessageW(self.editor, WM_SETFONT, self.fonts.ui.raw() as usize, 0);
        MoveWindow(
            self.search,
            s(self.sidebar(w) + 57),
            (s(64) - eh) / 2 + 1,
            (w - s(self.sidebar(w) + 278)).max(8),
            eh,
            1,
        );
        scroll::fit(
            self.editor,
            area(s(29), s(86), w - s(29), h - s(90)),
            self.dpi,
        );
        self.position_name();
        self.update()
    }
    unsafe fn commit(&mut self, next: Library) -> bool {
        let Ok(data) = serde_json::to_vec_pretty(&next) else {
            return false;
        };
        match write_checked(&self.path, &self.raw, data) {
            Ok(Outcome::Saved(data)) => {
                self.raw = Some(data);
                self.lib = next;
                self.flow.revision = self.flow.revision.wrapping_add(1);
                self.cache = list::Cache::default();
                if self.lib.publish_tags(&self.root).is_err() {
                    self.warning("短语已保存，主面板标签未刷新。请重新打开文匣。");
                }
                self.copied = NONE;
                self.zones.clear();
                self.selected = NONE;
                self.hot = Hit::Blank;
                self.update();
                true
            }
            _ => {
                self.warning("文匣保存失败，请检查文件是否已被其他程序修改，当前改动未写入。");
                false
            }
        }
    }
    unsafe fn filter(&mut self, input: String) {
        self.cache.refilter();
        self.zones.clear();
        self.scroll = 0;
        self.selected = NONE;
        self.hot = Hit::Blank;
        self.query = input.trim().to_lowercase();
        self.flow.input = input;
        self.update();
    }
    unsafe fn show_tab(&mut self, tab: usize, input: String) {
        if self.edit.is_some() || tab >= 3 + self.lib.tags.len() {
            return;
        }
        self.tab = tab;
        let cue = wide(&format!(
            "搜索{}",
            if tab == 0 {
                "全部短语"
            } else {
                self.current()
            }
        ));
        if self.flow.input != input || caption(self.search) != input {
            SetWindowTextW(self.search, wide(&input).as_ptr());
        }
        SendMessageW(self.search, 0x1501, 1, cue.as_ptr() as _);
        if !self.settings {
            SetFocus(self.search);
        }
        self.filter(input);
    }
    unsafe fn copy(&mut self, id: usize) {
        if let Err(reason) = copy_text(self.h, &self.lib.rows[id].text) {
            self.warning(reason);
            return;
        }
        if !self.pinned {
            ShowWindow(self.h, SW_HIDE);
            if self.valid_previous(self.previous) {
                SetForegroundWindow(self.previous);
            }
            PostQuitMessage(0);
        } else {
            self.copied = id;
            SetTimer(self.h, 1, 760, None);
            self.update();
        }
    }
    unsafe fn start_edit(&mut self, id: usize) {
        self.zones.clear();
        let draft = self.lib.rows.get(id).cloned().unwrap_or_else(|| Entry {
            text: String::new(),
            tags: if self.tab >= 3 {
                vec![self.current().to_owned()]
            } else {
                vec![]
            },
            star: self.tab == 1,
        });
        if draft.text.contains('\0') {
            self.warning("短语中含有空字符，无法完整载入编辑框。原文已保留。");
            return;
        }
        let content = editor_text(&draft.text);
        if SetWindowTextW(self.editor, wide(&content).as_ptr()) == 0
            || caption(self.editor) != content
        {
            self.warning("无法完整载入短语，原文已保留。");
            return;
        }
        self.edit = Some((id, draft));
        self.flow.saved_side = self.side;
        self.side = 0;
        ShowWindow(self.search, SW_HIDE);
        ShowWindow(self.editor, SW_SHOW);
        SetFocus(self.editor);
        SendMessageW(self.editor, EM_SETSEL, 0, 0);
    }
    unsafe fn end_edit(&mut self, save: bool, closing: bool) -> bool {
        let Some((id, mut draft)) = self.edit.clone() else {
            return true;
        };
        let content = caption(self.editor);
        // Preserve LF / mixed endings when only the tags or star changed.
        if content != editor_text(&draft.text) {
            draft.text = content;
        }
        if save {
            if draft.text.trim().is_empty() {
                self.warning("请先输入短语正文。");
                SetFocus(self.editor);
                return false;
            }
            let mut next = self.lib.clone();
            if id == NONE {
                next.rows.insert(0, draft);
                self.scroll = 0;
            } else {
                next.rows[id] = draft
            }
            if !self.commit(next) {
                return false;
            }
        } else {
            let dirty = self.lib.rows.get(id).map_or(!draft.text.is_empty(), |old| {
                old.text != draft.text || old.tags != draft.tags || old.star != draft.star
            });
            if dirty {
                self.flow.prompt = Some(Prompt::Discard(closing));
                return false;
            }
        }
        self.leave_edit();
        if save && id == NONE {
            self.switch(self.tab);
        }
        true
    }
    unsafe fn leave_edit(&mut self) {
        self.edit = None;
        self.zones.clear();
        self.side = self.flow.saved_side;
        ShowWindow(self.editor, SW_HIDE);
        ShowWindow(self.search, SW_SHOW);
        SetFocus(self.search);
        self.update();
    }
    unsafe fn context(&mut self, hit: Hit) {
        if self.tag_edit.is_some() || self.settings || self.edit.is_some() {
            return;
        }
        let painter = match hit {
            Hit::Row(i) if i < self.lib.rows.len() => context::Painter::new(
                self,
                &context::entries(self.lib.rows[i].star),
                self.ink(self.tab),
            ),
            Hit::Tag(i) if (3..self.lib.tags.len() + 3).contains(&i) => {
                context::Painter::new(self, &context::TAG_MENU, self.ink(i))
            }
            _ => return,
        };
        self.flow.prompt = Some(Prompt::Menu(hit, painter));
    }
    unsafe fn context_choice(&mut self, hit: Hit, choice: usize, confirmed: bool) {
        if !confirmed && matches!((hit, choice), (Hit::Row(_), 4) | (Hit::Tag(_), 2)) {
            self.flow.prompt = Some(Prompt::Delete(hit, choice));
            return;
        }
        if choice == 0 {
            return;
        }
        match hit {
            Hit::Row(i) if i < self.lib.rows.len() => {
                let mut next = self.lib.clone();
                let star = next.rows[i].star;
                match choice {
                    1 => {
                        self.start_edit(i);
                        return;
                    }
                    2 => next.rows[i].star = !star,
                    3 => {
                        let e = next.rows.remove(i);
                        next.rows.insert(0, e);
                        self.scroll = 0;
                    }
                    4 if confirmed => {
                        next.rows.remove(i);
                    }
                    _ => return,
                }
                self.commit(next);
            }
            Hit::Tag(i) if (3..self.lib.tags.len() + 3).contains(&i) => {
                let mut next = self.lib.clone();
                let old = next.tags[i - 3].clone();
                let mut tab = self.tab;
                match choice {
                    1 => {
                        self.begin_tag(i - 3);
                        return;
                    }
                    2 if confirmed => {
                        next.tags.remove(i - 3);
                        next.tag_ids.remove(i - 3);
                        for row in &mut next.rows {
                            row.tags.retain(|t| *t != old);
                        }
                        if tab == i {
                            tab = 0
                        } else if tab > i {
                            tab -= 1
                        }
                    }
                    _ => return,
                }
                let mut style = self.look.style.clone();
                style.badges.remove(&self.lib.tag_ids[i - 3]);
                if self.commit(next) {
                    self.save_style(style);
                    self.side = 0;
                    self.show_tab(tab, String::new())
                }
            }
            _ => {}
        }
    }
    fn tag_capacity_at(&self, h: i32) -> i32 {
        let free = h - self.s(58) - self.s(49) - self.first_tag_y();
        1 + free.max(0) / self.s(ROW_STEP)
    }
    fn tag_capacity(&self) -> i32 {
        self.tag_capacity_at(unsafe { client(self.h).bottom })
    }
    unsafe fn action(&mut self, op: Hit) {
        if self.tag_edit.is_some() {
            self.edit_action(op);
            return;
        }
        if self.settings && matches!(op, Hit::Row(_)) {
            return;
        }
        if self.settings
            && !matches!(
                op,
                Hit::Bind(_) | Hit::Reset(_) | Hit::ResetKeys | Hit::CancelReset
            )
        {
            self.stop_recording();
        }
        match op {
            Hit::Bind(_) | Hit::Reset(_) | Hit::ResetKeys | Hit::CancelReset => self.key_click(op),
            Hit::Blank | Hit::Icon(_) | Hit::Color(_) | Hit::Split | Hit::Scroll(_) => {}
            Hit::Row(i) => self.copy(i),
            Hit::Close => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
            }
            Hit::New => self.start_edit(NONE),
            Hit::Clear => self.switch(self.tab),
            Hit::AddTag => self.begin_tag(self.lib.tags.len()),
            Hit::EditTag => {
                if self.tab >= 3 {
                    self.begin_tag(self.tab - 3)
                }
            }
            Hit::Tag(i) => self.switch(i),
            Hit::Settings => self.settings(!self.settings),
            Hit::Resize(labels, d) => self.resize_text(labels, d),
            Hit::Paper(paper) => {
                if skin::reading().is_none() && paper != self.lib.paper {
                    let mut next = self.lib.clone();
                    next.paper = paper;
                    self.commit(next);
                }
            }
            Hit::Pin => self.toggle_pin(),
            Hit::Cancel | Hit::Save => {
                self.end_edit(op == Hit::Save, false);
            }
            Hit::Toggle(i) => {
                if let Some((_, d)) = &mut self.edit {
                    let t = &self.lib.tags[i];
                    if d.tags.contains(t) {
                        d.tags.retain(|s| s != t)
                    } else {
                        d.tags.push(t.clone())
                    }
                    SetFocus(self.editor);
                }
            }
            Hit::Star => {
                if let Some((_, d)) = &mut self.edit {
                    d.star = !d.star;
                    SetFocus(self.editor);
                }
            }
        }
        self.update()
    }
    fn toggle_pin(&mut self) {
        self.pinned = !self.pinned;
    }
    unsafe fn msg(&mut self, m: u32, w: usize, l: isize) -> Option<isize> {
        if space_platform::navigation::handle(m, w, l, |direction| self.travel(direction)) {
            return Some(1);
        }
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        let op = self.hit(x, y);
        if self.flow.reorder.is_some()
            && (matches!(
                m,
                WM_SIZE | WM_DPICHANGED | REFRESH | OPEN | TOGGLE | WM_CLOSE | WM_RBUTTONDOWN
            ) || (m == WM_ACTIVATE && w & 0xffff == 0))
        {
            self.end_drag(false);
        }
        match m {
            WM_SIZE => self.layout(),
            REFRESH => self.refine(),
            NAME_CHANGED => self.name_changed(),
            EDITOR_MOVED if self.edit.is_some() => self.pulse_bar(2),
            WM_DPICHANGED => {
                self.dpi = ((w & 0xffff) as i32).max(96);
                if l != 0 {
                    let r = *(l as *const RECT);
                    MoveWindow(self.h, r.left, r.top, r.right - r.left, r.bottom - r.top, 0);
                }
                self.replace_fonts();
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => self.end_drag(false),
            WM_TIMER if w == list::SCROLL_TIMER => self.scroll_drag(),
            WM_TIMER if (scroll::IDLE..scroll::IDLE + 3).contains(&w) => {
                KillTimer(self.h, w);
                self.flow.bars.visible[w - scroll::IDLE] = false;
                self.update()
            }
            WM_LBUTTONDOWN => {
                if self.settings && op == Hit::Blank {
                    self.stop_recording();
                }
                if op == Hit::Split {
                    self.flow.split = Some(self.pane());
                    SetCapture(self.h);
                } else if let Hit::Scroll(i) = op {
                    if let Some(t) = self.flow.thumbs[i] {
                        self.flow.bars.drag = Some((i, t.grab(y)));
                        SetCapture(self.h);
                        self.drag_to(x, y);
                    }
                } else if op == Hit::Blank && y < self.s(60) {
                    PostMessageW(
                        self.h,
                        WM_NCLBUTTONDOWN,
                        HTCAPTION as _,
                        GetMessagePos() as _,
                    );
                } else {
                    if self.tag_edit.is_none() && self.edit.is_none() {
                        let sortable = match op {
                            Hit::Row(_) => self.visible().len() > 1,
                            Hit::Tag(i) => i >= SYSTEM.len() && self.lib.tags.len() > 1,
                            _ => false,
                        };
                        if sortable {
                            self.flow.reorder = Some(list::ItemDrag::new(op, x, y));
                        }
                    }
                    self.down = op;
                    SetCapture(self.h);
                }
            }
            WM_LBUTTONUP if self.flow.split.is_some() || self.flow.bars.drag.is_some() => {
                self.drag_to(x, y);
                self.end_drag(true);
            }
            WM_LBUTTONUP if self.flow.reorder.is_some() => self.release_item(x, y, op),
            WM_LBUTTONUP => {
                let down = std::mem::take(&mut self.down);
                ReleaseCapture();
                if down == op && op != Hit::Blank {
                    self.action(op)
                }
            }
            WM_RBUTTONUP => {
                self.context(op);
                self.update();
            }
            WM_MOUSEMOVE if self.flow.split.is_some() || self.flow.bars.drag.is_some() => {
                self.drag_to(x, y)
            }
            WM_MOUSEMOVE if self.flow.reorder.is_some() => self.move_item(x, y),
            WM_MOUSEMOVE => {
                if self.hot != op {
                    self.hot = op;
                    self.update();
                }
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
                if op == Hit::Split {
                    SetCursor(LoadCursorW(0, IDC_SIZEWE));
                } else if op != Hit::Blank {
                    SetCursor(LoadCursorW(0, IDC_HAND));
                }
            }
            WM_MOUSELEAVE => {
                self.hot = Hit::Blank;
                self.update()
            }
            WM_MOUSEWHEEL if self.tag_edit.is_some() || self.flow.reorder.is_some() => {}
            WM_MOUSEWHEEL => {
                let mut pt = POINT { x, y };
                ScreenToClient(self.h, &mut pt);
                let editor = self.edit.is_some() && pt.y < client(self.h).bottom - self.s(78);
                let left = pt.x < self.s(self.pane()) || self.edit.is_some();
                let zone = if editor {
                    2
                } else if left {
                    0
                } else if self.settings {
                    3
                } else {
                    1
                };
                let key = Self::wheel_key(w);
                let steps = self.flow.wheel.steps(zone, key, (w >> 16) as i16);
                if steps == 0 {
                    return Some(0);
                }
                let dir = -steps;
                if editor {
                    self.scroll_editor(dir * 3);
                } else if self.wheel_binding(key, pt.x, steps) {
                    return Some(0);
                } else if left {
                    let n = if self.edit.is_some() {
                        1
                    } else {
                        self.tag_capacity()
                    };
                    self.pulse_bar(0);
                    self.side = (self.side + dir).clamp(0, (self.lib.tags.len() as i32 - n).max(0));
                } else {
                    self.pulse_bar(1);
                    if self.settings {
                        self.flow.help =
                            (self.flow.help + dir * self.s(65)).clamp(0, self.flow.help_max)
                    } else {
                        self.scroll = (self.scroll + dir * self.s(68)).clamp(0, self.max);
                    }
                    self.selected = NONE;
                }
                self.hot = Hit::Blank;
                self.update();
            }
            WM_ACTIVATE if w & 0xffff == 0 && self.settings => self.stop_recording(),
            WM_ACTIVATE
                if w & 0xffff == 0
                    && !self.pinned
                    && self.edit.is_none()
                    && self.tag_edit.is_none()
                    && !self.settings =>
            {
                if l == 0 || GetWindow(l, GW_OWNER) != self.h {
                    PostMessageW(self.h, WM_CLOSE, 0, 0);
                }
            }
            WM_CLOSE => {
                if self.tag_dirty() {
                    self.flow.prompt = Some(Prompt::DiscardTag);
                } else if self.end_edit(false, true) {
                    PostQuitMessage(0);
                }
            }
            TOGGLE => {
                if IsIconic(self.h) != 0 || !shown(self.h) {
                    self.remember_foreground();
                    ShowWindow(self.h, SW_RESTORE);
                    SetForegroundWindow(self.h);
                    SetFocus(if self.edit.is_some() {
                        self.editor
                    } else if self.tag_edit.is_some() {
                        self.name_box
                    } else if self.settings {
                        self.h
                    } else {
                        self.search
                    });
                } else if self.edit.is_some() || self.tag_edit.is_some() || self.settings {
                    self.stop_recording();
                    ShowWindow(self.h, SW_HIDE);
                } else {
                    PostQuitMessage(0);
                }
            }
            OPEN => {
                let target = if l == 1 {
                    self.lib.tab_for(w as u32)
                } else {
                    Some(w)
                };
                self.remember_foreground();
                ShowWindow(self.h, SW_SHOWNORMAL);
                SetForegroundWindow(self.h);
                // Foreground an existing draft. No external command may discard it.
                if self.edit.is_some() {
                    SetFocus(self.editor);
                } else if self.tag_edit.is_some() {
                    SetFocus(self.name_box);
                } else if l == OPEN_SETTINGS {
                    self.settings(true);
                } else {
                    if self.settings {
                        self.settings(false);
                    }
                    if l == OPEN_NEW {
                        self.start_edit(NONE);
                    } else if let Some(tab) = target.filter(|&t| t < self.lib.tags.len() + 3) {
                        self.side = (tab as i32 - 2 - self.tag_capacity()).max(0);
                        self.switch(tab);
                        SetFocus(self.search);
                    }
                }
            }
            _ => return None,
        }
        Some(0)
    }
}

thread_local! {
    static VIEW:RefCell<Option<View>>=const{RefCell::new(None)};
    // Composition/focus changes can be delivered synchronously from SetFocus.
    static COMPOSING:std::cell::Cell<HWND>=const{std::cell::Cell::new(0)};
}
unsafe extern "system" fn window(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == space_storage::theme::CHANGED || m == WM_SHOWWINDOW && w != 0 {
        skin::refresh(h);
    }
    match m {
        space_storage::fixture::FRAME if space_storage::isolated_station() => {
            if w == 0 {
                return skin::controls().map_or(0, |p| p.bar as isize + 1);
            }
            return space_storage::fixture::paint(h, space_theme::Module::Notes, w);
        }
        COMPOSITION | WM_COMMAND if m == COMPOSITION || (w >> 16) == EN_KILLFOCUS as usize => {
            COMPOSING.with(|slot| {
                if m == COMPOSITION && w != 0 {
                    slot.set(l);
                } else if slot.get() == l {
                    slot.set(0);
                }
            });
            return 0;
        }
        WM_CLOSE | TOGGLE | OPEN if IsWindowEnabled(h) == 0 => {
            dialog::foreground(h);
            return 0;
        }
        WM_DRAWITEM | WM_MEASUREITEM => {
            if let Some(v) = context::owner_draw(m, l) {
                return v;
            }
        }
        WM_CTLCOLOREDIT => {
            let control = GetDlgCtrlID(l) != 2;
            let bg = VIEW
                .with(|slot| {
                    slot.try_borrow().ok().and_then(|v| {
                        v.as_ref().map(|v| {
                            if control {
                                skin::controls().map_or_else(
                                    || if l == v.name_box { 0xffffff } else { v.paper() },
                                    |p| p.field,
                                )
                            } else {
                                v.paper()
                            }
                        })
                    })
                })
                .unwrap_or_else(|| {
                    if control {
                        skin::ui().frost
                    } else {
                        skin::paper(0)
                    }
                });
            SetBkColor(w as _, rgb(bg));
            SetDCBrushColor(w as _, rgb(bg));
            SetTextColor(
                w as _,
                rgb(if control {
                    skin::ui().text
                } else {
                    skin::page().text
                }),
            );
            return GetStockObject(DC_BRUSH);
        }
        WM_COMMAND if w & 0xffff == 2 && matches!((w >> 16) as u32, EN_CHANGE | EN_VSCROLL) => {
            PostMessageW(h, EDITOR_MOVED, 0, 0);
            return 0;
        }
        WM_COMMAND if (w & 0xffff) == 3 && (w >> 16) == EN_CHANGE as usize => {
            PostMessageW(h, NAME_CHANGED, 0, 0);
            return 0;
        }
        WM_COMMAND if (w & 0xffff) == 1 && (w >> 16) == EN_CHANGE as usize => {
            PostMessageW(h, REFRESH, 0, 0);
            return 0;
        }
        WM_GETMINMAXINFO => {
            let d = GetDpiForWindow(h).max(96) as i32;
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: 682 * d / 96,
                y: 390 * d / 96,
            };
            return 0;
        }
        WM_NCHITTEST => {
            let r = rect(h);
            let n = GetDpiForWindow(h) as i32 * 5 / 96;
            let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
            let a = if x < r.left + n {
                -1
            } else if x >= r.right - n {
                1
            } else {
                0
            };
            return if y < r.top + n {
                HTTOP as isize + if a < 0 { 1 } else { 2 * a }
            } else if y >= r.bottom - n {
                HTBOTTOM as isize + if a < 0 { 1 } else { 2 * a }
            } else if a < 0 {
                HTLEFT as _
            } else if a > 0 {
                HTRIGHT as _
            } else {
                HTCLIENT as _
            };
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        _ => {}
    }
    let result = with_view(|view| {
        if view.flow.modal {
            match m {
                WM_CLOSE | TOGGLE | OPEN => {
                    dialog::foreground(h);
                    return Some(0);
                }
                WM_ACTIVATE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL => {
                    return Some(0)
                }
                _ => {}
            }
        }
        if m == WM_PAINT || m == WM_PRINTCLIENT {
            let p = Paint::begin(h, if m == WM_PAINT { 0 } else { w as _ });
            view.paint(p.raw(), client(h));
            Some(0)
        } else {
            view.msg(m, w, l)
        }
    });
    result.flatten().unwrap_or_else(|| match m {
        WM_CLOSE | TOGGLE | OPEN => 0,
        _ => DefWindowProcW(h, m, w, l),
    })
}
pub(super) fn copy_text(h: HWND, text: &str) -> Result<(), &'static str> {
    if text.contains('\0') {
        return Err("短语中含有空字符，无法完整复制。原文已保留。");
    }
    let data = clipboard::Data::text(text).ok_or("无法为短语分配剪贴板内存。")?;
    let opened = (0..6).find_map(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        clipboard::Opened::new(h)
    });
    if opened.is_some_and(|clip| clip.empty() && clip.put(data)) {
        Ok(())
    } else {
        Err("剪贴板暂时不可用，请再试一次。")
    }
}
fn editor_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}
fn json_data(raw: &[u8]) -> &[u8] {
    raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw)
}
#[test]
fn multiline_editor_projection() {
    let projected = "一\r\n二\r\n三\r\n\r\n";
    assert_eq!(editor_text("一\n二\r三\r\n\n"), projected);
    assert_eq!(editor_text(projected), projected);
}
pub(super) unsafe fn run() -> Result<(), String> {
    let previous = GetForegroundWindow();
    if space_storage::installed() != space_storage::daily_mode() {
        return Err("请从对应版本的主面板打开文匣。".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = checked_profile(&exe)?;
    let request = startup::Request::parse(std::env::args_os().skip(2).find(|s| s != "--daily"))?;
    let class = wide(WINDOW);
    let key = format!(
        "SpaceNotes.Snippets.{:016x}",
        edit::fingerprint(&root.to_string_lossy().to_lowercase())
    );
    let prop = wide(&key);
    let (_lock, busy) = space_platform::process::instance_lock(&format!("Local\\{key}"))
        .map_err(|e| e.to_string())?;
    if busy {
        return request.forward(&root, &exe, &class, &prop);
    }
    let store = Store::new(root.clone()).map_err(|e| e.to_string())?;
    let path = store.data.join("Snippets.json");
    let raw = bytes(&path).map_err(|e| e.to_string())?;
    let mut lib: Library = match &raw {
        Some(b) => {
            serde_json::from_slice(json_data(b)).map_err(|_| "文匣文件无法读取，原文件已保留。")?
        }
        None if space_storage::daily_mode() => Library::empty(),
        None => Library::sample(),
    };
    lib.prepare_ids()?;
    if lib.paper.is_some_and(|i| i >= PAPERS.len()) || !(18..=36).contains(&lib.size) {
        return Err("文匣外观配置无效。".into());
    }
    let inherited = store
        .open_session()
        .ok()
        .and_then(|(s, _)| s.docs.get(MAIN).map(|p| p.paper))
        .filter(|&i| i < PAPERS.len())
        .unwrap_or(0);
    let tab = request.tab(&lib);
    let intent = request.intent;
    let index_unavailable = lib.publish_tags(&root).is_err();
    let _graphics = chrome::Startup::new()?;
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(window),
        hInstance: instance,
        hCursor: LoadCursorW(0, IDC_ARROW),
        hIcon: LoadIconW(instance, 1 as *const _),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    let _class = space_platform::window::WindowClass::register(&wc).map_err(|e| e.to_string())?;
    let [x, y, width, height] = bounds_with_default([0; 4], 1000, 668);
    let h = CreateWindowExW(
        WS_EX_APPWINDOW,
        class.as_ptr(),
        wide(if space_storage::daily_mode() {
            "文匣"
        } else {
            "文匣 · SpaceTome 隔离调试"
        })
        .as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN | WS_SYSMENU,
        x,
        y,
        width,
        height,
        0,
        0,
        instance,
        null(),
    );
    if h == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let owner = space_platform::window::Window::from_raw(h);
    let make = |id, style| {
        CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD | style,
            0,
            0,
            1,
            1,
            h,
            id,
            instance,
            null(),
        )
    };
    let search = make(1, WS_VISIBLE | ES_AUTOHSCROLL as u32);
    let editor = make(
        2,
        WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
    );
    let name_box = make(3, ES_AUTOHSCROLL as u32);
    if [search, editor, name_box]
        .iter()
        .any(|&h| h == 0 || !edit::track_find(h))
    {
        return Err("无法建立编辑框。".into());
    }
    SendMessageW(
        editor,
        windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
        1_000_000,
        0,
    );
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let _theme = skin::Session::open(&root, h, space_theme::Module::Notes);
    let look = Appearance::load(&root, &lib)?;
    let fonts = std::rc::Rc::new(Fonts::new(dpi, &look.style));
    let mut view = View {
        h,
        search,
        editor,
        name_box,
        look,
        flow: Default::default(),
        cache: Default::default(),
        settings: false,
        tag_edit: None,
        previous,
        root,
        dpi,
        path,
        raw,
        lib,
        inherited,
        tab: 0,
        scroll: 0,
        max: 0,
        side: 0,
        selected: NONE,
        query: String::new(),
        pinned: false,
        edit: None,
        zones: vec![],
        hot: Hit::Blank,
        down: Hit::Blank,
        copied: NONE,
        fonts,
    };
    if view.raw.is_none() && !space_storage::daily_mode() && !view.commit(view.lib.clone()) {
        return Err("无法创建示例短语库，请检查资料目录。".into());
    }
    view.layout();
    let first = tab.unwrap_or(0);
    view.side = (first as i32 - 2 - view.tag_capacity()).max(0);
    view.show_tab(first, String::new());
    VIEW.with(|slot| slot.replace(Some(view)));
    if SetPropW(h, prop.as_ptr(), 1) == 0 {
        drop(owner);
        VIEW.with(|slot| slot.take());
        return Err("无法注册文匣窗口。".into());
    }
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetFocus(search);
    if matches!(intent, OPEN_NEW | OPEN_SETTINGS) {
        PostMessageW(h, OPEN, 0, intent);
    }
    if index_unavailable {
        with_view(|v| v.warning("主面板标签暂时无法刷新，仍可在文匣内使用短语。"));
    }
    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
        if msg.message == WM_TIMER && msg.hwnd == h && msg.wParam == 1 {
            KillTimer(h, 1);
            VIEW.with(|slot| {
                if let Some(v) = slot.borrow_mut().as_mut() {
                    v.copied = NONE;
                    v.update();
                }
            });
            continue;
        }
        if msg.hwnd == editor && msg.message == WM_MOUSEWHEEL {
            SendMessageW(h, msg.message, msg.wParam, msg.lParam);
            continue;
        }
        if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            && msg.wParam != 229
            && !COMPOSING.with(|slot| slot.get() != 0 && slot.get() == msg.hwnd)
            && with_view(|v| !v.flow.modal && v.key(msg.wParam, msg.lParam)).unwrap_or(false)
        {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    drop(owner);
    VIEW.with(|slot| slot.take());
    Ok(())
}

#[cfg(test)]
#[test]
fn tags_keep_identity_without_publishing_body() {
    let mut lib = Library::sample();
    lib.tag_ids.clear();
    lib.prepare_ids().unwrap();
    let id = lib.tag_ids[1];
    let before = lib.catalog();
    assert_eq!(lib.tab_for(id), Some(4));
    assert_eq!(before[1].count, 3);
    assert!(!serde_json::to_string(&before)
        .unwrap()
        .contains("github.com"));
    lib.tags.remove(0);
    lib.tag_ids.remove(0);
    lib.tags[0] = "英译".into();
    assert_eq!(lib.tab_for(id), Some(3));
    assert_eq!(lib.catalog()[0].key(), before[1].key());
    assert_eq!(lib.tab_for(1), None);
    lib.add_tag("写作".into()).unwrap();
    assert_eq!(lib.tab_for(1), None);
    assert!(Library::empty().catalog().is_empty());
}
#[cfg(test)]
#[test]
fn classification_and_filter() {
    let mut lib = Library::sample();
    let writing = lib.resolve("写作").unwrap();
    let translating = lib.resolve("翻译").unwrap();
    assert_eq!(lib.search(writing, "站位"), vec![4]);
    assert!(lib.search(translating, "站位").is_empty());
    assert_eq!(lib.search(translating, "markdown"), vec![14]);
    lib.rows[4].tags.push("翻译".into());
    assert_eq!(lib.search(translating, "站位"), vec![4]);
    assert_eq!(lib.search(0, "站位"), vec![4]);
    assert_eq!(lib.search(1, "").len(), 3);
    assert_eq!(lib.search(2, "").len(), 1);
}

#[cfg(test)]
#[test]
fn upgrade_body_only_size() {
    let mut old = serde_json::to_value(Library::sample()).unwrap();
    old.as_object_mut().unwrap().remove("text_px");
    old["paper"] = 2.into();
    old["size"] = 24.into();
    let mut lib: Library = serde_json::from_value(old).unwrap();
    assert_eq!(lib.size, 27);
    assert_eq!(lib.paper, Some(2));
    assert_eq!(lib.rows.len(), 15);
    lib.size = 31;
    let reopened: Library = serde_json::from_slice(&serde_json::to_vec(&lib).unwrap()).unwrap();
    assert_eq!(reopened.size, 31);
}

#[cfg(test)]
#[test]
fn independent_library() {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!("Snippets-{}", space_platform::random_id().unwrap()));
    std::fs::create_dir(&dir).unwrap();
    let db = Store::new(dir.clone()).unwrap();
    let path = db.data.join("Snippets.json");
    let mut lib = Library::sample();
    let initial = serde_json::to_vec_pretty(&lib).unwrap();
    assert!(matches!(
        write_checked(&path, &None, initial.clone()).unwrap(),
        Outcome::Saved(_)
    ));
    let before = bytes(&path).unwrap();
    lib.rows[0].text = "  春风又绿江南岸。\r\n\r\n  第二行 🐟  ".into();
    let after = serde_json::to_vec_pretty(&lib).unwrap();
    assert!(matches!(
        write_checked(&path, &before, after).unwrap(),
        Outcome::Saved(_)
    ));
    assert!(matches!(
        write_checked(&path, &before, initial.clone()).unwrap(),
        Outcome::Conflict(_)
    ));
    let reopened: Library = serde_json::from_slice(&bytes(&path).unwrap().unwrap()).unwrap();
    assert_eq!(reopened.rows[0].text, lib.rows[0].text);
    reopened.publish_tags(&dir).unwrap();
    let index = std::fs::read(dir.join(INDEX)).unwrap();
    let tags: Vec<Tag> = serde_json::from_slice(&index).unwrap();
    assert_eq!(tags, lib.catalog());
    assert_eq!(tags.len(), lib.tags.len());
    assert_eq!(serde_json::to_vec(&tags).unwrap(), index);
    assert!(!std::str::from_utf8(&index)
        .unwrap()
        .contains("春风又绿江南岸"));
    assert_eq!(
        std::fs::read(db.data.join("Snippets.json.bak")).unwrap(),
        initial
    );
    let style = dir.join("Config/SpaceNotes/SnippetStyle.json");
    let sample = br#"{"labels":18,"body":36,"badges":{},"keys":{}}"#;
    std::fs::write(&style, [b"\xef\xbb\xbf".as_slice(), sample].concat()).unwrap();
    let look = Appearance::load(&dir, &lib).unwrap();
    assert_eq!((look.style.labels, look.style.body), (18, 36));
    let invalid = br#"{"labels":18,"body":36,"badges":{},"keys":{"SaveTag":37}}"#;
    std::fs::write(&style, invalid).unwrap();
    assert!(Appearance::load(&dir, &lib).is_err());
    assert_eq!(std::fs::read(style).unwrap(), invalid);
    assert!(!db.session.exists() && db.list().unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn offscreen_layout() {
    use space_platform::gdi::{MemoryDc, Object, Selection};
    unsafe {
        let _graphics = chrome::Startup::new().unwrap();
        for (dpi, tab, w, h, name) in [
            (120, 0, 1000, 668, "default"),
            (96, 0, 1000, 668, "mist"),
            (96, 0, 1000, 668, "suite-Nord-snippets"),
            (96, 0, 1000, 668, "suite-Nord-snippets-menu"),
            (96, 5, 1000, 668, "suite-Nord-snippets-inline"),
            (96, 0, 1000, 668, "suite-Nord-snippets-settings"),
            (96, 0, 1000, 668, "suite-Glass-snippets"),
            (96, 0, 1000, 668, "suite-Nord-whole-snippets"),
            (96, 0, 1000, 668, "suite-Glass-whole-snippets"),
            (96, 0, 1000, 668, "suite-Senyu-snippets"),
            (96, 0, 1000, 668, "suite-Senyu-whole-snippets"),
            (96, 0, 1000, 668, "suite-Senyu-snippets-menu"),
            (96, 5, 1000, 668, "suite-Senyu-snippets-inline"),
            (96, 0, 1000, 668, "suite-Senyu-snippets-settings"),
            (96, 0, 1000, 668, "suite-NordLight-snippets"),
            (96, 0, 1000, 668, "suite-NordLight-whole-snippets"),
            (96, 0, 1000, 668, "suite-NordLight-snippets-menu"),
            (96, 5, 1000, 668, "suite-NordLight-snippets-inline"),
            (96, 0, 1000, 668, "suite-NordLight-snippets-settings"),
            (96, 0, 1000, 668, "drag"),
            (96, 0, 1000, 668, "tag-drag"),
            (96, 0, 1000, 668, "menu"),
            (96, 5, 1000, 668, "inline"),
            (96, 0, 1000, 668, "settings"),
            (96, 0, 682, 390, "compact"),
            (96, 5, 1000, 668, "prompt"),
            (120, 0, 800, 540, "large"),
            (96, 3, 710, 460, "small"),
            (144, 4, 1000, 668, "green"),
        ] {
            let mut lib = Library::sample();
            if name == "large" {
                lib.size = 32;
            }
            let mut look = Appearance::sample(lib.size);
            if name == "settings" || name == "compact" {
                look.style.labels = 24;
                look.style.body = 29;
            }
            let fonts = std::rc::Rc::new(Fonts::new(dpi, &look.style));
            let mut view = View {
                h: 0,
                search: 0,
                editor: 0,
                name_box: 0,
                look,
                flow: Default::default(),
                cache: Default::default(),
                settings: false,
                tag_edit: None,
                previous: 0,
                root: PathBuf::new(),
                dpi,
                path: PathBuf::new(),
                raw: None,
                lib,
                inherited: if tab == 4 {
                    3
                } else if dpi == 96 {
                    2
                } else {
                    0
                },
                tab,
                scroll: 0,
                max: 0,
                side: 0,
                selected: NONE,
                query: String::new(),
                pinned: false,
                edit: None,
                zones: vec![],
                hot: Hit::Blank,
                down: Hit::Blank,
                copied: NONE,
                fonts,
            };
            skin::preview(None);
            if name.starts_with("suite-") {
                use space_theme::{Module, Policy, Scope, Settings};
                let mut settings = Settings {
                    theme: name.split('-').nth(1).unwrap().into(),
                    ..Default::default()
                };
                let id = Module::Notes;
                let whole = name.contains("-whole-");
                // This test-only legacy editor shares the Notes paper adapter.
                settings.set(
                    id,
                    Policy {
                        scope: if whole { Scope::Whole } else { Scope::Controls },
                        ..Policy::default()
                    },
                );
                let prior = view.lib.paper;
                for source in [None, Some(3)] {
                    view.lib.paper = source;
                    let original = view.paper();
                    assert_eq!(original, PAPERS[source.unwrap_or(view.inherited)].1);
                    skin::preview(Some(settings.resolve(id)));
                    let p = skin::controls().unwrap();
                    assert_eq!(view.paper(), if whole { p.paper } else { original });
                    assert_eq!(view.lib.paper, source);
                    skin::preview(None);
                    assert_eq!(view.paper(), original);
                }
                view.lib.paper = prior;
                skin::preview(Some(settings.resolve(id)));
            }
            if name == "inline" || name.ends_with("-inline") {
                view.preview_inline_tag(2);
            }
            view.settings = name == "settings" || name == "compact" || name.ends_with("-settings");
            let (width, height) = (view.s(w), view.s(h));
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biPlanes = 1;
            let memory = MemoryDc::new(0);
            let dc = memory.raw();
            let mut pixels = std::ptr::null_mut();
            let bmp = Object::from_raw(CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut pixels,
                0,
                0,
            ));
            let sel = Selection::select(dc, bmp.raw());
            assert!(sel.valid());
            view.paint(dc, area(0, 0, width, height));
            if name.starts_with("suite-") {
                let bar = skin::controls().unwrap().bar;
                assert_eq!(GetPixel(dc, view.s(w / 2), view.s(3)), rgb(bar));
                if !view.settings && view.tag_edit.is_none() {
                    let x = view.s(w / 2);
                    let y = view.s(68);
                    if let Some(p) = skin::reading().filter(|p| p.continuous()) {
                        // Compare the base stops in the free gap and both edges.
                        // A decorative layer may contribute light in the lower
                        // right, but never above or left of its bounds.
                        let lit = p.surface(h).unwrap().1.is_some();
                        let probe = if lit { width / 12 } else { width / 2 };
                        for (x, y) in [(x, y), (width - 6, height - 6), (probe, height - 6)] {
                            let v = (y as f64 + 0.5) / height as f64;
                            let expected = p
                                .scanline(v, width as usize, h)
                                .unwrap()
                                .nth(x as usize)
                                .unwrap();
                            let pixel = GetPixel(dc, x, y);
                            for k in [0, 8, 16] {
                                let channel = |c: u32| (c >> k) & 255;
                                // GDI triangulates the surface and rounds stop
                                // positions to device pixels.
                                assert!(
                                    channel(pixel).abs_diff(channel(rgb(expected))) <= 3,
                                    "{name} {x},{y}: {pixel:x} vs {:x}",
                                    rgb(expected)
                                );
                            }
                        }
                        if lit {
                            let y = height - 6;
                            let line = p
                                .scanline((y as f64 + 0.5) / height as f64, width as usize, h)
                                .unwrap();
                            let glow = line
                                .enumerate()
                                .skip(width as usize / 3)
                                .take(width as usize / 2)
                                .filter(|&(x, bg)| {
                                    let green = |v: u32| (v >> 8) & 255;
                                    green(GetPixel(dc, x as i32, y)) > green(bg) + 18
                                })
                                .count();
                            assert!(glow > width as usize / 40, "{name} missing edge light");
                        }
                    } else {
                        // Controls only must not recolour even one reading pixel.
                        assert_eq!(GetPixel(dc, x, y), rgb(view.paper()));
                    }
                }
            }
            if !view.settings {
                let measured = view.cache.measurements;
                assert!(measured > 0);
                if name == "tag-drag" {
                    let mut drag = list::ItemDrag::new(Hit::Tag(3), view.s(75), view.s(290));
                    let y = view.first_tag_y() + view.s(ROW_STEP) * 3 - view.s(3);
                    drag.track(view.s(75), y, view.s(5));
                    view.flow.reorder = Some(drag);
                    assert_eq!(view.drop_target(area(0, 0, width, height)), Some((3, y)));
                }
                if name == "drag" {
                    let mut drag = list::ItemDrag::new(Hit::Row(0), view.s(300), view.s(92));
                    drag.track(view.s(302), view.s(93), view.s(5));
                    view.flow.reorder = Some(drag);
                    let frame = area(0, 0, width, height);
                    assert!(view.drop_target(frame).is_none());
                    let rows = &view.cache.rows.as_ref().unwrap().entries;
                    let y = view.s(64) + rows[3].1;
                    let x = view.s(300);
                    let threshold = view.s(5);
                    let drag = view.flow.reorder.as_mut().unwrap();
                    drag.track(x, y, threshold);
                    assert_eq!(view.drop_target(frame), Some((3, y)));
                }
                view.paint(dc, area(0, 0, width, height));
                assert_eq!(view.cache.measurements, measured);
            }
            if name == "menu" || name.ends_with("-menu") {
                view.preview_menu(dc);
            }
            if view.settings {
                assert!(view.hit(view.s(w - 56), view.s(32)) == Hit::Settings);
                assert_eq!(
                    view.zones
                        .iter()
                        .filter(|(_, op)| matches!(op, Hit::Resize(..)))
                        .count(),
                    4
                );
            } else if view.tag_edit.is_some() {
                assert!(view.hit(view.s(w - 56), view.s(32)) == Hit::Save);
                assert_eq!(
                    view.zones
                        .iter()
                        .filter(|(_, op)| matches!(op, Hit::Icon(_)))
                        .count(),
                    10
                );
            } else {
                assert!(matches!(view.hit(view.s(300), view.s(92)), Hit::Row(_)));
                assert!(view.hit(view.s(75), view.s(290)) == Hit::Tag(3));
                assert!(view.hit(view.s(w - 64), view.s(32)) == Hit::Pin);
            }
            let mut face = [0u16; 64];
            let prev = SelectObject(dc, view.fonts.ui.raw());
            let len = GetTextFaceW(dc, 64, face.as_mut_ptr());
            println!(
                "{name} {}",
                String::from_utf16_lossy(&face[..len.max(1) as usize - 1])
            );
            SelectObject(dc, prev);
            let rows: Vec<_> = view
                .zones
                .iter()
                .filter(|(_, op)| matches!(op, Hit::Row(_)))
                .map(|(r, _)| r)
                .collect();
            if view.settings {
                assert!(rows.is_empty())
            } else {
                assert!(rows.len() >= 2)
            }
            for pair in rows.windows(2) {
                assert!(pair[1].top - pair[0].bottom >= view.s(9));
                assert!(view.hit(view.s(350), pair[0].bottom + 1) == Hit::Blank);
            }
            assert!(
                chrome::measure(dc, view.fonts.label.raw(), "常用链接").cx <= view.s(SIDEBAR - 94)
            );
            assert!(chrome::measure(dc, view.fonts.search.raw(), "文匣").cy <= view.s(48));
            if let Some(folder) = std::env::var_os("WENXIA_SCREENS") {
                GdiFlush();
                let mut rgba =
                    std::slice::from_raw_parts(pixels as *const u8, (width * height * 4) as usize)
                        .to_vec();
                for px in rgba.chunks_exact_mut(4) {
                    px.swap(0, 2);
                    px[3] = 255;
                }
                let file = std::fs::File::create(PathBuf::from(folder).join(format!("{name}.png")))
                    .unwrap();
                let mut encoder = png::Encoder::new(file, width as _, height as _);
                encoder.set_color(png::ColorType::Rgba);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&rgba)
                    .unwrap();
            }
        }
    }
}
