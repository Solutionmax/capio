//! Where things go, in logical pixels with a top left origin. Mirrors CapioCore/BarPlace.swift, CamPlace.swift (which
//! counts from the bottom) and PageFrame.swift.
use crate::core::geometry::{Point, Rect, Size};

/// The bar and the size tag around a selection.
pub mod bar {
    use super::*;

    pub const HEIGHT: f64 = 56.0;
    /// Between the selection and the bar.
    pub const GAP: f64 = 18.0;
    /// Between two groups of buttons.
    pub const POD_GAP: f64 = 8.0;
    /// Between the bar and the sides of the screen.
    pub const SIDE: f64 = 12.0;
    /// The top bar of GNOME, which lies over Capio while it records: the bar stays clear of it from the start.
    pub const TOP: f64 = 32.0;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Spot {
        Below,
        Above,
        Inside,
    }

    /// Under the selection, else above it, else inside along the bottom. `top` is what the top bar takes.
    pub fn spot(s: &Rect, bounds: &Rect, top: f64) -> Spot {
        if s.max_y() + GAP + HEIGHT <= bounds.max_y() - 10.0 {
            Spot::Below
        } else if s.min_y() - GAP - HEIGHT >= bounds.min_y() + top + 6.0 {
            Spot::Above
        } else {
            Spot::Inside
        }
    }

    /// The bar's frame, `width` wide: centred on the selection, never off the screen.
    pub fn frame(s: &Rect, width: f64, bounds: &Rect, top: f64) -> Rect {
        let y = match spot(s, bounds, top) {
            Spot::Below => s.max_y() + GAP,
            Spot::Above => s.min_y() - GAP - HEIGHT,
            Spot::Inside => s.max_y().min(bounds.max_y()) - GAP - HEIGHT,
        };
        let half = width.min(bounds.w - 2.0 * SIDE) / 2.0;
        let mid = s.mid_x().max(bounds.min_x() + SIDE + half).min(bounds.max_x() - SIDE - half);
        Rect::new(mid - width / 2.0, y, width, HEIGHT)
    }

    /// The groups side by side, centred on zero: the middle and the width of each.
    pub fn pods(widths: &[f64]) -> Vec<(f64, f64)> {
        let total = widths.iter().sum::<f64>() + POD_GAP * widths.len().saturating_sub(1) as f64;
        let mut x = -total / 2.0;
        widths
            .iter()
            .map(|w| {
                let mid = x + w / 2.0;
                x += w + POD_GAP;
                (mid, *w)
            })
            .collect()
    }

    /// The tag with the size: on top of the selection's left corner, inside when the bar or the edge of the screen is
    /// there, beside a selection that is too small for that. True when it is inside.
    pub fn tag(size: Size, s: &Rect, bounds: &Rect, top: f64) -> (Point, bool) {
        let gap = 12.0;
        let x = s.min_x().max(bounds.min_x() + 8.0).min(bounds.max_x() - size.w - 8.0);
        if s.min_y() - gap - size.h >= bounds.min_y() + 6.0 && spot(s, bounds, top) != Spot::Above {
            return (Point::new(x, s.min_y() - gap - size.h), false);
        }
        // A selection from the top of the screen starts under the top bar in the picture: the tag goes below that.
        let y = (s.min_y() + 14.0).max(bounds.min_y() + 44.0);
        if s.w >= size.w + 28.0 && y + size.h + 14.0 <= s.max_y() {
            return (Point::new(s.min_x() + 14.0, y), true);
        }
        let (right, left) = (s.max_x() + gap, s.min_x() - gap - size.w);
        let beside = if right + size.w <= bounds.max_x() - 8.0 { right } else { left.max(bounds.min_x() + 8.0) };
        (Point::new(beside, s.min_y().max(bounds.min_y() + 6.0).min(bounds.max_y() - size.h - 6.0)), false)
    }

    /// The pill about private details: at the other corner of the selection, on the line of the tag. Never over the tag.
    pub fn pill(size: Size, s: &Rect, tag: &Rect, bounds: &Rect) -> Point {
        // Outside, next to the tag, or under it when the selection is too narrow for the two.
        let is_inside = tag.min_y() >= s.min_y() && tag.min_x() >= s.min_x() && tag.max_x() <= s.max_x();
        let y = tag.mid_y() - size.h / 2.0;
        let right = s.max_x() - if is_inside { 14.0 } else { 0.0 } - size.w;
        if is_inside && right < tag.max_x() + 10.0 {
            return Point::new(right.max(bounds.min_x() + 10.0), tag.max_y() + 8.0);
        }
        let (x, last) = (right.max(tag.max_x() + 10.0), bounds.max_x() - size.w - 10.0);
        if x <= last {
            return Point::new(x, y);
        }
        // Against the side of the screen the tag has the last word: then the pill is on its left.
        Point::new(if last >= tag.max_x() + 10.0 { last } else { (tag.min_x() - 10.0 - size.w).max(bounds.min_x() + 10.0) }, y)
    }
}

/// How large the webcam bubble is and where it goes in the recorded area.
pub mod cam {
    use super::*;

