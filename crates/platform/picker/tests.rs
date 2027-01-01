use super::*;

#[test]
fn magnifier_keeps_center_pixel_at_edges_and_across_dpi() {
    let fonts = Fonts {
        ui: "Microsoft YaHei UI".into(),
        digits: "Segoe UI".into(),
        body: 20,
        secondary: 17,
        numbers: 20,
        bold: false,
    };
    let mut o = Overlay {
        readout: Readout {
            // Independently supply the grouped labels used by the mixed and
            // minimum-size fixtures without pulling the app into the platform.
            coordinate: |n| match n {
                -1770 => "-1,770".into(),
                -32768 => "-32,768".into(),
                _ => n.to_string(),
            },
            wash: None,
            motion: 0,
            surface: 0x302620,
            text: 0xffffff,
            muted: 0xe1cbbc,
        },
        hwnd: 0,
        dib: Dib::new(900, 800).unwrap(),
        vx: -900,
        vy: -100,
        px: 150,
        py: 140,
        mag: unsafe { zeroed() },
        monitor: unsafe { zeroed() },
        scale: 96,
        step: 1,
        wheel: 0,
        format: 0,
        failed: None,
        target: Target::Editor(|_, _| {}),
        fixture: true,
        lens: Lens::new(96, ZOOM[1], &fonts).unwrap(),
        fonts,
    };
    for _ in 0..3 {
        assert!(!o.zoom_by(30));
    }
    assert!(o.zoom_by(30));
    assert_eq!(o.step, 2);
    assert!(o.zoom_by(-240));
    assert_eq!(o.step, 0);
    assert!(o.zoom_by(120));
    assert_eq!(o.step, 1);
    unsafe {
        // All pixels belong to this test's memory bitmap. Never read the desktop.
        for y in 135..=145 {
            for x in 145..=155 {
                let bgr = if x + y < 289 {
                    0x41582a
                } else if x + y < 291 {
                    0xb1f200
                } else {
                    0xe8f6f2
                };
                SetPixel(o.dib.dc.raw(), x, y, bgr);
            }
        }
        for (i, dpi) in [96, 120, 144, 168].into_iter().enumerate() {
            o.lens = Lens::new(dpi, px(ZOOM[i], dpi), &o.fonts).unwrap();
            o.scale = dpi;
            o.format = i % 3;
            for (x, y) in [(0, 0), (899, 799), (899, 0), (0, 799), (150, 140)] {
                o.px = x;
                o.py = y;
                o.mag = mag_rect(x, y, &o.lens.card, o.dib.w, o.dib.h, dpi);
                assert!(
                    o.mag.left >= 0 && o.mag.right <= 900 && o.mag.top >= 0 && o.mag.bottom <= 800
                );
                SetPixel(o.dib.dc.raw(), x, y, 0xb1f200);
                GdiFlush();
                assert_eq!(o.dib.pixel(x, y), 0x00f2b1);
                draw_lens(&o);
                let g = o.lens.card.grid;
                let dc = o.lens.buffer.raw();
                let cx = g.left + MAG_CELLS * o.lens.zoom / 2;
                let cy = g.top + MAG_CELLS * o.lens.zoom / 2;
                assert_eq!(GetPixel(dc, cx, cy), 0xb1f200);
                let chip = o.lens.card.swatch;
                assert_eq!(
                    GetPixel(
                        dc,
                        (chip.left + chip.right) / 2,
                        (chip.top + chip.bottom) / 2
                    ),
                    0xb1f200
                );
                let point = o.screen_point();
                assert_eq!((point.x, point.y), (x - 900, y - 100));
                assert_eq!(g.top, o.lens.card.inset);
                assert_eq!(g.bottom, o.lens.card.bar.top);
                assert_eq!(o.lens.card.bar.bottom + g.top, o.lens.card.height);
                assert_eq!(GetPixel(dc, g.left + 4 * o.lens.zoom, cy), 0xffffff);
                for n in 1..MAG_CELLS {
                    let vertical = GetPixel(dc, g.left + n * o.lens.zoom, g.top + o.lens.zoom / 2);
                    let horizontal =
                        GetPixel(dc, g.left + o.lens.zoom / 2, g.top + n * o.lens.zoom);
                    assert_eq!(vertical, 0x909090);
                    assert_eq!(horizontal, vertical);
                }
            }
            save(&o, &format!("jflib-picker-{dpi}"));
        }
        for dpi in [96, 120, 144, 192] {
            let zoom = px(ZOOM[1], dpi);
            let large = Fonts {
                ui: o.fonts.ui.clone(),
                digits: o.fonts.digits.clone(),
                body: 30,
                secondary: 26,
                numbers: 32,
                bold: true,
            };
            let standard = Card::new(dpi, zoom, &o.fonts);
            o.scale = dpi;
            o.lens = Lens::new(dpi, zoom, &large).unwrap();
            let grid = o.lens.card.grid;
            assert_eq!(grid.bottom, standard.grid.bottom);
            assert_eq!(o.lens.card.width, standard.width);
            assert!(o.lens.card.height > standard.height);
            for format in 0..=2 {
                o.format = format;
                draw_lens(&o);
                assert_eq!(
                    GetPixel(
                        o.lens.buffer.raw(),
                        grid.left + MAG_CELLS * zoom / 2,
                        grid.top + MAG_CELLS * zoom / 2
                    ),
                    0xb1f200
                );
            }
        }
        save(&o, "grid-large-type");
        o.scale = 144;
        o.lens = Lens::new(o.scale, px(ZOOM[1], o.scale), &o.fonts).unwrap();
        o.mag = mag_rect(o.px, o.py, &o.lens.card, o.dib.w, o.dib.h, o.scale);
        for (name, color, format) in [
            ("grid-mixed", 0xb1f200, 0),
            ("grid-light", 0xf0e9e5, 0),
            ("grid-gray", 0x909090, 1),
            ("grid-dark", 0x222222, 0),
            ("grid-rgb", 0xffffff, 2),
        ] {
            let bg = Object::solid(0xffffff);
            FillRect(
                o.dib.dc.raw(),
                &Rect {
                    left: 160,
                    top: 0,
                    right: o.dib.w,
                    bottom: o.dib.h,
                },
                bg.raw(),
            );
            if name != "grid-mixed" {
                let brush = Object::solid(color);
                FillRect(
                    o.dib.dc.raw(),
                    &Rect {
                        left: 145,
                        top: 135,
                        right: 156,
                        bottom: 146,
                    },
                    brush.raw(),
                );
            }
            GdiFlush();
            o.format = format;
            (o.vx, o.vy) = if name == "grid-mixed" {
                (-1920, -1080)
            } else {
                (0, 0)
            };
            draw_lens(&o);
            let g = o.lens.card.grid;
            let dc = o.lens.buffer.raw();
            let cx = (g.left + g.right) / 2;
            let cy = (g.top + g.bottom) / 2;
            assert_eq!(GetPixel(dc, cx, cy), color);
            assert_ne!(GetPixel(dc, g.left + o.lens.zoom, cy), color);
            save(&o, name);
        }
        o.fonts.digits = "Consolas".into();
        o.fonts.bold = true;
        o.fonts.numbers = 32;
        o.fonts.secondary = 19;
        // A large signed desktop origin and the widest RGB string must fit together.
        o.vx = -32768 - o.px;
        o.vy = -32768 - o.py;
        for dpi in [96, 120, 144, 168, 192] {
            for zoom in ZOOM {
                o.lens = Lens::new(dpi, px(zoom, dpi), &o.fonts).unwrap();
                o.mag = mag_rect(o.px, o.py, &o.lens.card, o.dib.w, o.dib.h, dpi);
                draw_lens(&o);
                if zoom == ZOOM[0] {
                    save(&o, &format!("coords-small-{dpi}"));
                }
            }
        }
    }
}

unsafe fn save(o: &Overlay, name: &str) {
    let bmp = lens_bitmap(o).unwrap();
    let folder = crate::test_output::root().join("screens");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{name}.bmp")), bmp).unwrap();
}
