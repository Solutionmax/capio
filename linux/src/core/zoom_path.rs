//! Mirrors CapioCore/ZoomPath.swift and ClickLog.swift: which part of the picture a video shows at every moment, so it goes
//! closer to where you click.
use super::geometry::{Point, Rect};

/// A press of the mouse in a recording: when, on the recording's own clock in seconds, and where in the area (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomClick {
    pub time: f64,
    pub at: Point,
}

/// Where the mouse was pressed while recording. Only in memory, and only until the recording is saved.
#[derive(Clone, Debug, Default)]
pub struct ClickLog {
    area: Rect,
    presses: Vec<(f64, Point)>,
}

impl ClickLog {
    pub fn new(area: Rect) -> ClickLog {
        ClickLog { area, presses: Vec::new() }
    }

    /// `time` on the clock of whoever saw it, `p` in the coordinates of the area. Outside the area nothing is kept.
    /// Where a drag ends counts too.
    pub fn add(&mut self, time: f64, p: Point) {
        let a = &self.area;
        if a.w > 0.0 && a.h > 0.0 && (a.min_x()..a.max_x()).contains(&p.x) && (a.min_y()..a.max_y()).contains(&p.y) {
            self.presses.push((time, Point::new((p.x - a.x) / a.w, (p.y - a.y) / a.h)));
        }
    }

    /// On the recording's own clock: `on` gives the seconds since its first frame, None during a pause.
    pub fn clicks(&self, on: impl Fn(f64) -> Option<f64>) -> Vec<ZoomClick> {
        self.presses.iter().filter_map(|(t, at)| on(*t).filter(|t| *t >= 0.0).map(|time| ZoomClick { time, at: *at })).collect()
    }
}

/// How much larger the picture gets.
pub const SCALE: f64 = 1.8;
/// Going closer starts this long before the click, and moving along while it is close starts a little earlier: from there the
/// next place can still be out of sight.
const LEAD: f64 = 0.45;
const PAN_LEAD: f64 = 0.7;
/// Back to the whole picture, this long after the last click.
const LINGER: f64 = 1.6;
/// A next click within this time finds the picture still close. Going back takes about a second and the next way in starts `LEAD`
/// before its click: with less time than that it would turn round halfway, and the picture would seem to breathe.
const STAY: f64 = 3.0;
/// Clicks this soon after each other are one: the view cannot be at both, so it shows them together, from further away if need be.
const TOGETHER: f64 = 0.7;
/// Room around a click, as a part of the picture, and as a part of the view for one that is close enough to leave the view alone.
const MARGIN: f64 = 0.09;
const COMFORT: f64 = 0.2;
/// This much of the picture in view is all of it: less than this closer looks like a mistake.
const NEARLY_ALL: f64 = 0.86;
/// How fast the view follows, per second, after how long you see no movement any more, and after how long there is none.
pub const SPEED: f64 = 12.0;
const SETTLE: f64 = 1.0;
pub const REST: f64 = 1.7;

pub const WHOLE: Rect = Rect::new(0.0, 0.0, 1.0, 1.0);

/// A new target: when the view sets off for it, and which part of the picture it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub start: f64,
    pub to: Rect,
}

/// The part has a new target now and then, and the view follows it through a filter: it leaves slowly, is fast halfway and arrives
/// slowly, and a target that changes on the way bends the movement instead of breaking it. What is shown is always an average of
/// the targets so far, with weights that add up to one. A target never sticks out of the picture, so neither does the view.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ZoomPath {
    pub moves: Vec<Move>,
}

/// Clicks that are shown together.
struct Shot {
    first: f64,
    last: f64,
    frame: Rect,
}

impl ZoomPath {
    /// `duration`: how long the recording is. A way back that would not be finished by then is not started.
    pub fn new(clicks: &[ZoomClick], duration: f64) -> ZoomPath {
        let mut moves: Vec<Move> = Vec::new();
        let mut last: Option<f64> = None;
        for shot in shots(clicks, duration) {
            let at = moves.last().map_or(WHOLE, |m| m.to);
            let mut is_close = at != WHOLE;
            if let Some(last) = last.filter(|l| is_close && shot.first - l > STAY) {
                moves.push(Move { start: last + LINGER, to: WHOLE });
                is_close = false;
            }
            let to = if is_close && is_comfortable(&shot.frame, &at) { at } else { view_of(&shot.frame) };
            if to != moves.last().map_or(WHOLE, |m| m.to) {
                let start = if is_close { (shot.first - PAN_LEAD).max(last.unwrap_or(0.0) + 0.05) } else { shot.first - LEAD };
                moves.push(Move { start: start.max(moves.last().map_or(0.0, |m| m.start)).max(0.0), to });
            }
            last = Some(shot.last);
        }
        if let (Some(last), Some(at)) = (last, moves.last().map(|m| m.to)) {
            if at != WHOLE && last + LINGER + SETTLE <= duration {
                moves.push(Move { start: last + LINGER, to: WHOLE });
            }
        }
        ZoomPath { moves }
    }

