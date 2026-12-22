//! Mirrors CapioCore/PageStitcher.swift.
//! Puts the parts of a scrolling page together into one long picture. Every part is a picture of the same area; how far
//! the page moved between two parts is measured from the pictures themselves, so it does not matter who scrolled or how
//! far. A bar that stays at the top is kept once, one that stays at the bottom moves along to the end.
use image::{ImageBuffer, Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The first part.
    First,
    /// The page moved this many pixels and the picture grew by them.
    Added(usize),
    /// Nothing moved: the end of the page, or nobody scrolled.
    Still,
    /// Nothing to see before and after: an empty part of the page, or its empty end. The rows are added once something
    /// comes.
    Empty,
    /// No overlap with the part before: scrolled too far, or the page changed. The part is not used.
    Lost,
    /// The picture is as long as it may get.
    Full,
}

/// Longer than this gets no app to open it.
pub const MAX_HEIGHT: usize = 30_000;
const COLUMNS: usize = 48;
/// Two rows are the same when their columns differ less than this on average (0 to 255): room for text smoothing.
const TOLERANCE: u32 = 5;
/// The share of the detail in the overlap that has to match. Below 1 so a playing video or a blinking caret is no problem.
const NEEDED: f64 = 0.72;
/// From this share on a place is compared with the others: the right one with something that moves on it has to win from a
/// wrong one, also when it is not good enough then.
const LIKELY: f64 = 0.5;
/// Places in a list look the same in those columns, so they are compared dot by dot, in this many strips.
const STRIPS: usize = 40;
/// Fewer dots than this in a strip are nothing.
const SPECK: u32 = 3;

pub struct Stitcher {
    pixels: Vec<u8>,
    width: usize,
    parts: usize,
    last: Option<Rows>,
    /// The rows that stay at the top and the bottom, as far as known: the fewest that stood still while the page moved.
    bars: Option<(usize, usize)>,
    /// Scrolled through an empty part, not in the picture yet.
    gap: usize,
    limit: usize,
    /// This many rows at the bottom of a part give way to the next part, which has them too: a window has round corners
    /// there.
    margin: usize,
}

impl Stitcher {
    pub fn new(limit: usize, margin: usize) -> Stitcher {
        Stitcher { pixels: Vec::new(), width: 0, parts: 0, last: None, bars: None, gap: 0, limit, margin }
    }

    pub fn height(&self) -> usize {
        self.pixels.len().checked_div(self.width * 4).unwrap_or(0)
    }

    pub fn parts(&self) -> usize {
        self.parts
    }

    /// `expected`: how far the page was asked to scroll, in pixels. Only decides between places that look the same,
    /// unless `exact` (Capio did the scrolling itself): then it also says how far an empty part went by, where there is
    /// nothing to measure.
    pub fn add(&mut self, image: &RgbaImage, expected: Option<usize>, exact: bool) -> Step {
        let Some(rows) = Rows::read(image) else { return Step::Lost };
        let Some(before) = self.last.take() else {
            self.pixels = image.as_raw().clone();
            self.width = image.width() as usize;
            self.parts = 1;
            self.last = Some(rows);
            return Step::First;
        };
        let step = self.next(image, &rows, &before, expected, exact);
        self.last = Some(if matches!(step, Step::Added(_) | Step::Empty) { rows } else { before });
        step
    }

    fn next(&mut self, image: &RgbaImage, rows: &Rows, before: &Rows, expected: Option<usize>, exact: bool) -> Step {
        if image.width() as usize != self.width || rows.count != before.count {
            return Step::Lost;
        }
        if let Some(step) = expected.filter(|_| exact).and_then(|by| self.add_empty(image, rows, before, by)) {
            return step;
        }
        match shift(before, rows, expected, exact) {
            Shift::Still => Step::Still,
            Shift::Lost => self.after_empty(image, rows, before, expected),
            Shift::Moved { by, head, foot } => {
                self.bars = Some(self.bars.map_or((head, foot), |b| (b.0.min(head), b.1.min(foot))));
                self.append(image, by, foot.max(self.margin.min(rows.count - head - by)), 0)
            }
        }
    }

