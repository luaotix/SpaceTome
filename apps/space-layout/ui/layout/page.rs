//! Page geometry has no window or device context. A surface supplies text
//! widths. Only a frame surface consumes the drawing calls as well.
use super::{Layout, Viewport, R};
use crate::{
    adjust, selection, Act, Bounds, Entry, Library, Menu as Tools, Name as Naming, Overlay, Page,
    Picker, Press, Prompt, Scheme, Show, State, ARGS, INPUT, WIDTH,
};
use space_core::grouped;
use space_theme::{Palette, THEMES};
use Act::*;
mod chrome;
mod details;
mod diagram;
mod menu;
mod pages;
mod tree;

#[repr(usize)]
#[derive(Clone, Copy)]
pub(in crate::ui) enum Glyph {
    Layout,
    Auto,
    Info,
    _Tack, // Reserved slot in the legacy bitmap strip.
    Minus,
    Cross,
    Folder,
    Plus,
    Down,
    Right,
    Pencil,
    Check,
    Eye,
    Back,
    LeftEdge,
    RightEdge,
    TopEdge,
    BottomEdge,
    Monitor,
    More,
    Group,
    Layers,
    Single,
    _Theme,
    Max,
    Play,
    Restore,
    Power,
    Free,
    Grid0,
    Grid1,
    Grid2,
    Grid3,
    Grid4,
    Note,
    Browser,
    Paper,
}

pub(in crate::ui) trait Surface {
    fn measure(&mut self, text: &str, size: i32, bold: bool) -> i32;
    fn fill(&self, _: R, _: u32) {}
    fn tile(&self, _: R, _: u32, _: u32, _: i32) {}
    fn label(&mut self, _: R, _: &str, _: i32, _: bool, _: u32, _: bool) {}
    fn paragraph(&mut self, _: R, _: &str) {}
    fn focus(&self, _: R) {}
    fn icon(&mut self, _: i32, _: i32, _: i32, _: &str, _: &str) {}
    fn symbol(&self, _: R, _: Glyph, _: u32, _: (i32, i32)) {}
    fn window_icon(&mut self, _: R, _: Act, _: bool, _: u32) {}
    fn landscape(&self, _: R) {}
    fn veneer(&self, _: R) {}
    fn overlay(&self, _: R, _: u32, _: u8) {}
    fn gradient(&self, _: R, _: space_theme::Mesh, _: i32) {}
    fn finish(&self, b: R, surface: space_theme::Finish, radius: i32) {
        let (light, edge) = surface.edges();
        self.tile(b, light, edge, radius);
        self.gradient(b, surface.mesh(), radius);
    }
    fn begin_clip(&self, _: R) {}
    fn end_clip(&self) {}
}

pub(in crate::ui) struct View<'a> {
    pub point: Option<(i32, i32)>,
    pub edit_focus: usize,
    pub state: &'a State,
    pub lib: &'a Library,
    pub report: &'a (usize, Vec<String>),
    pub edit: Option<&'a adjust::Editor>,
    pub list: &'a selection::WindowList,
    pub picker: Option<&'a Picker>,
    pub problems: &'a [String],
}

pub(in crate::ui) fn compose(
    view: &View<'_>,
    viewport: Viewport,
    out: &mut impl Surface,
) -> Layout {
    let u = view.state;
    let w = viewport.width;
    let height = viewport.height;
    let mut c = PageLayout {
        p: Palette::get(u.theme),
        out,
        edit_focus: view.edit_focus,
        w,
        h: height,
        overlay: &u.overlay,
        in_prompt: false,
        hover: u.hover.filter(|a| u.overlay.allows(*a)),
        focus: u.focus.filter(|a| u.overlay.allows(*a)),
        pt: if u.prompt().is_some() || u.naming().is_some() {
            (-1, -1)
        } else {
            view.point.unwrap_or(u.point)
        },
        layout: Layout::next(viewport, &u.layout),
        clip: None,
        reveal: u.reveal,
        drag: u.press.map(Press::action),
    };
    let side = viewport.sidebar();
    c.out.fill(r(0, 0, w + 1, height + 1), c.p.settings);
    c.header(u, view.lib, side);
    c.tree(u, view.lib, side);
    let content = viewport.content();
    if matches!(u.page, Page::Home | Page::Edit) {
        c.home(view, content);
    } else {
        c.other(view, content);
    }
    if let Some((kind, x, y)) = u.menu() {
        c.menu(view, kind, x, y);
    }
    c.layout
}

