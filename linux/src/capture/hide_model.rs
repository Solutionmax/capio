//! Mirrors Capio/HideModel.swift: the private details in one picture. What was found, what is covered and how the covers
//! move. Behind the pill, the selection and the large view. Places are in the points of whoever shows the picture; whoever
//! draws it calls `step` until it rests.
use super::covers;
use crate::core::annotation::Rgba;
use crate::core::geometry::{Point, Rect};
use crate::core::private_details::{CoverChoice, PrivateDetail, PrivateKind};
use crate::core::spring::Spring;
use gtk::cairo;
use std::collections::{HashMap, HashSet};

const SWEEP: f64 = 0.56;
const MARGIN: f64 = 14.0;
const BEAM_HEIGHT: f64 = 40.0;
/// Springs rest by their own measure, which is points: a share of a cover counts as a hundred of them.
const UNIT: f64 = 100.0;

/// The line of light that goes down once and shuts what it passes.
#[derive(Clone, Copy)]
struct Beam {
    from: f64,
    to: f64,
    share: f64,
}

impl Beam {
    fn y(&self) -> f64 {
        self.from + (self.to - self.from) * self.share
    }
}

#[derive(Clone)]
pub struct HideModel {
    found: Vec<PrivateDetail>,
    /// Covered, apart from what was opened again.
    is_on: bool,
    /// Kinds that are switched off in the menu.
    skipped: HashSet<PrivateKind>,
    /// What the user uncovered, by what it says: it stays that way when the selection moves or a fresh picture is taken.
    opened: HashSet<String>,
    shows_menu: bool,
    /// Hide at once: also what nobody pressed Hide for is covered in what is saved, unless it was taken back.
    pub is_auto: bool,
    is_declined: bool,
    /// How many marks there were when it was hidden: undo takes the newer ones back first.
    marks: usize,
    pub style: CoverChoice,
    /// How far every cover is shut, and which one opens (from its other side).
    shut: HashMap<String, Spring>,
    rings: Vec<Spring>,
    ring_age: f64,
    beam: Option<Beam>,
}

fn key(d: &PrivateDetail) -> String {
    format!("{:?} {}", d.kind, d.text)
}

/// The same words can stand there twice.
fn id(d: &PrivateDetail) -> String {
    format!("{} {:.0} {:.0}", key(d), d.frame.x, d.frame.y)
}

/// What of it is in this area, also when only a part of it is.
pub fn inside(r: &Rect, all: &[PrivateDetail]) -> Vec<PrivateDetail> {
    let is_in = |d: &&PrivateDetail| {
        let i = d.frame.intersection(r);
        i.w > 2.0 && i.h > 2.0
    };
    all.iter().filter(is_in).cloned().collect()
}

impl HideModel {
    pub fn new(style: CoverChoice) -> HideModel {
        HideModel {
            found: Vec::new(),
            is_on: false,
            skipped: HashSet::new(),
            opened: HashSet::new(),
            shows_menu: false,
            is_auto: false,
            is_declined: false,
            marks: 0,
            style,
            shut: HashMap::new(),
            rings: Vec::new(),
            ring_age: 0.0,
            beam: None,
        }
    }

    fn is_covered(&self, d: &PrivateDetail) -> bool {
        !self.skipped.contains(&d.kind) && !self.opened.contains(&key(d))
    }