    /// Nothing in the overlap to measure with: the page moved as far as it was asked to. None when there is something.
    fn add_empty(&mut self, image: &RgbaImage, rows: &Rows, before: &Rows, by: usize) -> Option<Step> {
        let (head, foot) = self.bars.unwrap_or((0, 0));
        let end = rows.count.saturating_sub(foot.max(self.margin));
        let top = if head == 0 { 0 } else { head + 1 }; // the lower side of the bar is no part of the page
        let same = |a: usize, b: usize| u32::from(before.grey[a * COLUMNS].abs_diff(rows.grey[b * COLUMNS])) <= TOLERANCE;
        if by == 0 || top + by >= end || !before.is_empty(head + by..end) || !rows.is_empty(top..end - by) || !same(end - 1, end - by - 1) {
            return None;
        }
        if before.is_empty(top..end) && rows.is_empty(top..end) {
            self.gap += by;
            return Some(Step::Empty);
        }
        Some(self.append(image, self.gap + by, rows.count - end, head))
    }

    /// The part before was all empty and now something comes up from below. Nothing tells how far that was, only that it was
    /// at least up to there: the empty part may get too short, but the page goes on.
    fn after_empty(&mut self, image: &RgbaImage, rows: &Rows, before: &Rows, expected: Option<usize>) -> Step {
        let (head, foot) = self.bars.unwrap_or((0, 0));
        let end = rows.count.saturating_sub(foot.max(self.margin));
        let top = if head == 0 { 0 } else { head + 1 };
        let first = (top..end).find(|y| !rows.is_empty(*y..y + 1)).filter(|first| *first > top + 24);
        let Some(first) = first.filter(|_| before.is_empty(top..end)) else { return Step::Lost };
        self.append(image, self.gap + expected.unwrap_or(0).max(end - first), rows.count - end, head)
    }

    /// The bar at the bottom goes from the end of the picture to the end of the new part, which has it too.
    /// `empty`: where the new part starts when more went by than it shows; the rows it does not have are empty ones.
    fn append(&mut self, image: &RgbaImage, by: usize, foot: usize, empty: usize) -> Step {
        let room = self.limit.saturating_sub(self.height());
        if room == 0 {
            return Step::Full;
        }
        let (line, raw) = (self.width * 4, image.as_raw());
        let end = image.height() as usize - foot;
        let from = end.saturating_sub(by).max(empty);
        let blank = &raw[from * line..(from + 1) * line];
        self.pixels.truncate(self.pixels.len() - foot * line);
        (0..by - (end - from)).for_each(|_| self.pixels.extend_from_slice(blank));
        self.pixels.extend_from_slice(&raw[from * line..]);
        self.parts += 1;
        self.gap = 0;
        if by >= room { Step::Full } else { Step::Added(by) }
    }

    /// A small copy of everything so far, for the preview that grows along.
    pub fn preview(&self, max_width: u32) -> Option<RgbaImage> {
        let (w, h) = (self.width as u32, self.height() as u32);
        if w == 0 || h == 0 {
            return None;
        }
        let view: ImageBuffer<Rgba<u8>, &[u8]> = ImageBuffer::from_raw(w, h, &self.pixels[..])?;
        let k = (f64::from(max_width) / f64::from(w)).min(1.0);
        let size = |v: u32| ((f64::from(v) * k).round() as u32).max(1);
        Some(image::imageops::thumbnail(&view, size(w), size(h)))
    }

    /// The whole picture. The stitcher is empty after this.
    pub fn into_picture(self) -> Option<RgbaImage> {
        let (w, h) = (self.width as u32, self.height() as u32);
        if w == 0 { None } else { RgbaImage::from_raw(w, h, self.pixels) }
    }
}

/// Whether these show the same, apart from something small such as a caret: the page is not moving any more.
pub fn is_quiet(a: &RgbaImage, b: &RgbaImage) -> bool {
    if a.dimensions() != b.dimensions() {
        return false;
    }
    let (Some(p), Some(q)) = (Rows::read(a), Rows::read(b)) else { return false };
    let other = p.grey.iter().zip(&q.grey).filter(|(p, q)| p.abs_diff(**q) > 6).count();
    other <= (p.grey.len() / 500).max(4)
}

