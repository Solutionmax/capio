//! Mirrors CapioCore/StepPage.swift and the sheets of StepFile.swift: where everything is on the page of a guide, on the
//! screen, in the picture and in the PDF. White, one column, the numbers hanging to the left of it, in points of a page of
//! 860 wide. How high words are is measured with pango (`ui/guide/page.rs`) and comes in from outside.
use super::annotation::Rgba;
use super::geometry::{Point, Rect, Size};
use super::step_layout::StepArrow;
use chrono::{DateTime, Local, Utc};
use std::ops::Range;

/// The three kinds of text on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepText {
    Head,
    Title,
    Note,
}

impl StepText {
    pub fn size(self) -> f64 {
        match self {
            StepText::Head => 36.0,
            StepText::Title => 22.0,
            StepText::Note => 17.0,
        }
    }

    /// From one line to the next.
    pub fn line_height(self) -> f64 {
        match self {
            StepText::Head => 43.0,
            StepText::Title => 29.0,
            StepText::Note => 25.0,
        }
    }

    pub fn tracking(self) -> f64 {
        if self == StepText::Head { -0.4 } else { 0.0 }
    }

    pub fn color(self) -> Rgba {
        Rgba::hex(if self == StepText::Note { 0x47515B } else { 0x14181D })
    }
}

/// How high `text` is in a width.
pub type Measure<'a> = &'a dyn Fn(StepText, &str, f64) -> f64;

/// One step as it is on the page.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StepItem {
    pub number: u32,
    pub title: String,
    /// Empty: no line for it.
    pub note: String,
    /// The part of the screen in the picture, in points, and where in it was clicked.
    pub picture: Size,
    pub click: Point,
    /// The words that were clicked.
    pub label: Option<Rect>,
    /// See `StepArrow::busy`.
    pub busy: Vec<f64>,
    /// Where the number was dragged to, in points of the picture. None: Capio picks a place.
    pub badge: Option<Point>,
}

/// Where everything of a step is, from the top left of its own block.
#[derive(Clone, Debug, PartialEq)]
pub struct StepBlock {
    pub height: f64,
    pub badge: Point,
    pub title: Rect,
    pub note: Option<Rect>,
    pub picture: Rect,
    /// Page points for a point of the screen.
    pub zoom: f64,
    pub arrow: StepArrow,
}

impl StepBlock {
    /// How round the corners of the picture are: at least as round as those of a window of Ubuntu (15 on 26.04), or a bit
    /// of the desktop shows in them.
    pub fn radius(&self) -> f64 {
        (16.0 * self.zoom).max(12.0).min(self.picture.w.min(self.picture.h) / 2.0)
    }
}

pub const WIDTH: f64 = 860.0;
/// The one line everything starts on; the numbers are left of it.
pub const LEFT: f64 = 76.0;
pub const COLUMN: f64 = 728.0;
pub const TOP: f64 = 60.0;
pub const BOTTOM: f64 = 68.0;
/// Between two steps.
pub const GAP: f64 = 56.0;
/// Under the name of the guide, on top of the first step.
pub const UNDER_HEAD: f64 = 38.0;
const OVER_NOTE: f64 = 5.0;
const OVER_PICTURE: f64 = 17.0;
const TALLEST: f64 = 700.0;

/// The place for the name of the guide.
pub fn head_rect(text: &str, measure: Measure) -> Rect {
    Rect::new(LEFT, TOP, COLUMN, measure(StepText::Head, text, COLUMN))
}

/// From the top of the page to the first step.
pub fn start(head: &str, measure: Measure) -> f64 {
    if head.is_empty() { TOP } else { head_rect(head, measure).max_y() + UNDER_HEAD }
}

