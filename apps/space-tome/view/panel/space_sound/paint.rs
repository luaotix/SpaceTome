use super::*;
use space_theme::Finish;

pub(super) fn draw(c: &Canvas, v: &View) {
    let skin = crate::view::appearance::colors(space_theme::Module::Sound);
    let st = style();
    let size = st.text_size(11);
    c.block(Box2(0, 0, WIDTH + 1, v.height() + 1), skin.card, 0);
    let divider = v.app_top() - 5;
    if skin.tactile() {
        c.instrument(WIDTH, v.height(), v.app_top() - 5, skin.bar);
        c.finish(Box2(7, divider - 2, WIDTH - 14, 5), Finish::Brass, 2);
        c.screws(WIDTH, divider);
    } else if skin.continuous() {
        c.glaze(Box2(0, 0, WIDTH + 1, v.height() + 1), skin, 0);
        c.block(Box2(12, divider, WIDTH - 24, 1), skin.line, 0);
    } else {
        c.block(Box2(0, 0, WIDTH + 1, v.app_top() - 4), skin.even, 0);
        c.block(Box2(0, divider, WIDTH + 1, 1), skin.line, 0);
    }
    let paged = v.apps() > CAP;
    let end = v.title_end();
    let context = if v.failed {
        "音量更改未完全生效"
    } else if v.waiting {
        "正在连接…"
    } else if v.rows.is_empty() {
        "未连接播放设备"
    } else if let Some(i) = v.selected().filter(|i| *i != 0) {
        &v.rows[i].label
    } else {
        "SpaceSound"
    };
    let toggle = v.hover == Some(Hit::Device);
    if toggle {
        c.surface(Box2(6, 3, end - 7, 24), skin.selected, 6);
    }
    preferences::ink(
        c,
        Box2(12, 1, 36, 28),
        "混音",
        st.text_size(13),
        skin.ink,
        DT_LEFT,
        true,
        &st.font,
    );
    let left = if v.pinned {
        pin(c, skin, 55, 15, 0.8, true, false);
        68
    } else {
        49
    };
    preferences::ink(
        c,
        Box2(left, 2, end - left - 25, 27),
        context,
        size,
        if v.failed {
            skin.danger(0xa34824)
        } else {
            skin.soft
        },
        DT_LEFT,
        false,
        if context == "SpaceSound" {
            "Segoe UI"
        } else {
            &st.font
        },
    );
    if !v.rows.is_empty() {
        preferences::ink(
            c,
            Box2(end - 24, 2, 20, 27),
            if v.expanded { "\u{e70e}" } else { "\u{e70d}" },
            10,
            skin.strong,
            DT_CENTER,
            false,
            "Segoe MDL2 Assets",
        );
        if v.expanded {
            preferences::ink(
                c,
                Box2(13, 29, WIDTH - 26, DETAIL),
                &v.rows[0].label,
                12,
                skin.soft,
                DT_LEFT,
                false,
                &st.font,
            );
        }
    }
    let button = |area: Box2, action: Hit, symbol: &str, enabled: bool| {
        let active = enabled && v.hover == Some(action);
        if skin.tactile() {
            c.keycap(
                Box2(area.0 + (area.2 - 22) / 2, 4, 22, 22),
                if active { Finish::Mint } else { Finish::Ivory },
                6,
            );
        } else if active {
            c.surface(Box2(area.0 + (area.2 - 22) / 2, 5, 22, 22), skin.line, 6);
        }
        preferences::ink(
            c,
            area,
            symbol,
            11,
            if enabled { skin.soft } else { skin.rim },
            DT_CENTER,
            false,
            "Segoe MDL2 Assets",
        );
    };
    if paged {
        button(PREV, Hit::Prev, "\u{e76b}", v.first > 0);
        button(NEXT, Hit::Next, "\u{e76c}", v.first + CAP < v.apps());
        preferences::ink(
            c,
            Box2(197, 2, 29, 28),
            &format!("{}/{}", v.first / CAP + 1, v.apps().div_ceil(CAP)),
            st.text_size(11),
            skin.soft,
            DT_CENTER,
            false,
            &st.digits,
        );
    }
    button(CLOSE, Hit::Close, "\u{e711}", true);
    if !v.rows.is_empty() {
        draw_row(c, v, 0, &st);
    }
    if v.rows.len() <= 1 {
        let message = if !v.rows.is_empty() {
            "暂无使用此设备的应用"
        } else if v.worker.is_none() {
            "当前环境无法使用音频控制"
        } else {
            "连接后会自动显示音量"
        };
        preferences::ink(
            c,
            Box2(8, v.app_top(), WIDTH - 16, STEP),
            message,
            12,
            skin.soft,
            DT_CENTER,
            false,
            &st.font,
        );
    } else {
        for i in 0..v.count() {
            draw_row(c, v, v.first + i + 1, &st);
        }
    }
}
fn draw_row(c: &Canvas, v: &View, i: usize, st: &Style) {
    let skin = crate::view::appearance::colors(space_theme::Module::Sound);
    let row = &v.rows[i];
    let master = row.master();
    let y = v.row_top(i);
    let cy = y + STEP / 2;
    let level = row.level;
    let active = v.selected() == Some(i);
    if skin.tactile() {
        let face = Box2(7, y + 1, WIDTH - 14, STEP - 2);
        c.plate(
            face,
            if active {
                skin.selected
            } else if master {
                0xf8dfab
            } else {
                skin.card
            },
            0xe5c898,
            5,
        );
        let button = Box2(10, cy - 12, 24, 24);
        if level.muted {
            c.finish(button, Finish::Amber, 6);
        } else {
            c.keycap(button, if master { Finish::Mint } else { Finish::Ivory }, 6);
        }
        c.finish(
            Box2(TRACK - 5, cy - 4, END - TRACK + 10, 9),
            Finish::Inset,
            4,
        );
        for tick in 0..=20 {
            let length = if tick % 5 == 0 { 6 } else { 3 };
            c.surface(
                Box2(
                    TRACK + (END - TRACK) * tick / 20,
                    cy - 6 - length,
                    1,
                    length,
                ),
                0x896e54,
                0,
            );
        }
        c.surface(Box2(TRACK - 2, cy + 8, END - TRACK + 5, 6), 0x483924, 2);
        for x in (0..END - TRACK).step_by(5) {
            c.block(Box2(TRACK + x, cy + 9, 4, 3), 0x786548, 0);
        }
    } else if active {
        c.surface(
            Box2(5, y + 1, WIDTH - 10, STEP - 2),
            if master { skin.selected } else { skin.hover },
            7,
        );
    }
    let tone = if level.muted {
        skin.muted()
    } else if active || master {
        skin.strong
    } else {
        skin.accent
    };
    let icon = Box2(12, cy - 10, 20, 20);
    if master || row.system {
        let (symbol, color) = if row.system {
            ("\u{e977}", skin.strong) // Desktop PC
        } else if level.muted {
            ("\u{e74f}", skin.warning(0xb65a32))
        } else {
            ("\u{e767}", skin.strong)
        };
        preferences::ink(
            c,
            icon,
            symbol,
            18,
            color,
            DT_CENTER,
            false,
            "Segoe MDL2 Assets",
        );
    } else if let Some(image) = &row.icon {
        let r = Box2(13, cy - 9, 18, 18).rect(c.s);
        // Avoid nearest-neighbour upscaling a standard large icon by a few pixels.
        let size = match r.right - r.left {
            32..=36 => 32,
            n => n,
        };
        unsafe {
            DrawIconEx(
                c.dc,
                (r.left + r.right - size) / 2,
                (r.top + r.bottom - size) / 2,
                image.raw(),
                size,
                size,
                0,
                0,
                DI_NORMAL,
            );
        }
    } else {
        c.surface(Box2(13, cy - 9, 18, 18), skin.selected, 5);
        let ch = row
            .label
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        preferences::ink(c, icon, &ch, 12, skin.strong, DT_CENTER, true, &st.font);
    }
    if level.muted && !master {
        let badge = Box2(22, cy, 12, 12);
        c.surface(badge, skin.danger(0xb35b38), 6);
        preferences::ink(
            c,
            badge,
            "\u{e711}",
            7,
            skin.on_accent(),
            DT_CENTER,
            false,
            "Segoe MDL2 Assets",
        );
    }
    let len = |p: u8| ((END - TRACK) * i32::from(p) + 50) / 100;
    let fill = len(level.percent);
    let track = |length: i32, color| {
        if length > 0 {
            c.surface(Box2(TRACK, cy - 1, length, 2), color, 1);
        }
    };
    track(
        END - TRACK,
        if master || skin.continuous() {
            skin.rim
        } else {
            skin.line
        },
    );
    track(fill, tone);
    // Leave the setting and thumb readable even when a quiet signal
    // travels farther than the user's volume setting.
    let peak = len(v.meters[i]);
    for x in (0..peak).step_by(5) {
        let color = if skin.tactile() {
            if x < 122 {
                0x59e2ad
            } else if x < 158 {
                0xffcf63
            } else {
                0xff7954
            }
        } else if x < 122 {
            skin.active()
        } else if x < 158 {
            skin.meter_mid()
        } else {
            skin.warning(0xd89226)
        };
        c.block(Box2(TRACK + x, cy + 9, (peak - x).min(4), 3), color, 0);
    }
    let (w, h) = if active {
        (8, 16)
    } else if master {
        (6, 16)
    } else {
        (6, 14)
    };
    if skin.tactile() {
        let center = TRACK + fill;
        c.keycap(
            Box2(center - 7, cy - 11, 14, 18),
            if master {
                Finish::Coral
            } else if active {
                Finish::Amber
            } else {
                Finish::Ivory
            },
            4,
        );
        for dx in [-4, 0, 4] {
            c.surface(
                Box2(center + dx, cy - 7, 1, 10),
                if dx == 0 { 0x482f23 } else { 0xb98d62 },
                0,
            );
        }
    } else {
        c.surface(Box2(TRACK + fill - w / 2, cy - h / 2, w, h), tone, w / 2);
    }
    preferences::ink(
        c,
        Box2(237, y, 31, STEP),
        &level.percent.to_string(),
        if master { st.numbers } else { st.text_size(12) },
        if level.muted {
            skin.danger(0x96543b)
        } else {
            skin.ink
        },
        DT_RIGHT,
        master,
        &st.digits,
    );
}