/// How many pixels further down the page `b` is than `a`; 0 when they show the same, None when that can not be told.
pub fn distance(a: &RgbaImage, b: &RgbaImage) -> Option<i64> {
    if a.dimensions() != b.dimensions() {
        return None;
    }
    let (p, q) = (Rows::read(a)?, Rows::read(b)?);
    match shift(&p, &q, None, false) {
        Shift::Still => return Some(0),
        Shift::Moved { by, .. } => return Some(by as i64),
        Shift::Lost => {}
    }
    match shift(&q, &p, None, false) {
        Shift::Moved { by, .. } => Some(-(by as i64)),
        _ => None,
    }
}

/// Every row of a picture as `COLUMNS` grey values, without the scroll bar at the right edge.
struct Rows {
    count: usize,
    grey: Vec<u8>,
    /// Where there is something to see: the cell differs from the one above it or left of it. Empty paper says nothing
    /// about how far a page moved, so only these cells count.
    edge: Vec<bool>,
    /// The dots themselves, `across` in a row; every second one of a wide picture.
    dots: Vec<u8>,
    across: usize,
}

impl Rows {
    fn read(image: &RgbaImage) -> Option<Rows> {
        let (w, h, n) = (image.width() as usize, image.height() as usize, COLUMNS);
        if h == 0 || w < n {
            return None;
        }
        let body = w - (w / 12).min(36);
        let light = |p: &[u8]| (77 * u32::from(p[0]) + 151 * u32::from(p[1]) + 28 * u32::from(p[2])) >> 8;
        let skip = 1 + body / 1600;
        let across = body.div_ceil(skip);
        let mut dots = Vec::with_capacity(across * h);
        let mut grey = vec![0u8; n * h];
        for (line, out) in image.as_raw().chunks_exact(w * 4).zip(grey.chunks_exact_mut(n)) {
            dots.extend(line[..body * 4].chunks(skip * 4).map(|p| light(p) as u8));
            for (x, cell) in out.iter_mut().enumerate() {
                let (from, to) = (x * body / n, ((x + 1) * body / n).max(x * body / n + 1));
                let sum: u32 = line[from * 4..to * 4].chunks_exact(4).map(light).sum();
                *cell = (sum / (to - from) as u32) as u8;
            }
        }
        let far = |a: usize, b: usize| grey[a].abs_diff(grey[b]) > 10;
        let edge = (0..n * h).map(|i| (i >= n && far(i, i - n)) || (i % n > 0 && far(i, i - 1))).collect();
        Some(Rows { count: h, grey, edge, dots, across })
    }

    /// Nothing to see in these rows, one speck aside.
    fn is_empty(&self, rows: std::ops::Range<usize>) -> bool {
        self.edge[rows.start * COLUMNS..rows.end * COLUMNS].iter().filter(|e| **e).count() <= 2
    }
}

#[derive(Debug, PartialEq)]
enum Shift {
    Still,
    Lost,
    Moved { by: usize, head: usize, foot: usize },
}

/// The dots in `rows` of the new part that the one before does not show `by` lower; and without the bits of the row that
/// stood still instead, as a column next to the page does.
fn misses(a: &Rows, b: &Rows, rows: std::ops::Range<usize>, by: usize) -> (u32, u32) {
    let (n, bit) = (a.across, a.across.div_ceil(COLUMNS));
    let mut off = [(0u32, 0u32); COLUMNS];
    for y in rows {
        let (new, moved, stood) = (&b.dots[y * n..][..n], &a.dots[(y + by) * n..][..n], &a.dots[y * n..][..n]);
        for (((q, p), s), off) in new.chunks(bit).zip(moved.chunks(bit)).zip(stood.chunks(bit)).zip(&mut off) {
            let differ = |old: &[u8]| q.iter().zip(old).map(|(q, p)| u32::from(p.abs_diff(*q) > 6)).sum::<u32>();
            *off = (off.0 + differ(p), off.1 + differ(s));
        }
    }
    off.iter().fold((0, 0), |sum, (moved, stood)| (sum.0 + moved, sum.1 + moved.min(stood)))
}

/// The dots of something to see in `rows` of the new part that the one before does not show in the same place.
fn news(a: &Rows, b: &Rows, rows: std::ops::Range<usize>) -> u32 {
    let n = b.across;
    let differs = |i: usize, j: usize| b.dots[i].abs_diff(b.dots[j]) > 6;
    let ink = |i: usize| differs(i, i - 1) || (i >= n && differs(i, i - n));
    (rows.start * n + 1..rows.end * n).filter(|i| b.dots[*i].abs_diff(a.dots[*i]) > 6 && ink(*i)).count() as u32
}