    /// Nothing to go closer to.
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    /// Whether the whole picture is in view all the time between these two moments.
    pub fn is_still(&self, start: f64, end: f64) -> bool {
        self.view(start) == WHOLE && !self.moves.iter().any(|m| m.start > start && m.start < end)
    }

    /// The part of the picture that is in view at `t`: 0 to 1, as wide as it is high (so with the shape of the picture).
    pub fn view(&self, t: f64) -> Rect {
        let (mut x, mut y, mut side, mut from) = (0.0, 0.0, 1.0, WHOLE);
        for m in self.moves.iter().take_while(|m| t > m.start) {
            let part = eased(t - m.start);
            x += (m.to.x - from.x) * part;
            y += (m.to.y - from.y) * part;
            side += (m.to.w - from.w) * part;
            from = m.to;
        }
        // Back is all the way back, also when the sum is a hair off.
        if side > 1.0 - 1e-9 { WHOLE } else { Rect::new(x, y, side, side) }
    }
}

/// From 0 to 1, `t` seconds after the target changed: four times the same soft filter after each other, solved exactly, so the
/// picture at a moment does not depend on the frames before it.
pub fn eased(t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= REST {
        return 1.0;
    }
    let x = SPEED * t;
    1.0 - (-x).exp() * (1.0 + x * (1.0 + x / 2.0 * (1.0 + x / 3.0)))
}

fn shots(clicks: &[ZoomClick], duration: f64) -> Vec<Shot> {
    let is_in = |v: f64| (-0.001..1.001).contains(&v);
    let mut clicks: Vec<&ZoomClick> = clicks.iter().filter(|c| (0.0..=duration).contains(&c.time) && is_in(c.at.x) && is_in(c.at.y)).collect();
    clicks.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut out: Vec<Shot> = Vec::new();
    for c in clicks {
        match out.last_mut() {
            Some(s) if c.time - s.last < TOGETHER => {
                let (x, y) = (s.frame.x.min(c.at.x), s.frame.y.min(c.at.y));
                s.frame = Rect::new(x, y, s.frame.max_x().max(c.at.x) - x, s.frame.max_y().max(c.at.y) - y);
                s.last = c.time;
            }
            _ => out.push(Shot { first: c.time, last: c.time, frame: Rect::new(c.at.x, c.at.y, 0.0, 0.0) }),
        }
    }
    out
}

/// The view for these clicks: them in the middle, as close as they allow, and nothing from outside the picture.
fn view_of(frame: &Rect) -> Rect {
    let side = (1.0 / SCALE).max(frame.w.max(frame.h) + 2.0 * MARGIN);
    if side >= NEARLY_ALL {
        return WHOLE;
    }
    let most = 1.0 - side;
    Rect::new((frame.mid_x() - side / 2.0).clamp(0.0, most), (frame.mid_y() - side / 2.0).clamp(0.0, most), side, side)
}