/// `squeeze`: the picture this much smaller, to fit a sheet of paper.
pub fn block(s: &StepItem, squeeze: f64, measure: Measure) -> StepBlock {
    let title = Rect::new(LEFT, 0.0, COLUMN, measure(StepText::Title, &s.title, COLUMN));
    let note = (!s.note.is_empty()).then(|| Rect::new(LEFT, title.max_y() + OVER_NOTE, COLUMN, measure(StepText::Note, &s.note, COLUMN)));
    let size = Size::new(s.picture.w.max(1.0), s.picture.h.max(1.0));
    // Never larger than it was on the screen.
    let zoom = (COLUMN / size.w).min(TALLEST / size.h).min(1.0) * squeeze;
    let picture = Rect::new(LEFT, (note.unwrap_or(title).max_y() + OVER_PICTURE).round(), (size.w * zoom).round(), (size.h * zoom).round());
    let at = |p: Point| Point::new(picture.x + p.x * zoom, picture.y + p.y * zoom);
    let label = s.label.map(|l| Rect::at(at(l.origin()), Size::new(l.w * zoom, l.h * zoom)));
    let arrow = match s.badge {
        Some(badge) => StepArrow::from_badge(at(badge), at(s.click), label.as_ref(), &picture),
        None => StepArrow::place(at(s.click), label.as_ref(), &picture, &s.busy),
    };
    let badge = Point::new(LEFT - 36.0, StepText::Title.line_height() / 2.0);
    StepBlock { height: picture.max_y(), badge, title, note, picture, zoom, arrow }
}

pub fn height(head: &str, steps: &[StepItem], measure: Measure) -> f64 {
    let blocks: f64 = steps.iter().map(|s| block(s, 1.0, measure).height).sum();
    start(head, measure) + blocks + GAP * steps.len().saturating_sub(1) as f64 + BOTTOM
}

/// Pixels for a point in one long picture: 2, or less for a very long guide. None: too long for one picture.
pub fn scale(height: f64, limit: usize) -> Option<f64> {
    [2.0, 1.5, 1.0].into_iter().find(|k| height * k <= limit as f64)
}

/// The steps on one sheet of A4. `squeeze`: how much smaller their pictures are, `zoom`: everything, for a step that is
/// longer than a sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub steps: Range<usize>,
    pub squeeze: f64,
    pub zoom: f64,
}

/// In points of a printer.
pub const PAPER: Size = Size::new(595.28, 841.89);
/// The height of a sheet in points of the page.
pub const SHEET_HEIGHT: f64 = PAPER.h / PAPER.w * WIDTH;
/// Smaller is fine when one more step then fits on the sheet: two whole windows with the name of the guide over them do.
const LEAST_SQUEEZE: f64 = 0.72;

/// Divides the steps over the sheets: a step is never split.
pub fn sheets(head: &str, steps: &[StepItem], measure: Measure) -> Vec<Sheet> {
    let mut out: Vec<Sheet> = Vec::new();
    let mut from = 0;
    while from < steps.len() {
        let room = SHEET_HEIGHT - if out.is_empty() { start(head, measure) } else { TOP } - BOTTOM;
        let (mut end, mut texts, mut pictures) = (from, 0.0, 0.0);
        while end < steps.len() {
            let b = block(&steps[end], 1.0, measure);
            let more = b.height - b.picture.h + if end > from { GAP } else { 0.0 };
            if end > from && texts + more + (pictures + b.picture.h) * LEAST_SQUEEZE > room {
                break;
            }
            texts += more;
            pictures += b.picture.h;
            end += 1;
        }
        let squeeze = ((room - texts) / pictures).max(0.3).min(1.0);
        out.push(Sheet { steps: from..end, squeeze, zoom: (room / (texts + pictures * squeeze)).min(1.0) });
        from = end;
    }
    // The pictures of all sheets the same width, when that is only a little less.
    let even = out.iter().map(|s| s.squeeze).filter(|s| *s >= LEAST_SQUEEZE).fold(1.0, f64::min);
    out.into_iter().map(|s| Sheet { squeeze: s.squeeze.min(even), ..s }).collect()
}

