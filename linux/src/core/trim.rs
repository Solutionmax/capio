//! Mirrors CapioCore/Trim.swift: where the handles of Trim Video may go and what the result weighs.
//! OWNER: record agent (C).
use crate::core::history::naming;

/// The part of a video that stays, in seconds from the start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimRange {
    pub start: f64,
    pub end: f64,
}

impl TrimRange {
    #[cfg(test)]
    pub fn new(start: f64, end: f64) -> TrimRange {
        TrimRange { start, end }
    }


    pub fn length(&self) -> f64 {
        self.end - self.start
    }

    pub fn whole(duration: f64) -> TrimRange {
        TrimRange { start: 0.0, end: duration.max(0.0) }
    }
}

/// A trimmed video keeps at least this much, so a slip of the mouse cannot leave an empty file.
pub const MIN_LENGTH: f64 = 1.0;
/// Closer than this to the edges counts as the whole video (a frame at 60 a second is 0.017 s).
const WHOLE_SLACK: f64 = 0.05;

/// The shortest range there may be: one second, or the whole video when it is shorter than that.
pub fn minimum(duration: f64) -> f64 {
    MIN_LENGTH.min(duration.max(0.0))
}

/// Both ends inside the video and at least `minimum` apart; the start gives way first.
pub fn clamp(r: TrimRange, duration: f64) -> TrimRange {
    let d = duration.max(0.0);
    let gap = minimum(d);
    let end = r.end.max(gap).min(d);
    let start = r.start.max(0.0).min(end - gap);
    TrimRange { start, end }
}

/// The start handle moved to `t`: the end stays where it is.
pub fn move_start(r: TrimRange, t: f64, duration: f64) -> TrimRange {
    let end = clamp(r, duration).end;
    TrimRange { start: t.max(0.0).min(end - minimum(duration)), end }
}

/// The end handle moved to `t`: the start stays where it is.
pub fn move_end(r: TrimRange, t: f64, duration: f64) -> TrimRange {
    let start = clamp(r, duration).start;
    TrimRange { start, end: t.min(duration.max(0.0)).max(start + minimum(duration)) }
}

/// Nothing cut off: Save then keeps the file as it is.
pub fn is_whole(r: TrimRange, duration: f64) -> bool {
    r.start <= WHOLE_SLACK && r.end >= duration - WHOLE_SLACK
}

/// The new size, in proportion to the part that stays. A screen recording has a fairly even bit rate.
pub fn estimated_bytes(bytes: i64, r: TrimRange, duration: f64) -> i64 {
    if duration <= 0.0 || bytes <= 0 {
        return bytes;
    }
    let share = (r.length() / duration).clamp(0.0, 1.0);
    (bytes as f64 * share).round() as i64
}

/// The time under a point of the filmstrip, `x` from its left edge in a strip `width` wide.
pub fn time_at_x(x: f64, width: f64, duration: f64) -> f64 {
    if width <= 0.0 || duration <= 0.0 {
        return 0.0;
    }
    (x / width).clamp(0.0, 1.0) * duration
}

/// Where a time sits in the filmstrip, from its left edge.
pub fn x_of(t: f64, width: f64, duration: f64) -> f64 {
    if duration <= 0.0 {
        return 0.0;
    }
    (t / duration).clamp(0.0, 1.0) * width
}

/// Playing goes from the start handle when the playhead is outside the part that stays, or at its end.
pub fn play_from(playhead: f64, r: TrimRange) -> f64 {
    if playhead < r.start || playhead >= r.end - 0.05 { r.start } else { playhead }
}

/// What a press on the filmstrip takes hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Start,
    End,
    Playhead,
}

/// A press at `x`: a handle when it is near one (the closer wins), else the playhead. The second value is how far
/// the handle sits from the pointer, so the handle does not jump to it.
pub fn grab_at_x(x: f64, r: TrimRange, width: f64, duration: f64) -> (Grab, f64) {
    let sx = x_of(r.start, width, duration);
    let ex = x_of(r.end, width, duration);
    let near_start = x >= sx - 8.0 && x <= sx + 18.0;
    let near_end = x >= ex - 18.0 && x <= ex + 8.0;
    match (near_start, near_end) {
        (true, true) if (x - sx).abs() <= (x - ex).abs() => (Grab::Start, sx - x),
        (true, true) => (Grab::End, ex - x),
        (true, false) => (Grab::Start, sx - x),
        (false, true) => (Grab::End, ex - x),
        (false, false) => (Grab::Playhead, 0.0),
    }
}

