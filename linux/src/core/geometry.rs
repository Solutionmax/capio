//! Mirrors CapioCore/Geometry.swift. OWNER: capture agent (B). `Rect` is shared; keep its fields.
//! Selection math in logical pixels with a top left origin, as the overlay and the frozen picture use them.
//! `ToastPlacement` is not ported: it works in macOS screen coordinates; the toast is placed by the helper.

/// A rectangle in logical pixels (GTK units), origin top left.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }
}

impl Size {
    pub const fn new(w: f64, h: f64) -> Size {
        Size { w, h }
    }
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn at(origin: Point, size: Size) -> Rect {
        Rect::new(origin.x, origin.y, size.w, size.h)
    }

    pub fn min_x(&self) -> f64 {
        self.x.min(self.x + self.w)
    }
    pub fn max_x(&self) -> f64 {
        self.x.max(self.x + self.w)
    }
    pub fn min_y(&self) -> f64 {
        self.y.min(self.y + self.h)
    }
    pub fn max_y(&self) -> f64 {
        self.y.max(self.y + self.h)
    }
    pub fn mid_x(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn mid_y(&self) -> f64 {
        self.y + self.h / 2.0
    }
    pub fn origin(&self) -> Point {
        Point::new(self.x, self.y)
    }
    pub fn size(&self) -> Size {
        Size::new(self.w, self.h)
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// Like CGRect: the left and top edges count, the right and bottom ones do not.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min_x() && p.x < self.max_x() && p.y >= self.min_y() && p.y < self.max_y()
    }

    /// True when the two share some area; touching edges do not count.
    pub fn intersects(&self, o: &Rect) -> bool {
        !self.is_empty()
            && !o.is_empty()
            && self.min_x() < o.max_x()
            && o.min_x() < self.max_x()
            && self.min_y() < o.max_y()
            && o.min_y() < self.max_y()
    }

    /// The shared part, or an empty rect when there is none.
    pub fn intersection(&self, o: &Rect) -> Rect {
        let x0 = self.min_x().max(o.min_x());
        let y0 = self.min_y().max(o.min_y());
        let x1 = self.max_x().min(o.max_x());
        let y1 = self.max_y().min(o.max_y());
        if x1 < x0 || y1 < y0 {
            return Rect::default();
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// The smallest rect holding both.
    pub fn union(&self, o: &Rect) -> Rect {
        let x0 = self.min_x().min(o.min_x());
        let y0 = self.min_y().min(o.min_y());
        Rect::new(x0, y0, self.max_x().max(o.max_x()) - x0, self.max_y().max(o.max_y()) - y0)
    }

    /// Smaller by `dx` on the left and right and `dy` at the top and bottom (negative grows it).
    pub fn inset(&self, dx: f64, dy: f64) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }

    pub fn offset(&self, dx: f64, dy: f64) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

/// The eight grips on a selection, clockwise from the top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    pub const ALL: [Handle; 8] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Right,
        Handle::BottomRight,
        Handle::Bottom,
        Handle::BottomLeft,
        Handle::Left,
    ];

    /// The CSS cursor name for resizing with this grip.
    pub fn cursor(self) -> &'static str {
        match self {
            Handle::TopLeft => "nw-resize",
            Handle::Top => "n-resize",
            Handle::TopRight => "ne-resize",
            Handle::Right => "e-resize",
            Handle::BottomRight => "se-resize",
            Handle::Bottom => "s-resize",
            Handle::BottomLeft => "sw-resize",
            Handle::Left => "w-resize",
        }
    }
}

/// Selection math in view points with a top left origin.
pub struct SelectionMath;

impl SelectionMath {
    /// Below this a drag counts as a click.
    pub const MIN_SIZE: f64 = 4.0;

    pub fn clamp(p: Point, b: &Rect) -> Point {
        Point::new(p.x.max(b.min_x()).min(b.max_x()), p.y.max(b.min_y()).min(b.max_y()))
    }

    /// The rect spanned by a drag in any direction, kept inside `bounds`.
    pub fn rect(a: Point, b: Point, bounds: &Rect) -> Rect {
        let p = Self::clamp(a, bounds);
        let q = Self::clamp(b, bounds);
        Rect::new(p.x.min(q.x), p.y.min(q.y), (p.x - q.x).abs(), (p.y - q.y).abs())
    }

    pub fn point(h: Handle, r: &Rect) -> Point {
        match h {
            Handle::TopLeft => Point::new(r.min_x(), r.min_y()),
            Handle::Top => Point::new(r.mid_x(), r.min_y()),
            Handle::TopRight => Point::new(r.max_x(), r.min_y()),
            Handle::Right => Point::new(r.max_x(), r.mid_y()),
            Handle::BottomRight => Point::new(r.max_x(), r.max_y()),
            Handle::Bottom => Point::new(r.mid_x(), r.max_y()),
            Handle::BottomLeft => Point::new(r.min_x(), r.max_y()),
            Handle::Left => Point::new(r.min_x(), r.mid_y()),
        }
    }

