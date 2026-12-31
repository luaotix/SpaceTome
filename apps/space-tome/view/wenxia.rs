//! One Wenxia label identity and drawer mark for the launcher and clipboard.
//! Badges are keyed by stable label ID. Drawing never reads the profile.
use space_core::snippets::{Badge, STYLE};
use space_platform::gdiplus::Graphics;
use space_storage::config;
use space_theme::{mix, Palette};
use std::{collections::BTreeMap, path::Path};
use windows_sys::Win32::Graphics::GdiPlus as gp;

pub(crate) type Badges = BTreeMap<u32, Badge>;

#[derive(serde::Deserialize)]
struct Style {
    badges: Badges,
}

pub(crate) fn load(root: &Path) -> Badges {
    config::read(&root.join(STYLE))
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<Style>(config::json_bytes(&bytes)).ok())
        .map(|style| style.badges)
        .unwrap_or_default()
}

pub(crate) fn resolve(badges: &Badges, id: u32, index: usize, name: &str) -> Badge {
    badges
        .get(&id)
        .copied()
        .filter(|b| b.valid())
        .unwrap_or_else(|| Badge::automatic(index, name))
}

/// Only invoked on explicit confirmation. Preserve other groups, type sizes,
/// old shortcut settings and unrecognized fields in the shared section.
pub(crate) fn save(root: &Path, id: u32, choice: Option<Badge>) -> Result<Badges, &'static str> {
    const INVALID: &str = "无法读取文匣图标设置，已保留原配置";
    if id == 0 || choice.is_some_and(|b| !b.valid()) {
        return Err("分组或图标无效");
    }
    let path = root.join(STYLE);
    let old = config::read(&path).map_err(|_| INVALID)?;
    let mut data: serde_json::Value = match old.as_deref() {
        Some(bytes) => serde_json::from_slice(config::json_bytes(bytes)).map_err(|_| INVALID)?,
        None => serde_json::json!({"labels": 18, "body": 18, "badges": {}}),
    };
    let values = data
        .get_mut("badges")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or(INVALID)?;
    let key = id.to_string();
    let desired = choice.map(|b| serde_json::json!(b));
    let changed = desired.as_ref() != values.get(&key);
    if let Some(b) = desired {
        values.insert(key, b);
    } else {
        values.remove(&key);
    }
    let bytes = serde_json::to_vec_pretty(&data).map_err(|_| INVALID)?;
    let style: Style = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if changed {
        config::write_checked(&path, &bytes, old.as_deref())
            .map_err(|_| "未能保存分组图标，请重新打开后再试")?;
    }
    Ok(style.badges)
}

pub(crate) fn colors(p: Palette, badge: Badge) -> (u32, u32) {
    let ink = if p.dark {
        mix(badge.ink(), 0xffffff, 0.62)
    } else {
        badge.ink()
    };
    (ink, mix(p.card, ink, if p.dark { 0.17 } else { 0.13 }))
}

// Physical pixels. A contrasting rim separates the small source mark from
// the label tile. Standalone drawer icons have no rim.
pub(crate) fn drawer(g: &Graphics, p: Palette, x: f32, y: f32, radius: f32, rim: Option<u32>) {
    let fill = if p.dark { p.strong } else { p.accent };
    let ink = p.on_accent();
    unsafe {
        let (ctx, brush) = (g.graphics(), g.brush());
        let disk = |r: f32, color: u32| {
            gp::GdipSetSolidFillColor(brush, 0xff000000 | color);
            gp::GdipFillEllipse(ctx, brush, x - r, y - r, 2. * r, 2. * r);
        };
        if let Some(surface) = rim {
            disk(radius + (radius * 0.135).max(1.) * 1.15, surface);
        }
        disk(radius, fill);
        let bar = |color, half: f32, top: f32, bottom: f32| {
            gp::GdipSetSolidFillColor(brush, 0xff000000 | color);
            let w = (radius * half).round();
            gp::GdipFillRectangle(ctx, brush, x - w - 0.5, y + top - 0.5, w * 2., bottom - top);
        };
        let h = (radius * 0.16).max(1.);
        let mid = (radius * 0.30).round();
        let top = (radius * 0.60).round();
        bar(ink, 0.40, -top, -top + h);
        bar(ink, 0.56, -mid, -mid + h);
        bar(ink, 0.68, 0., top);
        bar(fill, 0.18, h, 2. * h);
    }
}
