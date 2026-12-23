//! Mirrors Capio/StepModel.swift: a guide while it is looked at and changed. What is on the page comes from here, for the
//! screen and for the files. No GTK in it; `ui/guide/pane.rs` shows it.
use super::geometry::{Point, Rect, Size};
use super::private_details::PrivateDetail;
use super::read_text::TextLine;
use super::step_layout::{self, label, step_crop, StepPress};
use super::step_page::{StepItem, StepText};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// The picture of a step: a file, for sixty of them in raw pixels would fill the memory.
#[derive(Clone, Debug, PartialEq)]
pub struct StepShot {
    pub file: PathBuf,
    /// In points of the screen it was taken of.
    pub size: Size,
    /// Pixels for a point.
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuideStep {
    pub id: u32,
    pub press: StepPress,
    pub shot: Arc<StepShot>,
    /// In points of the picture.
    pub click: Point,
    /// The name of the app, "" for the desktop.
    pub app: String,
    /// What is round the click, for the place of the arrow.
    pub busy: Vec<f64>,
    /// What the user typed; None is the title Capio made.
    pub title: Option<String>,
    pub note: String,
    /// The whole window instead of the part round the click.
    pub is_whole: bool,
    /// Where the number of the arrow was dragged to, in points of the picture.
    pub badge: Option<Point>,
}

impl GuideStep {
    pub fn new(id: u32, press: StepPress, shot: StepShot, click: Point, app: &str, busy: Vec<f64>) -> GuideStep {
        GuideStep { id, press, shot: Arc::new(shot), click, app: app.into(), busy, title: None, note: String::new(), is_whole: false, badge: None }
    }

    /// What of its picture is on the page.
    pub fn part(&self) -> Rect {
        step_crop::part(self.shot.size, self.click, self.is_whole)
    }

    pub fn is_large(&self) -> bool {
        step_crop::is_large(self.shot.size)
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Guide {
    pub head: String,
    pub steps: Vec<GuideStep>,
}

/// The text that is being typed; no step is the name of the guide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Typing {
    pub step: Option<u32>,
    pub kind: StepText,
}

impl Typing {
    pub const HEAD: Typing = Typing { step: None, kind: StepText::Head };
}

const UNDO_STEPS: usize = 100;

#[derive(Debug, Default)]
pub struct StepModel {
    pub guide: Guide,
    /// The words that were clicked, in points of the picture.
    labels: HashMap<u32, TextLine>,
    /// Every private detail, for the steps that were read; `opened` are the covers the user took off.
    details: HashMap<u32, Vec<PrivateDetail>>,
    opened: HashSet<(u32, usize)>,
    pub hides: bool,
    pub typing: Option<Typing>,
    /// Before the typing started, to undo all of it at once.
    typed_from: Option<Guide>,
    /// The step the keys are about.
    pub picked: Option<u32>,
    before: Vec<Guide>,
    /// Counts the changes, and which of those was copied or saved last.
    version: u64,
    taken: Option<u64>,
    masks: RefCell<Masks>,
}

/// The page asks for every title and note at every change: worked out once, until the steps or the covers change.
#[derive(Debug, Default)]
struct Masks {
    covered: Option<Vec<PrivateDetail>>,
    texts: HashMap<(bool, String), String>,
}

impl StepModel {
    pub fn new(steps: Vec<GuideStep>, labels: HashMap<u32, TextLine>) -> StepModel {
        StepModel { guide: Guide { head: String::new(), steps }, labels, ..StepModel::default() }
    }