fn mix(a: u32, b: u32, t: u32) -> u32 {
    let channel =
        |shift: u32| ((((a >> shift) & 255) * (255 - t) + ((b >> shift) & 255) * t) / 255) << shift;
    channel(16) | channel(8) | channel(0)
}
fn edge_icon(edges: u8) -> Glyph {
    match edges {
        1 | 5 | 9 | 13 => Glyph::LeftEdge,
        2 | 6 | 10 | 14 => Glyph::RightEdge,
        4 | 7 => Glyph::TopEdge,
        8 | 11 => Glyph::BottomEdge,
        _ => Glyph::Free,
    }
}
fn r(x: i32, y: i32, w: i32, h: i32) -> R {
    R::new(x, y, w, h)
}
fn dims(b: Bounds) -> String {
    format!("{} × {}", grouped(b.w), grouped(b.h))
}
fn pos(e: &Entry) -> &'static str {
    [
        "自由",
        "靠左",
        "靠右",
        "满宽",
        "靠上",
        "左上角",
        "右上角",
        "靠上 · 满宽",
        "靠下",
        "左下角",
        "右下角",
        "靠下 · 满宽",
        "满高",
        "靠左 · 满高",
        "靠右 · 满高",
        "铺满工作区",
    ][e.placement.edges as usize]
}
fn name(s: &str) -> &str {
    if s.eq_ignore_ascii_case("SpaceNotes.exe") {
        "便笺"
    } else if s.eq_ignore_ascii_case("msedge.exe") {
        "Microsoft Edge"
    } else if s.eq_ignore_ascii_case("chrome.exe") {
        "Google Chrome"
    } else {
        s.strip_suffix(".exe").unwrap_or(s)
    }
}
struct PageLayout<'a, S> {
    p: Palette,
    layout: Layout,
    out: &'a mut S,
    edit_focus: usize,
    w: i32,
    h: i32,
    overlay: &'a Overlay,
    in_prompt: bool,
    hover: Option<Act>,
    focus: Option<Act>,
    pt: (i32, i32),
    clip: Option<R>,
    reveal: bool,
    drag: Option<Act>,
}
impl<S: Surface> PageLayout<'_, S> {
    fn text(&mut self, b: R, t: &str, c: u32) {
        self.out.label(b, t, 14, false, c, false)
    }
    fn enabled(&self, a: Act) -> bool {
        // A confirmation button can share its action with the button on
        // the page behind it (Run, LaunchPlan, Login). Only the former acts.
        self.overlay.allows(a)
            && (self.in_prompt || !matches!(self.overlay, Overlay::Prompt(_)) || a.window_control())
    }
    fn hit(&mut self, b: R, a: Act) {
        if !self.enabled(a) {
            return;
        }
        let Some(b) = self.layout.add_hit(b, a, self.clip) else {
            return;
        };
        if self.focus == Some(a) {
            self.out.focus(b);
        }
    }
    fn icon(&mut self, x: i32, y: i32, size: i32, path: &str, exe: &str) {
        if path.as_bytes().get(1) == Some(&b':')
            && path
                .get(path.len().saturating_sub(4)..)
                .is_some_and(|s| s.eq_ignore_ascii_case(".exe"))
            && !self.layout.icons.iter().any(|p| p == path)
        {
            self.layout.icons.push(path.to_owned());
        }
        self.out.icon(x, y, size, path, exe)
    }
    fn entry_icon(&mut self, x: i32, y: i32, size: i32, e: &Entry) {
        self.icon(x, y, size, &e.path, &e.exe)
    }
    fn input(&mut self, b: R, id: usize, locked: bool) {
        let b = if id == INPUT {
            self.button(r(b.x + b.w - 29, b.y, 30, b.h), "✓", Act::Ok, false);
            R { w: b.w - 31, ..b }
        } else {
            b
        };
        let focus = self.edit_focus == id;
        self.out.tile(
            b,
            if locked { self.p.bar } else { self.p.field },
            if focus { self.p.accent } else { self.p.line },
            4,
        );
        if !locked {
            self.layout.field(b, id);
        }
    }
    fn begin(&mut self, k: usize, b: R, total: i32, show: Option<(i32, i32)>) -> i32 {
        self.clip = Some(b);
        self.out.begin_clip(b);
        self.layout.scroll[k].place(b, total, show)
    }

    fn end(&mut self, k: usize) {
        self.out.end_clip();
        self.clip = None;
        let hot = self.hover == Some(Scroll(k)) || self.drag == Some(Scroll(k));
        if let Some(rail) = self.layout.scroll[k].rail(hot) {
            let s = self.layout.scroll[k];
            if hot || s.show {
                self.out.tile(s.thumb, self.p.rim, self.p.rim, 4)
            }
            self.hit(rail, Scroll(k));
        }
    }

    fn floating(&self, b: R, fill: u32, radius: i32) {
        self.out.tile(b, fill, self.p.rim, radius);
        if let Some(stops) = self.p.surface(b.h) {
            self.out.gradient(b, stops, radius);
        }
    }
    fn prompt(&mut self, p: &Prompt, b: R) {
        self.in_prompt = true;
        self.floating(b, self.p.card, 6);
        self.out.label(
            r(b.x + 14, b.y + 5, b.w - 65, 34),
            &p.title,
            15,
            true,
            self.p.ink,
            false,
        );
        self.button(r(b.x + b.w - 39, b.y + 4, 32, 30), "×", Cancel, false);
        let text = r(b.x + 14, b.y + 39, b.w - 28, b.h - 86);
        self.out.paragraph(text, &p.info);
        let y = b.y + b.h - 41;
        if let Some(a) = p.yes {
            let t = match a {
                Go(..) => "查看原方案 ›",
                Act::Ok => "确认记录",
                Run => "继续恢复",
                LaunchPlan => "继续启动",
                Login => "确认启用",
                Remove(_) => "移除",
                _ => "删除",
            };
            self.button(r(b.x + b.w - 124, y, 110, 32), t, a, !matches!(a, Go(..)));
            self.button(r(b.x + b.w - 208, y, 73, 32), "取消", Dismiss, false)
        } else {
            self.button(r(b.x + b.w - 104, y, 90, 32), "返回", Dismiss, false)
        }
        self.in_prompt = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(i32);
    impl Surface for Fixed {
        fn measure(&mut self, text: &str, _: i32, _: bool) -> i32 {
            text.chars().count() as i32 * self.0
        }
    }

    fn page(state: &State, viewport: Viewport, advance: i32) -> Layout {
        let lib = Library {
            items: vec![Scheme {
                name: "ABC".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let view = View {
            point: None,
            edit_focus: 0,
            state,
            lib: &lib,
            report: &Default::default(),
            edit: None,
            list: &Default::default(),
            picker: None,
            problems: &[],
        };
        compose(&view, viewport, &mut Fixed(advance))
    }

    #[test]
    fn modal_targets_match_commands_and_do_not_expose_the_original_button() {
        let mut state = State::new(true);
        let viewport = Viewport::new(1136, 844, 96);
        let lib = Library {
            items: vec![Scheme {
                name: "Test".into(),
                entries: vec![Entry {
                    id: "entry".into(),
                    exe: "demo".into(),
                    path: "demo".into(),
                    class: "demo".into(),
                    title: "demo".into(),
                    placement: Default::default(),
                    launch: Default::default(),
                    bounds: Bounds {
                        x: 0,
                        y: 0,
                        w: 480,
                        h: 300,
                    },
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        for yes in [
            Some(Run),
            Some(LaunchPlan),
            Some(Delete(0)),
            Some(Go(0, None)),
            None,
        ] {
            state.overlay = Overlay::Prompt(Prompt {
                title: "?".into(),
                info: String::new(),
                yes,
            });
            let view = View {
                point: None,
                edit_focus: 0,
                state: &state,
                lib: &lib,
                report: &Default::default(),
                edit: None,
                list: &Default::default(),
                picker: None,
                problems: &[],
            };
            state.layout = compose(&view, viewport, &mut Fixed(10));
            assert_eq!(
                state.tab_order(),
                std::iter::once(Dismiss).chain(yes).collect::<Vec<_>>()
            );
            assert!(state
                .layout
                .hits
                .iter()
                .all(|(_, a)| state.overlay.allows(*a)));
            assert!(!state.overlay.allows(Plan(0)));
            assert!(!state.overlay.allows(Go(1, None)));
            assert!(state.overlay.allows(Maximize));
            assert_eq!(state.layout.hit(915, 90), None, "original Run button");
            assert_eq!(
                state.layout.hit(1060, 90),
                None,
                "original LaunchPlan button"
            );
            assert!(state.layout.bounds(Rules).is_none());
            assert!(state.layout.bounds(Plan(0)).is_none());
            if let Some(act) = yes {
                assert_eq!(
                    state.layout.hits.iter().filter(|(_, a)| *a == act).count(),
                    1
                );
                assert_eq!(state.layout.hit(999, 800), Some(act));
            }
        }
        state.overlay = Overlay::Naming(Naming::Plan(0));
        state.layout = page(&state, viewport, 10);
        assert_eq!(state.tab_order(), [Act::Ok]);
        assert!(state.layout.bounds(Maximize).is_none());
        assert!(state.layout.bounds(Pin).is_some());
        state.pin = true;
        let pinned = page(&state, viewport, 10);
        assert!(pinned.bounds(Maximize).is_some());
        assert!(!state.overlay.allows(Delete(0)));
        assert_eq!(state.layout.bounds(Menu(Tools::Themes)), None);
    }

    #[test]
    fn title_controls_follow_residency_even_at_minimum_width() {
        for desktop in [true, false] {
            let mut state = State::new(desktop);
            for w in [684, 1136] {
                for pinned in [false, true, false] {
                    state.pin = pinned;
                    let layout = page(&state, Viewport::new(w, 844, 96), 10);
                    for op in [Menu(Tools::Themes), Pin, Min, Maximize, Close] {
                        let b = layout.bounds(op);
                        assert_eq!(b.is_some(), pinned || matches!(op, Pin | Menu(_)));
                        if let Some(b) = b {
                            let (x, y) = b.center();
                            assert_eq!(layout.hit(x, y), Some(op));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn real_page_tracks_title_width_naming_and_clamped_menu_without_a_window() {
        let mut state = State::new(true);
        let wide = Viewport::new(1136, 844, 96);
        let narrow = Viewport::new(684, 540, 96);
        let plan = Menu(Tools::Plan(0));
        assert_eq!(
            page(&state, wide, 10).bounds(plan),
            Some(r(281, 75, 30, 30))
        );
        assert_eq!(
            page(&state, wide, 16).bounds(plan),
            Some(r(299, 75, 30, 30))
        );
        assert_eq!(
            page(&state, narrow, 10).bounds(plan),
            Some(r(218, 66, 30, 30))
        );
        state.overlay = Overlay::Naming(Naming::Plan(0));
        assert_eq!(
            page(&state, wide, 10).fields,
            [(INPUT, r(24, 130, 139, 21))]
        );
        assert_eq!(
            page(&state, narrow, 10).fields,
            [(INPUT, r(24, 130, 85, 21))]
        );
        state.overlay = Overlay::Menu(Tools::Plan(0), 900, 700);
        let layout = page(&state, narrow, 10);
        assert_eq!(layout.bounds(ExitAfter), Some(r(496, 394, 172, 33)));
        assert_eq!(layout.hit(496, 393), Some(Blank));
        assert_eq!(layout.hit(496, 394), Some(ExitAfter));
        assert_eq!(layout.hit(496, 496), Some(Delete(0)));
        assert_eq!(layout.bounds(Rules), None);
    }
}
