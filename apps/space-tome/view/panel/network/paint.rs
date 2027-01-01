use super::super::print::{curve, mix};
use super::*;
use space_monitor_core::grouped;
use space_theme::Finish;
pub(super) fn amount(n: f64, rate: bool) -> String {
    let mut value = n;
    let units = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut unit = 0;
    while value >= 1024. && unit < units.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    let places = if unit == 0 || value >= 100. {
        0
    } else if value >= 10. {
        1
    } else {
        2
    };
    format!(
        "{} {}{}",
        grouped(format!("{value:.places$}")),
        units[unit],
        if rate { "/s" } else { "" }
    )
}
fn action(c: &Canvas, v: &View, a: Box2, cmd: Hit, text: &str, enabled: bool) {
    let skin = crate::view::appearance::colors(space_theme::Module::Network);
    let hot = v.hover == Some(cmd) && enabled;
    if skin.tactile() {
        c.keycap(a, if hot { Finish::Mint } else { Finish::Ivory }, 7);
    } else if hot {
        c.surface(a, skin.selected, 14);
    }
    preferences::ink(
        c,
        a,
        text,
        if matches!(cmd, Hit::Prev | Hit::Next) {
            21
        } else {
            14
        },
        if enabled { skin.strong } else { skin.muted() },
        DT_CENTER,
        false,
        &style().font,
    );
}
fn explanation(v: &View) -> &'static str {
    if v.offline {
        return "暂时无法连接机况，正在重试";
    }
    match v.data.status {
        Status::Starting => "正在读取网络计数…",
        Status::Paused => "应用记录已暂停，可在机况设置的「网络」页开启",
        Status::Unsupported => "此系统不支持进程网络计数，整机采样不受影响",
        Status::Unavailable => "无法读取进程网络计数，正在重试",
        _ if v.tab == 0 => "当前没有观测到应用收发数据",
        _ if v.tab == 2 => "今天尚未记录到可识别的代理流量",
        _ if v.history.period != 0 => "这段时间没有应用流量记录",
        _ => "今天尚未记录到应用流量",
    }
}
const LEFT: i32 = 26;
const AXIS_FONT: i32 = 7;
const AXIS_GAP: i32 = 6;
const AXIS_INSET: i32 = 2;
const RIGHT: i32 = WIDTH - LEFT;
const WINDOW_MS: f64 = 60_000.;
const BASE: f64 = 54.;
const RISE: f64 = 48.;
pub(super) fn on_chart(x: i32, y: i32) -> bool {
    (LEFT..=RIGHT).contains(&x) && (86..=144).contains(&y)
}
pub(super) fn position(age: u32) -> f64 {
    RIGHT as f64 - age as f64 / WINDOW_MS * (RIGHT - LEFT) as f64
}
fn age_ms(x: f64) -> f64 {
    (RIGHT as f64 - x) * WINDOW_MS / (RIGHT - LEFT) as f64
}
// Snap to a measured sample, never extrapolate into missing history.
pub(super) fn nearest(data: &Network, x: i32) -> Option<(u32, [f64; 2])> {
    let first = data.trend.first()?.0;
    if x < position(first).round() as i32 || !(LEFT..=RIGHT).contains(&x) {
        return None;
    }
    let age = age_ms(x as f64).round() as u32;
    data.trend
        .iter()
        .min_by_key(|(ms, _)| ms.abs_diff(age))
        .copied()
}

pub(super) fn axis(peak: f64) -> (f64, String, String) {
    let mut unit = 1.;
    let mut suffix = "B/s";
    for name in ["KB/s", "MB/s", "GB/s", "TB/s", "PB/s"] {
        if peak < unit * 1024. {
            break;
        }
        unit *= 1024.;
        suffix = name;
    }
    let mut step = 1.;
    while peak > unit * step * 10. {
        step *= 10.;
    }
    let top = [2., 3., 4., 5., 6., 8., 10.]
        .into_iter()
        .map(|n| n * step)
        .find(|n| n * unit >= peak)
        .unwrap_or(10. * step);
    (
        top * unit,
        format!("{} {suffix}", grouped(top)),
        format!("{} {suffix}", grouped(top / 2.)),
    )
}