    pub fn has_unsaved(&self) -> bool {
        !self.guide.steps.is_empty() && self.taken != Some(self.version)
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// This version was copied or saved: closing loses nothing now, unless something changed in the meantime.
    pub fn took(&mut self, version: u64) {
        self.taken = Some(version);
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    pub fn index(&self, id: u32) -> Option<usize> {
        self.guide.steps.iter().position(|s| s.id == id)
    }

    // ---- Changing it ----

    /// What is covered is another list from here on.
    fn forget(&mut self) {
        *self.masks.get_mut() = Masks::default();
    }

    fn remember(&mut self, old: Guide) {
        let extra = (self.before.len() + 1).saturating_sub(UNDO_STEPS);
        self.before.drain(..extra);
        self.before.push(old);
    }

    fn change(&mut self, body: impl FnOnce(&mut Guide)) {
        self.end_typing();
        self.remember(self.guide.clone());
        self.version += 1;
        body(&mut self.guide);
        self.forget();
    }

    fn change_step(&mut self, id: u32, body: impl FnOnce(&mut GuideStep)) {
        if let Some(i) = self.index(id) {
            self.change(|g| body(&mut g.steps[i]));
        }
    }

    pub fn undo(&mut self) {
        self.end_typing();
        let Some(last) = self.before.pop() else { return };
        self.guide = last;
        self.version += 1;
        self.forget();
        self.picked = self.picked.filter(|id| self.index(*id).is_some());
    }

    /// The step after it is the picked one then.
    pub fn delete(&mut self, id: u32) {
        let Some(i) = self.index(id) else { return };
        self.change(|g| drop(g.steps.remove(i)));
        if self.picked == Some(id) {
            self.picked = self.guide.steps.get(i).or(self.guide.steps.last()).map(|s| s.id);
        }
    }

    /// One up or down.
    pub fn shift(&mut self, id: u32, by: i32) {
        let Some(i) = self.index(id) else { return };
        if let Some(to) = i.checked_add_signed(by as isize).filter(|to| *to < self.guide.steps.len()) {
            self.change(|g| g.steps.swap(i, to));
        }
    }

    pub fn toggle_whole(&mut self, id: u32) {
        if self.index(id).is_some_and(|i| self.guide.steps[i].is_large()) {
            self.change_step(id, |s| s.is_whole = !s.is_whole);
        }
    }

    /// The number of the arrow to `p`, in points of the part that is shown.
    pub fn move_badge(&mut self, id: u32, p: Point) {
        self.change_step(id, |s| {
            let part = s.part();
            s.badge = Some(Point::new(p.x + part.x, p.y + part.y));
        });
    }

    /// Another step for the keys: the next one, or the first.
    pub fn pick(&mut self, d: i32) {
        let last = self.guide.steps.len() as i32 - 1;
        if last < 0 {
            return;
        }
        let i = match self.picked.and_then(|id| self.index(id)) {
            Some(i) => (i as i32 + d).clamp(0, last),
            None if d > 0 => 0,
            None => last,
        };
        self.picked = Some(self.guide.steps[i as usize].id);
    }

    // ---- Typing ----

    pub fn start_typing(&mut self, t: Typing) {
        if self.typing == Some(t) || t.step.is_some_and(|id| self.index(id).is_none()) {
            return;
        }
        self.end_typing();
        self.typed_from = Some(self.guide.clone());
        self.typing = Some(t);
        self.picked = t.step.or(self.picked);
    }

    pub fn typed(&mut self, text: &str) {
        let Some(t) = self.typing else { return };
        self.version += 1;
        match t.step.and_then(|id| self.index(id)) {
            None => self.guide.head = text.into(),
            Some(i) if t.kind == StepText::Note => self.guide.steps[i].note = text.into(),
            Some(i) => self.guide.steps[i].title = Some(text.into()),
        }
    }

    pub fn end_typing(&mut self) {
        if self.typing.take().is_none() {
            return;
        }
        if let Some(old) = self.typed_from.take().filter(|old| *old != self.guide) {
            self.remember(old);
        }
        let tidy = |s: &mut String| *s = s.trim().to_string();
        tidy(&mut self.guide.head);
        self.guide.steps.iter_mut().for_each(|s| {
            tidy(&mut s.note);
            s.title.as_mut().map(tidy);
        });
    }

    /// Where Tab goes: the name, then the title and the note of every step.
    pub fn next_text(&self, t: Typing) -> Option<Typing> {
        let step = match (t.kind, t.step) {
            (StepText::Head, _) => self.guide.steps.first()?.id,
            (StepText::Title, Some(id)) => return Some(Typing { step: Some(id), kind: StepText::Note }),
            (_, id) => self.guide.steps.get(self.index(id?)? + 1)?.id,
        };
        Some(Typing { step: Some(step), kind: StepText::Title })
    }

    // ---- What is on the page ----

    pub fn head(&self) -> String {
        self.shown(&self.guide.head, false, Some(Typing::HEAD))
    }

    pub fn items(&self) -> Vec<StepItem> {
        (0..self.guide.steps.len()).map(|i| self.item(i)).collect()
    }

    pub fn item(&self, i: usize) -> StepItem {
        let s = &self.guide.steps[i];
        let part = s.part();
        let at = |p: Point| Point::new(p.x - part.x, p.y - part.y);
        let typing = Typing { step: Some(s.id), kind: StepText::Note };
        let note = self.shown(&s.note, false, Some(typing));
        StepItem {
            number: i as u32 + 1,
            title: self.title(s),
            // Room for the field while it is still empty.
            note: if note.is_empty() && self.typing == Some(typing) { " ".into() } else { note },
            picture: part.size(),
            click: at(s.click),
            label: self.labels.get(&s.id).map(|l| l.frame().offset(-part.x, -part.y)),
            busy: s.busy.clone(),
            badge: s.badge.map(at),
        }
    }

    fn title(&self, s: &GuideStep) -> String {
        if let Some(own) = &s.title {
            return self.shown(own, false, Some(Typing { step: Some(s.id), kind: StepText::Title }));
        }
        let words = self.labels.get(&s.id);
        // The button that was clicked is a private detail itself.
        let hidden = words.and_then(|w| self.covered(s.id).into_iter().find(|d| d.frame.intersects(&w.frame())));
        let name = hidden.map(|d| d.kind.label().to_string()).or_else(|| words.and_then(|w| label::clean(&w.text())));
        self.shown(&s.press.title(name.as_deref()), true, None)
    }

    fn shown(&self, text: &str, is_automatic: bool, mine: Option<Typing>) -> String {
        if !self.hides || (mine.is_some() && self.typing == mine) {
            return text.into();
        }
        let key = (is_automatic, text.to_string());
        if let Some(known) = self.masks.borrow().texts.get(&key) {
            return known.clone();
        }
        let mut masks = self.masks.borrow_mut();
        let covered = masks.covered.get_or_insert_with(|| self.guide.steps.iter().flat_map(|s| self.covered(s.id)).collect());
        let out = step_layout::masked(text, covered, is_automatic);
        masks.texts.insert(key, out.clone());
        out
    }

    // ---- Private details ----

    pub fn found(&mut self, id: u32, details: Vec<PrivateDetail>) {
        self.details.insert(id, details);
        self.forget();
    }

    /// The steps whose picture was not read, or could not be: nobody knows what is private in those.
    pub fn unread(&self) -> Vec<&GuideStep> {
        self.guide.steps.iter().filter(|s| !self.details.contains_key(&s.id)).collect()
    }

    /// Nothing that had to be covered is in the open.
    pub fn may_leave(&self) -> bool {
        !self.hides || self.unread().is_empty()
    }

    /// "step 3", "step 2, 5": those that could not be read.
    pub fn unread_words(&self) -> String {
        let numbers: Vec<String> = self.unread().iter().filter_map(|s| self.index(s.id)).map(|i| (i + 1).to_string()).collect();
        format!("step {}", numbers.join(", "))
    }

    /// What is covered in the picture of this step.
    pub fn covered(&self, id: u32) -> Vec<PrivateDetail> {
        let all = self.details.get(&id).filter(|_| self.hides);
        all.into_iter().flatten().enumerate().filter(|(i, _)| !self.opened.contains(&(id, *i))).map(|(_, d)| d.clone()).collect()
    }

    /// In all steps, covered or not.
    pub fn private_count(&self) -> usize {
        self.guide.steps.iter().filter_map(|s| self.details.get(&s.id)).map(Vec::len).sum()
    }

    pub fn covered_count(&self) -> usize {
        self.guide.steps.iter().map(|s| self.covered(s.id).len()).sum()
    }

    pub fn hide(&mut self, on: bool) {
        self.end_typing();
        self.version += 1;
        self.hides = on;
        self.forget();
    }

    /// The cover at `p`, open or not, in points of the whole picture. `frame` is how large a cover is round its words.
    pub fn cover_at(&self, id: u32, p: Point, frame: impl Fn(&Rect) -> Rect) -> Option<usize> {
        self.details.get(&id).filter(|_| self.hides)?.iter().position(|d| frame(&d.frame).contains(p))
    }

    /// A click on a cover opens it, a click on the words closes it again.
    pub fn toggle_cover(&mut self, id: u32, which: usize) {
        self.version += 1;
        if !self.opened.remove(&(id, which)) {
            self.opened.insert((id, which));
        }
        self.forget();
    }

    /// The app most of the steps were taken in.
    pub fn app(&self) -> Option<&str> {
        let all: Vec<&str> = self.guide.steps.iter().map(|s| s.app.as_str()).filter(|a| !a.is_empty()).collect();
        all.iter().max_by_key(|a| all.iter().filter(|b| b == a).count()).copied()
    }
}

/// What to say when clicks did not become steps: Capio had no picture of them.
pub fn missing(n: usize) -> (String, String) {
    let (title, what) = match n {
        1 => ("One step is missing".into(), "that click. It is"),
        n => (format!("{n} steps are missing"), "those clicks. They are"),
    };
    (title, format!("Capio had no picture of the screen at {what} not in the guide."))
}

/// "1 step", "6 steps".
pub fn count(n: usize) -> String {
    if n == 1 { "1 step".into() } else { format!("{n} steps") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::private_details::PrivateKind;
    use crate::core::read_text::TextWord;

    const MAIL: &str = "ana@velonorte.test";

    fn step(id: u32) -> GuideStep {
        let shot = StepShot { file: format!("/nowhere/{id}.png").into(), size: Size::new(1400.0, 900.0), scale: 1.0 };
        GuideStep::new(id, StepPress::Click, shot, Point::new(700.0, 450.0), if id == 2 { "Files" } else { "Shop" }, vec![])
    }

    fn model(n: u32) -> StepModel {
        let words = |text: &str| TextLine { words: vec![TextWord::new(text, Rect::new(650.0, 440.0, 100.0, 16.0))] };
        StepModel::new((1..=n).map(step).collect(), HashMap::from([(1, words("Save")), (2, words(MAIL))]))
    }

    fn ids(m: &StepModel) -> Vec<u32> {
        m.guide.steps.iter().map(|s| s.id).collect()
    }

    fn mail() -> PrivateDetail {
        PrivateDetail { kind: PrivateKind::Email, text: MAIL.into(), frame: Rect::new(650.0, 440.0, 100.0, 16.0) }
    }

    #[test]
    fn steps_move_go_and_come_back() {
        let mut m = model(3);
        m.picked = Some(3);
        m.shift(3, -1);
        assert_eq!((ids(&m), m.item(1).number), (vec![1, 3, 2], 2), "numbers follow the order");
        m.shift(1, -1);
        assert_eq!(ids(&m), [1, 3, 2], "the first cannot go up");
        m.delete(3);
        assert_eq!((ids(&m), m.picked), (vec![1, 2], Some(2)), "the next one is picked");
        m.delete(2);
        assert_eq!(m.picked, Some(1));
        m.delete(1);
        assert!(m.picked.is_none() && !m.has_unsaved(), "without steps there is nothing to lose");
        (0..4).for_each(|_| m.undo());
        assert_eq!((ids(&m), m.can_undo()), (vec![1, 2, 3], false));
    }

    #[test]
    fn typing_is_one_thing_to_undo() {
        let mut m = model(2);
        m.start_typing(Typing { step: Some(1), kind: StepText::Title });
        ["C", "Cl", "Close it "].iter().for_each(|t| m.typed(t));
        m.start_typing(Typing { step: Some(1), kind: StepText::Note });
        assert_eq!((m.item(0).title.as_str(), m.item(0).note.as_str()), ("Close it", " "), "an empty note has room while it is typed");
        m.end_typing();
        assert_eq!(m.item(0).note, "");
        m.undo();
        assert_eq!((m.item(0).title.as_str(), m.can_undo()), ("Click “Save”", false));
        let next = |t: Typing| m.next_text(t);
        let title = |id| Typing { step: Some(id), kind: StepText::Title };
        let note = |id| Typing { step: Some(id), kind: StepText::Note };
        assert_eq!((next(Typing::HEAD), next(title(1)), next(note(1)), next(note(2))), (Some(title(1)), Some(note(1)), Some(title(2)), None));
    }

    #[test]
    fn the_part_that_is_shown() {
        let mut m = model(1);
        assert_eq!((m.item(0).picture, m.item(0).click), (Size::new(1000.0, 640.0), Point::new(500.0, 320.0)));
        assert_eq!(m.item(0).label.map(|l| l.x), Some(450.0));
        m.move_badge(1, Point::new(600.0, 200.0));
        m.toggle_whole(1);
        assert_eq!((m.item(0).picture, m.item(0).badge), (Size::new(1400.0, 900.0), Some(Point::new(800.0, 330.0))), "the number stays where it was");
        m.undo();
        m.undo();
        assert_eq!(m.item(0).badge, None);
    }

    #[test]
    fn private_details_are_nowhere() {
        let mut m = model(2);
        assert_eq!(m.item(1).title, format!("Click “{MAIL}”"));
        m.start_typing(Typing::HEAD);
        m.typed(&format!("Mail {MAIL}"));
        m.hide(true);
        assert_eq!((m.unread().len(), m.unread_words().as_str(), m.may_leave(), m.covered_count()), (2, "step 1, 2", false, 0));
        assert_eq!(m.item(1).title, "Click “Email”", "a title Capio made, before the picture is read");
        m.found(1, vec![]);
        assert_eq!((m.unread_words().as_str(), m.may_leave()), ("step 2", false), "one that could not be read is not one without secrets");
        m.found(2, vec![mail()]);
        assert_eq!((m.may_leave(), m.private_count(), m.covered_count()), (true, 1, 1));
        assert_eq!((m.head(), m.item(1).title), ("Mail Email".into(), "Click “Email”".into()));
        let at = m.cover_at(2, Point::new(700.0, 445.0), |r| *r).expect("a cover");
        m.took(m.version());
        assert!(!m.has_unsaved());
        m.toggle_cover(2, at);
        assert!(m.has_unsaved() && m.covered(2).is_empty() && m.head().contains(MAIL), "one that is opened is not private any more");
        m.toggle_cover(2, at);
        assert!(!m.head().contains(MAIL), "and closed again it is");
        m.delete(2);
        assert!(m.head().contains(MAIL), "without the step nothing says it is private");
        m.undo();
        assert!(!m.head().contains(MAIL));
        m.hide(false);
        assert_eq!((m.covered_count(), m.cover_at(2, Point::new(700.0, 445.0), |r| *r)), (0, None));
    }

    #[test]
    fn picking_and_counting() {
        let mut m = model(3);
        m.pick(1);
        assert_eq!(m.picked, Some(1));
        m.pick(-1);
        assert_eq!(m.picked, Some(1));
        (0..5).for_each(|_| m.pick(1));
        assert_eq!((m.picked, m.app()), (Some(3), Some("Shop")));
        assert_eq!((count(1).as_str(), count(6).as_str()), ("1 step", "6 steps"));
        assert_eq!(missing(1).1, "Capio had no picture of the screen at that click. It is not in the guide.");
        assert_eq!(missing(3).0, "3 steps are missing");
        (0..200).for_each(|i| m.shift(2, if i % 2 == 0 { 1 } else { -1 }));
        assert_eq!(m.before.len(), UNDO_STEPS);
    }
}