/// The rows at the top and at the bottom that stand still, and how many at the bottom may do so at most. None when all of
/// them do.
fn bars(a: &Rows, b: &Rows) -> Option<(usize, usize, usize)> {
    let (h, n, m) = (a.count, COLUMNS, a.across);
    let same = |y: usize| {
        let row = y * n..(y + 1) * n;
        let off: u32 = a.grey[row.clone()].iter().zip(&b.grey[row]).map(|(p, q)| u32::from(p.abs_diff(*q))).sum();
        off <= TOLERANCE * n as u32
    };
    let other = |y: usize| a.dots[y * m..(y + 1) * m].iter().zip(&b.dots[y * m..(y + 1) * m]).any(|(p, q)| p.abs_diff(*q) > 60);
    // Lines of a list differ too little for `same`, and so does a caret in a bar. Dots that differ close together may be a
    // caret; where they go on is certainly no bar any more.
    let standing = |rows: &mut dyn Iterator<Item = usize>| {
        let (mut count, mut first) = (0, None);
        for y in rows.take_while(|y| same(*y)) {
            if other(y) {
                let first = *first.get_or_insert(count);
                if count > first + h / 12 {
                    return (first, count);
                }
            }
            count += 1;
        }
        (count, count)
    };
    let (head, _) = standing(&mut (0..h));
    let (foot, most) = standing(&mut (head..h).rev());
    (head < h).then_some((head, foot, most))
}

