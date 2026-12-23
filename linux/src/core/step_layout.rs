//! Mirrors CapioCore/StepLayout.swift: what a click of a step guide was, its words, the part of the window that is shown, and
//! the arrow. Which window it was is up to the helper (helper/watch.js), so `StepArea` is not in here.
use super::annotation::NUMBER_RADIUS;
use super::geometry::{Point, Rect, SelectionMath, Size};
use super::private_details::{self, PrivateDetail};
use super::read_text::{TextLine, TextWord};
use image::RgbaImage;

/// What was done with the mouse at a step of a guide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepPress {
    Click,
    Double,
    Right,
}

impl StepPress {
    /// `label`: the words that were clicked.
    pub fn title(self, label: Option<&str>) -> String {
        let verb = match self {
            StepPress::Click => "Click",
            StepPress::Double => "Double click",
            StepPress::Right => "Right click",
        };
        label.map_or_else(|| format!("{verb} here"), |l| format!("{verb} “{l}”"))
    }
}

/// Whether a second click makes a double click of the first: soon enough and on the same spot.
pub fn is_double(first: ((i32, i32), f64), second: ((i32, i32), f64), within_ms: f64) -> bool {
    let (dx, dy) = (second.0.0 - first.0.0, second.0.1 - first.0.1);
    second.1 - first.1 <= within_ms && f64::from(dx).hypot(f64::from(dy)) < 12.0
}

/// The words of a button, a link or a menu item, from what was read round a click.
pub mod label {
    use super::*;

    /// Longer than this it is a text, not the name of something to press.
    pub const LONGEST: usize = 40;
    /// How far next to its words a button is still pressed, in points.
    const REACH: Size = Size::new(26.0, 14.0);

    /// The words at `p`; None when there are none, or too many. All in points.
    pub fn at(p: Point, lines: &[TextLine]) -> Option<TextLine> {
        let near = lines.iter().flat_map(groups).filter(|l| l.frame().inset(-REACH.w, -REACH.h).contains(p));
        let near = near.min_by(|a, b| distance(p, &a.frame()).total_cmp(&distance(p, &b.frame())))?;
        clean(&near.text()).filter(|name| name.chars().count() <= LONGEST)?;
        Some(near)
    }

    /// Words on one line with more than a space between them are separate things: the items of a menu bar, a name and its price.
    pub fn groups(line: &TextLine) -> Vec<TextLine> {
        let mut out: Vec<Vec<TextWord>> = Vec::new();
        for w in &line.words {
            match out.last_mut() {
                Some(group) if group.last().is_some_and(|l| w.frame.x - l.frame.max_x() <= l.frame.h.max(w.frame.h) * 0.75) => group.push(w.clone()),
                _ => out.push(vec![w.clone()]),
            }
        }
        out.into_iter().map(|words| TextLine { words }).collect()
    }

    fn distance(p: Point, r: &Rect) -> f64 {
        (r.min_x() - p.x).max(p.x - r.max_x()).max(0.0).hypot((r.min_y() - p.y).max(p.y - r.max_y()).max(0.0))
    }

    /// Without the arrows, dots and plus signs that are drawn next to a name; None when nothing is left.
    pub fn clean(text: &str) -> Option<String> {
        let whole = text.replace("...", "…");
        let s = whole.trim_start_matches(|c: char| !c.is_alphanumeric() && !"€$£#@(/".contains(c));
        let s = s.trim_end_matches(|c: char| !c.is_alphanumeric() && !"€$£%?!…)/".contains(c));
        s.contains(char::is_alphanumeric).then(|| s.to_string())
    }
}

/// How much of the window is shown.
pub mod step_crop {
    use super::*;

    pub const CLOSE_UP: Size = Size::new(1000.0, 640.0);

    /// Large enough for a close up to make a difference.
    pub fn is_large(size: Size) -> bool {
        size.w > 1000.0 || size.h > 700.0
    }

