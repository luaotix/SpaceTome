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
                let v = match i {
                    0 => &mut self.style.body,
                    1 => &mut self.style.secondary,
                    2 => &mut self.style.numbers,
                    _ => return false,
                };
                let (min, max) = preferences::SIZES[i];
                *v = (*v + delta).clamp(min, max);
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
        // Preview all three independent roles, on their real reading surface.
        c.plate(Box2(18, 61, 360, 89), p.paper, p.rim, 14);
        preferences::ink(
            c,
            Box2(36, 67, 170, 40),
            "今日概览",
            st.body,
            p.ink,
            DT_LEFT,
            st.bold,
            &st.font,
        );
        preferences::ink(
            c,
            Box2(36, 108, 170, 35),
            "按键次数",
            st.secondary,
            p.soft,
            DT_LEFT,
            st.bold,
            &st.font,
        );
        c.surface(Box2(210, 80, 1, 51), p.line, 0);
        preferences::ink(
            c,
            Box2(221, 78, 143, 54),
            "6,868",
            st.numbers,
            p.strong,
            DT_CENTER,
            true,
            &st.digits,
        );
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
            ui.step(c, y, s, v, i, Some(preferences::SIZES[i]))
        }
        rule(c, 381);
        ui.toggle(c, 381, "文字加粗", st.bold, Op::Bold);
        card(c, 437, 51);
        ui.step(
            c,
            440,
            "面板缩放",
            st.percent(),
            3,
            Some(preferences::SIZES[3]),
        );
    }
}
