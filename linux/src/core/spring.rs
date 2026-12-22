//! Mirrors CapioCore/Spring.swift: a number on a damped spring, solved exactly for every step, so it moves the same at 60
//! and at 120 frames a second. `response` and `damping` read as in SwiftUI's `spring(response:dampingFraction:)`.
//! Drive it from a tick callback: `s = s.stepped(dt)` until `s.is_at_rest()`.
use crate::core::geometry::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    response: f64,
    damping: f64,
}

impl Spring {
    pub fn new(value: f64) -> Spring {
        Spring { value, velocity: 0.0, target: value, response: 0.3, damping: 0.999 }
    }

    /// Off to `target`, from where it is and with the speed it has. `kick` adds speed, in points a second.
    pub fn going(self, target: f64, response: f64, damping: f64, kick: f64) -> Spring {
        Spring {
            value: self.value,
            velocity: self.velocity + kick,
            target,
            response: response.max(0.01),
            damping: damping.clamp(0.1, 0.999),
        }
    }

    pub fn is_at_rest(&self) -> bool {
        (self.value - self.target).abs() < 0.05 && self.velocity.abs() < 1.0
    }

    /// Where it is `dt` seconds later.
    pub fn stepped(self, dt: f64) -> Spring {
        if self.is_at_rest() {
            return Spring { value: self.target, velocity: 0.0, ..self };
        }
        let d = self.value - self.target;
        let w = std::f64::consts::TAU / self.response;
        let wd = w * (1.0 - self.damping * self.damping).sqrt();
        let e = (-self.damping * w * dt).exp();
        let (s, c) = (wd * dt).sin_cos();
        let b = (self.velocity + self.damping * w * d) / wd;
        Spring {
            value: self.target + e * (d * c + b * s),
            velocity: e * ((b * wd - self.damping * w * d) * c - (d * wd + self.damping * w * b) * s),
            ..self
        }
    }
}

/// A rectangle with rounded corners, every side on a spring of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringRect {
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    radius: Spring,
}

impl SpringRect {
    pub fn new(r: Rect, radius: f64) -> SpringRect {
        SpringRect { x: Spring::new(r.x), y: Spring::new(r.y), w: Spring::new(r.w), h: Spring::new(r.h), radius: Spring::new(radius) }
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.x.value, self.y.value, self.w.value.max(1.0), self.h.value.max(1.0))
    }

    pub fn target(&self) -> Rect {
        Rect::new(self.x.target, self.y.target, self.w.target, self.h.target)
    }

    pub fn corner(&self) -> f64 {
        self.radius.value.max(0.0)
    }

    pub fn is_at_rest(&self) -> bool {
        [self.x, self.y, self.w, self.h, self.radius].iter().all(Spring::is_at_rest)
    }

    /// Hardly moves any more, less than a point in a tenth of a second.
    pub fn is_slow(&self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|s| s.velocity.abs() < 10.0)
    }

    /// `kick` gives the width a push (and the left edge half of it back), the little wobble of something that lands.
    /// `speed` is how fast it was moving when it was let go, in points a second.
    pub fn going(self, r: Rect, radius: f64, response: f64, damping: f64, kick: f64, speed: (f64, f64)) -> SpringRect {
        SpringRect {
            x: self.x.going(r.x, response, damping, speed.0 - kick / 2.0),
            y: self.y.going(r.y, response, damping, speed.1),
            w: self.w.going(r.w, response, damping, kick),
            h: self.h.going(r.h, response, damping, 0.0),
            radius: self.radius.going(radius, response, 0.95, 0.0),
        }
    }

    pub fn stepped(self, dt: f64) -> SpringRect {
        SpringRect {
            x: self.x.stepped(dt),
            y: self.y.stepped(dt),
            w: self.w.stepped(dt),
            h: self.h.stepped(dt),
            radius: self.radius.stepped(dt),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(s: Spring, rate: u32, seconds: f64) -> Spring {
        (0..(f64::from(rate) * seconds).round() as u32).fold(s, |s, _| s.stepped(1.0 / f64::from(rate)))
    }

    #[test]
    fn a_spring_arrives_at_the_same_place_at_any_frame_rate() {
        let s = Spring::new(0.0).going(100.0, 0.3, 0.8, 0.0);
        assert!(after(s, 120, 1.0).is_at_rest() && (after(s, 120, 1.0).value - 100.0).abs() < 0.1);
        let (coarse, fine) = (after(s, 60, 0.1), after(s, 240, 0.1));
        assert!((coarse.value - fine.value).abs() < 0.001);
        let turned = coarse.going(0.0, 0.3, 0.8, 0.0);
        assert!(turned.value == coarse.value && turned.velocity == coarse.velocity, "it turns round without a jump");
    }

    #[test]
    fn an_edge_ends_where_it_goes() {
        let (from, to) = (Rect::new(100.0, 100.0, 200.0, 100.0), Rect::new(0.0, 0.0, 1000.0, 600.0));
        let s = SpringRect::new(from, 10.0).going(to, 0.0, 0.3, 0.8, 0.0, (0.0, 0.0));
        assert!(s.rect() == from && s.target() == to && !s.is_at_rest());
        assert_eq!((0..240).fold(s, |s, _| s.stepped(1.0 / 120.0)).rect(), to);
    }
}