    /// The part of a picture of `size` that is shown, with the click in it.
    pub fn part(size: Size, p: Point, whole: bool) -> Rect {
        if whole || !is_large(size) {
            return Rect::new(0.0, 0.0, size.w, size.h);
        }
        let (w, h) = (CLOSE_UP.w.min(size.w), CLOSE_UP.h.min(size.h));
        let at = |p: f64, close: f64, all: f64, len: f64| (p - close / 2.0).round().clamp(0.0, (all - len).max(0.0));
        Rect::new(at(p.x, CLOSE_UP.w, size.w, w), at(p.y, CLOSE_UP.h, size.h, h), w, h)
    }
}

/// The arrow to a click, with the number at its tail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepArrow {
    /// The middle of the number.
    pub badge: Point,
    pub tail: Point,
    pub tip: Point,
}

const NEAR: f64 = 14.0;
const LENGTH: f64 = 76.0;
const EDGE: f64 = 26.0;
/// Slanted and rather steep first: words run sideways, so an arrow from above or below stays off them.
const WAYS: [(f64, f64); 8] = [(0.6, 0.8), (-0.6, 0.8), (0.6, -0.8), (-0.6, -0.8), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];

impl StepArrow {
    /// From the side of `area` with most room, or when `busy` tells what there is around the click (see there), over the
    /// least of it. `label` is the words that were clicked: the tip stays off them.
    pub fn place(p: Point, label: Option<&Rect>, area: &Rect, busy: &[f64]) -> StepArrow {
        struct Option_ {
            way: (f64, f64),
            tip: f64,
            room: f64,
            calm: f64,
        }
        let inner = inner(area);
        let options: Vec<Option_> = WAYS
            .iter()
            .enumerate()
            .map(|(i, &way)| {
                let room = room(p, way, &inner);
                let calm = -busy.get(i).unwrap_or(&0.0) - if i < 4 { 0.0 } else { 0.12 } + room.min(600.0) / 6_000.0;
                Option_ { way, tip: start(p, way, label), room, calm }
            })
            .collect();
        let fits = options.iter().filter(|o| o.room >= o.tip + LENGTH).max_by(|a, b| a.calm.total_cmp(&b.calm));
        let best = fits.or_else(|| options.iter().max_by(|a, b| (a.room - a.tip).total_cmp(&(b.room - b.tip)))).unwrap_or(&options[0]);
        let far = best.tip + LENGTH.min((best.room - best.tip).max(NUMBER_RADIUS + 12.0));
        let at = |d: f64| Point::new(p.x + best.way.0 * d, p.y + best.way.1 * d);
        StepArrow { badge: at(far), tail: at(far - NUMBER_RADIUS), tip: at(best.tip) }
    }

    /// With the number where it was dragged to; it stays in the picture and off the click.
    pub fn from_badge(badge: Point, p: Point, label: Option<&Rect>, area: &Rect) -> StepArrow {
        let b = SelectionMath::clamp(badge, &inner(area));
        let (dx, dy) = (b.x - p.x, b.y - p.y);
        let long = dx.hypot(dy);
        let least = NEAR + NUMBER_RADIUS + 12.0;
        let way = if long < 1.0 { WAYS[0] } else { (dx / long, dy / long) };
        let far = long.max(least);
        let at = |d: f64| Point::new(p.x + way.0 * d, p.y + way.1 * d);
        let tip = start(p, way, label).min(far - NUMBER_RADIUS - 12.0);
        StepArrow { badge: at(far), tail: at(far - NUMBER_RADIUS), tip: at(tip) }
    }

