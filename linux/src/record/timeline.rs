//! Mirrors CapioCore/RecordingTimeline.swift: pauses on the pipeline clock, and where a buffer lands on the
//! recording's own timeline. A buffer taken during a pause is dropped; later ones move back by every pause before
//! them, so the file has no gap. Times are running time in nanoseconds, the clock every source stamps with.

#[derive(Clone, Debug, Default)]
pub struct PauseTimeline {
    closed: Vec<(u64, u64)>,
    open_start: Option<u64>,
}

impl PauseTimeline {

    pub fn pause(&mut self, at: u64) {
        if self.open_start.is_none() {
            self.open_start = Some(at);
        }
    }

    pub fn resume(&mut self, at: u64) {
        let Some(start) = self.open_start.take() else { return };
        if at > start {
            self.closed.push((start, at));
        }
    }

    /// How far a buffer taken at `t` moves back; None when it falls inside a pause.
    pub fn offset(&self, t: u64) -> Option<u64> {
        match self.pause_start(t) {
            Some(_) => None,
            None => Some(self.paused_before(t)),
        }
    }

    /// The recording's own time at `t`; inside a pause, the moment that pause began.
    pub fn position(&self, t: u64) -> u64 {
        let p = self.pause_start(t).unwrap_or(t);
        p - self.paused_before(p)
    }

    fn pause_start(&self, t: u64) -> Option<u64> {
        if let Some(s) = self.open_start.filter(|&s| t >= s) {
            return Some(s);
        }
        self.closed.iter().find(|&&(s, e)| t >= s && t < e).map(|&(s, _)| s)
    }

    /// Time spent in pauses that were over by `t`.
    fn paused_before(&self, t: u64) -> u64 {
        self.closed.iter().filter(|&&(_, e)| e <= t).map(|&(s, e)| e - s).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000_000;

    fn sec(s: f64) -> u64 {
        (s * S as f64).round() as u64
    }

    #[test]
    fn pauses_drop_and_shift_buffers() {
        let mut p = PauseTimeline::default();
        assert_eq!(p.offset(sec(1000.0)), Some(0));
        assert_eq!(p.position(sec(1000.0)), sec(1000.0));
        p.pause(sec(1010.0));
        assert!(p.open_start.is_some());
        assert_eq!(p.offset(sec(1009.99)), Some(0), "just before the pause stays");
        assert_eq!(p.offset(sec(1010.0)), None, "inside the pause is dropped");
        assert_eq!(p.offset(sec(1012.0)), None);
        assert_eq!(p.position(sec(1015.0)), sec(1010.0), "Stop while paused ends where the pause began");
        p.resume(sec(1020.0));
        assert!(p.open_start.is_none());
        assert_eq!(p.offset(sec(1020.0)), Some(sec(10.0)));
        assert_eq!(p.offset(sec(1025.0)), Some(sec(10.0)));
        assert_eq!(p.offset(sec(1015.0)), None, "late buffers keep their own place");
        assert_eq!(p.offset(sec(1005.0)), Some(0));
        assert_eq!(p.position(sec(1020.0)), sec(1010.0), "no gap and no overlap after the resume");
        p.pause(sec(1030.0));
        p.resume(sec(1031.0));
        assert_eq!(p.offset(sec(1040.0)), Some(sec(11.0)), "two pauses add up");
        assert_eq!(p.position(sec(1030.5)), sec(1020.0));
        p.resume(sec(1050.0));
        p.pause(sec(1060.0));
        p.pause(sec(1070.0));
        assert_eq!(p.position(sec(1080.0)), sec(1049.0), "a second Pause or a lone Resume changes nothing");
    }
}
