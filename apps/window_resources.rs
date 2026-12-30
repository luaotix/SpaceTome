//! Build script only. LLD accepts standard Win32 .res files directly, so the
//! standalone checkout needs no system resource compiler or external SDK.
use std::{env, fs, path::PathBuf};

include!("product_info.rs");
// A DIB per size keeps the silhouette readable on a scaled Windows taskbar.
// Coordinates below use a 32 x 32 canvas. Four samples per axis soften edges.
#[derive(Clone, Copy)]
enum Mark {
    Layout,
    Guide,
    Clip,
}
fn pixel(mark: Mark, x: f32, y: f32) -> u32 {
    let inside = |l: f32, t: f32, w: f32, h: f32, r: f32| {
        let dx = ((x - l - w / 2.).abs() - w / 2. + r).max(0.);
        let dy = ((y - t - h / 2.).abs() - h / 2. + r).max(0.);
        dx * dx + dy * dy <= r * r
    };
    if !inside(0., 1., 32., 30., 7.) {
        return 0;
    }
    if matches!(mark, Mark::Clip) {
        // The launcher's drawer, with two visible sheets and a recessed pull.
        if inside(12., 18., 8., 3., 1.5) {
            return 0xff15534d;
        }
        if inside(4., 14., 24., 12., 3.) {
            return 0xfff4fcf8;
        }
        if inside(6., 9., 20., 3., 1.5) {
            return 0xff83e2cc;
        }
        if inside(9., 5., 14., 2.5, 1.25) {
            return 0xffffcf84;
        }
        return 0xff134f4a;
    }
    if matches!(mark, Mark::Layout) {
        if inside(4., 5., 10., 22., 2.) {
            return 0xff73d3c7;
        }
        if inside(16., 5., 12., 9., 2.) {
            return 0xfff4f9ff;
        }
        if inside(16., 16., 12., 11., 2.) {
            return 0xff88b5eb;
        }
    } else {
        for i in 0..4 {
            for j in 0..2 {
                if inside(5. + i as f32 * 6., 6. + j as f32 * 6., 4., 4., 1.) {
                    return if (i, j) == (2, 0) {
                        0xff80ded0
                    } else {
                        0xffeff6ff
                    };
                }
            }
        }
        if inside(5., 19., 22., 6., 2.) {
            return 0xff90e4de;
        }
    }
    0xff263e5b
}
fn dib(mark: Mark, n: usize) -> Vec<u8> {
    let mut b = vec![];
    for v in [40, n as u32, 2 * n as u32, 0x200001, 0, 0, 0, 0, 0, 0] {
        b.extend(v.to_le_bytes());
    }
    let stride = n.div_ceil(32) * 4;
    let mut mask = vec![0; stride * n];
    for j in 0..n {
        for i in 0..n {
            let mut rgb = [0u32; 3];
            let mut count = 0;
            for k in 0..16 {
                let coord = |i: usize, p| (i as f32 + (p as f32 + 0.5) / 4.) * 32. / n as f32;
                let c = pixel(mark, coord(i, k % 4), coord(n - 1 - j, k / 4));
                if c == 0 {
                    continue;
                }
                for (sum, v) in rgb.iter_mut().zip(c.to_le_bytes()) {
                    *sum += u32::from(v);
                }
                count += 1;
            }
            if count == 0 {
                mask[j * stride + i / 8] |= 128 >> (i % 8);
            }
            b.extend(rgb.map(|v| (v / count.max(1)) as u8));
            b.push(((255 * count + 8) / 16) as u8);
        }
    }
    b.extend(mask);
    b
}
include!("app_icon.rs");
fn main() {
    println!("cargo:rerun-if-changed=../product_info.rs");
    println!("cargo:rerun-if-changed=../app_icon.rs");
    let layout = env::var("CARGO_PKG_NAME").unwrap() == "space-layout";
    let bin = if layout { "SpaceLayout" } else { "SpaceTome" };
    let mut res = vec![];
    record(&mut res, 0, 0, &[]);
    if layout {
        mark_group(&mut res, Mark::Layout, 1, 1);
    } else {
        app_icon(&mut res, "view/panel/SpaceTome.ico");
        mark_group(&mut res, Mark::Guide, 2, 1);
        icon_group(&mut res, "view/picker/SpaceColor.ico", 3, 201);
        mark_group(&mut res, Mark::Clip, 4, 301);
    }
    record(&mut res, 16, 1, &version(bin));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("window.res");
    fs::write(&out, res).unwrap();
    println!("cargo:rerun-if-changed=../window_resources.rs");
    println!("cargo:rustc-link-arg-bin={bin}={}", out.display());
}

fn mark_group(res: &mut Vec<u8>, mark: Mark, group_id: u16, base: u16) {
    let sizes = [16u8, 20, 24, 32, 40, 48, 64, 128];
    let mut group = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    for (i, n) in sizes.into_iter().enumerate() {
        let id = base + i as u16;
        let pixels = dib(mark, n as usize);
        record(res, 3, id, &pixels);
        group.extend([n, n, 0, 0, 1, 0, 32, 0]);
        group.extend((pixels.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
    }
    record(res, 14, group_id, &group);
}