    /// How much there is to see where an arrow could lie, 0 to 1 for each way: words and buttons round the click are better
    /// not covered. `click` in points of the picture, `scale` its pixels for a point.
    pub fn busy(image: &RgbaImage, scale: f64, click: Point) -> Vec<f64> {
        const REACH: i32 = 130;
        const SIDE: i32 = 2 * REACH;
        if scale <= 0.0 || image.width() == 0 || image.height() == 0 {
            return Vec::new();
        }
        // The square round the click in grey, one value a point. Outside the picture it is black, as nothing is there to cover.
        let grey: Vec<i32> = (0..SIDE * SIDE)
            .map(|i| {
                let at = |v: i32, c: f64| ((f64::from(v - REACH) + 0.5 + c) * scale).floor();
                mean(image, at(i % SIDE, click.x), at(i / SIDE, click.y), scale.round().max(1.0) as i64)
            })
            .collect();
        let is_edge = |x: i32, y: i32| {
            if !(1..SIDE - 1).contains(&x) || !(1..SIDE - 1).contains(&y) {
                return false;
            }
            let g = |x: i32, y: i32| grey[(y * SIDE + x) as usize];
            (g(x + 1, y) - g(x - 1, y)).abs() + (g(x, y + 1) - g(x, y - 1)).abs() > 28
        };
        let share = |v: &(f64, f64)| {
            let (mut seen, mut hits) = (0, 0);
            for d in (0..).map(|i| NEAR + 6.0 + 2.0 * f64::from(i)).take_while(|d| *d <= NEAR + LENGTH + 18.0) {
                // The number is wider than the line.
                let wide = if d > NEAR + LENGTH - 18.0 { 18 } else { 9 };
                for off in (-wide..=wide).step_by(2).map(f64::from) {
                    seen += 1;
                    hits += i32::from(is_edge(REACH + (v.0 * d - v.1 * off) as i32, REACH + (v.1 * d + v.0 * off) as i32));
                }
            }
            (f64::from(hits) / f64::from(seen.max(1)) * 3.0).min(1.0)
        };
        WAYS.iter().map(share).collect()
    }
}

/// The mean grey of `n` by `n` pixels round (x, y).
fn mean(image: &RgbaImage, x: f64, y: f64, n: i64) -> i32 {
    let (mut sum, mut count) = (0, 0);
    for dy in 0..n {
        for dx in 0..n {
            let (x, y) = (x as i64 + dx - n / 2, y as i64 + dy - n / 2);
            if x >= 0 && y >= 0 && x < i64::from(image.width()) && y < i64::from(image.height()) {
                let [r, g, b, _] = image.get_pixel(x as u32, y as u32).0.map(i32::from);
                sum += (r * 299 + g * 587 + b * 114) / 1000;
                count += 1;
            }
        }
    }
    sum / count.max(1)
}

fn inner(area: &Rect) -> Rect {
    area.inset(EDGE.min(area.w / 4.0), EDGE.min(area.h / 4.0))
}

/// How far the tip stays from the click: past the words, but never far.
fn start(p: Point, v: (f64, f64), label: Option<&Rect>) -> f64 {
    match label.map(|l| l.inset(-5.0, -5.0)).filter(|b| b.contains(p)) {
        Some(words) => room(p, v, &words).max(NEAR).min(60.0),
        None => NEAR,
    }
}

/// From `p` to the edge of `r`; 0 when it is outside.
fn room(p: Point, v: (f64, f64), r: &Rect) -> f64 {
    if r.w <= 1.0 || r.h <= 1.0 {
        return 0.0;
    }
    if !r.contains(p) {
        // Close to the edge the way back in counts.
        let q = SelectionMath::clamp(p, r);
        if (q.x - p.x) * v.0 < 0.0 || (q.y - p.y) * v.1 < 0.0 {
            return 0.0;
        }
        let inside = Point::new(q.x.max(r.min_x() + 0.01).min(r.max_x() - 0.01), q.y.max(r.min_y() + 0.01).min(r.max_y() - 0.01));
        return room(inside, v, r);
    }
    let to = |p: f64, v: f64, low: f64, high: f64| {
        if v > 0.0 {
            (high - p) / v
        } else if v < 0.0 {
            (low - p) / v
        } else {
            f64::INFINITY
        }
    };
    to(p.x, v.0, r.min_x(), r.max_x()).min(to(p.y, v.1, r.min_y(), r.max_y()))
}

