//! Menus replace all underlying hit targets, including the title bar.
use super::*;
impl<S: Surface> PageLayout<'_, S> {
    pub(super) fn menu(&mut self, app: &View<'_>, kind: Tools, x: i32, y: i32) {
        let u = app.state;
        let l = app.lib;
        let mut items: Vec<(String, Act)> = match kind {
            Tools::Themes => std::iter::once((
                format!("{} 跟随 SpaceTome", if u.inherit { "✓" } else { "　" }),
                Theme(None),
            ))
            .chain(
                THEMES
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.available)
                    .map(|(i, t)| {
                        (
                            format!(
                                "{} {}",
                                if !u.inherit && u.theme == i {
                                    "✓"
                                } else {
                                    "　"
                                },
                                t.name
                            ),
                            Theme(Some(i)),
                        )
                    }),
            )
            .collect(),
            Tools::Plan(j) => vec![
                (
                    format!("{} 恢复成功后自动退出", if u.exit { "✓" } else { "　" }),
                    ExitAfter,
                ),
                ("重命名".into(), Name(Naming::Plan(j))),
                ("移至分组   ›".into(), Menu(Tools::Move(j))),
                ("删除方案".into(), Delete(j)),
            ],
            Tools::Group(j) => vec![
                ("组内新建".into(), Name(Naming::New(Some(j)))),
                ("重命名".into(), Name(Naming::Group(j))),
                ("解散组并保留方案".into(), Dissolve(j)),
            ],
            Tools::Entry(j) => {
                let p = &l.items[u.index];
                vec![
                    ("尺寸与贴边".into(), Edit(j)),
                    ("重新记录".into(), Add(Some(j))),
                    (
                        (if p.entries[j].id == p.front {
                            "取消前置"
                        } else {
                            "恢复后前置"
                        })
                        .into(),
                        Front(j),
                    ),
                    ("移除窗口".into(), Remove(j)),
                ]
            }
            Tools::Move(j) => l
                .groups
                .iter()
                .enumerate()
                .map(|(g, s)| (s.name.clone(), Move(j, Some(g))))
                .collect(),
        };
        if let Tools::Move(j) = kind {
            items.push(("移出分组".into(), Move(j, None)))
        }
        let menu = self.layout.viewport.menu(x, y, items.len());
        let (x, y, height) = (menu.x, menu.y, menu.h);
        self.layout.hits.clear();
        self.hit(r(0, 0, self.w, self.h), Blank);
        self.floating(menu, self.p.settings, 7);
        let start = self.begin(
            2,
            r(x + 4, y + 5, 181, height - 10),
            items.len() as i32 * 34,
            None,
        );
        for (j, (t, a)) in items.into_iter().enumerate() {
            let b = r(x + 5, start + j as i32 * 34, 172, 33);
            if b.contains(self.pt.0, self.pt.1) {
                self.out.tile(b, self.p.selected, self.p.selected, 4)
            }
            self.text(
                r(b.x + 11, b.y, b.w - 14, b.h),
                &t,
                if matches!(a, Remove(_) | Delete(_)) {
                    if self.p.dark {
                        0xffadb5
                    } else {
                        0xa64451
                    }
                } else {
                    self.p.ink
                },
            );
            self.hit(b, a)
        }
        self.end(2)
    }
}
