//! Project recorded monitors and windows onto a single logical grid.
use super::R;
use space_layout_core::model::{Bounds, Scheme};

pub(crate) fn screen_pairs(saved: &str) -> Vec<(Bounds, Bounds)> {
    saved
        .split(';')
        .filter_map(|part| {
            let (_, coords) = part.rsplit_once(':')?;
            let values = coords
                .split(',')
                .map(str::parse::<i32>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            let rect = |v: &[i32]| {
                let b = Bounds {
                    x: v[0],
                    y: v[1],
                    w: v[2].checked_sub(v[0])?,
                    h: v[3].checked_sub(v[1])?,
                };
                b.valid().then_some(b)
            };
            if values.len() != 8 {
                return None;
            }
            let full = rect(&values)?;
            let work = rect(&values[4..])?;
            (work.x >= full.x
                && work.y >= full.y
                && work.x + work.w <= full.x + full.w
                && work.y + work.h <= full.y + full.h)
                .then_some((full, work))
        })
        .collect()
}
pub(crate) fn screens_fallback(s: &Scheme) -> Vec<Bounds> {
    s.entries.iter().map(|e| e.bounds).collect()
}

pub(crate) struct Map {
    pub ratio: f64,
    pub screens: Vec<R>,
    pub windows: Vec<(usize, R)>,
}

pub(crate) fn project(p: &Scheme, screens: &[Bounds], area: R, sel: Option<usize>) -> Map {
    let mut map = Map {
        ratio: 1.,
        screens: vec![],
        windows: vec![],
    };
    let Some(x) = screens.iter().map(|b| b.x).min() else {
        return map;
    };
    let y = screens.iter().map(|b| b.y).min().unwrap();
    let w = screens
        .iter()
        .map(|b| b.x as f64 + b.w as f64 - x as f64)
        .fold(1., f64::max);
    let h = screens
        .iter()
        .map(|b| b.y as f64 + b.h as f64 - y as f64)
        .fold(1., f64::max);
    let ratio = (area.w.max(1) as f64 / w).min(area.h.max(1) as f64 / h);
    map.ratio = ratio;
    let ox = area.x as f64 + (area.w as f64 - w * ratio) / 2.;
    let oy = area.y as f64 + (area.h as f64 - h * ratio) / 2.;
    let project = |b: Bounds| {
        let l = ox + (b.x as f64 - x as f64) * ratio;
        let t = oy + (b.y as f64 - y as f64) * ratio;
        let left = (l.round() as i32).clamp(area.x, area.x + area.w.max(0));
        let top = (t.round() as i32).clamp(area.y, area.y + area.h.max(0));
        let right = ((l + b.w as f64 * ratio).round() as i32).clamp(left, area.x + area.w.max(0));
        let bottom = ((t + b.h as f64 * ratio).round() as i32).clamp(top, area.y + area.h.max(0));
        R::new(left, top, right - left, bottom - top)
    };
    map.screens = screens.iter().copied().map(project).collect();
    for (i, e) in p.entries.iter().enumerate() {
        let r = project(e.bounds);
        if r.w > 0 && r.h > 0 {
            map.windows.push((i, r));
        }
    }
    map.windows
        .sort_by_key(|(i, _)| (Some(*i) == sel, p.entries[*i].id == p.front));
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use space_layout_core::model::{Entry, Launch};
    #[test]
    fn preview_spans_negative_monitors() {
        let monitors = |s| {
            screen_pairs(s)
                .into_iter()
                .map(|(_, work)| work)
                .collect::<Vec<_>>()
        };
        let screens = monitors("A:-800,0,0,600,-800,0,0,560;B:0,0,800,600,0,0,800,560;");
        let mut plan = Scheme::default();
        let entry = Entry {
            launch: Launch::default(),
            placement: Default::default(),
            id: "one".into(),
            path: String::new(),
            exe: "SpaceNotes.exe".into(),
            class: String::new(),
            title: String::new(),
            bounds: Bounds {
                x: -800,
                y: 0,
                w: 400,
                h: 560,
            },
        };
        plan.entries.push(entry);
        let m = project(&plan, &screens, R::new(0, 0, 800, 300), Some(0));
        assert_eq!(m.screens.len(), 2);
        assert_eq!(m.windows[0].1, R::new(0, 10, 200, 280));
        assert!(monitors("bad;A:-9999999999,2,3,4;").is_empty());
    }
}