    /// The grip under `p`, corners first so a small selection still resizes diagonally.
    pub fn handle(p: Point, r: &Rect) -> Option<Handle> {
        Self::handle_within(p, r, 8.0)
    }

    pub fn handle_within(p: Point, r: &Rect, radius: f64) -> Option<Handle> {
        use Handle::*;
        [TopLeft, TopRight, BottomRight, BottomLeft, Top, Right, Bottom, Left].into_iter().find(|h| {
            let q = Self::point(*h, r);
            (q.x - p.x).abs() <= radius && (q.y - p.y).abs() <= radius
        })
    }

    /// Drags one grip to `p`; the opposite edges stay where they are. Crossing over flips cleanly.
    pub fn resize(r: &Rect, h: Handle, p: Point, bounds: &Rect) -> Rect {
        use Handle::*;
        let q = Self::clamp(p, bounds);
        let min_x = if matches!(h, TopLeft | BottomLeft | Left) { q.x } else { r.min_x() };
        let max_x = if matches!(h, TopRight | BottomRight | Right) { q.x } else { r.max_x() };
        let min_y = if matches!(h, TopLeft | TopRight | Top) { q.y } else { r.min_y() };
        let max_y = if matches!(h, BottomLeft | BottomRight | Bottom) { q.y } else { r.max_y() };
        Rect::new(min_x.min(max_x), min_y.min(max_y), (max_x - min_x).abs(), (max_y - min_y).abs())
    }

    /// Moves `r` by (`dx`, `dy`), never past the edges of `bounds`.
    pub fn move_by(r: &Rect, dx: f64, dy: f64, bounds: &Rect) -> Rect {
        let x = (r.min_x() + dx).max(bounds.min_x()).min(bounds.max_x() - r.w);
        let y = (r.min_y() + dy).max(bounds.min_y()).min(bounds.max_y() - r.h);
        Rect::new(x, y, r.w, r.h)
    }

    /// A rect in global logical pixels as a rect on a monitor whose top left is `origin`.
    pub fn local(r: &Rect, origin: Point) -> Rect {
        r.offset(-origin.x, -origin.y)
    }

    /// What a click without a drag takes: the frontmost window under the point, else the whole screen.
    pub fn pick(windows: &[Rect], p: Point, bounds: &Rect) -> Rect {
        windows.iter().find(|w| w.contains(p)).copied().unwrap_or(*bounds).intersection(bounds)
    }

    /// Whole pixels for cropping an image captured at `scale`.
    pub fn pixel_rect(r: &Rect, scale: f64) -> Rect {
        let x = (r.min_x() * scale).round();
        let y = (r.min_y() * scale).round();
        Rect::new(x, y, (r.max_x() * scale).round() - x, (r.max_y() * scale).round() - y)
    }

    /// The tool strip sits above the selection: on its left edge, or centred when the selection is narrower.
    /// Without room above it moves inside the selection.
    pub fn strip_origin(s: &Rect, strip: Size, bounds: &Rect, gap: f64) -> Point {
        let wanted = if s.w >= strip.w { s.min_x() } else { s.mid_x() - strip.w / 2.0 };
        let x = wanted.max(bounds.min_x() + 8.0).min(bounds.max_x() - strip.w - 8.0);
        let above = s.min_y() - gap - strip.h;
        Point::new(x, if above >= bounds.min_y() + 4.0 { above } else { s.min_y() + gap })
    }

    /// The round buttons and the tool strip together, so one never covers the other. The bar keeps its own place
    /// (under, above, inside); the strip takes the first free spot of: above the selection, on top of the bar when
    /// the bar went above, inside the selection, under the bar, on top of the bar.
    pub fn tools(s: &Rect, bar: Size, strip: Size, bounds: &Rect, gap: f64) -> (Point, Point) {
        let bar = Rect::at(Self::bar_origin(s, bar, bounds, 8.0), bar);
        let x = Self::strip_origin(s, strip, bounds, gap).x;
        let on_top = bar.min_y() - gap - strip.h;
        let mut ys = vec![s.min_y() - gap - strip.h];
        if bar.max_y() <= s.min_y() {
            ys.push(on_top);
        }
        ys.extend([s.min_y() + gap, bar.max_y() + gap, on_top]);
        let free = ys.into_iter().find(|y| {
            let r = Rect::new(x, *y, strip.w, strip.h);
            r.min_y() >= bounds.min_y() + 4.0 && r.max_y() <= bounds.max_y() - 4.0 && !r.intersects(&bar)
        });
        // A screen too small for both keeps the old spot inside the selection
        (bar.origin(), Point::new(x, free.unwrap_or(s.min_y() + gap)))
    }