/// Close enough to the middle of the view to leave it where it is. At a side of the picture there is nothing further to show.
fn is_comfortable(frame: &Rect, view: &Rect) -> bool {
    let (room, end) = (view.w * COMFORT, 1.0 - 1e-9);
    let low = |v: f64| if v <= 0.0 { 0.0 } else { room };
    let high = |v: f64| if v >= end { 0.0 } else { room };
    frame.min_x() >= view.min_x() + low(view.min_x())
        && frame.max_x() <= view.max_x() - high(view.max_x())
        && frame.min_y() >= view.min_y() + low(view.min_y())
        && frame.max_y() <= view.max_y() - high(view.max_y())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEAR: f64 = 1.0 / SCALE;

    fn path(clicks: &[(f64, f64, f64)], duration: f64) -> ZoomPath {
        ZoomPath::new(&clicks.iter().map(|(time, x, y)| ZoomClick { time: *time, at: Point::new(*x, *y) }).collect::<Vec<_>>(), duration)
    }

    #[test]
    fn goes_closer_just_before_a_click_and_back_after_it() {
        let none = path(&[], 10.0);
        assert!(none.is_empty() && none.view(4.0) == WHOLE && none.is_still(0.0, 10.0));
        let one = path(&[(3.0, 0.5, 0.4)], 10.0);
        assert!(one.view(2.5) == WHOLE && one.view(2.56).w < 1.0);
        let way = (1.0 - one.view(3.0).w) / (1.0 - NEAR);
        assert!(way > 0.7 && way < 0.95, "nearly there at the click: {way}");
        let there = one.view(4.55);
        assert!((there.w - NEAR).abs() < 1e-4 && (there.mid_x() - 0.5).abs() < 1e-3 && (there.mid_y() - 0.4).abs() < 1e-3, "{there:?}");
        assert!(one.view(4.5).w < NEAR + 0.001 && one.view(5.0).w > NEAR + 0.05 && one.view(6.4) == WHOLE);
        assert!(one.is_still(0.0, 2.4) && one.is_still(6.5, 10.0) && !one.is_still(0.0, 3.0) && !one.is_still(3.5, 4.0));
        let corner = path(&[(3.0, 1.0, 0.0)], 10.0).view(4.5);
        assert!((corner.max_x() - 1.0).abs() < 1e-4 && corner.y.abs() < 1e-4);
        assert!(path(&[(3.0, 0.5, 0.5)], 5.0).view(5.0).w < NEAR + 0.001, "no way back that is cut off by the end");
        assert_eq!(path(&[(0.1, 0.5, 0.5)], 8.0).view(0.0), WHOLE);
        assert!(path(&[(3.0, 1.4, 0.5), (-1.0, 0.5, 0.5), (12.0, 0.5, 0.5)], 10.0).is_empty(), "clicks from outside do not count");
    }

    #[test]
    fn moves_along_without_going_back_in_between() {
        let two = path(&[(5.1, 0.75, 0.7), (3.0, 0.25, 0.3)], 12.0);
        let between: Vec<Rect> = (0..=52).map(|i| two.view(4.0 + f64::from(i) * 0.05)).collect();
        assert!(between.iter().all(|v| v.w < NEAR + 0.06) && between.windows(2).all(|w| w[1].x >= w[0].x - 1e-9));
        assert!(two.view(5.1).inset(0.05, 0.05).contains(Point::new(0.75, 0.7)));
        assert_eq!(path(&[(3.0, 0.5, 0.5), (4.0, 0.55, 0.46), (5.0, 0.42, 0.55)], 12.0).moves.len(), 2);
        assert_eq!(path(&[(3.0, 0.5, 0.5), (5.8, 0.55, 0.5)], 12.0).moves.len(), 2);
        assert_eq!(path(&[(3.0, 0.5, 0.5), (6.2, 0.55, 0.5)], 12.0).moves.len(), 4, "back only when there is time for it");
        let pair = path(&[(3.0, 0.2, 0.5), (3.2, 0.75, 0.5)], 12.0).view(4.0);
        assert!(pair.w > NEAR + 0.1 && pair.min_x() < 0.2 && pair.max_x() > 0.75, "two at once are both in view: {pair:?}");
        assert!(path(&[(3.0, 0.05, 0.05), (3.1, 0.95, 0.95)], 12.0).is_empty());
    }

    /// Whatever is clicked: inside the picture, no jump, no jerk, and every click in view at its moment.
    #[test]
    fn is_smooth_and_never_outside_the_picture() {
        let mut seed: u64 = 7;
        let mut random = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        for _ in 0..400 {
            let (mut t, spread) = (0.0, random() * 2.5);
            let mut clicks = Vec::new();
            for _ in 0..12 {
                t += 0.05 + random() * spread * 2.0;
                clicks.push((t, random(), random()));
            }
            let p = path(&clicks, t + random() * 4.0);
            assert!(p.moves.windows(2).all(|w| w[0].start <= w[1].start));
            let mut before: Option<(Rect, f64)> = None;
            for i in 0..((t + 4.0) * 60.0) as usize {
                let v = p.view(i as f64 / 60.0);
                assert!(v.x >= -1e-9 && v.y >= -1e-9 && v.max_x() <= 1.0 + 1e-9 && v.max_y() <= 1.0 + 1e-9 && v.w >= NEAR - 1e-9);
                let now = before.map_or(0.0, |(old, _)| (v.mid_x() - old.mid_x()) * 60.0);
                if let Some((_, speed)) = before.filter(|_| i > 1) {
                    assert!(now.abs() < 1.5 && (now - speed).abs() * 60.0 < 12.0, "a jump or a jerk at {i}: {now} after {speed}");
                }
                before = Some((v, now));
            }
            for (t, x, y) in clicks {
                assert!(p.view(t).inset(-0.02, -0.02).contains(Point::new(x, y)), "a click out of view at {t}");
            }
        }
    }

    #[test]
    fn the_log_is_on_the_clock_of_the_recording() {
        let mut log = ClickLog::new(Rect::new(100.0, 200.0, 400.0, 200.0));
        for (t, x, y) in [(1002.0, 200.0, 250.0), (1004.0, 300.0, 300.0), (1006.0, 90.0, 300.0), (1007.0, 150.0, 350.0)] {
            log.add(t, Point::new(x, y));
        }
        // A pause from 1003 to 1005.
        let on = |t: f64| if t < 1003.0 { Some(t - 1000.0) } else if t < 1005.0 { None } else { Some(t - 1002.0) };
        assert_eq!(log.clicks(on), [ZoomClick { time: 2.0, at: Point::new(0.25, 0.25) }, ZoomClick { time: 5.0, at: Point::new(0.125, 0.75) }]);
        assert!(log.clicks(|t| Some(t - 1008.0)).is_empty(), "none from before the first frame");
    }
}
