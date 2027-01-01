//! Paint into a single offscreen frame, using cached list geometry.
use super::*;

impl View {
    pub(super) unsafe fn paint(&mut self, target: HDC, frame: RECT) {
        let (w, h) = (frame.right, frame.bottom);
        let Some(buf) = Layer::new(target, w, h) else {
            return;
        };
        let dc = buf.raw();
        // On the reading page only the rail can register a moving strip.
        // Editing and custom stationery never enter the motion cache.
        let glaze = skin::controls().and_then(|p| p.surface(h * 96 / self.dpi));
        let motion = (self.h != 0 && WindowFromDC(target) == self.h).then(|| {
            let level = if (self.settings || glaze.and_then(|mesh| mesh.2).is_some())
                && self.tag_edit.is_none()
                && self.edit.is_none()
            {
                skin::motion()
            } else {
                0
            };
            space_platform::gdi::motion::Frame::begin(self.h, dc, frame, level)
        });
        SetBkMode(dc, TRANSPARENT as _);
        let dpi = self.dpi;
        let s = |n: i32| (n * dpi + 48) / 96;
        let u = dpi as f32 / 96.;
        let (side, bar) = (s(self.sidebar(w)), s(64));
        let paper = self.paper();
        let accent = skin::controls().map_or_else(|| self.ink(self.tab), |p| p.strong);
        let rail =
            skin::controls().map_or_else(|| canvas::blend(paper, 0xffffff, 0.51), |p| p.card);
        let page_edge =
            skin::reading().map_or_else(|| canvas::blend(paper, 0x60798a, 0.24), |p| p.rim);
        let edge = skin::controls().map_or(page_edge, |p| p.rim);
        let page_base =
            skin::reading().map_or_else(|| canvas::blend(paper, 0xffffff, 0.66), |p| p.card);
        let base = skin::controls().map_or(page_base, |p| p.bar);
        let shadow = canvas::blend(paper, 0x334d56, 0.095);
        let Some(v) = Vector::new(dc) else { return };
        let round = |r, c| v.rounded(r, 8. * u, c, None);
        let marker = |a: i32, b: i32, y: i32| {
            fill(dc, area(a, y - s(1), b, y + s(1)), accent);
            for x in [a, b] {
                v.rounded(
                    area(x - s(3), y - s(3), x + s(3), y + s(3)),
                    3. * u,
                    accent,
                    None,
                );
            }
        };
        let grip = |left: i32, mid: i32, color| {
            for x in [left, left + s(5)] {
                for dy in [0, 5, 10] {
                    let top = mid - s(6) + s(dy);
                    v.rounded(area(x, top, x + s(2), top + s(2)), u, color, None);
                }
            }
        };
        let (ui, small, ico, body) = (
            self.fonts.label.raw(),
            self.fonts.small.raw(),
            self.fonts.icon.raw(),
            self.fonts.ui.raw(),
        );
        let line = |r: RECT, t: &str, f, c| {
            words(
                dc,
                f,
                r,
                t,
                c,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            )
        };
        let icon = |r, t, c| center(dc, ico, r, t, c);
        // Tag swatches belong to the user. Provide a light backing for the
        // original glyph on dark surfaces, never recolor its stored swatch.
        let badge = |r: RECT, label: &str, color, theme: Option<space_theme::Palette>| {
            if let Some(p) = theme.filter(|p| p.dark) {
                let x = (r.left + r.right) / 2;
                let y = (r.top + r.bottom) / 2;
                let a = s(15);
                v.rounded(area(x - a, y - a, x + a, y + a), 8. * u, p.ink, None);
            }
            center(dc, ico, r, label, color);
        };
        let dark = skin::controls().is_some_and(|p| p.dark);
        self.zones.clear();
        canvas::background(dc, frame, paper, 0, 0);
        fill(dc, area(0, 0, w, bar), base);
        let whole = skin::reading().is_some_and(|p| p.continuous());
        if let Some(mut colors) = glaze {
            if !self.settings {
                colors.2 = None;
            }
            // The title, rail, settings and editor frame share the same light.
            // Under controls-only policy the reading pane isn't painted over.
            if whole || self.settings || self.edit.is_some() {
                space_platform::gdi::gradient(dc, frame, colors, 0);
            } else {
                space_platform::gdi::gradient_region(dc, frame, area(0, 0, w, bar), colors);
                space_platform::gdi::gradient_region(dc, frame, area(0, bar, side, h), colors);
            }
            if let Some(style) = glaze.filter(|_| !self.settings) {
                space_platform::gdi::control_band(dc, area(0, bar, side, h), style);
            }
        }
        fill(dc, area(0, bar - 1, w, bar), edge);
        let logo = area(s(21), s(17), s(51), s(47));
        round(logo, accent);
        // A small drawer with two slips of paper.
        let stroke = |x: f32, y: f32, x2: f32, y2: f32| {
            v.line(x * u, y * u, x2 * u, y2 * u, 1.5 * u, skin::ui().on)
        };
        stroke(30., 25., 42., 25.);
        stroke(28., 28.5, 44., 28.5);
        v.rounded(
            area(s(27), s(31), s(45), s(40)),
            2. * u,
            skin::ui().on,
            None,
        );
        v.line(34. * u, 33.5 * u, 38. * u, 33.5 * u, 1.6 * u, accent);
        line(
            area(s(62), 0, side, bar),
            "文匣",
            self.fonts.title.raw(),
            skin::ui().text,
        );
        if let Some((id, draft)) = &self.edit {
            v.rounded(
                area(s(13), bar + s(10), w - s(13), h - s(76)),
                11. * u,
                base,
                Some(edge),
            );
            v.rounded(
                area(s(22), bar + s(17), w - s(22), h - s(85)),
                6. * u,
                paper,
                None,
            );
            line(
                area(s(156), 0, w - s(190), bar),
                if *id == NONE {
                    "新增短语"
                } else {
                    "编辑短语"
                },
                ui,
                skin::ui().ink,
            );
            for (i, (op, label)) in [(Hit::Save, "保存"), (Hit::Cancel, "取消")]
                .into_iter()
                .enumerate()
            {
                let x = w - s(96 + 82 * i as i32);
                let r = area(x, s(9), x + s(74), s(55));
                self.zones.push((r, op));
                if op == Hit::Save {
                    round(
                        r,
                        if self.hot == op {
                            skin::controls().map_or(0x195456, |p| p.accent)
                        } else {
                            skin::controls().map_or(ACCENT, |p| p.strong)
                        },
                    );
                } else {
                    v.rounded(
                        r,
                        8. * u,
                        if self.hot == op {
                            skin::ui().selected
                        } else {
                            base
                        },
                        Some(edge),
                    );
                }
                center(
                    dc,
                    self.fonts.hint.raw(),
                    r,
                    label,
                    if i == 0 {
                        skin::ui().on
                    } else {
                        skin::ui().ink
                    },
                );
            }
            let mut x = s(22);
            let y = h - s(66);
            if skin::controls().is_some() && glaze.is_none() {
                fill(dc, area(0, h - s(76), w, h), base);
            }
            let star = area(x, y, x + s(40), y + s(48));
            self.zones.push((star, Hit::Star));
            icon(
                star,
                if draft.star { "\u{e735}" } else { "\u{e734}" },
                if draft.star {
                    skin::controls().map_or(0xb37b35, |p| p.warning(0xb37b35))
                } else {
                    skin::ui().ink
                },
            );
            x += s(48);
            for (i, t) in self.lib.tags.iter().enumerate().skip(self.side as usize) {
                let width = (chrome::measure(dc, ui, t).cx + s(28)).min(s(140));
                if x + width > w - s(15) {
                    break;
                }
                let r = area(x, y, x + width, y + s(48));
                self.zones.push((r, Hit::Toggle(i)));
                let on = draft.tags.contains(t);
                let color = self.ink(i + 3);
                let tint = if on {
                    0.12
                } else if self.hot == Hit::Toggle(i) {
                    0.06
                } else {
                    0.0
                };
                v.rounded(
                    area(x, y + s(3), x + width, y + s(45)),
                    9. * u,
                    if dark && on {
                        skin::ui().selected
                    } else {
                        canvas::blend(base, color, tint)
                    },
                    Some(if on && dark {
                        skin::ui().accent
                    } else if on {
                        color
                    } else {
                        edge
                    }),
                );
                center(
                    dc,
                    ui,
                    r,
                    t,
                    if on && dark {
                        skin::ui().ink
                    } else if on {
                        color
                    } else {
                        skin::ui().muted
                    },
                );
                x += width + s(8)
            }
        } else {
            let customizing = self.settings || self.tag_edit.is_some();
            if !customizing {
                let search = area(side + s(13), s(7), w - s(182), s(57));
                v.rounded(
                    search,
                    10. * u,
                    skin::controls().map_or(paper, |p| p.field),
                    Some(edge),
                );
                if self.search == 0 {
                    line(
                        area(side + s(57), search.top, search.right, search.bottom),
                        &format!(
                            "搜索{}",
                            if self.tab == 0 {
                                "全部短语"
                            } else {
                                self.current()
                            }
                        ),
                        self.fonts.search.raw(),
                        skin::ui().muted,
                    );
                }
                icon(
                    area(side + s(17), s(7), side + s(55), s(57)),
                    "\u{e721}",
                    skin::ui().muted,
                );
                if !self.query.is_empty() {
                    let r = area(search.right - s(34), s(14), search.right, s(50));
                    self.zones.push((r, Hit::Clear));
                    v.glyph(r, u * 0.82, Glyph::Close, skin::ui().muted, false);
                }
                for (i, (op, g)) in [
                    (Hit::Close, Glyph::Close),
                    (Hit::Pin, Glyph::Pin),
                    (Hit::Settings, Glyph::Background),
                    (Hit::New, Glyph::Plus),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = w - s(46 + i as i32 * 41);
                    let r = area(x, s(14), x + s(36), s(50));
                    self.zones.push((r, op));
                    let on = op == Hit::Pin && self.pinned;
                    if op == Hit::New {
                        round(
                            r,
                            if self.hot == op {
                                canvas::blend(accent, skin::ui().text, 0.20)
                            } else {
                                accent
                            },
                        );
                    } else if self.hot == op || on {
                        round(
                            r,
                            if op == Hit::Close {
                                skin::controls().map_or(0xf3d8d6, |p| p.danger_fill())
                            } else {
                                skin::ui().selected
                            },
                        );
                    }
                    if op == Hit::Settings {
                        icon(r, "\u{e713}", skin::ui().ink);
                        continue;
                    }
                    v.glyph(
                        r,
                        1.28 * u,
                        g,
                        if op == Hit::New {
                            skin::ui().on
                        } else if on {
                            accent
                        } else {
                            skin::ui().ink
                        },
                        on,
                    );
                }
            }
            if glaze.is_none() {
                fill(dc, area(0, bar, side, h), rail);
            }
            let capacity = self.tag_capacity_at(h);
            let extra = i32::from(
                self.tag_edit
                    .is_some_and(|t| t.index == self.lib.tags.len()),
            );
            let side_max = (self.lib.tags.len() as i32 + extra - capacity).max(0);
            self.side = self.side.min(side_max);
            fill(dc, area(side - 1, bar, side, h), edge);
            let mut y = bar + s(13);
            for (i, t) in SYSTEM
                .iter()
                .copied()
                .chain(self.lib.tags.iter().map(String::as_str))
                .chain(
                    self.tag_edit
                        .filter(|t| t.index == self.lib.tags.len())
                        .map(|_| ""),
                )
                .enumerate()
            {
                if i == 3 {
                    y += s(11);
                    fill(dc, area(s(21), y, side - s(21), y + 1), edge);
                    y += s(14);
                }
                if i >= 3 && i < 3 + self.side as usize {
                    continue;
                }
                if y + s(49) > h - s(58) {
                    break;
                }
                let r = area(s(11), y, side - s(11), y + s(49));
                let op = Hit::Tag(i);
                self.zones.push((r, op));
                let active = i == self.tab;
                let color = if i < 3 {
                    skin::controls().map_or_else(
                        || self.ink(i),
                        |p| [p.strong, p.warning(0x925412), p.blue][i],
                    )
                } else {
                    self.ink(i)
                };
                if self.tag_edit.is_some_and(|t| t.index + 3 == i) {
                    v.rounded(
                        r,
                        8. * u,
                        skin::controls().map_or(0xffffff, |p| p.field),
                        Some(color),
                    );
                    icon(
                        area(s(14), y, s(52), r.bottom),
                        self.badge(i - 3).glyph(),
                        color,
                    );
                    if self.name_box == 0 {
                        line(area(s(52), y, r.right, r.bottom), t, ui, skin::ui().ink);
                    }
                    y += s(ROW_STEP);
                    continue;
                }
                let c = if dark && i >= SYSTEM.len() {
                    skin::ui().accent
                } else {
                    color
                };
                let moving = self.moving_item() == Some(op);
                if moving {
                    v.rounded(r, 9. * u, canvas::blend(rail, color, 0.14), Some(color));
                } else if active || self.hot == op {
                    v.rounded(
                        r,
                        9. * u,
                        canvas::blend(rail, color, if active { 0.105 } else { 0.05 }),
                        active.then(|| canvas::blend(rail, color, 0.23)),
                    );
                }
                if i >= SYSTEM.len()
                    && self.lib.tags.len() > 1
                    && self.tag_edit.is_none()
                    && (moving || self.hot == op)
                {
                    grip(s(14), (y + r.bottom) / 2, c);
                }
                let a = area(s(14), y, s(54), r.bottom);
                if i < 3 {
                    icon(a, ["\u{e80a}", "\u{e734}", "\u{e8ec}"][i], c);
                } else {
                    badge(a, self.badge(i - 3).glyph(), color, skin::controls());
                }
                line(
                    area(s(55), y, side - s(42), r.bottom),
                    t,
                    ui,
                    if active { c } else { skin::ui().ink },
                );
                let count = self.cache.count(&self.lib, i);
                words(
                    dc,
                    small,
                    area(side - s(45), y, side - s(20), r.bottom),
                    &space_core::grouped(count),
                    c,
                    DT_RIGHT | DT_SINGLELINE | DT_VCENTER,
                );
                y += s(ROW_STEP);
            }
            if let (Some(Hit::Tag(_)), Some((_, top))) =
                (self.moving_item(), self.drop_target(frame))
            {
                marker(s(14), side - s(16), top);
            }
            let r = area(s(11), h - s(52), side - s(11), h - s(12));
            self.zones.push((r, Hit::AddTag));
            v.rounded(
                r,
                8. * u,
                if self.hot == Hit::AddTag {
                    canvas::blend(rail, skin::controls().map_or(ACCENT, |p| p.strong), 0.10)
                } else {
                    base
                },
                Some(edge),
            );
            v.glyph(
                area(s(15), r.top, s(51), r.bottom),
                u * 0.92,
                Glyph::Plus,
                skin::ui().muted,
                false,
            );
            line(
                area(s(53), r.top, r.right, r.bottom),
                "新建标签",
                ui,
                skin::ui().muted,
            );
            let bar = if customizing {
                self.strip(dc, &v, frame, bar)
            } else {
                bar
            };
            if self.settings {
                if glaze.is_none() {
                    v.rounded(
                        area(side + s(14), bar + s(10), w - s(16), h - s(12)),
                        11. * u,
                        base,
                        Some(edge),
                    );
                }
                self.help_list(dc, &v, w, h - s(20), bar + s(12))
            } else {
                let base = page_base;
                let edge = page_edge;
                let accent = skin::reading().map_or_else(|| self.ink(self.tab), |p| p.strong);
                if self.visible().is_empty() {
                    center(
                        dc,
                        ui,
                        area(side, bar, w, h),
                        if !self.query.is_empty() {
                            "没有匹配的短语"
                        } else {
                            "这里还没有短语，点右上角 ＋ 新增"
                        },
                        skin::page().muted,
                    );
                }
                let sortable = !customizing && self.visible().len() > 1;
                let text_x = side + if sortable { s(43) } else { s(28) };
                let width = w - s(53) - text_x;
                self.measure_rows(dc, width, body);
                let Some(rows) = self.cache.rows.as_ref() else {
                    return;
                };
                if let Some(&(_, total, ht, _)) = rows.entries.get(self.selected) {
                    self.scroll = self
                        .scroll
                        .min(total - s(6))
                        .max((total + ht + s(4) - (h - bar)).min(total))
                        .max(0);
                }
                self.max = (rows.total + s(8) - h + bar).max(0);
                self.scroll = self.scroll.clamp(0, self.max);
                let saved = SaveDC(dc);
                IntersectClipRect(dc, side, bar, w, h);
                let first = rows
                    .entries
                    .partition_point(|&(_, start, ht, _)| start + ht <= self.scroll);
                for (k, &(id, start, ht, long)) in rows.entries.iter().enumerate().skip(first) {
                    let y = bar + start - self.scroll;
                    if y >= h {
                        break;
                    }
                    let op = Hit::Row(id);
                    let r = area(side + s(14), y + s(5), w - s(16), y + ht - s(5));
                    self.zones
                        .push((area(r.left, r.top.max(bar), r.right, r.bottom), op));
                    let active = !customizing && (self.hot == op || self.selected == k);
                    let e = &self.lib.rows[id];
                    let primary = e
                        .tags
                        .first()
                        .and_then(|name| self.lib.resolve(name))
                        .filter(|&tab| tab >= 3);
                    let color = if self.tab < 3 {
                        primary.map_or(accent, |tab| self.ink(tab))
                    } else {
                        accent
                    };
                    let moving = self.moving_item() == Some(op);
                    let tint = if moving {
                        0.14
                    } else if self.copied == id {
                        0.12
                    } else if active {
                        0.055
                    } else {
                        0.0
                    };
                    let outline = if moving {
                        color
                    } else if active || self.copied == id {
                        canvas::blend(base, color, 0.40)
                    } else {
                        edge
                    };
                    if whole && tint == 0.0 {
                        if k > 0 {
                            fill(
                                dc,
                                area(r.left + s(10), y, r.right - s(10), y + 1),
                                skin::page().line,
                            );
                        }
                    } else {
                        if !whole {
                            let offset = if active || moving { s(3) } else { s(2) };
                            v.rounded(
                                area(r.left, r.top + offset, r.right, r.bottom + offset),
                                10. * u,
                                shadow,
                                None,
                            );
                        }
                        v.rounded(r, 10. * u, canvas::blend(base, color, tint), Some(outline));
                    }
                    if sortable {
                        let tint = if moving || active {
                            color
                        } else {
                            canvas::blend(base, skin::page().ink, 0.39)
                        };
                        grip(side + s(24), y + ht / 2, tint);
                    }
                    words(
                        dc,
                        body,
                        area(text_x, y + s(20), w - s(53), y + ht - s(17)),
                        list::preview(&e.text),
                        skin::page().text,
                        DT_WORDBREAK | DT_EDITCONTROL | DT_EXPANDTABS | DT_END_ELLIPSIS,
                    );
                    let action = area(w - s(53), y + s(15), w - s(17), y + s(61));
                    if self.copied == id {
                        v.glyph(
                            action,
                            u,
                            Glyph::Check,
                            skin::reading().map_or(ACCENT, |p| p.strong),
                            true,
                        )
                    } else if active {
                        icon(
                            action,
                            "\u{e8c8}",
                            skin::reading().map_or(ACCENT, |p| p.strong),
                        )
                    } else if e.star {
                        icon(action, "\u{e735}", 0xba8d51)
                    } else if long {
                        icon(action, "\u{e712}", skin::page().muted)
                    } else if self.tab < 3 {
                        if let Some(tab) = primary {
                            badge(
                                action,
                                self.badge(tab - 3).glyph(),
                                if skin::reading().is_some() {
                                    color
                                } else {
                                    canvas::blend(color, 0xffffff, 0.16)
                                },
                                skin::reading(),
                            )
                        }
                    }
                }
                if let (Some(Hit::Row(_)), Some((_, top))) =
                    (self.moving_item(), self.drop_target(frame))
                {
                    marker(
                        side + s(17),
                        w - s(19),
                        top.clamp(bar + s(4), (h - s(4)).max(bar + s(4))),
                    );
                }
                RestoreDC(dc, saved);
                if self.tag_edit.is_none() {
                    self.paint_bar(
                        &v,
                        1,
                        area(w - s(15), bar + s(7), w - s(3), h - s(7)),
                        h - bar,
                        self.max,
                        self.scroll,
                    );
                }
            }
            if self.tag_edit.is_none() {
                self.paint_bar(
                    &v,
                    0,
                    area(side - s(18), self.first_tag_y(), side - s(6), h - s(57)),
                    capacity,
                    side_max,
                    self.side,
                );
                self.zones
                    .push((area(side - s(5), bar, side + s(6), h), Hit::Split));
                if self.hot == Hit::Split || self.flow.split.is_some() {
                    fill(dc, area(side - 1, bar, side + 1, h), skin::ui().blue);
                }
            }
        }
        if self.edit.is_some() {
            let page =
                (client(self.editor).bottom / chrome::measure(dc, body, "国").cy.max(1)).max(1);
            let pos = SendMessageW(self.editor, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
            let lines = SendMessageW(
                self.editor,
                windows_sys::Win32::UI::Controls::EM_GETLINECOUNT,
                0,
                0,
            ) as i32;
            self.paint_bar(
                &v,
                2,
                area(w - s(25), s(86), w - s(8), h - s(90)),
                page,
                lines - page,
                pos,
            );
        }
        v.outline(frame, 1., chrome::LINE);
        drop(v);
        drop(motion);
        BitBlt(target, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    }
}