    /// Where the round buttons go: under the selection, else above it, else inside along the bottom.
    pub fn bar_origin(s: &Rect, bar: Size, bounds: &Rect, gap: f64) -> Point {
        let x = (s.mid_x() - bar.w / 2.0).max(bounds.min_x() + 8.0).min(bounds.max_x() - bar.w - 8.0);
        if s.max_y() + gap + bar.h <= bounds.max_y() - 8.0 {
            return Point::new(x, s.max_y() + gap);
        }
        if s.min_y() - gap - bar.h >= bounds.min_y() + 8.0 {
            return Point::new(x, s.min_y() - gap - bar.h);
        }
        Point::new(x, s.max_y() - gap - bar.h)
    }
}

/// The row under the selection: the size on the left, then one wide Screenshot button with the small
/// screencast and GIF circles beside it, the pin, and settings on the right corner.
/// Positions are left edges, in points from the bar's left.
pub struct BarLayout;

impl BarLayout {
    pub const WHITE: f64 = 48.0;
    pub const PRIME: f64 = 56.0;
    pub const SMALL: f64 = 44.0;
    pub const GHOST: f64 = 40.0;
    /// The Screenshot button: as tall as `PRIME`, wide enough for its word and the Return key.
    pub const WIDE: f64 = 200.0;
    pub const GAP: f64 = 10.0;
    /// Room for the shadow around the buttons.
    pub const PAD: f64 = 6.0;
    /// Room kept at the left for the size label.
    pub const LABEL: f64 = 150.0;
    const GROUP: f64 = Self::WIDE + Self::GAP + Self::SMALL + Self::GAP + Self::SMALL;
    /// Narrowest bar in which nothing overlaps.
    pub const MIN_WIDTH: f64 = Self::LABEL + Self::GAP + Self::GROUP + 8.0 + Self::GHOST + Self::GAP + Self::WHITE;

    /// As wide as the selection, never narrower than `MIN_WIDTH` or wider than the screen.
    pub fn width(selection: &Rect, bounds: &Rect) -> f64 {
        selection.w.max(Self::MIN_WIDTH).min(bounds.w - 16.0 - 2.0 * Self::PAD).max(Self::MIN_WIDTH)
    }

    /// Left edges of the size label, screenshot, screencast, GIF, pin, settings.
    /// The group is centred, but never closer to the size label than one gap.
    pub fn slots(width: f64) -> [f64; 6] {
        let start = (Self::LABEL + Self::GAP).max(((width - Self::GROUP) / 2.0).round());
        [
            0.0,
            start,
            start + Self::WIDE + Self::GAP,
            start + Self::WIDE + Self::SMALL + 2.0 * Self::GAP,
            start + Self::GROUP + 8.0,
            width - Self::WHITE,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect::new(x, y, w, h)
    }
    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }
    const SCREEN: Rect = Rect::new(0.0, 0.0, 1000.0, 600.0);
    const SEL: Rect = Rect::new(100.0, 100.0, 200.0, 100.0);

    #[test]
    fn selection_math_matches_the_mac() {
        assert_eq!(SelectionMath::rect(p(300.0, 200.0), p(100.0, 50.0), &SCREEN), r(100.0, 50.0, 200.0, 150.0));
        assert_eq!(SelectionMath::rect(p(900.0, 500.0), p(1200.0, 900.0), &SCREEN), r(900.0, 500.0, 100.0, 100.0));
        assert_eq!(SelectionMath::handle(p(103.0, 98.0), &SEL), Some(Handle::TopLeft));
        assert_eq!(SelectionMath::handle(p(200.0, 200.0), &SEL), Some(Handle::Bottom));
        assert_eq!(SelectionMath::handle(p(200.0, 150.0), &SEL), None);
        assert_eq!(SelectionMath::resize(&SEL, Handle::Right, p(350.0, 999.0), &SCREEN), r(100.0, 100.0, 250.0, 100.0));
        assert_eq!(SelectionMath::resize(&SEL, Handle::Left, p(400.0, 0.0), &SCREEN), r(300.0, 100.0, 100.0, 100.0));
        assert_eq!(SelectionMath::move_by(&SEL, 2000.0, -500.0, &SCREEN), r(800.0, 0.0, 200.0, 100.0));
        assert_eq!(SelectionMath::pixel_rect(&r(10.3, 5.6, 100.4, 50.2), 2.0), r(21.0, 11.0, 200.0, 101.0));
    }

    #[test]
    fn bar_goes_under_above_or_inside() {
        let bar = Size::new(300.0, 44.0);
        assert_eq!(SelectionMath::bar_origin(&SEL, bar, &SCREEN, 16.0).y, 216.0);
        assert_eq!(SelectionMath::bar_origin(&r(0.0, 500.0, 1000.0, 100.0), bar, &SCREEN, 16.0).y, 440.0);
        assert_eq!(SelectionMath::bar_origin(&SCREEN, bar, &SCREEN, 16.0).y, 540.0);
    }