    /// Stored under `cam_shape` as "circle", "soft" or "tall".
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Shape {
        Circle,
        Soft,
        Tall,
    }

    impl Shape {
        pub const ALL: [Shape; 3] = [Shape::Circle, Shape::Soft, Shape::Tall];

        pub fn stored(name: &str) -> Shape {
            Self::ALL.into_iter().find(|s| s.name() == name).unwrap_or(Shape::Circle)
        }

        pub fn name(self) -> &'static str {
            match self {
                Shape::Circle => "circle",
                Shape::Soft => "soft",
                Shape::Tall => "tall",
            }
        }

        pub fn title(self) -> &'static str {
            match self {
                Shape::Circle => "Circle",
                Shape::Soft => "Wide",
                Shape::Tall => "Tall",
            }
        }
    }

    /// Small, normal and large: the height of the circle, stored as `cam_size`.
    pub const SIZES: [f64; 3] = [124.0, 164.0, 216.0];

    /// The nearest of the three; nothing stored is the middle one.
    pub fn size(stored: f64) -> f64 {
        if stored.is_nan() || stored <= 0.0 {
            return SIZES[1];
        }
        SIZES.into_iter().min_by(|a, b| (a - stored).abs().total_cmp(&(b - stored).abs())).unwrap_or(SIZES[1])
    }

    /// One smaller or larger; the same one at the end.
    pub fn next(size: f64, bigger: bool) -> f64 {
        let i = SIZES.iter().position(|s| *s == size).unwrap_or(1);
        SIZES[if bigger { (i + 1).min(SIZES.len() - 1) } else { i.saturating_sub(1) }]
    }

    /// The size and the corner radius. Never more than a part of the area, so a small one is not all face.
    pub fn bubble(shape: Shape, size: f64, area: Size) -> (Size, f64) {
        let s = size.min(area.w * 0.42).min(area.h * 0.56).round();
        match shape {
            Shape::Circle => (Size::new(s, s), s / 2.0),
            Shape::Soft => (Size::new((s * 1.42).round(), s), (s / 2.0).min(28.0)),
            Shape::Tall => (Size::new((s * 0.82).round(), (s * 1.2).round()), (s * 0.41).min(28.0)),
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Corner {
        pub right: bool,
        pub top: bool,
    }

    /// Where a new bubble starts: bottom right.
    pub const START: Corner = Corner { right: true, top: false };

    /// The bubble in a corner of the area, a little away from its sides.
    pub fn frame(size: Size, area: &Rect, at: Corner) -> Rect {
        let gap = (area.w * 0.04).min(20.0);
        Rect::new(
            if at.right { area.max_x() - gap - size.w } else { area.min_x() + gap },
            if at.top { area.min_y() + gap } else { area.max_y() - gap - size.h },
            size.w,
            size.h,
        )
    }

    /// The corner a bubble goes to when it is let go: where it would have slid to with the speed it had (points a second).
    pub fn corner(bubble: &Rect, speed: (f64, f64), area: &Rect) -> Corner {
        Corner { right: bubble.mid_x() + speed.0 * 0.16 > area.mid_x(), top: bubble.mid_y() + speed.1 * 0.16 < area.mid_y() }
    }

    /// As far as a dragged bubble goes.
    pub fn clamp(bubble: &Rect, area: &Rect) -> Rect {
        Rect::new(
            bubble.x.min(area.max_x() - bubble.w).max(area.min_x()),
            bubble.y.min(area.max_y() - bubble.h).max(area.min_y()),
            bubble.w,
            bubble.h,
        )
    }
}

/// What Full page scrolls when it is picked for a selection that is already there: the window around the selection,
/// because a page is as large as its window. A selection that is most of its window already stays: that is somebody who
/// left out the bars and sidebars on purpose. `picked`: the selection is a window or screen that was clicked.
pub fn page_around(area: &Rect, picked: bool, windows: &[Rect], bounds: &Rect) -> Rect {
    let middle = Point::new(area.mid_x(), area.mid_y());
    let Some(window) = windows.iter().find(|w| w.contains(middle)).map(|w| w.intersection(bounds)) else { return *area };
    if picked && area != bounds {
        return *area;
    }
    let inside = area.x >= window.x && area.y >= window.y && area.max_x() <= window.max_x() && area.max_y() <= window.max_y();
    if inside && area.w * area.h > window.w * window.h * 0.4 { *area } else { window }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0.0, 0.0, 1000.0, 600.0);

    fn holds(outer: &Rect, r: &Rect) -> bool {
        r.x >= outer.x && r.y >= outer.y && r.max_x() <= outer.max_x() && r.max_y() <= outer.max_y()
    }

    #[test]
    fn the_bar_goes_under_above_or_inside() {
        let s = Rect::new(100.0, 100.0, 200.0, 100.0);
        assert_eq!(bar::frame(&s, 300.0, &SCREEN, 0.0), Rect::new(50.0, 218.0, 300.0, 56.0));
        assert_eq!(bar::frame(&Rect::new(0.0, 500.0, 1000.0, 100.0), 300.0, &SCREEN, 0.0).max_y(), 482.0);
        assert_eq!(bar::frame(&SCREEN, 300.0, &SCREEN, 0.0).max_y(), 582.0);
        assert_eq!(bar::spot(&Rect::new(0.0, 90.0, 1000.0, 510.0), &SCREEN, 38.0), bar::Spot::Inside, "never over the top bar");
        assert_eq!(bar::pods(&[380.0, 416.0, 104.0]), vec![(-268.0, 380.0), (138.0, 416.0), (406.0, 104.0)]);
        assert!(bar::pods(&[]).is_empty());
    }

    #[test]
    fn bar_and_size_stay_on_the_screen_and_apart() {
        let screen = Rect::new(0.0, 0.0, 1512.0, 982.0);
        let size = Size::new(150.0, 28.0);
        for y in (0..=960).step_by(20) {
            for h in [20, 60, 120, 300, 600, 982].into_iter().filter(|h| y + h <= 982) {
                for x in [0, 300, 900, 1470] {
                    for w in [40, 400, 1512].into_iter().filter(|w| x + w <= 1512) {
                        let s = Rect::new(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
                        let b = bar::frame(&s, 930.0, &screen, 38.0);
                        let tag = Rect::at(bar::tag(size, &s, &screen, 38.0).0, size);
                        assert!(holds(&screen, &b) && holds(&screen, &tag) && !b.intersects(&tag), "{s:?}: bar {b:?} tag {tag:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_pill_is_free_of_the_tag_and_on_the_screen() {
        let screen = Rect::new(0.0, 0.0, 1440.0, 900.0);
        let (pill, tag) = (Size::new(210.0, 34.0), Size::new(86.0, 28.0));
        let area = Rect::new(84.0, 239.0, 426.0, 366.0);
        for (x, y, w, h) in [
            (84.0, 239.0, 426.0, 366.0), (0.0, 0.0, 1440.0, 900.0), (0.0, 0.0, 300.0, 200.0), (1380.0, 400.0, 60.0, 60.0), (0.0, 300.0, 40.0, 40.0),
            (100.0, 780.0, 200.0, 120.0), (100.0, 700.0, 600.0, 200.0), (1200.0, 20.0, 240.0, 300.0), (600.0, 100.0, 80.0, 700.0),
        ] {
            let s = Rect::new(x, y, w, h);
            let t = Rect::at(bar::tag(tag, &s, &screen, bar::TOP).0, tag);
            let r = Rect::at(bar::pill(pill, &s, &t, &screen), pill);
            assert!(holds(&screen, &r) && !r.intersects(&t), "{s:?}: pill {r:?} tag {t:?}");
        }
        assert_eq!(bar::pill(pill, &area, &Rect::new(84.0, 199.0, 86.0, 28.0), &screen), Point::new(300.0, 196.0));
    }

    #[test]
    fn the_webcam_fits_its_corner() {
        for area in [Rect::new(100.0, 50.0, 800.0, 500.0), Rect::new(0.0, 0.0, 90.0, 60.0)] {
            for shape in cam::Shape::ALL {
                for size in cam::SIZES {
                    let (b, radius) = cam::bubble(shape, size, area.size());
                    assert!(radius <= b.w / 2.0 + 0.5 && radius <= b.h / 2.0 + 0.5);
                    for (right, top) in [(true, true), (true, false), (false, true), (false, false)] {
                        let at = cam::Corner { right, top };
                        let f = cam::frame(b, &area, at);
                        assert!(holds(&area, &f), "{shape:?} {size} in {area:?}");
                        assert_eq!(cam::corner(&f, (0.0, 0.0), &area), at, "it stays in its corner");
                    }
                }
            }
        }
        let area = Rect::new(0.0, 0.0, 800.0, 500.0);
        let f = cam::frame(Size::new(164.0, 164.0), &area, cam::START);
        assert!(!cam::corner(&f, (-4000.0, 0.0), &area).right, "thrown to the other side");
        assert_eq!(cam::clamp(&f.offset(900.0, 0.0), &area).max_x(), 800.0);
        assert_eq!((cam::size(0.0), cam::size(130.0), cam::size(f64::NAN)), (164.0, 124.0, 164.0));
        assert_eq!((cam::next(164.0, true), cam::next(216.0, true), cam::next(124.0, false)), (216.0, 216.0, 124.0));
    }

    #[test]
    fn full_page_takes_the_window_around_the_area() {
        let (window, screen) = (Rect::new(100.0, 50.0, 1000.0, 700.0), Rect::new(0.0, 0.0, 1440.0, 900.0));
        let around = |r: Rect, picked| page_around(&r, picked, &[window], &screen);
        assert_eq!(around(Rect::new(300.0, 200.0, 200.0, 100.0), false), window);
        let most = Rect::new(300.0, 120.0, 780.0, 620.0);
        assert_eq!(around(most, false), most);
        assert!(around(window, true) == window && around(screen, true) == window);
        let outside = Rect::new(1200.0, 800.0, 100.0, 60.0);
        assert_eq!(around(outside, false), outside);
    }
}