#[derive(Debug, PartialEq)]
pub(super) struct Scale {
    pub high: String,
    pub mid: String,
    pub peak: f64,
    pub middle: f64,
}
impl Scale {
    pub fn compressed(&self) -> bool {
        self.peak > 2. * self.middle
    }
    pub fn y(&self, value: f64) -> f64 {
        let ratio = if value <= self.middle {
            value / self.middle
        } else {
            1. + (value - self.middle) / (self.peak - self.middle)
        };
        BASE - RISE * 0.5 * ratio.clamp(0., 2.)
    }
}

// Keep ordinary traffic linear. When a short burst dominates the range,
// the lower half shows typical positive samples, the upper half the burst.
// Zero is never an estimate for the busy rate. No samples are discarded.
fn scale_for(mut speeds: Vec<f64>) -> Scale {
    speeds.retain(|v| *v > 0.);
    speeds.sort_unstable_by(f64::total_cmp);
    let peak = speeds.last().copied().unwrap_or_default();
    if speeds.len() >= 5 {
        let skip = (speeds.len() / 8).max(1);
        let typical = speeds[speeds.len() - 1 - skip];
        let (middle, mid, _) = axis(typical);
        if peak >= 4. * middle {
            return Scale {
                peak,
                middle,
                high: amount(peak, true),
                mid,
            };
        }
    }
    let (peak, high, mid) = axis(peak);
    Scale {
        peak,
        middle: peak / 2.,
        high,
        mid,
    }
}

// Samples store upload first. The graph shows download first.
pub(super) fn axes(data: &Network) -> [Scale; 2] {
    [1, 0].map(|dir| scale_for(data.trend.iter().map(|(_, speed)| speed[dir]).collect()))
}

// Interpolate in display coordinates so a segment crossing the scale break
// stays smooth. Smooth only the plotted line, never the underlying readings.
pub(super) fn trace(data: &Network, j: usize, axis: &Scale, step: f64) -> Vec<(f64, f64)> {
    let samples = &data.trend;
    let values: Vec<_> = samples.iter().map(|(_, s)| axis.y(s[1 - j])).collect();
    let left = position(samples[0].0);
    let end = RIGHT as f64;
    let n = ((end - left) / step).ceil() as usize;
    let mut i = 0;
    let mut points = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let x = (left + k as f64 * step).min(end);
        let age = age_ms(x);
        while i + 1 < samples.len() && samples[i + 1].0 as f64 > age {
            i += 1
        }
        let a = samples[i].0 as f64;
        let b = samples.get(i + 1).map_or(0., |s| s.0 as f64);
        let z = i as f64 + (a - age) / (a - b).max(1.);
        points.push((x, curve(&values, z)));
    }
    // A symmetric Gaussian in logical pixels removes small kinks without
    // shifting peaks in time. Keep the ends exact and limit movement of
    // narrow peaks so even one short transfer stays visible.
    let sigma = 1.95;
    let weights: Vec<_> = (1..=(3. * sigma / step).ceil() as usize)
        .map(|j| (-0.5 * (j as f64 * step / sigma).powi(2)).exp())
        .collect();
    points
        .iter()
        .enumerate()
        .map(|(k, &(x, y))| {
            let mut sum = 0.;
            let mut weight = 1.;
            for (i, &w) in weights.iter().take(k.min(n - k)).enumerate() {
                sum += (points[k - i - 1].1 + points[k + i + 1].1 - 2. * y) * w;
                weight += 2. * w;
            }
            (x, y + 3. * (sum / (weight * 3.)).tanh())
        })
        .collect()
}

