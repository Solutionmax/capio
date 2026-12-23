//! Mirrors CapioCore/ReadText.swift: words that were read in a picture, with their places.
use super::geometry::{Point, Rect, Size};
use std::ops::Range;

/// A word and where it is. The unit of the box is up to whoever read it (0 to 1, or points), with a top left origin.
#[derive(Clone, Debug, PartialEq)]
pub struct TextWord {
    pub text: String,
    pub frame: Rect,
}

impl TextWord {
    #[cfg(test)]
    pub fn new(text: &str, frame: Rect) -> TextWord {
        TextWord { text: text.into(), frame }
    }
}

/// Words that belong together on one line, left to right.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TextLine {
    pub words: Vec<TextWord>,
}

fn union(a: Option<Rect>, b: Rect) -> Rect {
    let Some(a) = a else { return b };
    let (x, y) = (a.min_x().min(b.min_x()), a.min_y().min(b.min_y()));
    Rect::new(x, y, a.max_x().max(b.max_x()) - x, a.max_y().max(b.max_y()) - y)
}

impl TextLine {
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    pub fn frame(&self) -> Rect {
        self.words.iter().fold(None, |all, w| Some(union(all, w.frame))).unwrap_or_default()
    }

    /// Where a part of `text` is, counted in characters. Half a word is half its box: letters are about as wide as each other.
    pub fn frame_of(&self, range: Range<usize>) -> Rect {
        let (mut at, mut out) = (0, None);
        for w in &self.words {
            let n = w.text.chars().count();
            let (from, to) = (range.start.max(at), range.end.min(at + n));
            if from < to {
                let unit = w.frame.w / n as f64;
                out = Some(union(out, Rect::new(w.frame.x + (from - at) as f64 * unit, w.frame.y, (to - from) as f64 * unit, w.frame.h)));
            }
            at += n + 1;
        }
        out.unwrap_or_default()
    }

    /// The same line in another unit: scaled first, then moved.
    pub fn mapped(&self, scale: Size, offset: Point) -> TextLine {
        let map = |r: Rect| Rect::new(r.x * scale.w + offset.x, r.y * scale.h + offset.y, r.w * scale.w, r.h * scale.h);
        TextLine { words: self.words.iter().map(|w| TextWord { text: w.text.clone(), frame: map(w.frame) }).collect() }
    }

    /// Only the words with their middle in `area`; None when none is.
    pub fn inside(&self, area: &Rect) -> Option<TextLine> {
        let is_in = |r: &Rect| (area.min_x()..area.max_x()).contains(&r.mid_x()) && (area.min_y()..area.max_y()).contains(&r.mid_y());
        let words: Vec<TextWord> = self.words.iter().filter(|w| is_in(&w.frame)).cloned().collect();
        (!words.is_empty()).then_some(TextLine { words })
    }
}

/// What goes on the clipboard: line by line, or as one line.
pub fn joined(lines: &[TextLine], keep_lines: bool) -> String {
    lines.iter().map(TextLine::text).collect::<Vec<_>>().join(if keep_lines { "\n" } else { " " })
}

