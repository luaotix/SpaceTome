use super::*;
pub(super) struct State {
    pub(super) style: Style,
}
impl State {
    pub(super) fn changed(&self) -> bool {
        self.style != style()
    }
    pub(super) fn new() -> Self {
        Self { style: style() }
    }
    pub(super) fn perform(&mut self, ui: &mut Ui, op: Op) -> bool {
        match op {
            Op::Back => ui.sub = Sub::None,
            Op::Reset => self.style = Style::default(),
            Op::Undo => self.style = style(),
            Op::Save => {
                if ROOT.with(|r| self.style.save(&r.borrow())).is_ok() {
                    preferences::apply(self.style.clone());
                    return true;
                }
                ui.notice = "无法保存，请检查 panel.json 文件".into();
            }
            Op::Font | Op::NumberFont => {
                ui.sub = if op == Op::Font {
                    Sub::Fonts
                } else {
                    Sub::Numerals
                };
                ui.offset = 0;
            }
            Op::Choose(i) => {
                if let Some(v) = typeface::names().get(i).cloned() {
                    if ui.sub == Sub::Numerals {
                        self.style.digits = v
                    } else {
                        self.style.font = v
                    }
                    ui.sub = Sub::None;
                }
            }
            Op::Next if ui.offset + 9 < typeface::names().len() => ui.offset += 9,
            Op::Step(3, delta) => self.style.adjust_zoom(delta),
            Op::Step(i, delta) => {
                let (v, min, max, step) = match i {
                    0 => (&mut self.style.body, 13, 22, 1),
                    1 => (&mut self.style.secondary, 11, 19, 1),
                    2 => (&mut self.style.numbers, 18, 32, 1),
                    _ => return false,
                };
                *v = (*v + delta * step).clamp(min, max);
            }
            Op::Bold => self.style.bold ^= true,
            _ => (),
        }
        false
    }
    pub(super) fn render(&self, ui: &mut Ui, c: &Canvas) {
        let title = match ui.sub {
            Sub::Numerals => "数字字体",
            Sub::Fonts => "选择字体",
            _ => "字体与缩放",
        };
        label(
            c,
            Box2(if ui.on_page() { 18 } else { 65 }, 9, 300, 46),
            title,
            20,
            theme().ink,
            DT_LEFT,
            true,
        );
        if ui.sub == Sub::None {
            self.appearance(ui, c)
        } else {
            let selected = if ui.sub == Sub::Numerals {
                &self.style.digits
            } else {
                &self.style.font
            };
            ui.list(c, typeface::names(), selected);
        }
        ui.footer(c, true, "恢复默认");
        if ui.on_page() && ui.notice.is_empty() && self.changed() {
            ui.button(c, Box2(139, 515, 107, 39), "撤销更改", Op::Undo, false);
        }
    }
    fn appearance(&self, ui: &mut Ui, c: &Canvas) {
        let st = self.style.clone();
        let p = theme();
        let bg = if p.dark { p.selected } else { p.strong };
        c.surface(Box2(18, 61, 360, 89), bg, 14);
        for (x, name, data) in [(37, "今日打字", "2,182"), (213, "今日按键", "6,868")] {
            preferences::ink(
                c,
                Box2(x, 68, 145, 27),
                name,
                st.body,
                if p.dark {
                    p.ink
                } else {
                    print::mix(bg, 0xffffff, 0.8)
                },
                DT_LEFT,
                st.bold,
                &st.font,
            );
            preferences::ink(
                c,
                Box2(x, 91, 147, 49),
                data,
                st.numbers,
                if p.dark {
                    if x == 37 {
                        p.strong
                    } else {
                        p.blue
                    }
                } else {
                    0xffffff
                },
                DT_LEFT,
                true,
                &st.digits,
            );
        }
        c.surface(Box2(193, 78, 1, 55), print::mix(bg, 0xffffff, 0.29), 0);
        card(c, 161, 264);
        ui.row(
            c,
            161,
            "界面字体",
            &typeface::display_name(&st.font),
            Op::Font,
        );
        rule(c, 205);
        ui.row(
            c,
            205,
            "数字字体",
            &typeface::display_name(&st.digits),
            Op::NumberFont,
        );
        for (i, (s, v)) in [
            ("正文字号", st.body),
            ("辅助字号", st.secondary),
            ("统计数字", st.numbers),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 249 + i as i32 * 44;
            rule(c, y);
            ui.step(c, y, s, v, i)
        }
        rule(c, 381);
        ui.toggle(c, 381, "文字加粗", st.bold, Op::Bold);
        card(c, 437, 51);
        ui.step(c, 440, "面板缩放", st.percent(), 3);
    }
}