/// The name of the guide as the name of a file; the date when it has none.
pub fn file_name(head: &str, date: DateTime<Utc>, is_taken: impl Fn(&str) -> bool) -> String {
    let plain: String = head.chars().map(|c| if c.is_control() || "/:\\\u{2028}\u{2029}".contains(c) { ' ' } else { c }).collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = words.trim_start_matches('.').chars().take(80).collect();
    let stem = match name.trim() {
        "" => format!("Step guide {}", date.with_timezone(&Local).format("%Y-%m-%d at %H.%M.%S")),
        name => name.to_string(),
    };
    let first = format!("{stem}.pdf");
    if !is_taken(&first) {
        return first;
    }
    (2u32..).map(|n| format!("{stem} ({n}).pdf")).find(|name| !is_taken(name)).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As if every letter were half as wide as it is high.
    fn measure(text: StepText, words: &str, width: f64) -> f64 {
        let lines: f64 = words.split('\n').map(|l| (l.chars().count() as f64 * text.size() * 0.5 / width).ceil().max(1.0)).sum();
        lines * text.line_height()
    }

    fn step(number: u32, title: &str, note: &str, picture: Size) -> StepItem {
        StepItem { number, title: title.into(), note: note.into(), picture, click: Point::new(picture.w / 2.0, picture.h / 2.0), ..StepItem::default() }
    }

    fn plain(number: u32) -> StepItem {
        step(number, "Click “Save”", "", Size::new(1000.0, 640.0))
    }

    #[test]
    fn where_things_are() {
        let of = |s: &StepItem| block(s, 1.0, &measure);
        let one = of(&plain(1));
        assert!(one.picture.w == COLUMN && (one.picture.h - COLUMN * 0.64).abs() <= 1.0, "a close up fills the column");
        assert_eq!(of(&step(1, "Click “Save”", "One line", Size::new(1000.0, 640.0))).height, one.height + 25.0 + 5.0, "a note takes its own room");
        let long = of(&step(1, &"Click the button ".repeat(12), "", Size::new(1000.0, 640.0)));
        assert!(long.title.h >= 3.0 * 29.0 && long.picture.y > long.title.max_y(), "a long title wraps, the picture goes down");
        let small = of(&step(1, "", "", Size::new(420.0, 180.0)));
        assert_eq!((small.picture.size(), small.zoom), (Size::new(420.0, 180.0), 1.0), "a small window is not blown up");
        assert!(of(&step(1, "", "", Size::new(390.0, 1400.0))).picture.h <= 700.0, "a tall window fits");
        let two = [plain(1), plain(2)];
        assert!(height("", &two, &measure) < height("How to", &two, &measure), "no name, no room for it");
        assert_eq!((scale(10_000.0, 30_000), scale(29_000.0, 30_000), scale(31_000.0, 30_000)), (Some(2.0), Some(1.0), None));
        let dragged = of(&StepItem { badge: Some(Point::new(100.0, 100.0)), ..plain(1) });
        assert!((dragged.arrow.badge.x - (LEFT + 72.8)).abs() < 0.01, "the number is where it was dragged to");
    }

    #[test]
    fn a_step_is_never_split() {
        for n in [1u32, 2, 3, 7, 20] {
            let steps: Vec<StepItem> = (1..=n).map(|i| StepItem { note: if i % 3 == 0 { "A note".into() } else { String::new() }, ..plain(i) }).collect();
            let all = sheets("How to", &steps, &measure);
            assert_eq!(all.iter().flat_map(|s| s.steps.clone()).collect::<Vec<_>>(), (0..n as usize).collect::<Vec<_>>(), "{n}");
            assert!(all.iter().all(|s| s.squeeze >= 0.72 && s.zoom == 1.0) && all.len() <= n as usize / 2 + 1, "two steps on a sheet, {n} on {}", all.len());
        }
        let endless = sheets("", &[plain(1), StepItem { note: "word ".repeat(1_500), ..plain(2) }, plain(3)], &measure);
        assert!(endless.len() >= 2 && endless.iter().any(|s| s.zoom < 1.0), "a step longer than a sheet gets smaller");
        assert!(sheets("", &[], &measure).is_empty());
    }

    #[test]
    fn a_name_for_the_file() {
        let name = |head: &str, taken: &str| file_name(head, Utc::now(), |n| n == taken);
        assert_eq!(name("How to", "How to.pdf"), "How to (2).pdf");
        assert_eq!(name("../a/b:c", ""), "a b c.pdf");
        assert_eq!(name("Two\nlines", ""), "Two lines.pdf");
        assert!(name(" ", "").starts_with("Step guide 2"), "without a name it is the date");
        assert!(name(&"x".repeat(300), "").len() < 100);
    }
}