fn strokes(dc: HDC, s: f32, top: f32, lines: &[Vec<(f64, f64)>; 2], axes: &[Scale; 2]) {
    let skin = crate::view::appearance::colors(space_theme::Module::Network);
    use windows_sys::Win32::Graphics::GdiPlus as gp;
    unsafe {
        let Some(g) = space_platform::gdiplus::Graphics::new(dc) else {
            return;
        };
        for (j, line) in lines.iter().enumerate() {
            let points: Vec<_> = line
                .iter()
                .map(|&(x, y)| gp::PointF {
                    X: x as f32 * s - 0.5,
                    Y: (top + y as f32) * s - 0.5,
                })
                .collect();
            let ink = skin.series()[j];
            gp::GdipSetPenColor(g.pen(), 0xf0000000 | ink);
            gp::GdipSetPenWidth(
                g.pen(),
                if skin.continuous() {
                    2.05 * s
                } else {
                    1.55 * s
                },
            );
            if points.len() > 1 {
                gp::GdipDrawLines(g.graphics(), g.pen(), points.as_ptr(), points.len() as i32);
            }
            if axes[j].compressed() {
                let x = if j == 0 { LEFT - 3 } else { RIGHT + 3 };
                gp::GdipSetPenWidth(g.pen(), 1.05 * s);
                for dy in [18., 21.5] {
                    let y = top + dy;
                    gp::GdipDrawLine(
                        g.graphics(),
                        g.pen(),
                        (x - 2) as f32 * s,
                        (y + 1.5) * s,
                        (x + 2) as f32 * s,
                        (y - 1.5) * s,
                    );
                }
            }
        }
    }
}
const CHART: Box2 = Box2(0, 86, WIDTH, 64);

pub(super) struct Plot {
    palette: space_theme::Palette,
    scale: f64,
    samples: Vec<(u32, [f64; 2])>,
    lines: [Vec<(f64, f64)>; 2],
    scales: [Scale; 2],
    image: Option<buffer::Dib>,
}

fn plot(c: &Canvas, data: &Network) -> Plot {
    let skin = crate::view::appearance::colors(space_theme::Module::Network);
    let area = CHART;
    let r = area.rect(c.s);
    let (w, h) = ((r.right - r.left) as usize, (r.bottom - r.top) as usize);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let position = (area.1 as f64 + (y as f64 + 0.5) / c.s) / HEIGHT as f64;
        if skin.tactile() {
            let ly = (y as f64 / c.s) as i32;
            for x in 0..w {
                let lx = (x as f64 / c.s) as i32;
                let inside = (LEFT..=RIGHT).contains(&lx);
                let tick = ((lx - LEFT) * 20 + (RIGHT - LEFT) / 2) / (RIGHT - LEFT);
                let marker = inside && lx == LEFT + ((RIGHT - LEFT) * tick + 10) / 20;
                pixels.push(
                    if lx <= 2 || lx >= WIDTH - 3 || ly == 0 || ly == area.3 - 1 {
                        0x9b845b
                    } else if marker && ly >= area.3 - if tick % 5 == 0 { 6 } else { 4 } {
                        0x8e6b45
                    } else if inside && (ly % 12 == 0 || (lx - LEFT) % 17 == 0) {
                        0xd2dcc4
                    } else {
                        0xe9eed7
                    },
                );
            }
        } else if let Some(row) = skin.scanline(position, w, HEIGHT) {
            pixels.extend(row);
        } else {
            pixels.extend(std::iter::repeat_n(
                mix(skin.even, skin.paper, y as f64 / h as f64),
                w,
            ));
        }
    }
    let samples = &data.trend;
    let scales = axes(data);
    for y in 0..h {
        let yy = (y as f64 + 0.5) / c.s;
        let line = [BASE, BASE - RISE / 2., BASE - RISE]
            .iter()
            .any(|line| (yy - line).abs() <= 0.55 / c.s);
        if !line {
            continue;
        }
        for x in 0..w {
            let xx = (x as f64 + 0.5) / c.s;
            if xx < LEFT as f64 || xx > RIGHT as f64 {
                continue;
            }
            let p = &mut pixels[y * w + x];
            *p = mix(*p, skin.soft, 0.12);
        }
    }
    let lines = [0, 1].map(|j| {
        if samples.is_empty() {
            Vec::new()
        } else {
            trace(data, j, &scales[j], 1. / c.s)
        }
    });
    for (j, line) in lines.iter().enumerate() {
        for &(xx, y_top) in line {
            let x = (xx * c.s).floor() as usize;
            if x >= w {
                continue;
            }
            for (y, p) in pixels[x..].iter_mut().step_by(w).enumerate() {
                let yy = (y as f64 + 0.5) / c.s;
                if yy >= y_top && yy < 61. {
                    *p = mix(
                        *p,
                        if skin.continuous() {
                            mix(
                                skin.series()[j],
                                if j == 0 { skin.selected } else { skin.hover },
                                0.19,
                            )
                        } else {
                            skin.series()[j]
                        },
                        if skin.continuous() {
                            0.34 * ((61. - yy) / (61. - y_top))
                        } else {
                            0.18 * ((61. - yy) / (61. - y_top)).powi(2)
                        },
                    );
                }
            }
        }
    }
    let image = buffer::Dib::pixels(w as i32, h as i32, |out| out.copy_from_slice(&pixels));
    let s = c.s as f32;
    if let Some(dib) = &image {
        // Preserve the same subpixel y origin at fractional scaling.
        strokes(
            dib.raw(),
            s,
            area.1 as f32 - r.top as f32 / s,
            &lines,
            &scales,
        );
    } else {
        raster(c, area, w, h, &pixels);
        strokes(c.dc, s, area.1 as f32, &lines, &scales);
    }
    Plot {
        palette: skin,
        scale: c.s,
        samples: samples.clone(),
        lines,
        scales,
        image,
    }
}

