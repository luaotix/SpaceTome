//! Positions are physical screen pixels. The owner supplies a client hit box,
//! never a guessed offset from the top-left corner of its window.
use super::*;
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy)]
pub(super) struct Placement {
    anchor: RECT,
    work: RECT,
    owner: RECT,
    cursor: RECT, // Relative to the hotspot. May have a negative origin.
    gap: i32,
}

fn intersection(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn cursor_bounds(cursor: HCURSOR) -> RECT {
    unsafe {
        let mut icon: ICONINFO = zeroed();
        if cursor != 0 && GetIconInfo(cursor, &mut icon) != 0 {
            let _mask = crate::gdi::Object::from_raw(icon.hbmMask);
            let _image = crate::gdi::Object::from_raw(icon.hbmColor);
            let mono = icon.hbmColor == 0;
            let bitmap = if mono { icon.hbmMask } else { icon.hbmColor };
            let mut bm: BITMAP = zeroed();
            if GetObjectW(
                bitmap,
                size_of::<BITMAP>() as _,
                (&mut bm as *mut BITMAP).cast(),
            ) != 0
            {
                let x = icon.xHotspot as i32;
                let y = icon.yHotspot as i32;
                return RECT {
                    left: -x,
                    top: -y,
                    right: bm.bmWidth - x,
                    bottom: bm.bmHeight / (if mono { 2 } else { 1 }) - y,
                };
            }
        }
        let w = GetSystemMetrics(SM_CXCURSOR).max(24);
        let h = GetSystemMetrics(SM_CYCURSOR).max(24);
        RECT {
            left: -w / 2,
            top: -h / 2,
            right: w,
            bottom: h,
        }
    }
}
impl Placement {
    pub fn new(owner: HWND, mut target: RECT, pt: POINT, scale: f64) -> Option<Self> {
        unsafe {
            let mut origin: POINT = zeroed();
            if ClientToScreen(owner, &mut origin) == 0 {
                return None;
            }
            OffsetRect(&mut target, origin.x, origin.y);
            let mut owner_area = zeroed();
            if GetClientRect(owner, &mut owner_area) == 0 {
                return None;
            }
            OffsetRect(&mut owner_area, origin.x, origin.y);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..zeroed()
            };
            if GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
                return None;
            }
            let mut work = info.rcWork;
            let margin = (5. * scale).round() as i32;
            InflateRect(&mut work, -margin, -margin);
            let mut data = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as _,
                ..zeroed()
            };
            let cursor = if GetCursorInfo(&mut data) != 0 && data.hCursor != 0 {
                data.hCursor
            } else {
                LoadCursorW(0, IDC_HAND)
            };
            InflateRect(&mut owner_area, -margin, 0);
            Some(Self {
                anchor: target,
                work,
                owner: owner_area,
                cursor: cursor_bounds(cursor),
                gap: (4. * scale).ceil() as i32,
            })
        }
    }
    pub fn available(self) -> (i32, i32) {
        (
            self.work.right - self.work.left,
            self.work.bottom - self.work.top,
        )
    }
    // If a very tall description cannot fit even on the sides of the
    // target, reflow it into the larger of the two clear vertical spaces.
    pub fn compact(self, pt: POINT) -> (i32, i32) {
        let g = self.avoid(pt);
        (
            self.available().0,
            (g.top - self.work.top).max(self.work.bottom - g.bottom),
        )
    }
    fn avoid(self, pt: POINT) -> RECT {
        let mut r = self.cursor;
        unsafe {
            OffsetRect(&mut r, pt.x, pt.y);
            InflateRect(&mut r, self.gap, self.gap);
        }
        r
    }
    pub fn obstructed(self, rect: RECT, pt: POINT) -> bool {
        intersection(self.avoid(pt), rect)
    }
    pub fn place(self, pt: POINT, size: SIZE) -> Option<POINT> {
        let (w, h) = (size.cx, size.cy);
        let (a, m, g) = (self.anchor, self.work, self.gap);
        let (mw, mh) = self.available();
        if w <= 0 || h <= 0 || w > mw || h > mh {
            return None;
        }
        let guard = self.avoid(pt);
        // Rightmost toolbar hints align with the owner's inside edge.
        // A narrower owner (e.g. a small note) can still show a full title.
        let left = m.left.max(self.owner.left);
        let right = m.right.min(self.owner.right);
        let cx = |x: i32| {
            if right - left >= w {
                x.clamp(left, right - w)
            } else {
                x.clamp(m.left, m.right - w)
            }
        };
        let cy = |y: i32| y.clamp(m.top, m.bottom - h);
        let center = cx(a.left + (a.right - a.left - w) / 2);
        let middle = cy(a.top + (a.bottom - a.top - h) / 2);
        // Prefer the whole space beneath the button. Test both the hit box
        // and the cursor bitmap, including custom large hands and shadows.
        let candidates = [
            (center, (a.bottom + g).max(guard.bottom)),
            (center, (a.top - g).min(guard.top) - h),
            ((a.right + g).max(guard.right), middle),
            ((a.left - g).min(guard.left) - w, middle),
            // Tall gutters and full-width targets can fill the work area.
            (cx(pt.x - w / 2), guard.bottom),
            (cx(pt.x - w / 2), guard.top - h),
            (guard.right, cy(pt.y - h / 2)),
            (guard.left - w, cy(pt.y - h / 2)),
        ];
        candidates.into_iter().find_map(|(x, y)| {
            let b = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            (x >= m.left
                && y >= m.top
                && b.right <= m.right
                && b.bottom <= m.bottom
                && !intersection(b, guard))
            .then_some(POINT { x, y })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_corners_and_large_cursors_stay_clear() {
        for dpi in [96, 120, 144, 192, 240] {
            let px = |n: i32| n * dpi / 96;
            let work = RECT {
                left: -px(1000),
                top: -px(750),
                right: -px(20),
                bottom: -px(40),
            };
            let size = SIZE {
                cx: px(254),
                cy: px(66),
            };
            for x in [work.left + 1, work.left + px(420), work.right - 1] {
                for y in [work.top + 1, work.top + px(400), work.bottom - 1] {
                    for side in [32, 64, 112] {
                        let pt = POINT { x, y };
                        let a = RECT {
                            left: x - px(18),
                            top: y - px(16),
                            right: x + px(18),
                            bottom: y + px(16),
                        };
                        let cursor = RECT {
                            left: -px(side / 3),
                            top: -px(2),
                            right: px(side * 2 / 3),
                            bottom: px(side - 2),
                        };
                        let p = Placement {
                            anchor: a,
                            work,
                            owner: work,
                            cursor,
                            gap: px(5),
                        };
                        let dest = p.place(pt, size).unwrap();
                        let b = RECT {
                            left: dest.x,
                            top: dest.y,
                            right: dest.x + size.cx,
                            bottom: dest.y + size.cy,
                        };
                        assert!(
                            b.left >= work.left
                                && b.right <= work.right
                                && b.top >= work.top
                                && b.bottom <= work.bottom
                        );
                        assert!(!intersection(b, a));
                        assert!(!p.obstructed(b, pt));
                        if y == work.bottom - 1 {
                            assert!(b.bottom < a.top)
                        } else {
                            assert!(b.top > a.bottom)
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn rightmost_toolbar_button_respects_client_inset() {
        let work = RECT {
            left: -800,
            top: 0,
            right: 800,
            bottom: 840,
        };
        let p = Placement {
            anchor: RECT {
                left: 323,
                top: 90,
                right: 363,
                bottom: 130,
            },
            work,
            owner: RECT {
                left: -390,
                top: 65,
                right: 380,
                bottom: 600,
            },
            cursor: RECT {
                left: -6,
                top: -2,
                right: 26,
                bottom: 30,
            },
            gap: 4,
        };
        let pt = POINT { x: 348, y: 122 };
        let b = p.place(pt, SIZE { cx: 160, cy: 48 }).unwrap();
        assert_eq!(b.x + 160, 380);
        assert!(b.y >= pt.y + 34);
    }
    #[test]
    fn tall_controls_use_the_side_and_impossible_sizes_stay_hidden() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 480,
        };
        let p = Placement {
            anchor: RECT { right: 25, ..work },
            work,
            owner: work,
            cursor: RECT {
                left: -5,
                top: -3,
                right: 28,
                bottom: 31,
            },
            gap: 5,
        };
        let pt = POINT { x: 15, y: 15 };
        assert!(p.place(pt, SIZE { cx: 240, cy: 80 }).unwrap().x > 43);
        assert!(p.place(pt, SIZE { cx: 680, cy: 80 }).is_none());
        assert!(p.place(pt, SIZE { cx: 640, cy: 480 }).is_none());
        let pt = POINT { x: 320, y: 195 };
        let (cx, cy) = p.compact(pt);
        let fallback = p.place(pt, SIZE { cx, cy }).unwrap();
        assert!(fallback.y >= pt.y + 31 + 5 && fallback.y + cy <= work.bottom);
    }
}