/// How many thumbnails fill the strip: enough to find a spot, at most 24.
pub fn frame_count(strip_width: f64, strip_height: f64, aspect: f64) -> usize {
    let each = strip_height * aspect;
    if each <= 0.0 {
        return 4;
    }
    ((strip_width / each).ceil() as usize).clamp(4, 24)
}

/// "Length 12:27 · 196 MB (was 201 MB)", as parts so the window can set the numbers in bold.
pub fn length_parts(r: TrimRange, bytes: i64, duration: f64) -> (String, String, String) {
    (naming::duration(r.length()), naming::size(estimated_bytes(bytes, r, duration)), naming::size(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: f64 = 768.0; // 12:48

    #[test]
    fn ranges_stay_inside_and_a_second_long() {
        assert_eq!(clamp(TrimRange::new(-3.0, 900.0), VIDEO), TrimRange::new(0.0, VIDEO));
        assert_eq!(clamp(TrimRange::new(500.0, 500.25), VIDEO), TrimRange::new(499.25, 500.25));
        assert_eq!(clamp(TrimRange::new(0.0, 0.3), VIDEO), TrimRange::new(0.0, 1.0));
        assert_eq!(clamp(TrimRange::new(0.2, 0.4), 0.6), TrimRange::new(0.0, 0.6));
        let mid = TrimRange::new(4.0, 751.0);
        assert_eq!(move_start(mid, 800.0, VIDEO), TrimRange::new(750.0, 751.0));
        assert_eq!(move_start(mid, -10.0, VIDEO), TrimRange::new(0.0, 751.0));
        assert_eq!(move_end(mid, 2.0, VIDEO), TrimRange::new(4.0, 5.0));
        assert_eq!(move_end(mid, 9_999.0, VIDEO), TrimRange::new(4.0, VIDEO));
        assert_eq!(minimum(VIDEO), MIN_LENGTH);
        assert_eq!(MIN_LENGTH, 1.0);
        assert!(is_whole(TrimRange::new(0.02, VIDEO - 0.01), VIDEO));
        assert!(!is_whole(mid, VIDEO));
    }

    #[test]
    fn size_in_proportion() {
        let was: i64 = 201_000_000;
        let mid = TrimRange::new(4.0, 751.0);
        let estimate = estimated_bytes(was, mid, VIDEO);
        assert_eq!(estimate, (201_000_000.0_f64 * 747.0 / 768.0).round() as i64);
        assert_eq!(estimated_bytes(was, TrimRange::whole(VIDEO), VIDEO), was);
        assert_eq!(estimated_bytes(was, mid, 0.0), was);
        let (length, size, before) = length_parts(mid, was, VIDEO);
        assert_eq!(length, "12:27");
        assert_eq!(size, naming::size(estimate));
        assert_eq!(before, "201 MB");
    }

    #[test]
    fn the_filmstrip_maps_points_and_times() {
        assert_eq!(time_at_x(410.0, 820.0, VIDEO), 384.0);
        assert_eq!(time_at_x(-40.0, 820.0, VIDEO), 0.0);
        assert_eq!(time_at_x(900.0, 820.0, VIDEO), VIDEO);
        assert_eq!(x_of(192.0, 820.0, VIDEO), 205.0);
        assert_eq!(time_at_x(10.0, 0.0, VIDEO), 0.0);
        assert_eq!(x_of(5.0, 820.0, 0.0), 0.0);
        let mid = TrimRange::new(4.0, 751.0);
        assert_eq!(play_from(100.0, mid), 100.0);
        assert_eq!(play_from(2.0, mid), 4.0);
        assert_eq!(play_from(751.0, mid), 4.0);
    }

    #[test]
    fn a_press_takes_the_nearest_handle() {
        let r = TrimRange::new(100.0, 700.0);
        let sx = x_of(100.0, 768.0, VIDEO);
        assert_eq!(grab_at_x(sx + 5.0, r, 768.0, VIDEO), (Grab::Start, -5.0));
        assert_eq!(grab_at_x(x_of(700.0, 768.0, VIDEO) - 3.0, r, 768.0, VIDEO), (Grab::End, 3.0));
        assert_eq!(grab_at_x(400.0, r, 768.0, VIDEO).0, Grab::Playhead);
        // Both handles close together: the closer one wins.
        let tight = TrimRange::new(100.0, 110.0);
        assert_eq!(grab_at_x(x_of(110.0, 768.0, VIDEO) + 1.0, tight, 768.0, VIDEO).0, Grab::End);
        assert_eq!(frame_count(820.0, 58.0, 16.0 / 9.0), 8);
        assert_eq!(frame_count(820.0, 58.0, 0.1), 24);
        assert_eq!(frame_count(820.0, 58.0, 20.0), 4);
    }
}
