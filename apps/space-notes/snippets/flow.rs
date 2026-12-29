use super::*;

#[derive(Default)]
pub(super) struct Flow {
    pub(super) visits: space_platform::navigation::History<navigation::Location>,
    pub(super) input: String,
    pub(super) revision: usize,
    pub(super) prompt: Option<Prompt>,
    pub(super) modal: bool,
    pub(super) saved_side: i32,
    pub(super) capture: keys::Capture,
    pub(super) wheel: Wheel,
    pub(super) reorder: Option<list::ItemDrag>,
    pub(super) split: Option<i32>,
    pub(super) bars: scroll::Bars,
    pub(super) thumbs: [Option<scroll::Thumb>; 4],
    pub(super) help: i32,
    pub(super) help_max: i32,
}

#[derive(Default)]
pub(super) struct Wheel {
    target: (u8, u16),
    remainder: i32,
}
impl Wheel {
    pub(super) fn steps(&mut self, zone: u8, key: u16, delta: i16) -> i32 {
        if self.target != (zone, key) {
            self.target = (zone, key);
            self.remainder = 0;
        }
        self.remainder += i32::from(delta);
        let steps = self.remainder / 120;
        self.remainder %= 120;
        steps
    }
}
#[test]
fn wheel_accumulates_per_zone_and_chord() {
    let mut wheel = Wheel::default();
    assert_eq!(wheel.steps(0, 1, 90), 0);
    assert_eq!(wheel.steps(0, 1, 30), 1);
    assert_eq!(wheel.steps(0, 1, -320), -2);
    assert_eq!(wheel.steps(0, 2, -60), 0);
    assert_eq!(wheel.steps(1, 2, -60), 0);
    assert_eq!(wheel.steps(1, 2, -60), -1);
}

impl View {
    pub(super) fn sidebar(&self, w: i32) -> i32 {
        self.flow
            .split
            .unwrap_or(self.look.style.sidebar)
            .clamp(158, (w * 96 / self.dpi - 438).max(158))
    }
    pub(super) fn pane(&self) -> i32 {
        self.sidebar(unsafe { client(self.h).right })
    }
    pub(super) unsafe fn pulse_bar(&mut self, i: usize) {
        self.flow.bars.visible[i] = true;
        SetTimer(self.h, scroll::IDLE + i, 1200, None);
        self.update()
    }
    pub(super) unsafe fn paint_bar(
        &mut self,
        v: &Vector,
        i: usize,
        track: RECT,
        page: i32,
        max: i32,
        pos: i32,
    ) {
        let thumb = scroll::Thumb::help(track, page, max, pos, self.s(26));
        self.flow.thumbs[i] = thumb;
        if let Some(t) = thumb {
            self.zones.push((track, Hit::Scroll(i)));
            let hot =
                self.hot == Hit::Scroll(i) || self.flow.bars.drag.is_some_and(|(j, _)| j == i);
            if hot || self.flow.bars.visible[i] {
                t.draw(
                    v,
                    self.dpi,
                    if hot { 5. } else { 2. },
                    if hot { chrome::BLUE } else { chrome::LINE },
                )
            }
        }
    }
    pub(super) unsafe fn drag_to(&mut self, x: i32, y: i32) {
        if self.flow.split.is_some() {
            self.flow.split = Some((x * 96 + self.dpi / 2) / self.dpi);
            self.flow.split = Some(self.pane());
            self.layout();
            SetCursor(LoadCursorW(0, IDC_SIZEWE));
        } else if let Some((i, grab)) = self.flow.bars.drag {
            if let Some(t) = self.flow.thumbs[i] {
                let target = t.position(y, grab);
                if i == 0 {
                    self.side = target
                } else if i == 2 {
                    self.scroll_editor(
                        target - SendMessageW(self.editor, EM_GETFIRSTVISIBLELINE, 0, 0) as i32,
                    );
                } else if self.settings {
                    self.flow.help = target
                } else {
                    self.selected = NONE;
                    self.scroll = target
                }
                self.pulse_bar(i)
            }
        }
    }
    pub(super) unsafe fn end_drag(&mut self, save: bool) {
        if self.flow.reorder.take().is_some() {
            KillTimer(self.h, list::SCROLL_TIMER);
            self.update();
        }
        let width = self.flow.split.take();
        if let Some((i, _)) = self.flow.bars.drag.take() {
            self.pulse_bar(i)
        }
        self.down = Hit::Blank;
        if GetCapture() == self.h {
            ReleaseCapture();
        }
        if let Some(width) = width {
            if save {
                let mut next = self.look.style.clone();
                next.sidebar = width;
                self.save_style(next);
            }
            self.layout()
        }
    }
    pub(super) unsafe fn scroll_editor(&mut self, lines: i32) {
        SendMessageW(self.editor, EM_LINESCROLL, 0, lines as isize);
        self.pulse_bar(2)
    }
}