fn shift(a: &Rows, b: &Rows, expected: Option<usize>, exact: bool) -> Shift {
    let (h, n) = (a.count, COLUMNS);
    let near = |p: u8, q: u8, most: u32| u32::from(p.abs_diff(q)) <= most;
    let stood: Vec<bool> = (0..h * n).map(|i| (a.edge[i] == b.edge[i]) & near(a.grey[i], b.grey[i], TOLERANCE)).collect();
    // The share of what there is to see in `rows` of the new part that was `by` higher up in the one before. What is not, but
    // stood still, says nothing: a column next to the page does not scroll along.
    let matching = |rows: std::ops::Range<usize>, by: usize| -> f64 {
        let (new, old) = (rows.start * n..rows.end * n, (rows.start + by) * n..(rows.end + by) * n);
        let new = b.grey[new.clone()].chunks_exact(n).zip(b.edge[new.clone()].chunks_exact(n)).zip(stood[new].chunks_exact(n));
        let old = a.grey[old.clone()].chunks_exact(n).zip(a.edge[old].chunks_exact(n));
        let (mut seen, mut hits) = (0usize, 0usize);
        for (((q, qe), stood), (p, pe)) in new.zip(old) {
            // One row at a time in small numbers: that is what makes it fast.
            let (mut row, mut hit_row) = (0u8, 0u8);
            for ((((q, qe), stood), p), pe) in q.iter().zip(qe).zip(stood).zip(p).zip(pe) {
                let hit = (qe == pe) & near(*p, *q, 2 * TOLERANCE);
                row += u8::from((qe | pe) & (hit | !stood));
                hit_row += u8::from((qe | pe) & hit);
            }
            seen += usize::from(row);
            hits += usize::from(hit_row);
        }
        if seen >= n / 4 { hits as f64 / seen as f64 } else { 0.0 }
    };
    let Some((head, foot, most_foot)) = bars(a, b) else { return Shift::Still };
    let zone = h - head - foot;
    let shortest = (zone / 12).max(24);
    // A caret or a small animation, not a page that moved.
    if zone <= shortest * 2 {
        return Shift::Still;
    }
    let shares: Vec<f64> = (1..=zone - shortest).map(|by| matching(head..h - foot - by, by)).collect();
    let share = |by: usize| shares.get(by.wrapping_sub(1)).copied().unwrap_or(0.0);
    // Little overlap finds a match more easily than much overlap, and Capio knows how far it scrolled: anything else has to be
    // better to win.
    let score = |by: usize| match expected.map(|e| by.abs_diff(e)) {
        Some(off) if exact => share(by) - 0.06 * off as f64 / zone as f64 - 0.2 * off.min(6) as f64 / 6.0,
        _ => share(by) - 0.06 * by as f64 / zone as f64,
    };
    let strip = (zone / STRIPS).max(8);
    let strips = |by: usize| (0..(zone - by) / strip).map(|i| head + i * strip).map(|y| y..y + strip);
    let news: Vec<bool> = strips(0).map(|rows| news(a, b, rows) >= SPECK).collect();
    // Every place gets a point for a strip with something new in it that came from there, and loses one for a strip that did
    // not. The first one is no place at all: something on the page moves, the page itself does not.
    let still = matching(0..h, 0);
    let mut best = (still >= LIKELY).then_some((0, 10.0 * still - 5.0, true));
    let top = |by: usize| share(by) >= LIKELY && share(by) >= share(by - 1).max(share(by + 1));
    let total = |by: usize, right: f64, wrong: f64| {
        10.0 * score(by) + f64::max(right - wrong, 0.0) - 10.0 * (wrong + 1.0) / (right + wrong + 2.0)
    };
    let asked = expected.filter(|by| (1..=shares.len()).contains(by));
    for by in asked.into_iter().chain((1..=shares.len()).filter(|by| top(*by) && asked != Some(*by))) {
        // Not even with every strip right: no need to look.
        let most = news.iter().take(strips(by).len()).filter(|new| **new).count() as f64;
        if best.is_some_and(|(_, best, _)| total(by, most, 0.0) <= best) {
            continue;
        }
        let (mut right, mut wrong) = (0.0, 0.0);
        for (rows, new) in strips(by).zip(&news) {
            match misses(a, b, rows, by) {
                (_, off) if off >= SPECK => wrong += 1.0,
                (off, _) if *new => right += if off < SPECK { 1.0 } else { 0.7 },
                _ => {}
            }
        }
        let total = total(by, right, wrong);
        if best.is_none_or(|(_, best, _)| total > best) {
            best = Some((by, total, right > wrong));
        }
        // Where Capio scrolled to, and every strip says so.
        if exact && asked == Some(by) && wrong == 0.0 && right >= 3.0 {
            break;
        }
    }
    match best {
        Some((0, ..)) if still >= NEEDED => Shift::Still,
        // A bit of the page that counts as bar is in the picture all the same. A bit of the bar that does not is there twice.
        Some((by, _, sure)) if by > 0 && (sure || share(by) >= NEEDED) => {
            Shift::Moved { by, head, foot: most_foot.min(h - head - by) }
        }
        _ => Shift::Lost,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 320;

    fn fill(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, g: u8) {
        for py in y..(y + h).min(img.height()) {
            for px in x..(x + w).min(img.width()) {
                img.put_pixel(px, py, Rgba([g, g, g, 255]));
            }
        }
    }

    /// A page with lines of "text" and empty bands, drawn the same every time.
    fn page(height: u32) -> RgbaImage {
        let mut img = RgbaImage::from_pixel(W, height, Rgba([255; 4]));
        let mut seed = 42u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % n) as u32
        };
        let mut y = 20;
        while y < height - 30 {
            if next(9) == 0 {
                y += 50 + next(60);
                continue;
            }
            let grey = (next(60) * 255 / 100) as u8;
            let mut x = 20;
            while x < W - 60 {
                let w = 14 + next(50);
                fill(&mut img, x, y, w, 11, grey);
                x += w + 8;
            }
            y += 24;
        }
        img
    }

    /// What the screen shows at `offset`, under a bar that stays at the top and over one that stays at the bottom.
    fn view(page: &RgbaImage, offset: u32, height: u32, head: u32, foot: u32, spot: u8) -> RgbaImage {
        let mut v = image::imageops::crop_imm(page, 0, offset, W, height).to_image();
        for (y, h, g) in [(0, head, 64), (height - foot, foot, 100)] {
            fill(&mut v, 0, y, W, h, g);
            fill(&mut v, 40, y + h / 3, 90, h / 3, 240);
        }
        if spot > 0 {
            fill(&mut v, 150, height / 2, 40, 30, spot * 25);
        }
        v
    }

    #[test]
    fn a_page_comes_back_whole() {
        let (long, high) = (1500u32, 400u32);
        let page = page(long);
        for (name, head, foot, spot) in [("plain", 0, 0, 0u8), ("bars", 40, 30, 0), ("something moves", 0, 0, 2)] {
            let mut s = Stitcher::new(MAX_HEIGHT, 0);
            assert_eq!(s.add(&view(&page, 0, high, head, foot, spot), None, false), Step::First);
            let (mut offset, mut n) = (0u32, 0u8);
            while offset < long - high {
                let by = [170, 150, 190, 61][usize::from(n) % 4].min(long - high - offset);
                offset += by;
                n += 1;
                let part = view(&page, offset, high, head, foot, if spot > 0 { spot + n % 7 } else { 0 });
                assert_eq!(s.add(&part, Some(170), false), Step::Added(by as usize), "{name}: part {n}");
            }
            let end = view(&page, offset, high, head, foot, if spot > 0 { 9 } else { 0 });
            assert_eq!(s.add(&end, Some(170), false), Step::Still, "{name}: the end does not move");
            assert_eq!((s.width, s.height(), s.parts()), (W as usize, long as usize, usize::from(n) + 1), "{name}");
            assert_eq!(s.preview(80).map(|p| p.dimensions()), Some((80, 375)));
            let out = s.into_picture().expect("a picture");
            if spot == 0 {
                let wrong = (head..long - foot).filter(|y| (0..W).any(|x| out.get_pixel(x, *y) != page.get_pixel(x, *y))).count();
                assert_eq!(wrong, 0, "{name}: every row of the page is there");
            }
        }
    }

    /// A list: every line looks like the next one, only its small number tells them apart.
    fn list(height: u32) -> RgbaImage {
        const DIGITS: [u16; 10] = [0x7B6F, 0x2C97, 0x73E7, 0x72CF, 0x5BC9, 0x79CF, 0x79EF, 0x7249, 0x7BEF, 0x7BCF];
        let mut img = RgbaImage::from_pixel(W, height, Rgba([255; 4]));
        for (line, y) in (0..height).step_by(40).enumerate() {
            fill(&mut img, 10, y + 4, W - 50, 32, 226);
            fill(&mut img, 24, y + 14, 50, 11, 40);
            for (place, digit) in [line / 100 % 10, line / 10 % 10, line % 10].into_iter().enumerate() {
                for dot in (0..15).filter(|d| DIGITS[digit] >> (14 - d) & 1 == 1) {
                    fill(&mut img, 80 + place as u32 * 12 + dot % 3 * 3, y + 12 + dot / 3 * 3, 3, 3, 40);
                }
            }
        }
        img
    }

    #[test]
    fn no_line_of_a_list_is_lost_or_there_twice() {
        let (long, high) = (2400u32, 480u32);
        let page = list(long);
        for (name, head, foot, spins) in [("plain", 0, 0, false), ("bars", 50, 34, false), ("something moves", 0, 0, true)] {
            let part = |offset: u32, n: u32| {
                let mut v = view(&page, offset, high, head, foot, 0);
                if spins {
                    fill(&mut v, 200, 222, 12, 12, (n % 7 * 30) as u8);
                }
                v
            };
            for (asked, exact) in [(200, true), (240, true), (217, true), (160, false), (93, false)] {
                let mut s = Stitcher::new(MAX_HEIGHT, 0);
                s.add(&part(0, 0), None, false);
                let (mut offset, mut n) = (0u32, 0);
                while offset < long - high {
                    let by = asked.min(long - high - offset);
                    offset += by;
                    n += 1;
                    let step = s.add(&part(offset, n), exact.then_some(asked as usize), exact);
                    assert_eq!(step, Step::Added(by as usize), "{name}, {asked}: part {n}");
                }
                assert_eq!(s.height(), long as usize, "{name}, {asked}");
            }
        }
    }

    /// The end of a list comes long before the distance that was asked for, or somebody scrolls nearly out of reach.
    #[test]
    fn a_list_moves_far_less_or_far_more_than_asked() {
        let (long, high) = (4600u32, 1440u32);
        let page = list(long);
        for (from, by, asked) in [(long - high - 100, 100, 720), (0, 1300, 1300), (0, 60, 900)] {
            let mut s = Stitcher::new(MAX_HEIGHT, 0);
            s.add(&view(&page, from, high, 0, 0, 0), None, false);
            let step = s.add(&view(&page, from + by, high, 0, 0, 0), Some(asked as usize), true);
            assert_eq!(step, Step::Added(by as usize), "{by}, asked {asked}");
        }
        let (head, foot) = (400, 340);
        for by in [480u32, 520, 560] {
            let mut s = Stitcher::new(MAX_HEIGHT, 0);
            s.add(&view(&page, 0, high, head, foot, 0), None, false);
            let step = s.add(&view(&page, by, high, head, foot, 0), Some(520), true);
            assert_eq!(step, Step::Added(by as usize), "high bars, {by}");
        }
    }

    /// The menu of a manual or a mailbox: it stands still next to the page, and one line in it lights up as the page goes by.
    #[test]
    fn a_column_next_to_the_page_does_not_scroll_along() {
        let (long, high) = (2050u32, 480u32);
        let menu = page(high);
        for (name, page) in [("a page", page(long)), ("a list", list(long))] {
            for (asked, exact, lights) in [(240, true, false), (240, true, true), (217, true, true), (160, false, false)] {
                let part = |offset: u32, spins: bool| {
                    let mut v = view(&page, offset, high, 0, 0, 0);
                    fill(&mut v, 120, 0, 180, high, 255);
                    image::imageops::replace(&mut v, &image::imageops::crop_imm(&menu, 30, 0, 170, high).to_image(), 130, 0);
                    if lights {
                        fill(&mut v, 130, offset / 90 * 20, 150, 14, 200);
                    }
                    if spins {
                        fill(&mut v, 150, 222, 12, 12, 90);
                    }
                    v
                };
                let mut s = Stitcher::new(MAX_HEIGHT, 0);
                s.add(&part(0, false), None, false);
                let mut offset = 0;
                while offset < long - high {
                    let by = asked.min(long - high - offset);
                    offset += by;
                    let step = s.add(&part(offset, false), exact.then_some(asked as usize), exact);
                    assert_eq!(step, Step::Added(by as usize), "{name}, {asked}, {lights}: at {offset}");
                }
                assert_eq!(s.add(&part(offset, true), exact.then_some(asked as usize), exact), Step::Still, "{name}, {asked}: the end");
                assert_eq!(s.height(), long as usize, "{name}, {asked}");
            }
        }
    }

    /// The field at the bottom of a chat with a caret in it, over a list that moves by whole lines: the bar is there once.
    #[test]
    fn a_caret_in_the_bar_at_the_bottom() {
        let (long, high, foot) = (2400u32, 800u32, 80u32);
        let page = list(long);
        let part = |offset: u32, n: u32| {
            let mut v = view(&page, offset, high, 0, foot, 0);
            fill(&mut v, 200, high - 36, 2, 16, if n % 2 == 0 { 100 } else { 250 });
            v
        };
        let mut s = Stitcher::new(MAX_HEIGHT, 0);
        s.add(&part(0, 0), None, false);
        for n in 1..=4 {
            assert_eq!(s.add(&part(n * 400, n), Some(400), true), Step::Added(400), "part {n}");
        }
        let out = s.into_picture().expect("a picture");
        let wrong = (0..long - foot).filter(|y| (0..W).any(|x| out.get_pixel(x, *y) != page.get_pixel(x, *y))).count();
        assert_eq!((out.height(), wrong), (long, 0), "rows that are not the page");
    }

    #[test]
    fn a_blinking_caret_is_not_a_page_that_moved() {
        let page = list(1200);
        let mut s = Stitcher::new(MAX_HEIGHT, 0);
        s.add(&view(&page, 0, 480, 50, 34, 0), None, false);
        let mut blink = view(&page, 0, 480, 50, 34, 0);
        fill(&mut blink, 200, 456, 2, 18, 0);
        assert_eq!(s.add(&blink, Some(240), true), Step::Still);
    }

    #[test]
    fn a_jump_is_not_guessed_at() {
        let page = page(1500);
        let mut s = Stitcher::new(MAX_HEIGHT, 0);
        s.add(&view(&page, 0, 400, 0, 0, 0), None, false);
        assert_eq!(s.add(&view(&page, 900, 400, 0, 0, 0), None, false), Step::Lost);
        assert_eq!(s.height(), 400);
        assert_eq!(s.add(&view(&page, 160, 400, 0, 0, 0), None, false), Step::Added(160), "back in reach goes on");
        let mut one = RgbaImage::from_pixel(W, 400, Rgba([255; 4]));
        let mut two = one.clone();
        fill(&mut one, 60, 360, 120, 20, 20);
        fill(&mut two, 180, 60, 120, 20, 20);
        let mut empty = Stitcher::new(MAX_HEIGHT, 0);
        empty.add(&one, None, false);
        assert_eq!(empty.add(&two, Some(170), false), Step::Lost, "an overlap with nothing in it");
    }

    #[test]
    fn stops_at_the_longest_picture() {
        let page = page(1500);
        let mut s = Stitcher::new(500, 0);
        s.add(&view(&page, 0, 400, 0, 0, 0), None, false);
        assert_eq!(s.add(&view(&page, 170, 400, 0, 0, 0), None, false), Step::Full);
    }

    /// A page with almost three screens where there is nothing to see: only the asked distance tells how long that is.
    fn gappy() -> RgbaImage {
        let mut img = page(2500);
        fill(&mut img, 0, 520, W, 1160, 255);
        img
    }

    fn rows_that_differ(a: &RgbaImage, b: &RgbaImage, rows: std::ops::Range<u32>) -> usize {
        rows.filter(|y| (0..W).any(|x| a.get_pixel(x, *y) != b.get_pixel(x, *y))).count()
    }

    #[test]
    fn an_empty_part_keeps_its_length() {
        let (page, high) = (gappy(), 400u32);
        for (name, head, foot) in [("plain", 0, 0), ("bars", 40, 30)] {
            let mut s = Stitcher::new(MAX_HEIGHT, 0);
            s.add(&view(&page, 0, high, head, foot, 0), None, false);
            let (mut offset, mut empty) = (0u32, 0);
            while offset < 2500 - high {
                let by = 170.min(2500 - high - offset);
                offset += by;
                match s.add(&view(&page, offset, high, head, foot, 0), Some(170), true) {
                    Step::Empty => empty += 1,
                    Step::Added(_) => {}
                    other => panic!("{name}: part at {offset} is {other:?}"),
                }
            }
            assert!(empty >= 3, "{name}: {empty} empty steps");
            assert_eq!(s.height(), 2500, "{name}");
            assert_eq!(s.add(&view(&page, offset, high, head, foot, 0), Some(170), true), Step::Still, "{name}: the end");
            let out = s.into_picture().expect("a picture");
            assert_eq!(rows_that_differ(&out, &page, head..2500 - foot), 0, "{name}: every row is there");
        }
    }

    #[test]
    fn the_page_goes_on_after_an_empty_part() {
        let (page, high) = (gappy(), 400u32);
        let mut s = Stitcher::new(MAX_HEIGHT, 0);
        s.add(&view(&page, 900, high, 0, 0, 0), None, false);
        let after = view(&page, 1480, high, 0, 0, 0);
        assert!(matches!(s.add(&after, None, false), Step::Added(_)));
        let out = s.into_picture().expect("a picture");
        let end = image::imageops::crop_imm(&out, 0, out.height() - high, W, high).to_image();
        assert_eq!(rows_that_differ(&end, &after, 0..high), 0);
    }

    #[test]
    fn round_corners_are_only_at_the_very_end() {
        let (page, high) = (page(1500), 400u32);
        let cornered = |offset: u32| {
            let mut v = view(&page, offset, high, 40, 0, 0);
            for i in 0..14u32 {
                let y = high - 14 + i;
                fill(&mut v, 0, y, i + 1, 1, 0);
                fill(&mut v, W - i - 1, y, i + 1, 1, 0);
            }
            v
        };
        let mut s = Stitcher::new(MAX_HEIGHT, 20);
        s.add(&cornered(0), None, false);
        for offset in (1..=1100 / 220).map(|n| n * 220) {
            assert_eq!(s.add(&cornered(offset), Some(220), true), Step::Added(220), "part at {offset}");
        }
        assert_eq!(s.height(), 1500);
        assert_eq!(rows_that_differ(&s.into_picture().expect("a picture"), &page, 40..1480), 0);
    }

    #[test]
    fn tells_quiet_and_how_far_back() {
        let page = page(1500);
        let (here, there) = (view(&page, 300, 400, 0, 0, 0), view(&page, 440, 400, 0, 0, 0));
        assert_eq!((distance(&here, &there), distance(&there, &here), distance(&here, &here)), (Some(140), Some(-140), Some(0)));
        assert_eq!(distance(&here, &view(&page, 900, 400, 0, 0, 0)), None);
        assert!(is_quiet(&here, &here));
        assert!(!is_quiet(&here, &view(&page, 301, 400, 0, 0, 0)), "one line further is not quiet");
    }
}