    pub fn found(&self) -> usize {
        self.found.len()
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    pub fn shows_menu(&self) -> bool {
        self.shows_menu
    }

    /// What is covered on the screen now.
    pub fn covered(&self) -> usize {
        if self.is_on { self.found.iter().filter(|d| self.is_covered(d)).count() } else { 0 }
    }

    /// Whether what is saved gets covers, also when the reading is not done yet.
    pub fn wants_covers(&self) -> bool {
        self.is_on || (self.is_auto && !self.is_declined)
    }

    /// The covers for a picture in which `details` were read.
    pub fn covers(&self, details: Vec<PrivateDetail>) -> Vec<PrivateDetail> {
        if self.wants_covers() { details.into_iter().filter(|d| self.is_covered(d)).collect() } else { Vec::new() }
    }

    /// What was found per kind with how many and whether it is hidden, in the order of the menu.
    pub fn kinds(&self) -> Vec<(PrivateKind, usize, bool)> {
        let count = |k: PrivateKind| self.found.iter().filter(|d| d.kind == k).count();
        PrivateKind::ALL.into_iter().map(|k| (k, count(k), !self.skipped.contains(&k))).filter(|(_, n, _)| *n > 0).collect()
    }

    // MARK: what happens

    /// The selection is new, moved or read: this is in it now.
    pub fn look(&mut self, next: Vec<PrivateDetail>) {
        if next == self.found {
            return;
        }
        self.found = next;
        self.aim(false);
        self.shows_menu &= !self.found.is_empty();
        self.settle();
    }

    /// Everything covered. `marks`: how many there are on the picture.
    pub fn hide(&mut self, marks: usize) {
        if self.is_on || self.found.is_empty() {
            return;
        }
        let top = self.found.iter().map(|d| d.frame.min_y()).fold(f64::MAX, f64::min);
        let bottom = self.found.iter().map(|d| d.frame.max_y()).fold(f64::MIN, f64::max);
        self.opened.clear();
        self.skipped.clear();
        self.marks = marks;
        self.aim(false);
        self.is_on = true;
        self.beam = Some(Beam { from: top - MARGIN, to: bottom + MARGIN, share: 0.0 });
        self.settle();
    }

    /// Whether the undo was for the covers: they go before marks that are older.
    pub fn undo(&mut self, marks: usize) -> bool {
        if !self.is_on || marks > self.marks {
            return false;
        }
        self.is_on = false;
        self.is_declined = true;
        self.shows_menu = false;
        self.beam = None;
        self.settle();
        true
    }

    fn at(&self, p: Point) -> Option<&PrivateDetail> {
        self.found.iter().find(|d| covers::frame(&d.frame, 1.0).contains(p)).filter(|d| self.is_on && !self.skipped.contains(&d.kind))
    }

    /// A click on a cover opens it, a click on what is open shuts it. False when there is nothing here.
    pub fn toggle(&mut self, p: Point) -> bool {
        let Some(k) = self.at(p).map(key) else { return false };
        if !self.opened.remove(&k) {
            self.opened.insert(k);
        }
        self.settle();
        true
    }

    pub fn is_over(&self, p: Point) -> bool {
        self.at(p).is_some()
    }

    pub fn set(&mut self, kind: PrivateKind, on: bool) {
        if on { self.skipped.remove(&kind) } else { self.skipped.insert(kind) };
        self.settle();
    }

    pub fn show_menu(&mut self, on: bool) {
        self.shows_menu = on && self.is_on;
    }

    /// X hides, and then opens the list of what is hidden; the digits are its switches while it is open.
    pub fn pressed(&mut self, c: char, marks: usize) -> bool {
        if c == 'x' {
            if self.found.is_empty() {
                return false;
            }
            if self.is_on { self.shows_menu = !self.shows_menu } else { self.hide(marks) }
            return true;
        }
        let n = c.to_digit(10).filter(|_| self.shows_menu).map(|n| n as usize);
        let Some((kind, _, is_hidden)) = n.and_then(|n| self.kinds().get(n.checked_sub(1)?).copied()) else { return false };
        self.set(kind, !is_hidden);
        true
    }

    /// Another selection: from the start.
    pub fn reset(&mut self) {
        *self = HideModel { is_auto: self.is_auto, ..HideModel::new(self.style) };
    }

    // MARK: movement

    fn settle(&mut self) {
        let all: HashSet<String> = self.found.iter().map(id).collect();
        self.shut.retain(|k, _| all.contains(k));
        // The line of light shuts them, when it is there.
        self.settle_above(if self.beam.is_some() { f64::MIN } else { f64::MAX });
    }

    /// Opens what has to be open, and shuts what has to be shut as far down as `y`.
    fn settle_above(&mut self, y: f64) {
        for d in &self.found {
            let is_shut = self.is_on && self.is_covered(d);
            if is_shut && d.frame.min_y() > y {
                continue;
            }
            let s = self.shut.entry(id(d)).or_insert(Spring::new(0.0));
            if is_shut && s.target == 0.0 {
                *s = s.going(UNIT, 0.32, 0.78, 0.0);
            } else if !is_shut && s.target > 0.0 {
                *s = s.going(0.0, 0.26, 0.95, 0.0);
            }
        }
    }

    /// The pointer or the keyboard is on Hide: a ring round everything it would cover.
    pub fn aim(&mut self, on: bool) {
        self.rings = if on && !self.is_on { vec![Spring::new(0.0); self.found.len()] } else { Vec::new() };
        self.ring_age = 0.0;
    }

    pub fn step(&mut self, dt: f64) {
        if let Some(b) = self.beam {
            let b = Beam { share: (b.share + dt / SWEEP).min(1.0), ..b };
            self.settle_above(b.y());
            self.beam = Some(b).filter(|b| b.share < 1.0);
            if self.beam.is_none() {
                self.settle(); // what came into the selection meanwhile
            }
        }
        self.shut.values_mut().for_each(|s| *s = s.stepped(dt));
        self.ring_age += dt;
        // One after the other, from the top.
        for (i, s) in self.rings.iter_mut().enumerate() {
            if s.target == 0.0 && self.ring_age >= i as f64 * 0.022 {
                *s = s.going(UNIT, 0.28, 0.6, 0.0);
            }
            *s = s.stepped(dt);
        }
    }

    pub fn is_at_rest(&self) -> bool {
        self.beam.is_none() && self.shut.values().all(Spring::is_at_rest) && self.rings.iter().all(|s| s.is_at_rest() && s.target > 0.0)
    }

    // MARK: drawing

    /// Whether there is anything to draw.
    pub fn is_seen(&self) -> bool {
        self.beam.is_some() || !self.rings.is_empty() || self.shut.values().any(|s| s.value > 0.1)
    }

    /// The covers as they are now, for a context in the points of the picture.
    pub fn draw_covers(&self, cr: &cairo::Context) {
        for d in &self.found {
            let k = self.shut.get(&id(d)).map_or(0.0, |s| s.value / UNIT);
            if k <= 0.001 {
                continue;
            }
            if self.is_on && self.is_covered(d) {
                covers::draw(cr, d, self.style, 1.0, k);
                continue;
            }
            // It opens to the right.
            let r = covers::frame(&d.frame, 1.0);
            let _ = cr.save();
            cr.rectangle(r.max_x() - r.w * k, r.y, r.w * k, r.h);
            cr.clip();
            covers::draw(cr, d, self.style, 1.0, 1.0);
            let _ = cr.restore();
        }
    }

    /// The rings and the line of light, only for the eye. `area`: the picture. `line`: one point of the screen.
    pub fn draw_light(&self, cr: &cairo::Context, area: &Rect, line: f64, accent: Rgba) {
        if let Err(e) = self.light(cr, area, line, accent) {
            eprintln!("capio: drawing the rings failed: {e}");
        }
    }

    fn light(&self, cr: &cairo::Context, area: &Rect, line: f64, accent: Rgba) -> Result<(), cairo::Error> {
        for (d, ring) in self.found.iter().zip(&self.rings).filter(|(_, s)| s.value > 1.0) {
            let k = ring.value / UNIT;
            let r = covers::frame(&d.frame, 1.0);
            let small = 0.12 * (1.0 - k) / 2.0;
            let q = r.inset(-r.w * small, -r.h * small);
            for (out, c) in [(3.0 * line, Rgba::gray(1.0, 0.9)), (line, accent)] {
                let o = q.inset(-out, -out);
                super::render::rounded(cr, &o, (covers::RADIUS + out).min(o.w / 2.0).min(o.h / 2.0));
                cr.set_line_width(2.0 * line);
                cr.set_source_rgba(c.r, c.g, c.b, c.a * k.min(1.0));
                cr.stroke()?;
            }
        }
        let Some(beam) = self.beam else { return Ok(()) };
        let (y, h) = (beam.y(), BEAM_HEIGHT * line);
        let alpha = (std::f64::consts::PI * beam.share).sin().max(0.0).sqrt();
        let glow = cairo::LinearGradient::new(0.0, y - h, 0.0, y);
        glow.add_color_stop_rgba(0.0, accent.r, accent.g, accent.b, 0.0);
        glow.add_color_stop_rgba(1.0, accent.r, accent.g, accent.b, 0.22 * alpha);
        cr.rectangle(area.x, y - h, area.w, h);
        cr.set_source(&glow)?;
        cr.fill()?;
        cr.rectangle(area.x, y, area.w, 2.0 * line);
        cr.set_source_rgba(accent.r, accent.g, accent.b, alpha);
        cr.fill()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail(kind: PrivateKind, text: &str, y: f64) -> PrivateDetail {
        PrivateDetail { kind, text: text.into(), frame: Rect::new(100.0, y, 80.0, 14.0) }
    }

    fn all() -> Vec<PrivateDetail> {
        vec![detail(PrivateKind::Email, "a@b.test", 10.0), detail(PrivateKind::Phone, "+44 7700 900123", 40.0), detail(PrivateKind::Email, "a@b.test", 70.0)]
    }

    fn model() -> HideModel {
        let mut m = HideModel::new(CoverChoice::Label);
        m.look(all());
        m
    }

    fn rest(m: &mut HideModel) {
        (0..200).for_each(|_| m.step(1.0 / 60.0));
        assert!(m.is_at_rest());
    }

    #[test]
    fn hide_covers_everything_and_a_click_opens_what_says_the_same() {
        let mut m = model();
        assert_eq!((m.found(), m.covered(), m.wants_covers()), (3, 0, false));
        assert!(m.covers(all()).is_empty() && !m.toggle(Point::new(110.0, 15.0)), "nothing is covered yet");
        assert!(m.pressed('x', 0) && m.is_on() && m.covered() == 3);
        assert!(m.toggle(Point::new(110.0, 15.0)) && m.covered() == 1, "both places with that address");
        assert!(m.is_over(Point::new(110.0, 15.0)) && !m.is_over(Point::new(10.0, 15.0)), "a click shuts it again");
        assert_eq!(m.covers(all()), [all()[1].clone()]);
        // The selection moves away and back: what was opened stays open.
        m.look(Vec::new());
        m.look(all());
        assert_eq!(m.covered(), 1);
        m.toggle(Point::new(110.0, 75.0));
        assert_eq!(m.covered(), 3);
    }

    #[test]
    fn the_menu_switches_kinds_and_only_opens_when_hidden() {
        let mut m = model();
        m.show_menu(true);
        assert!(!m.shows_menu() && !m.pressed('1', 0));
        m.pressed('x', 0);
        m.pressed('x', 0);
        assert!(m.shows_menu());
        assert_eq!(m.kinds(), [(PrivateKind::Email, 2, true), (PrivateKind::Phone, 1, true)]);
        assert!(m.pressed('1', 0) && m.covered() == 1);
        assert!(!m.toggle(Point::new(110.0, 15.0)), "a kind that is off has no covers to click");
        assert!(!m.pressed('3', 0) && !m.pressed('0', 0));
        assert!(m.pressed('1', 0) && m.covered() == 3);
        m.look(Vec::new());
        assert!(!m.shows_menu() && !m.pressed('x', 0));
    }

    #[test]
    fn undo_takes_newer_marks_first_and_ends_hide_at_once() {
        let mut m = model();
        m.is_auto = true;
        assert!(m.wants_covers() && m.covers(all()).len() == 3, "also what is taken before the covers were seen");
        m.hide(1);
        assert!(!m.undo(2) && m.is_on(), "a mark that came later goes first");
        assert!(m.undo(1) && !m.is_on() && !m.wants_covers() && !m.undo(0));
        m.reset();
        assert!(m.wants_covers() && m.found() == 0, "another selection starts again");
    }

    #[test]
    fn the_line_shuts_what_it_passes_and_everything_comes_to_rest() {
        let mut m = model();
        m.hide(0);
        let shutting = |m: &HideModel| m.shut.values().filter(|s| s.target > 0.0).count();
        assert!(!m.is_at_rest() && shutting(&m) == 0);
        m.step(0.2);
        assert_eq!(shutting(&m), 1, "only the first one yet");
        rest(&mut m);
        assert!(m.shut.values().all(|s| s.value == UNIT) && m.is_seen());
        m.undo(0);
        rest(&mut m);
        assert!(!m.is_seen());
        m.aim(true);
        assert!(!m.is_at_rest() && m.is_seen());
        rest(&mut m);
        m.aim(false);
        assert!(m.is_at_rest() && !m.is_seen());
        // Without movement two very long steps do all of it.
        m.hide(0);
        m.step(60.0);
        m.step(60.0);
        assert!(m.is_at_rest() && m.shut.values().all(|s| s.value == UNIT));
    }

    #[test]
    fn half_a_detail_in_the_selection_counts() {
        assert_eq!(inside(&Rect::new(150.0, 0.0, 200.0, 30.0), &all()).len(), 1);
        assert!(inside(&Rect::new(179.0, 0.0, 200.0, 30.0), &all()).is_empty(), "a hair of it does not");
    }
}