/// `text` without what is covered in the pictures. In an automatic title everything private goes, also what was read there only.
pub fn masked(text: &str, covered: &[PrivateDetail], is_automatic: bool) -> String {
    let mut out: Vec<char> = text.chars().collect();
    if is_automatic {
        for (kind, r) in private_details::find_in_text(text).into_iter().rev() {
            out.splice(r, kind.label().chars());
        }
    }
    covered.iter().fold(out.into_iter().collect(), |text, d| replaced(&text, &d.text, d.kind.label()))
}

/// Every `from` in `text`, in any case, as `to`.
fn replaced(text: &str, from: &str, to: &str) -> String {
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let (text, from): (Vec<char>, Vec<char>) = (text.chars().collect(), from.chars().collect());
    let (mut out, mut i) = (String::new(), 0);
    while i < text.len() {
        let is_here = !from.is_empty() && text.len() - i >= from.len() && from.iter().zip(&text[i..]).all(|(a, b)| same(*a, *b));
        if is_here {
            out.push_str(to);
            i += from.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::private_details::PrivateKind;

    fn words(all: &[(&str, f64, f64)], y: f64) -> TextLine {
        TextLine { words: all.iter().map(|(t, x, w)| TextWord::new(t, Rect::new(*x, y, *w, 14.0))).collect() }
    }

    #[test]
    fn the_words_that_were_clicked() {
        let bar = words(&[("Bikes", 0.0, 34.0), ("Workshop", 60.0, 62.0), ("Visit", 150.0, 30.0)], 10.0);
        let button = words(&[("Add", 20.0, 26.0), ("to", 50.0, 14.0), ("cart", 68.0, 28.0)], 60.0);
        let lines = [bar, button];
        let at = |x: f64, y: f64| label::at(Point::new(x, y), &lines).map(|l| l.text());
        assert_eq!((at(80.0, 16.0).as_deref(), at(160.0, 18.0).as_deref()), (Some("Workshop"), Some("Visit")), "one item of a row");
        assert_eq!((at(60.0, 66.0).as_deref(), at(115.0, 80.0).as_deref()), (Some("Add to cart"), Some("Add to cart")), "also next to them");
        assert_eq!((at(300.0, 66.0), at(60.0, 120.0)), (None, None), "nothing where no words are");
        let long: Vec<(&str, f64, f64)> = (0..12).map(|i| ("lengthy", f64::from(i) * 50.0, 46.0)).collect();
        assert_eq!(label::at(Point::new(100.0, 16.0), &[words(&long, 10.0)]), None, "a sentence is not the name of a button");
    }

    #[test]
    fn titles() {
        assert_eq!(StepPress::Click.title(Some("Save")), "Click “Save”");
        assert_eq!(StepPress::Double.title(None), "Double click here");
        assert_eq!(StepPress::Right.title(Some("Costa 3")), "Right click “Costa 3”");
        for (from, to) in [
            ("+ New", Some("New")),
            ("Save As...", Some("Save As…")),
            ("File ›", Some("File")),
            ("€ 890", Some("€ 890")),
            ("• •", None),
            ("Colour (dark)", Some("Colour (dark)")),
        ] {
            assert_eq!(label::clean(from).as_deref(), to, "{from}");
        }
    }

    #[test]
    fn two_clicks_are_one_double_click() {
        let first = ((100, 100), 1_000.0);
        assert!(is_double(first, ((102, 99), 1_300.0), 400.0));
        assert!(!is_double(first, ((102, 99), 1_500.0), 400.0), "too late");
        assert!(!is_double(first, ((112, 100), 1_100.0), 400.0), "somewhere else");
    }

    #[test]
    fn a_close_up_stays_inside() {
        let large = Size::new(1400.0, 860.0);
        assert_eq!(step_crop::part(large, Point::new(1390.0, 5.0), false), Rect::new(400.0, 0.0, 1000.0, 640.0));
        assert_eq!(step_crop::part(large, Point::new(0.0, 0.0), true), Rect::new(0.0, 0.0, 1400.0, 860.0), "the whole window");
        assert!(!step_crop::is_large(Size::new(1000.0, 700.0)));
        let narrow = step_crop::part(Size::new(390.0, 844.0), Point::new(100.0, 800.0), false);
        assert_eq!(narrow, Rect::new(0.0, 204.0, 390.0, 640.0), "a narrow window keeps its width");
    }

    #[test]
    fn the_arrow_stays_in_the_picture() {
        let area = Rect::new(76.0, 60.0, 728.0, 480.0);
        for (x, y) in [(80.0, 62.0), (800.0, 536.0), (440.0, 300.0), (90.0, 530.0), (790.0, 70.0)] {
            let a = StepArrow::place(Point::new(x, y), None, &area, &[]);
            let away = (a.tip.x - x).hypot(a.tip.y - y);
            assert!(area.inset(20.0, 20.0).contains(a.badge) && (away - 14.0).abs() < 0.01, "{a:?} for {x} {y}");
            assert!((a.tail.x - a.tip.x).hypot(a.tail.y - a.tip.y) >= 12.0, "it can be seen for {x} {y}");
        }
        let place = |x: f64, y: f64| StepArrow::place(Point::new(x, y), None, &area, &[]).badge;
        assert!(place(100.0, 100.0).x > 100.0 && place(780.0, 520.0).y < 520.0, "from the side with most room");
        let label = Rect::new(380.0, 292.0, 120.0, 16.0);
        assert!(!label.contains(StepArrow::place(Point::new(440.0, 300.0), Some(&label), &area, &[]).tip), "the tip stays off the words");
        let tiny = StepArrow::place(Point::new(20.0, 10.0), None, &Rect::new(0.0, 0.0, 60.0, 30.0), &[]);
        let none = StepArrow::place(Point::default(), None, &Rect::default(), &[]);
        assert!(tiny.badge.x.is_finite() && tiny.badge.y.is_finite() && none.tip.x.is_finite());
    }

    #[test]
    fn the_arrow_comes_from_a_calm_side() {
        // Something to read right under the click on the right: the arrow comes from elsewhere.
        let mut image = RgbaImage::from_pixel(800, 600, image::Rgba([255; 4]));
        for x in (410..560).step_by(8).flat_map(|x| x..x + 4) {
            (320..440).for_each(|y| image.put_pixel(x, y, image::Rgba([0, 0, 0, 255])));
        }
        let click = Point::new(200.0, 150.0);
        let busy = StepArrow::busy(&image, 2.0, click);
        assert!(busy.len() == 8 && busy[0] > 0.3 && busy[3] == 0.0, "{busy:?}");
        let calm = StepArrow::place(click, None, &Rect::new(0.0, 0.0, 400.0, 300.0), &busy);
        assert!(!(calm.badge.x > 200.0 && calm.badge.y > 150.0), "not over what is there");
    }

    #[test]
    fn a_dragged_number_keeps_its_arrow() {
        let (area, click) = (Rect::new(0.0, 0.0, 700.0, 400.0), Point::new(300.0, 200.0));
        let a = StepArrow::from_badge(Point::new(450.0, 120.0), click, None, &area);
        assert!((a.badge.x - 450.0).abs() < 0.01 && (a.badge.y - 120.0).abs() < 0.01);
        assert!(((a.tip.x - 300.0).hypot(a.tip.y - 200.0) - 14.0).abs() < 0.01, "it still points at the click");
        assert!(area.contains(StepArrow::from_badge(Point::new(2_000.0, -90.0), click, None, &area).badge), "it stays in the picture");
        let close = StepArrow::from_badge(click, click, None, &area);
        assert!((close.tail.x - close.tip.x).hypot(close.tail.y - close.tip.y) >= 11.99, "never on the click itself");
    }

    #[test]
    fn nothing_private_in_the_words() {
        let mail = PrivateDetail { kind: PrivateKind::Email, text: "ana@velonorte.test".into(), frame: Rect::default() };
        assert_eq!(masked("Click “ana@velonorte.test”", &[], true), "Click “Email”");
        assert_eq!(masked("Mail Ana@velonorte.test or info@shop.test", &[mail], false), "Mail Email or info@shop.test", "typed words: only what is covered");
    }
}
