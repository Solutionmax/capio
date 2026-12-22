//! Mirrors CapioCore/ShelfPlan.swift: the overview in one row. Where every card and every day goes is worked out before
//! anything is drawn, so only the cards in sight have to exist, however many captures there are.
use super::geometry::{Rect, Size};
use super::history::{CaptureRecord, fold};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use std::fmt::Display;
use std::ops::Range;

/// How high a picture is, the room before the first card, between two cards and between two days.
pub const FACE: f64 = 196.0;
pub const START: f64 = 18.0;
pub const GAP: f64 = 14.0;
pub const DAY_GAP: f64 = 18.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub record: CaptureRecord,
    pub x: f64,
    pub width: f64,
}

impl Card {
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }
}

/// The heading over the cards of one day.
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub title: String,
    pub min_x: f64,
    pub max_x: f64,
}

impl Day {
    /// Where the heading is while the row is scrolled by `offset`: over its first card, and in sight as long as one of
    /// its cards is.
    pub fn place(&self, offset: f64, text_width: f64) -> f64 {
        self.min_x.max(offset + START).min((self.max_x - text_width).max(self.min_x)) + 3.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Date,
    Size,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShelfPlan {
    pub cards: Vec<Card>,
    pub days: Vec<Day>,
    pub width: f64,
}

impl ShelfPlan {
    /// `records` in the order they are shown. By size there are no days, one heading says what comes first.
    pub fn new<Tz: TimeZone>(mut records: Vec<CaptureRecord>, order: Order, now: DateTime<Utc>, tz: &Tz) -> ShelfPlan
    where
        Tz::Offset: Display,
    {
        if order == Order::Size {
            records.sort_by_key(|r| std::cmp::Reverse(r.bytes));
        }
        let mut plan = ShelfPlan { cards: Vec::with_capacity(records.len()), days: Vec::new(), width: 0.0 };
        let (mut x, mut current): (f64, Option<Option<NaiveDate>>) = (START, None);
        for r in records {
            let day = (order == Order::Date).then(|| r.created_at.with_timezone(tz).date_naive());
            if current != Some(day) {
                x += if current.is_some() { DAY_GAP } else { 0.0 };
                current = Some(day);
                let title = if day.is_some() { day_title(r.created_at, now, tz) } else { "Largest first".into() };
                plan.days.push(Day { title, min_x: x, max_x: x });
            }
            let width = width(&r);
            if let Some(last) = plan.days.last_mut() {
                last.max_x = x + width;
            }
            plan.cards.push(Card { record: r, x, width });
            x += width + GAP;
        }
        plan.width = if plan.cards.is_empty() { 0.0 } else { x + 4.0 };
        plan
    }

    /// The cards between `offset` and `offset + span`, and one screen's edge more on both sides.
    pub fn visible(&self, offset: f64, span: f64) -> Range<usize> {
        const MARGIN: f64 = 400.0;
        let from = self.cards.partition_point(|c| c.max_x() <= offset - MARGIN);
        let to = self.cards.partition_point(|c| c.x < offset + span + MARGIN);
        from..to.max(from)
    }

    /// The offset at which card `i` is in sight, the same as now when it already is.
    pub fn offset_showing(&self, i: usize, offset: f64, span: f64) -> f64 {
        let Some(c) = self.cards.get(i) else { return offset };
        let end = (self.width - span).max(0.0);
        if c.x - offset < START {
            return (c.x - 40.0).clamp(0.0, end);
        }
        if c.max_x() - offset > span - 50.0 {
            return (c.max_x() - span + 90.0).clamp(0.0, end);
        }
        offset
    }
}

/// As wide as the picture asks for, within reason; what does not fit is cropped from the top.
pub fn width(r: &CaptureRecord) -> f64 {
    if r.pixel_width <= 1 || r.pixel_height <= 1 {
        return 262.0;
    }
    (FACE * f64::from(r.pixel_width) / f64::from(r.pixel_height)).round().clamp(140.0, 396.0)
}

/// "Today", "Yesterday", "Sunday" for the week before, then "Fri 4 Dec", and with the year once it is another year.
pub fn day_title<Tz: TimeZone>(date: DateTime<Utc>, now: DateTime<Utc>, tz: &Tz) -> String
where
    Tz::Offset: Display,
{
    let (day, today) = (date.with_timezone(tz).date_naive(), now.with_timezone(tz).date_naive());
    match (today - day).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => day.format("%A").to_string(),
        _ if day.year() == today.year() => day.format("%a %-d %b").to_string(),
        _ => day.format("%-d %b %Y").to_string(),
    }
}

/// "9:12", under a card and in the clipboard list.
pub fn clock<Tz: TimeZone>(date: DateTime<Utc>, tz: &Tz) -> String
where
    Tz::Offset: Display,
{
    date.with_timezone(tz).format("%-H:%M").to_string()
}

/// Room under the picture of the large view for the buttons.
pub const LOOK_FOOT: f64 = 130.0;

/// The large view of a capture: how big, and where on the screen. `picture` in points. A long picture keeps its own
/// width and scrolls, everything else fits as a whole and a small one gets a little larger.
pub fn look_frame(picture: Size, is_long: bool, screen: Size) -> Rect {
    if picture.w <= 0.0 || picture.h <= 0.0 {
        return Rect::new(screen.w / 2.0, screen.h / 2.0, 1.0, 1.0);
    }
    let wide = (screen.w - 160.0).max(200.0);
    let size = if is_long {
        let w = picture.w.min(wide);
        Size::new(w, (screen.h - 200.0).max(200.0).min(w * picture.h / picture.w))
    } else {
        let k = (wide / picture.w).min((screen.h - 250.0).max(200.0) / picture.h).min(1.5);
        Size::new(picture.w * k, picture.h * k)
    };
    let y = ((screen.h - LOOK_FOOT - size.h) / 2.0).max(48.0);
    Rect::new(((screen.w - size.w) / 2.0).round(), y.round(), size.w.round(), size.h.round())
}

/// Which words of a picture the search found: those that hold one of the words of the query, whatever their capitals
/// and accents.
pub fn found_words<S: AsRef<str>>(words: &[S], query: &str) -> Vec<usize> {
    let query = fold(query);
    let parts: Vec<&str> = query.split_whitespace().collect();
    let hit = |w: &S| {
        let word = fold(w.as_ref());
        parts.iter().any(|p| word.contains(p))
    };
    words.iter().enumerate().filter(|(_, w)| hit(w)).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::super::history::{CaptureKind, filter};
    use super::*;
    use chrono::Duration;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 22, 12, 0, 0).unwrap()
    }

    fn shot(ago: Duration, w: u32, h: u32, bytes: i64) -> CaptureRecord {
        CaptureRecord::new("a.png".into(), CaptureKind::Screenshot, now() - ago, bytes, w, h, None)
    }

    fn plan(records: Vec<CaptureRecord>, order: Order) -> ShelfPlan {
        ShelfPlan::new(records, order, now(), &Utc)
    }

    #[test]
    fn days_are_named_as_people_say_them() {
        let title = |ago: Duration| day_title(now() - ago, now(), &Utc);
        let titles: Vec<String> = [0, 1, 2, 6, 7, 400].iter().map(|d| title(Duration::days(*d))).collect();
        assert_eq!(titles, ["Today", "Yesterday", "Sunday", "Wednesday", "Tue 15 Dec", "17 Nov 2025"]);
        assert_eq!(title(Duration::hours(13)), "Yesterday"); // the day counts, not the hours
        assert_eq!(clock(now() - Duration::minutes(168), &Utc), "9:12");
    }

    #[test]
    fn a_card_is_as_wide_as_its_picture_within_reason() {
        let w = |w, h| width(&shot(Duration::zero(), w, h, 1));
        assert_eq!([w(1600, 900), w(390, 2000), w(3000, 300), w(0, 0)], [348.0, 140.0, 396.0, 262.0]);
    }

    #[test]
    fn cards_stand_in_a_row_with_room_between_the_days() {
        let list = vec![
            shot(Duration::seconds(60), 800, 400, 5),
            shot(Duration::seconds(120), 800, 400, 900),
            shot(Duration::days(1), 800, 400, 70),
        ];
        let p = plan(list.clone(), Order::Date);
        assert_eq!(p.cards.iter().map(|c| c.x).collect::<Vec<_>>(), [18.0, 424.0, 848.0]);
        assert_eq!(p.days.iter().map(|d| (d.title.as_str(), d.min_x)).collect::<Vec<_>>(), [("Today", 18.0), ("Yesterday", 848.0)]);
        assert_eq!(p.width, 848.0 + 392.0 + GAP + 4.0);
        assert_eq!(plan(vec![], Order::Date).width, 0.0);
        let by_size = plan(list, Order::Size);
        assert_eq!(by_size.cards.iter().map(|c| c.record.bytes).collect::<Vec<_>>(), [900, 70, 5]);
        assert_eq!(by_size.days.iter().map(|d| d.title.as_str()).collect::<Vec<_>>(), ["Largest first"]);
        let today = &p.days[0];
        assert_eq!([today.place(0.0, 40.0), today.place(300.0, 40.0)], [21.0, 321.0]);
        assert_eq!(today.place(5000.0, 40.0), today.max_x - 37.0);
    }

    #[test]
    fn only_what_is_in_sight_exists() {
        let p = plan((0..1000).map(|i| shot(Duration::minutes(i), 800, 400, 1)).collect(), Order::Date);
        let r = p.visible(40_000.0, 1420.0);
        assert!(r.len() < 9 && p.cards[r].iter().any(|c| c.x >= 40_000.0 && c.max_x() <= 41_420.0));
        assert_eq!(p.visible(0.0, 1420.0).start, 0);
        assert!(plan(vec![], Order::Date).visible(0.0, 1420.0).is_empty());
        let to = p.offset_showing(10, 0.0, 1420.0);
        assert!(p.cards[10].x >= to && p.cards[10].max_x() <= to + 1420.0);
        assert_eq!(p.offset_showing(1, 0.0, 1420.0), 0.0);
        assert_eq!(p.offset_showing(5000, 7.0, 1420.0), 7.0);
    }

    #[test]
    fn the_search_finds_the_app_and_marks_the_words() {
        let r = CaptureRecord { app: Some("Safari".into()), ..shot(Duration::zero(), 800, 400, 1) };
        assert_eq!(filter(&[r.clone()], None, "safa", false), [r]);
        assert_eq!(found_words(&["Café", "menu", "Orange", "cake,"], "cafe  CAKE"), [0, 3]);
        assert!(found_words(&["a"], " ").is_empty());
    }

    #[test]
    fn the_large_view_leaves_room_for_its_buttons() {
        let screen = Size::new(1440.0, 900.0);
        assert_eq!(look_frame(Size::new(520.0, 392.0), false, screen), Rect::new(330.0, 91.0, 780.0, 588.0));
        let big = look_frame(Size::new(2880.0, 1800.0), false, screen);
        assert_eq!((big.h, big.w), (650.0, 1040.0));
        assert!(big.max_y() + 18.0 + 56.0 <= 900.0);
        assert_eq!(look_frame(Size::new(800.0, 6000.0), true, screen), Rect::new(320.0, 48.0, 800.0, 700.0));
        assert_eq!(look_frame(Size::new(0.0, 0.0), false, screen).w, 1.0);
    }
}