/// Text with lines as one line.
pub fn one_line(text: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// How far apart pieces of one row may be, in heights of the text.
pub const ROW_GAP: f64 = 1.5;

/// Pieces that stand next to each other on one row, put together: a number with wide gaps is often read in parts.
pub fn rows(lines: &[TextLine], gap: f64) -> Vec<TextLine> {
    let mut sorted = lines.to_vec();
    sorted.sort_by(|a, b| a.frame().x.total_cmp(&b.frame().x));
    let mut out: Vec<TextLine> = Vec::new();
    for line in sorted {
        let r = line.frame();
        let is_next = |l: &TextLine| {
            let o = l.frame();
            is_one_row(&o, &r) && r.min_x() - o.max_x() <= gap * o.h.min(r.h)
        };
        match out.iter().rposition(is_next) {
            Some(i) => {
                out[i].words.extend(line.words);
                out[i].words.sort_by(|a, b| a.frame.x.total_cmp(&b.frame.x)); // a word can fill a hole in the row
            }
            None => out.push(line),
        }
    }
    out.sort_by(|a, b| reading_order(&a.frame(), &b.frame()));
    out
}

fn reading_order(a: &Rect, b: &Rect) -> std::cmp::Ordering {
    a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
}

fn is_one_row(a: &Rect, b: &Rect) -> bool {
    let low = a.h.min(b.h);
    a.max_y().min(b.max_y()) - a.min_y().max(b.min_y()) > 0.5 * low && a.h.max(b.h) < 1.8 * low
}

/// The lines of one reading, and the words that only the other one saw.
pub fn together(first: Vec<TextLine>, other: &[TextLine]) -> Vec<TextLine> {
    let size = |r: &Rect| r.w * r.h;
    let is_same = |a: &Rect, b: &Rect| a.intersects(b) && size(&a.intersection(b)) > 0.15 * size(a).min(size(b));
    let is_new = |w: &&TextWord| !first.iter().flat_map(|l| &l.words).any(|o| is_same(&o.frame, &w.frame));
    let more: Vec<TextLine> = other.iter().map(|l| TextLine { words: l.words.iter().filter(is_new).cloned().collect() }).collect();
    first.into_iter().chain(more).filter(|l| !l.words.is_empty()).collect()
}

/// Lines that belong together (a paragraph, a small table), in the order you read them.
pub fn blocks(lines: &[TextLine]) -> Vec<Vec<TextLine>> {
    let mut block: Vec<usize> = (0..lines.len()).collect();
    for i in 0..lines.len() {
        for j in i + 1..lines.len() {
            if block[i] != block[j] && belongs(&lines[i], &lines[j]) {
                let (from, to) = (block[j], block[i]);
                block.iter_mut().filter(|b| **b == from).for_each(|b| *b = to);
            }
        }
    }
    let of = |n: usize| -> Vec<TextLine> { (0..lines.len()).filter(|i| block[*i] == n).map(|i| lines[i].clone()).collect() };
    // In a table what is next to each other is one line. Columns of long lines are not in one block.
    let mut out: Vec<Vec<TextLine>> = (0..lines.len()).map(of).filter(|b| !b.is_empty()).map(|b| rows(&b, f64::INFINITY)).collect();
    out.sort_by(|a, b| reading_order(&frame_of_block(a), &frame_of_block(b)));
    out
}

fn belongs(a: &TextLine, b: &TextLine) -> bool {
    let (p, q) = (a.frame(), b.frame());
    let low = p.h.min(q.h);
    if p.h.max(q.h) >= 1.8 * low {
        return false;
    }
    if is_one_row(&p, &q) {
        // A name and what it is, not two columns of a newspaper.
        let is_short = a.text().chars().count().min(b.text().chars().count()) <= 24;
        return p.min_x().max(q.min_x()) - p.max_x().min(q.max_x()) <= if is_short { 7.0 } else { 1.0 } * low;
    }
    p.min_y().max(q.min_y()) - p.max_y().min(q.max_y()) <= 2.0 * low && p.max_x().min(q.max_x()) > p.min_x().max(q.min_x())
}

pub fn frame_of_block(block: &[TextLine]) -> Rect {
    block.iter().fold(None, |all, l| Some(union(all, l.frame()))).unwrap_or_default()
}

/// The words with their middle in `area`, block by block.
pub fn lines_in(lines: &[TextLine], area: &Rect) -> Vec<TextLine> {
    blocks(&lines.iter().filter_map(|l| l.inside(area)).collect::<Vec<_>>()).concat()
}

/// "1 word", "22 words".
pub fn count(text: &str) -> String {
    match text.split_whitespace().count() {
        1 => "1 word".into(),
        n => format!("{n} words"),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Words of 7 points a letter, 14 high.
    pub fn line(text: &str, x: f64, y: f64) -> TextLine {
        let mut at = x;
        let word = |w: &str| {
            let r = Rect::new(at, y, w.chars().count() as f64 * 7.0, 14.0);
            at = r.max_x() + 5.0;
            TextWord::new(w, r)
        };
        TextLine { words: text.split(' ').map(word).collect() }
    }

    #[test]
    fn blocks_of_text_in_reading_order() {
        let table = [line("Customer", 0.0, 0.0), line("Email", 0.0, 34.0), line("Marta Vidal", 104.0, 1.0), line("marta@example.com", 104.0, 35.0)];
        let note = [line("Lock comes later. Write to", 10.0, 84.0), line("Marta when it is here.", 10.0, 104.0)];
        let found = blocks(&[note.to_vec(), table.to_vec()].concat());
        let texts: Vec<String> = found.iter().map(|b| joined(b, true)).collect();
        assert_eq!(texts, ["Customer Marta Vidal\nEmail marta@example.com", "Lock comes later. Write to\nMarta when it is here."]);
        assert_eq!(frame_of_block(&found[0]), frame_of_block(&table));
        let column = |text: &str, x: f64| (0..4).map(|i| line(text, x, f64::from(i) * 20.0)).collect::<Vec<_>>();
        assert_eq!(blocks(&[column("the quick brown fox jumps over it", 0.0), column("and the lazy dog sleeps all day", 300.0)].concat()).len(), 2);
        let some = lines_in(&[table.to_vec(), note.to_vec()].concat(), &Rect::new(90.0, -5.0, 200.0, 60.0));
        assert_eq!(some.iter().map(TextLine::text).collect::<Vec<_>>(), ["Marta Vidal", "marta@example.com"]);
        // Short names with what they are far to the right, as a real order page is read.
        let order = [("Customer", 0.0, 0.0), ("Email", 0.0, 34.0), ("Phone", 0.0, 68.0), ("Marta Vidal", 125.0, 1.0), ("marta@example.com", 125.0, 35.0), ("+44 7700 900123", 125.0, 69.0)];
        let found = blocks(&order.map(|(t, x, y)| line(t, x, y)));
        assert_eq!(found.iter().map(|b| joined(b, true)).collect::<Vec<_>>(), ["Customer Marta Vidal\nEmail marta@example.com\nPhone +44 7700 900123"]);
        assert!(blocks(&[]).is_empty());
        assert_eq!(rows(&[line("one", 0.0, 0.0), line("two", 300.0, 0.0)], ROW_GAP).len(), 2);
        assert_eq!(one_line("one \n  two\n\nthree"), "one two three");
    }

    #[test]
    fn two_readings_are_one_text() {
        let whole = line("The parcel left the warehouse", 0.0, 0.0);
        let mut torn = whole.clone();
        let parcel = torn.words.remove(1);
        let pieces = TextLine { words: vec![TextWord::new("pa", Rect::new(parcel.frame.x, 1.0, 14.0, 13.0))] };
        let faint = line("Faint words", 0.0, 13.0);
        let text = |lines: Vec<TextLine>| joined(&lines_in(&lines, &Rect::new(-10.0, -10.0, 900.0, 200.0)), true);
        assert_eq!(text(together(vec![whole.clone()], &[pieces, faint])), "The parcel left the warehouse\nFaint words");
        assert_eq!(text(together(vec![torn], &[whole])), "The parcel left the warehouse", "a word back in its place");
    }

    #[test]
    fn places_of_words_and_parts_of_them() {
        let line = TextLine {
            words: vec![
                TextWord::new("Mail", Rect::new(0.0, 10.0, 40.0, 12.0)),
                TextWord::new("(a@b.co)", Rect::new(50.0, 10.0, 80.0, 12.0)),
                TextWord::new("now", Rect::new(140.0, 11.0, 30.0, 12.0)),
            ],
        };
        assert_eq!(line.frame_of(6..12), Rect::new(60.0, 10.0, 60.0, 12.0));
        assert_eq!(line.frame_of(0..17), line.frame());
        assert_eq!(line.inside(&Rect::new(45.0, 0.0, 200.0, 40.0)).map(|l| l.text()).as_deref(), Some("(a@b.co) now"));
        assert!(line.inside(&Rect::default()).is_none());
        assert_eq!(line.mapped(Size::new(2.0, 1.0), Point::new(5.0, 0.0)).words[1].frame, Rect::new(105.0, 10.0, 160.0, 12.0));
        assert_eq!(joined(&[line.clone(), line], false), "Mail (a@b.co) now Mail (a@b.co) now");
        assert_eq!((count("one"), count(" a b\nc ")), ("1 word".into(), "3 words".into()));
    }
}
