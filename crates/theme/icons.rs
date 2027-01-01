//! Palette-driven controls. Callers own hit testing, time and invalidation.
//! Only normalized progress is retained, so a live palette change needs no reset.
use crate::{mix, Motion, Palette};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brand {
    Everything,
    Google,
}

impl Brand {
    pub const STROKE_WIDTH: f32 = 1.95;

    /// Google segments in draw order. The horizontal bar shares the blue arc.
    pub fn colors(self) -> &'static [u32] {
        match self {
            Self::Everything => &[0xf77d00],
            Self::Google => &[0xfbbc05, 0xea4335, 0x34a853, 0x4285f4],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Action,
    Brand(Brand),
    Product,
    Status(u32),
    Content(u32),
    User(u32),
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct State {
    pub hovered: bool,
    pub selected: bool,
    pub pressed: bool,
    pub disabled: bool,
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    emphasis: f64,
    selection: f64,
    press: f64,
    disabled: bool,
}

impl Frame {
    /// Elevation in logical pixels for a physical control. The same transition
    /// that changes the ink also moves the object and its cast shadow.
    pub fn lift(self) -> i32 {
        (self.emphasis * 4. - self.press * 6.).round() as i32
    }
}

impl State {
    pub fn frame(self) -> Frame {
        if self.disabled {
            return Frame {
                disabled: true,
                ..Frame::default()
            };
        }
        Frame {
            emphasis: u8::from(self.hovered || self.selected || self.pressed).into(),
            selection: u8::from(self.selected).into(),
            press: u8::from(self.pressed).into(),
            disabled: false,
        }
    }
}

/// A change of direction continues from the displayed value. Only a tick
/// advances time, so partial and full paints in the same frame are identical.
#[derive(Default, Debug)]
pub struct Transition {
    frame: Frame,
    target: Frame,
    start: Option<(Instant, Frame)>,
    color_ms: u32,
    press_ms: u32,
}

impl Transition {
    pub fn frame(&self) -> Frame {
        self.frame
    }
    pub fn running(&self) -> bool {
        self.start.is_some()
    }

    pub fn set(&mut self, state: State, motion: Motion, now: Instant) {
        let mut target = state.frame();
        if motion != Motion::Natural {
            target.press = 0.;
            self.frame.press = 0.;
        }
        if motion == Motion::Off || state.disabled || self.frame.disabled {
            self.frame = target;
            self.target = target;
            self.start = None;
            return;
        }
        if self.target == target {
            return;
        }
        self.target = target;
        self.color_ms = if motion == Motion::Subtle {
            90
        } else if self.frame.selection != target.selection {
            160
        } else if target.emphasis > self.frame.emphasis {
            140
        } else {
            200
        };
        self.press_ms = if state.pressed { 70 } else { 120 };
        self.start = (self.frame != target).then_some((now, self.frame));
    }

    pub fn advance(&mut self, now: Instant) {
        let Some((start, from)) = self.start else {
            return;
        };
        let ms = now.saturating_duration_since(start).as_secs_f64() * 1000.;
        let ease = |a: f64, b: f64, d: u32| {
            let t = ms / f64::from(d);
            if t >= 1. {
                b
            } else {
                a + (b - a) * t * t * (3. - 2. * t)
            }
        };
        self.frame.emphasis = ease(from.emphasis, self.target.emphasis, self.color_ms);
        self.frame.selection = ease(from.selection, self.target.selection, self.color_ms);
        self.frame.press = ease(from.press, self.target.press, self.press_ms);
        if self.frame == self.target {
            self.start = None
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub surface: u32,
    pub opacity: f64,
    pub ink: u32,
    pub badge: Option<u32>,
    pub scale: f32,
    paper: u32,
    reveal: f64,
}

impl Style {
    pub fn tone(self, original: u32) -> u32 {
        if self.reveal == 0. {
            return self.ink;
        }
        let tone = mix(self.ink, original, self.reveal);
        if distinct(tone, self.paper) {
            return tone;
        }
        // Keep the hue of each segment. Search at 8-bit precision so the
        // correction doesn't jump in visible steps during a slow reveal.
        let pole = contrast_pole(self.paper);
        let (mut low, mut high) = (0., 1.);
        for _ in 0..8 {
            let mid = (low + high) * 0.5;
            if distinct(mix(tone, pole, mid), self.paper) {
                high = mid;
            } else {
                low = mid;
            }
        }
        mix(tone, pole, high)
    }
}

fn luminance(c: u32) -> f64 {
    let linear = |shift: u32| {
        let v = f64::from((c >> shift) & 255) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}

/// WCAG relative contrast for two opaque sRGB colors, including user content.
pub fn contrast_ratio(a: u32, b: u32) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn distinct(a: u32, b: u32) -> bool {
    contrast_ratio(a, b) >= 3.
}

pub fn contrast_pole(paper: u32) -> u32 {
    if luminance(paper) > 0.179 {
        0
    } else {
        0xffffff
    }
}

fn readable(ink: u32, paper: u32) -> u32 {
    if distinct(ink, paper) {
        return ink;
    }
    let pole = contrast_pole(paper);
    for step in 1..=10 {
        let candidate = mix(ink, pole, f64::from(step) / 10.);
        if distinct(candidate, paper) {
            return candidate;
        }
    }
    pole
}

impl Frame {
    pub fn style(self, p: Palette, background: u32, role: Role) -> Style {
        // Both search providers share a subdued tile in every palette.
        let (hover, selected) = if matches!(role, Role::Brand(_)) {
            (mix(p.bar, p.hover, 0.55), mix(p.bar, p.selected, 0.55))
        } else {
            (p.hover, p.selected)
        };
        let surface = mix(hover, selected, self.selection);
        let paper = mix(background, surface, self.emphasis);
        let mut style = Style {
            surface,
            opacity: self.emphasis,
            ink: mix(
                p.soft,
                mix(p.accent, p.strong, self.selection),
                self.emphasis,
            ),
            badge: None,
            scale: 1. - 0.06 * self.press as f32,
            paper,
            reveal: 0.,
        };
        match role {
            Role::Content(color) | Role::User(color) => {
                style.ink = color;
                style.scale = 1.;
                return style;
            }
            Role::Status(color) => style.ink = color,
            Role::Product => {
                let badge = readable(mix(p.strong, p.accent, self.emphasis), paper);
                style.badge = Some(if self.disabled {
                    mix(badge, paper, 0.48)
                } else {
                    badge
                });
                style.ink = readable(p.on_accent(), badge);
                return style;
            }
            Role::Brand(_) => {
                style.ink = p.soft;
                style.reveal = self.emphasis;
            }
            Role::Action => {}
        }
        style.ink = if self.disabled {
            mix(style.ink, paper, 0.48)
        } else {
            readable(style.ink, paper)
        };
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const HOVER: State = State {
        hovered: true,
        selected: false,
        pressed: false,
        disabled: false,
    };
    const ACTIVE: State = State {
        hovered: false,
        selected: true,
        ..HOVER
    };

    #[test]
    fn every_registered_palette_supplies_control_feedback() {
        for theme in crate::THEMES {
            let p = theme.palette;
            for background in [p.bar, p.sky(), p.settings, p.paper] {
                for state in [
                    State::default(),
                    HOVER,
                    ACTIVE,
                    State {
                        pressed: true,
                        ..HOVER
                    },
                ] {
                    let frame = state.frame();
                    let standard = if state.selected {
                        p.selected
                    } else if state.hovered {
                        p.hover
                    } else {
                        background
                    };
                    for role in [
                        Role::Action,
                        Role::Brand(Brand::Google),
                        Role::Brand(Brand::Everything),
                        Role::Product,
                        Role::Status(p.danger(0x990000)),
                    ] {
                        let style = frame.style(p, background, role);
                        let paper = mix(background, style.surface, style.opacity);
                        if matches!(role, Role::Brand(_)) && state != State::default() {
                            assert_eq!(paper, mix(p.bar, standard, 0.55));
                        } else {
                            assert_eq!(paper, standard);
                        }
                        let base = style.badge.unwrap_or(paper);
                        assert!(distinct(style.ink, base), "{} {role:?} {state:?}", theme.id);
                        if let Some(badge) = style.badge {
                            assert!(distinct(badge, paper));
                        }
                        if let Role::Brand(brand) = role {
                            for &color in brand.colors() {
                                let tone = style.tone(color);
                                if state == State::default() {
                                    assert_eq!(tone, style.ink);
                                } else if distinct(color, paper) {
                                    assert_eq!(tone, color);
                                }
                                assert!(distinct(tone, paper), "{} {brand:?} {state:?}", theme.id);
                            }
                        }
                        let muted = State {
                            disabled: true,
                            ..state
                        }
                        .frame()
                        .style(p, background, role);
                        assert_eq!((muted.opacity, muted.scale), (0., 1.));
                        assert_eq!(muted.tone(0xff0000), muted.ink);
                    }
                }
            }
        }
    }
    #[test]
    fn search_marks_adapt_throughout_reveal() {
        for theme in crate::THEMES {
            let p = theme.palette;
            for background in [p.bar, p.sky(), p.settings, p.paper] {
                for step in 0..=20 {
                    let t = f64::from(step) / 20.;
                    for (emphasis, selection) in [(t, 0.), (t, t), (1., t)] {
                        let frame = Frame {
                            emphasis,
                            selection,
                            ..Frame::default()
                        };
                        let style = |brand| frame.style(p, background, Role::Brand(brand));
                        let surface = style(Brand::Everything).surface;
                        let paper = mix(background, surface, emphasis);
                        for brand in [Brand::Everything, Brand::Google] {
                            let mark = style(brand);
                            assert_eq!(mark.surface, surface);
                            for &color in brand.colors() {
                                let raw = mix(mark.ink, color, emphasis);
                                let tone = mark.tone(color);
                                assert!(distinct(tone, paper), "{} {brand:?} {t}", theme.id);
                                if distinct(raw, paper) {
                                    assert_eq!(tone, raw);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nord_search_marks_preserve_approved_colors() {
        let p = crate::palette("Nord");
        assert_eq!(Brand::STROKE_WIDTH, 1.95);
        for brand in [Brand::Everything, Brand::Google] {
            for (state, tile) in [(HOVER, 0x1a3248), (ACTIVE, 0x1e384e)] {
                let mark = state.frame().style(p, p.bar, Role::Brand(brand));
                assert_eq!(mark.surface, tile);
                for &color in brand.colors() {
                    assert_eq!(mark.tone(color), color);
                }
            }
        }
    }

    #[test]
    fn low_contrast_is_repaired_without_overwriting_samples() {
        let mut p = crate::default_theme().palette;
        for paper in [0x101112, 0x808080, 0xffffff] {
            p.soft = paper;
            p.accent = paper;
            p.strong = paper;
            p.hover = paper;
            let style = HOVER.frame().style(p, paper, Role::Action);
            assert!(distinct(style.ink, paper));
            for role in [Role::Content(paper), Role::User(paper)] {
                assert_eq!(HOVER.frame().style(p, paper, role).ink, paper);
            }
        }
    }
    #[test]
    fn reversal_preserves_the_frame_and_selection_outlives_hover() {
        let mut icon = Transition::default();
        let origin = Instant::now();
        let at = |t| origin + Duration::from_millis(t);
        icon.set(HOVER, Motion::Natural, at(0));
        icon.advance(at(70));
        assert!((icon.frame().emphasis - 0.5).abs() < 1e-6);
        let middle = icon.frame();
        icon.set(State::default(), Motion::Natural, at(70));
        assert_eq!(icon.frame(), middle);
        icon.advance(at(270));
        assert!(!icon.running());
        assert_eq!(icon.frame(), Frame::default());
        icon.set(ACTIVE, Motion::Natural, at(280));
        icon.advance(at(440));
        assert_eq!(icon.frame(), ACTIVE.frame());
        icon.set(
            State {
                hovered: true,
                ..ACTIVE
            },
            Motion::Natural,
            at(450),
        );
        icon.set(ACTIVE, Motion::Natural, at(460));
        assert!(!icon.running());
        assert_eq!(icon.frame(), ACTIVE.frame());
    }
    #[test]
    fn press_release_and_motion_policy() {
        let now = Instant::now();
        let mut icon = Transition::default();
        let down = State {
            pressed: true,
            ..HOVER
        };
        for level in [Motion::Off, Motion::Subtle, Motion::Natural] {
            icon.set(State::default(), Motion::Off, now);
            icon.set(down, level, now);
            assert_eq!(icon.running(), level != Motion::Off);
            icon.advance(now + Duration::from_millis(140));
            assert_eq!(
                icon.frame().press,
                if level == Motion::Natural { 1. } else { 0. }
            );
            assert!(!icon.running());
            icon.set(HOVER, level, now + Duration::from_millis(150));
            icon.advance(now + Duration::from_millis(270));
            assert_eq!(icon.frame(), HOVER.frame());
            assert!(!icon.running());
        }
        icon.set(ACTIVE, Motion::Natural, now);
        icon.set(ACTIVE, Motion::Off, now);
        assert_eq!(icon.frame(), ACTIVE.frame());
        assert!(!icon.running());
    }
}
