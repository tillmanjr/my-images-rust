//! Window geometry: fitting an image (plus header) into a bounding box, and keeping
//! the corner nearest the screen edge in place when the window changes shape.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

/// Largest window (header + image) inside `bounds` whose image area keeps the image's
/// aspect ratio. `header_height(width)` gives the header height for a window width,
/// since a narrower window may wrap the title onto more lines.
pub fn fit_window(bounds: Size, image: Size, mut header_height: impl FnMut(f64) -> f64) -> Size {
    if image.w <= 0.0 || image.h <= 0.0 {
        return bounds;
    }
    let aspect = image.h / image.w;
    let mut w = bounds.w;
    // The header height only grows as the width shrinks, so a few rounds settle it.
    for _ in 0..4 {
        let header = header_height(w);
        let image_h = w * aspect;
        if header + image_h <= bounds.h + 0.5 {
            break;
        }
        w = ((bounds.h - header) / aspect).max(1.0);
    }
    let header = header_height(w);
    let image_h = (w * aspect).min((bounds.h - header).max(1.0));
    Size { w: w.round(), h: (header + image_h).round() }
}

/// Where a window of `new_w` x `new_h` goes when it replaces `old`: the corner of `old`
/// nearest its monitor's work-area edges stays put, and the result is kept inside
/// `work_area`.
pub fn reanchor(old: Rect, new_w: i32, new_h: i32, work_area: Rect) -> Rect {
    let anchor_right = (work_area.right() - old.right()) < (old.x - work_area.x);
    let anchor_bottom = (work_area.bottom() - old.bottom()) < (old.y - work_area.y);
    let x = if anchor_right { old.right() - new_w } else { old.x };
    let y = if anchor_bottom { old.bottom() - new_h } else { old.y };
    clamp_into(Rect { x, y, w: new_w, h: new_h }, work_area)
}

/// Moves `r` so it lies inside `area`, preferring its top-left when it is too large.
pub fn clamp_into(r: Rect, area: Rect) -> Rect {
    let x = r.x.min(area.right() - r.w).max(area.x);
    let y = r.y.min(area.bottom() - r.h).max(area.y);
    Rect { x, y, ..r }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Size = Size { w: 400.0, h: 400.0 };

    #[test]
    fn landscape_fills_width() {
        let s = fit_window(B, Size { w: 800.0, h: 400.0 }, |_| 30.0);
        assert_eq!(s, Size { w: 400.0, h: 230.0 });
    }

    #[test]
    fn portrait_fills_height() {
        let s = fit_window(B, Size { w: 300.0, h: 600.0 }, |_| 30.0);
        assert_eq!(s, Size { w: 185.0, h: 400.0 });
    }

    #[test]
    fn portrait_in_wide_box() {
        // 1.1.2 got this wrong: it used the box width for the portrait width calculation.
        let s = fit_window(Size { w: 1000.0, h: 300.0 }, Size { w: 300.0, h: 600.0 }, |_| 30.0);
        assert_eq!(s, Size { w: 135.0, h: 300.0 });
    }

    #[test]
    fn landscape_in_tall_box() {
        let s = fit_window(Size { w: 300.0, h: 1000.0 }, Size { w: 600.0, h: 300.0 }, |_| 30.0);
        assert_eq!(s, Size { w: 300.0, h: 180.0 });
    }

    #[test]
    fn narrower_window_with_taller_header_still_fits() {
        let header = |w: f64| if w < 300.0 { 60.0 } else { 30.0 };
        let s = fit_window(B, Size { w: 100.0, h: 200.0 }, header);
        assert!(s.h <= 400.0, "{s:?}");
        assert_eq!(s, Size { w: 170.0, h: 400.0 });
    }

    const WA: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };

    #[test]
    fn top_left_window_keeps_top_left() {
        let old = Rect { x: 50, y: 40, w: 400, h: 300 };
        assert_eq!(reanchor(old, 200, 400, WA), Rect { x: 50, y: 40, w: 200, h: 400 });
    }

    #[test]
    fn bottom_right_window_keeps_bottom_right() {
        let old = Rect { x: 1500, y: 700, w: 400, h: 300 };
        assert_eq!(reanchor(old, 200, 250, WA), Rect { x: 1700, y: 750, w: 200, h: 250 });
    }

    #[test]
    fn top_right_window_keeps_top_right() {
        let old = Rect { x: 1500, y: 10, w: 400, h: 300 };
        assert_eq!(reanchor(old, 300, 200, WA), Rect { x: 1600, y: 10, w: 300, h: 200 });
    }

    #[test]
    fn result_is_clamped() {
        // Bottom-anchored at y=1000, growing to 400 tall: 600..1000 stays on screen.
        let r = reanchor(Rect { x: 10, y: 900, w: 100, h: 100 }, 400, 400, WA);
        assert_eq!(r, Rect { x: 10, y: 600, w: 400, h: 400 });
        // Right-anchored near the right edge, growing past the left edge: clamped to x=0.
        let r = reanchor(Rect { x: 1800, y: 10, w: 100, h: 100 }, 2000, 100, WA);
        assert_eq!(r.x, 0);
        assert_eq!(clamp_into(Rect { x: -50, y: 2000, w: 100, h: 100 }, WA), Rect { x: 0, y: 940, w: 100, h: 100 });
    }
}