fn chart(c: &Canvas, v: &View, st: &Style) {
    let skin = crate::view::appearance::colors(space_theme::Module::Network);
    let area = CHART;
    let mut cache = v.chart.borrow_mut();
    if cache.as_ref().is_some_and(|p| {
        p.image.is_none() || p.palette != skin || p.scale != c.s || p.samples != v.data.trend
    }) {
        *cache = None;
    }
    let plot = cache.get_or_insert_with(|| plot(c, &v.data));
    let (lines, scales) = (&plot.lines, &plot.scales);
    if let Some(image) = &plot.image {
        let r = area.rect(c.s);
        unsafe {
            BitBlt(
                c.dc,
                r.left,
                r.top,
                image.width,
                image.height,
                image.raw(),
                0,
                0,
                SRCCOPY,
            );
        }
    }
    let selected = v.chart_x.and_then(|x| nearest(&v.data, x));
    if let Some((age, _)) = selected {
        use windows_sys::Win32::Graphics::GdiPlus as gp;
        unsafe {
            if let Some(g) = c.graphics() {
                let s = c.s as f32;
                let x = position(age) as f32 * s;
                gp::GdipSetSolidFillColor(g.brush(), 0x80000000 | skin.strong);
                for y in (6..54).step_by(4) {
                    gp::GdipFillRectangle(
                        g.graphics(),
                        g.brush(),
                        x - 0.65 * s,
                        (area.1 + y) as f32 * s,
                        1.3 * s,
                        2.5 * s,
                    );
                }
            }
        }
    }
    let text =
        |a, s: &str, col, align, bold| preferences::ink(c, a, s, 12, col, align, bold, &st.font);
    for (j, Scale { high, mid, .. }) in scales.iter().enumerate() {
        let (x, align) = if j == 0 {
            (AXIS_INSET, DT_RIGHT)
        } else {
            (RIGHT + AXIS_GAP, DT_LEFT)
        };
        let tick = |y, s: &str, color| {
            preferences::ink(
                c,
                Box2(x, y - 5, LEFT - AXIS_INSET - AXIS_GAP, 10),
                s,
                AXIS_FONT,
                color,
                align,
                false,
                "Segoe UI",
            );
        };
        // Stacked units keep the graph wide. A compressed scale can switch
        // units at the midpoint, so only omit the unit when it is unchanged.
        let mut last_unit = "";
        for (row, label) in [high.as_str(), mid.as_str(), "0"].into_iter().enumerate() {
            let (number, unit) = label.split_once(' ').unwrap_or((label, ""));
            let y = area.1 + (BASE - RISE) as i32 + row as i32 * (RISE as i32 / 2);
            tick(y, number, skin.series()[j]);
            if !unit.is_empty() && unit != last_unit {
                tick(y + 8, unit, mix(skin.series()[j], skin.soft, 0.4));
                last_unit = unit;
            }
        }
    }
    if let Some((age, rate)) = selected {
        let x = position(age).round() as i32;
        let time = if age == 0 {
            "现在".into()
        } else {
            format!("{} 秒前", (age as f64 / 100.).round() / 10.)
        };
        text(Box2(16, 144, 75, 20), &time, skin.soft, DT_LEFT, false);
        let ys = [0, 1].map(|j| {
            let trace_y = lines[j]
                .iter()
                .min_by_key(|&&(px, _)| ((px - position(age)).abs() * 1000.) as u32)
                .map_or_else(|| scales[j].y(rate[1 - j]), |p| p.1);
            area.1 + trace_y.round() as i32
        });
        let dot = |y, r, color| c.surface(Box2(x - r, y - r, r * 2, r * 2), color, r);
        if (ys[0] - ys[1]).abs() < 8 {
            let y = (ys[0] + ys[1]) / 2;
            dot(y, 6, skin.card);
            dot(y, 5, skin.series()[0]);
            dot(y, 3, skin.card);
            dot(y, 2, skin.series()[1]);
        } else {
            for j in 0..2 {
                dot(ys[j], 4, skin.card);
                dot(ys[j], 3, skin.series()[j]);
            }
        }
        for (j, name) in ["↓ 下载", "↑ 上传"].iter().enumerate() {
            let value = rate[1 - j];
            text(
                Box2(87 + 146 * j as i32, 144, 143, 20),
                &format!("{name}  {}", amount(value, true)),
                skin.series()[j],
                DT_RIGHT,
                true,
            );
        }
    } else {
        text(
            Box2(LEFT, 144, 74, 20),
            "60 秒前",
            skin.soft,
            DT_LEFT,
            false,
        );
        text(
            Box2((LEFT + RIGHT) / 2 - 32, 144, 64, 20),
            "30 秒前",
            skin.soft,
            DT_CENTER,
            false,
        );
        text(
            Box2(RIGHT - 64, 144, 64, 20),
            "现在",
            skin.soft,
            DT_RIGHT,
            false,
        );
    }
}
fn traffic_summary(c: &Canvas, v: &View, st: &Style) {
    let skin = crate::view::appearance::colors(space_theme::Module::Network);
    let y = v.header_end();
    let cell = |x, width| Box2(x, y, width, SUMMARY_HEIGHT);
    c.block(Box2(28, y + SUMMARY_HEIGHT - 1, 340, 1), skin.line, 0);
    preferences::ink(
        c,
        Box2(28, y - 2, 17, SUMMARY_HEIGHT),
        "∑",
        16,
        skin.strong,
        DT_CENTER,
        true,
        "Segoe UI Symbol",
    );
    preferences::ink(
        c,
        cell(48, 32),
        "总计",
        14,
        skin.ink,
        DT_LEFT,
        true,
        &st.font,
    );
    let amounts = v.traffic.map(|[up, down]| [up + down, down, up]);
    for (i, color) in [skin.ink, skin.series()[0], skin.series()[1]]
        .into_iter()
        .enumerate()
    {
        let text = amounts.map_or_else(|| "—".to_owned(), |v| amount(v[i] as f64, false));
        let (number, unit) = text.split_once(' ').unwrap_or((&text, ""));
        let left = if i == 0 { 82 } else { EDGE[i] };
        let right = EDGE[i + 1] - 6;
        let mut end = right;
        if !unit.is_empty() {
            let width = if unit == "B" { 9 } else { 18 };
            end -= width + 3;
            preferences::ink(
                c,
                Box2(right - width, y + 2, width, SUMMARY_HEIGHT),
                unit,
                12,
                skin.soft,
                DT_RIGHT,
                st.bold,
                &st.digits,
            );
        }
        preferences::ink(
            c,
            cell(left, end - left),
            number,
            16,
            color,
            DT_RIGHT,
            true,
            &st.digits,
        );
    }
}
pub(super) fn draw(c: &Canvas, v: &View) {
    let skin = crate::view::appearance::colors(space_theme::Module::Network);
    let st = style();
    let font = |a, s: &str, px, col, align, bold| {
        preferences::ink(c, a, s, px, col, align, bold || st.bold, &st.font)
    };
    c.block(Box2(0, 0, WIDTH + 1, HEIGHT + 1), skin.paper, 0);
    if skin.tactile() {
        c.instrument(WIDTH, HEIGHT, 42, skin.bar);
        c.screws(WIDTH, HEIGHT - 12);
        for (x, cmd) in [(266, Hit::Settings), (303, Hit::Pin), (351, Hit::Close)] {
            c.keycap(
                Box2(x, 6, 32, 30),
                if v.hover == Some(cmd) {
                    Finish::Mint
                } else {
                    Finish::Ivory
                },
                9,
            );
        }
        c.finish(Box2(8, 40, WIDTH - 16, 47), Finish::Inset, 8);
        c.plate(Box2(10, 43, WIDTH - 20, 42), 0xe9eed7, 0x948159, 5);
        c.surface(Box2(197, 49, 1, 29), 0xb3b298, 0);
    } else if skin.continuous() {
        c.glaze(Box2(0, 0, WIDTH + 1, HEIGHT + 1), skin, 0);
        c.block(Box2(18, 207, WIDTH - 36, 1), skin.line, 0);
    } else {
        c.block(Box2(0, 0, WIDTH + 1, 87), skin.even, 0);
    }
    font(Box2(18, 5, 47, 34), "机况", 20, skin.ink, DT_LEFT, true);
    font(
        Box2(69, 6, 120, 34),
        "SpaceMonitor",
        17,
        skin.soft,
        DT_LEFT,
        false,
    );
    if let Some(link) = v.link.as_ref().filter(|_| !v.offline) {
        font(
            Box2(187, 7, 71, 32),
            &link.alias,
            13,
            skin.soft,
            DT_RIGHT,
            false,
        );
    }
    let gear = v.hover == Some(Hit::Settings);
    if gear {
        c.surface(OPTIONS, skin.hover, 12);
    }
    preferences::ink(
        c,
        OPTIONS,
        "\u{e713}",
        18,
        if gear { skin.strong } else { skin.soft },
        DT_CENTER,
        false,
        "Segoe MDL2 Assets",
    );
    let hot = v.hover == Some(Hit::Pin);
    if hot {
        c.surface(Box2(303, 6, 34, 32), skin.hover, 12);
    }
    pin(c, skin, 320, 22, 1., v.pinned, hot);
    if v.hover == Some(Hit::Close) {
        c.surface(CLOSE, skin.card, 10);
    }
    font(CLOSE, "×", 21, skin.soft, DT_CENTER, false);
    for (i, title) in ["↓ 下载", "↑ 上传"].iter().enumerate() {
        let x = 20 + 187 * i as i32;
        let color = skin.series()[i];
        font(Box2(x, 45, 49, 37), title, 15, color, DT_LEFT, true);
        let s = v
            .data
            .physical
            .map_or_else(|| "—".into(), |r| amount(r[1 - i], true));
        let (n, unit) = s.split_once(' ').unwrap_or((&s, ""));
        preferences::ink(
            c,
            Box2(x + 48, 42, 70, 41),
            n,
            26,
            color,
            DT_RIGHT,
            true,
            &st.digits,
        );
        font(Box2(x + 123, 50, 49, 31), unit, 14, color, DT_LEFT, false);
    }
    chart(c, v, &st);
    if skin.tactile() {
        c.finish(Box2(14, 164, 368, 44), Finish::Inset, 10);
    } else if !skin.continuous() {
        c.surface(Box2(16, 166, 364, 40), skin.line, 14);
    }
    for (i, s) in TABS.iter().enumerate() {
        let active = v.tab == i;
        if skin.tactile() {
            c.keycap(
                tab(i),
                if active {
                    Finish::Mint
                } else if v.hover == Some(Hit::Tab(i)) {
                    Finish::Amber
                } else {
                    Finish::Ivory
                },
                8,
            );
            c.plate(
                Box2(tab(i).0 + 9, 182, 8, 8),
                if active { 0x118258 } else { 0xc8b18e },
                0xb8a87d,
                4,
            );
        } else if active || v.hover == Some(Hit::Tab(i)) {
            if !skin.continuous() {
                c.surface(tab(i), if active { skin.card } else { skin.paper }, 11);
            } else if !active {
                c.surface(tab(i), skin.hover, 10);
            }
            if active {
                c.tab_edge(skin, tab(i));
            }
        }
        font(
            tab(i),
            s,
            15,
            if active { skin.strong } else { skin.soft },
            DT_CENTER,
            active,
        );
    }
    if skin.tactile() {
        c.finish(Box2(13, 212, 370, 314), Finish::Inset, 9);
        c.surface(Box2(16, 216, 364, 305), skin.card, 7);
    } else if !skin.continuous() {
        c.surface(Box2(16, 213, 364, 309), skin.card, 16);
    }
    if v.tab == 1 {
        for (i, label) in PERIODS.iter().enumerate() {
            let a = period_box(i);
            let active = i == v.history.period;
            if active || v.hover == Some(Hit::Period(i)) {
                c.surface(a, if active { skin.selected } else { skin.paper }, 9);
            }
            font(
                a,
                label,
                14,
                if active { skin.strong } else { skin.soft },
                DT_CENTER,
                active,
            );
        }
        c.block(Box2(30, 249, 336, 1), skin.selected, 0);
    }
    let count = if v.tab == 2 {
        "代理".to_string()
    } else {
        if v.history.message(v.tab).is_some() {
            "应用".into()
        } else {
            format!("应用  {}", grouped(v.total()))
        }
    };
    for (i, s) in [count.as_str(), "下载", "上传"].iter().enumerate() {
        let j = metric(v.tab, i);
        let sorted = j == v.sort;
        let mut a = column(i, v.header_end() - 31, 31);
        if v.hover == Some(Hit::Sort(j)) {
            c.surface(a, skin.selected, 10);
        }
        a.0 += 6;
        a.2 -= 12;
        let suffix = if !sorted {
            ""
        } else if v.descending {
            " ↓"
        } else {
            " ↑"
        };
        font(
            a,
            &format!("{s}{suffix}"),
            13,
            if sorted { skin.strong } else { skin.soft },
            if i == 0 { DT_LEFT } else { DT_RIGHT },
            sorted,
        );
    }
    if v.tab == 1 {
        traffic_summary(c, v, &st);
    }
    let line = v.line_height();
    if v.total() == 0 {
        font(
            Box2(27, v.top(), 342, 517 - v.top()),
            v.history.message(v.tab).unwrap_or_else(|| explanation(v)),
            14,
            skin.soft,
            DT_CENTER,
            false,
        );
    }
    for (i, row) in v.visible().enumerate() {
        let relay = v.tab == 2;
        let y = v.top() + i as i32 * v.step();
        let pinned = v.is_pinned(i);
        let hot = v.hover.and_then(Hit::slot) == Some(i);
        let dragging = v.pressed.as_ref().filter(|p| p.dragged);
        if skin.tactile() {
            c.surface(Box2(27, y + v.step() - 1, 342, 1), skin.paper, 0);
        }
        if pinned || hot {
            c.surface(
                Box2(21, y + 1, 354, v.step() - 2),
                if pinned && (hot || dragging.is_some_and(|p| p.id == row.id)) {
                    skin.selected
                } else if pinned {
                    skin.hover
                } else if skin.continuous() {
                    skin.even
                } else {
                    skin.paper
                },
                9,
            );
            if v.hover == Some(Hit::Unpin(i)) && dragging.is_none() {
                c.surface(Box2(147, y + v.icon_offset(), 22, 22), skin.card, 8);
            }
            if pinned && hot {
                if let Some(p) = dragging.filter(|p| p.id != row.id) {
                    let after = v.top_rows.iter().position(|r| r.id == p.id)
                        < v.top_rows.iter().position(|r| r.id == row.id);
                    c.surface(
                        Box2(27, y + if after { v.step() - 1 } else { -1 }, 342, 2),
                        skin.strong,
                        1,
                    );
                }
            }
            pin(c, skin, 158, y + line / 2, 0.72, pinned, hot);
        }
        let area = Box2(28, y + v.icon_offset(), 22, 22);
        if let Some(icon) = v.icons.get(&row.id) {
            let r = area.rect(c.s);
            unsafe {
                DrawIconEx(
                    c.dc,
                    r.left,
                    r.top,
                    icon.raw(),
                    r.right - r.left,
                    r.bottom - r.top,
                    0,
                    0,
                    DI_NORMAL,
                );
            }
        } else {
            c.surface(area, skin.selected, 6);
            let initial = row
                .totals
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            font(area, &initial, 12, skin.strong, DT_CENTER, true);
        }
        font(
            Box2(58, y, if pinned || hot { 89 } else { 109 }, line),
            &row.totals.name,
            14,
            skin.ink,
            DT_LEFT,
            false,
        );
        if relay {
            font(
                Box2(58, y + STEP, 109, STEP),
                "今日累计",
                13,
                skin.soft,
                DT_LEFT,
                false,
            );
        }
        for j in 1..=4 {
            if !relay && (v.tab == 1) != (j > 2) {
                continue;
            }
            let col = 1 + (j - 1) % 2;
            let sub = relay && j > 2;
            let mut a = column(col, y + if sub { line } else { 0 }, line);
            if sub && v.hover == Some(Hit::Sort(j)) {
                c.surface(a, skin.selected, 8);
            }
            a.2 -= 6;
            let n = value(row, j);
            let s = n.map_or_else(|| "—".into(), |x| amount(x, j <= 2));
            let highlight = j == v.sort && n.is_some_and(|x| x > 0.);
            preferences::ink(
                c,
                a,
                &s,
                if sub { 13 } else { 14 },
                if n.is_none() {
                    skin.muted()
                } else if highlight {
                    skin.series()[col - 1]
                } else if sub {
                    skin.soft
                } else {
                    skin.ink
                },
                DT_RIGHT,
                highlight,
                &st.digits,
            );
        }
    }
    action(c, v, HISTORY, Hit::History, "在迹录中查看  ›", true);
    if v.pages() > 1 {
        action(c, v, PREV, Hit::Prev, "‹", v.page != 0);
        action(c, v, NEXT, Hit::Next, "›", v.page + 1 < v.pages());
        font(
            Box2(304, 529, 46, 32),
            &format!("{} / {}", grouped(v.page + 1), grouped(v.pages())),
            13,
            skin.soft,
            DT_CENTER,
            true,
        );
    }
    let hint = if let Some(error) = v.pin_error {
        error
    } else if v.pressed.as_ref().is_some_and(|p| p.dragged) {
        "松开完成排序"
    } else if matches!(v.hover, Some(Hit::Unpin(_))) {
        "点击取消置顶"
    } else if let Some(Hit::App(i)) = v.hover {
        if !v.is_pinned(i) {
            "点击置顶"
        } else if v.top_rows.len() > 1 {
            "按住拖动排序"
        } else {
            "点图钉取消置顶"
        }
    } else if v.offline {
        "上次汇总"
    } else if v.data.status == Status::Paused {
        "记录已暂停"
    } else if v.tab == 2 {
        "转发量单列"
    } else {
        "含本机通信"
    };
    font(
        Box2(146, 529, 114, 32),
        hint,
        12,
        skin.soft,
        DT_CENTER,
        false,
    );
}