    #[test]
    fn bar_layout_matches_the_mac() {
        assert_eq!(BarLayout::slots(600.0), [0.0, 160.0, 370.0, 424.0, 476.0, 552.0]);
        assert_eq!(BarLayout::slots(1000.0)[1], 346.0);
        assert_eq!(BarLayout::width(&r(0.0, 0.0, 120.0, 80.0), &SCREEN), BarLayout::MIN_WIDTH);
        assert_eq!(BarLayout::width(&SEL.inset(-200.0, 0.0), &SCREEN), 600.0);
        assert_eq!(BarLayout::width(&SCREEN, &SCREEN), SCREEN.w - 28.0);
        let narrow = BarLayout::slots(BarLayout::MIN_WIDTH);
        assert!(narrow[0] + BarLayout::LABEL < narrow[1] && narrow[4] + BarLayout::GHOST <= narrow[5]);
        assert_eq!(BarLayout::MIN_WIDTH, 574.0);
    }

    #[test]
    fn buttons_and_tools_never_overlap_and_stay_on_screen() {
        let screen = r(0.0, 0.0, 1512.0, 982.0);
        let bar_h = BarLayout::PRIME + 2.0 * BarLayout::PAD;
        let strip = Size::new(430.0, 40.0);
        let mut clashes = Vec::new();
        for y in (0..=960).step_by(20) {
            for h in [20, 60, 120, 300, 600, 982] {
                if (y + h) as f64 > screen.max_y() {
                    continue;
                }
                for x in [0, 300, 900] {
                    for w in [40, 400, 1512] {
                        if (x + w) as f64 > screen.max_x() {
                            continue;
                        }
                        let s = r(x as f64, y as f64, w as f64, h as f64);
                        let bar_w = BarLayout::width(&s, &screen) + 2.0 * BarLayout::PAD;
                        let (b, t) = SelectionMath::tools(&s, Size::new(bar_w, bar_h), strip, &screen, 10.0);
                        let bar = Rect::at(b, Size::new(bar_w, bar_h));
                        let st = Rect::at(t, strip);
                        let inside = |q: &Rect| q.intersection(&screen) == *q;
                        if bar.intersects(&st) || !inside(&bar) || !inside(&st) {
                            clashes.push(s);
                        }
                    }
                }
            }
        }
        assert!(clashes.is_empty(), "first clash {:?} of {}", clashes.first(), clashes.len());
    }

    #[test]
    fn tool_strip_places_like_the_mac() {
        let strip = Size::new(430.0, 40.0);
        let at = |s: Rect| SelectionMath::strip_origin(&s, strip, &SCREEN, 10.0);
        assert_eq!(at(r(244.0, 166.0, 524.0, 274.0)), p(244.0, 116.0));
        assert_eq!(at(r(330.0, 230.0, 300.0, 140.0)), p(265.0, 180.0));
        assert_eq!(at(r(0.0, 20.0, 1000.0, 500.0)), p(8.0, 30.0));
        assert_eq!(at(r(900.0, 300.0, 100.0, 100.0)).x, 562.0);
    }

    #[test]
    fn a_click_picks_the_front_window_or_the_screen() {
        let wins = [r(100.0, 100.0, 300.0, 200.0), r(0.0, 50.0, 900.0, 700.0)];
        assert_eq!(SelectionMath::pick(&wins, p(150.0, 150.0), &SCREEN), wins[0]);
        assert_eq!(SelectionMath::pick(&wins, p(50.0, 400.0), &SCREEN), r(0.0, 50.0, 900.0, 550.0));
        assert_eq!(SelectionMath::pick(&wins, p(950.0, 10.0), &SCREEN), SCREEN);
        assert_eq!(SelectionMath::local(&r(1940.0, 30.0, 10.0, 10.0), p(1920.0, 0.0)), r(20.0, 30.0, 10.0, 10.0));
    }

    #[test]
    fn rect_edges_behave_like_cgrect() {
        assert!(SEL.contains(p(100.0, 100.0)) && !SEL.contains(p(300.0, 150.0)));
        assert!(!r(0.0, 0.0, 10.0, 10.0).intersects(&r(10.0, 0.0, 10.0, 10.0)));
        assert!(r(0.0, 0.0, 10.0, 10.0).intersection(&r(20.0, 0.0, 5.0, 5.0)).is_empty());
        assert_eq!(r(0.0, 0.0, 10.0, 10.0).union(&r(20.0, -5.0, 5.0, 5.0)), r(0.0, -5.0, 25.0, 15.0));
    }
}
