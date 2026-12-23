//! From the shortcut to Done (the `StepRun` of Capio/StepGuide.swift): the helper tells about every click and gives the
//! window as it was right before it, this makes steps of them.
use super::bar::{Press, Stage, StepBar};
use super::reading::{self, StepFolder, Taken};
use super::sparks::Sparks;
use crate::capture::pin;
use crate::core::geometry::{Point, Rect};
use crate::core::read_text::TextLine;
use crate::core::step_guide::{GuideStep, StepModel, missing};
use crate::core::step_layout::{StepPress, is_double};
use crate::helper;
use crate::helper::watch::{self, Click, Picture, Watch};
use crate::ui::toast;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The last pictures and their words get this long after Done.
const PATIENCE: Duration = Duration::from_secs(8);
const LOOK_AGAIN: Duration = Duration::from_millis(40);
/// So often it is looked at whether the helper is still there: GNOME stops it when the screen is locked.
const PULSE: Duration = Duration::from_secs(1);

/// A click, and what is known of it by now.
struct Mark {
    /// The number the helper gave it.
    id: u32,
    press: StepPress,
    /// Where and when it was clicked last: the second click of a double click, and a third, belong to the first.
    last: ((i32, i32), f64),
    step: Option<GuideStep>,
    words: Option<TextLine>,
    /// The picture is there and its words are read.
    is_settled: bool,
}

/// The guide that was made, with the folder its pictures are in.
pub type Made = (StepModel, Rc<StepFolder>);

pub struct StepRun {
    bar: Rc<StepBar>,
    sparks: Rc<Sparks>,
    folder: Rc<StepFolder>,
    watch: RefCell<Option<Watch>>,
    marks: RefCell<Vec<Mark>>,
    /// It is over: what still comes in is for nobody.
    is_over: Cell<bool>,
}

impl StepRun {
    /// On the screen with the mouse. None, with the reason on the screen, when it cannot start.
    pub fn start() -> Option<Rc<StepRun>> {
        let failed = |why: &str| toast::show_error("Could not start the step guide", why);
        let folder = StepFolder::new().map_err(|e| failed(&e.to_string())).ok()?;
        let at = helper::pointer().unwrap_or_default();
        let screens = crate::ui::desk::monitors().into_iter().map(|(_, f)| Rect::new(f.x().into(), f.y().into(), f.width().into(), f.height().into()));
        let screens: Vec<Rect> = screens.collect();
        let here = Point::new(at.0.into(), at.1.into());
        let Some(screen) = screens.iter().find(|s| s.contains(here)).or(screens.first()).copied() else {
            failed("Capio found no screen.");
            return None;
        };
        let room = helper::work_area(at.0, at.1).unwrap_or(screen);
        let run = Rc::new_cyclic(|me: &std::rc::Weak<StepRun>| {
            let me = me.clone();
            let bar = StepBar::new(move |p| {
                if let Some(run) = me.upgrade() {
                    run.pressed(p);
                }
            });
            StepRun { bar, sparks: Sparks::new(room), folder: Rc::new(folder), watch: RefCell::default(), marks: RefCell::default(), is_over: Cell::new(false) }
        });
        run.bar.show(room);
        run.sparks.show(); // over the bar
        if !run.listen() {
            failed("The Capio helper of GNOME did not answer.");
            run.end();
            return None;
        }
        run.bar.set_stage(Stage::Watching);
        run.keep_watch();
        Some(run)
    }

    /// The clicks come in from here on. The watch stops when it is dropped, so none stays behind.
    fn listen(self: &Rc<Self>) -> bool {
        let (click, picture) = (Rc::downgrade(self), Rc::downgrade(self));
        let watch = watch::clicks_with_pictures(
            move |c| {
                if let Some(run) = click.upgrade() {
                    run.clicked(&c);
                }
            },
            move |p| {
                if let Some(run) = picture.upgrade() {
                    run.pictured(p);
                }
            },
        );
        self.watch.replace(watch).is_none() && self.watch.borrow().is_some()
    }

    /// Without the helper there are no clicks any more: what there is becomes the guide.
    fn keep_watch(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        glib::timeout_add_local(PULSE, move || {
            if me.upgrade().is_none_or(|r| r.is_over.get() || r.bar.stage() == Stage::Ending) {
                return glib::ControlFlow::Break;
            }
            if helper::available() {
                return glib::ControlFlow::Continue;
            }
            toast::show_error("The step guide stopped", "Capio could not see the screen any more. The steps so far are kept.");
            super::finish();
            glib::ControlFlow::Break
        });
    }

    /// Esc is for the guide while it watches, also when another app has the keyboard. Paused, that app gets it back.
    pub fn wants_escape(&self) -> bool {
        !self.is_over.get() && !self.bar.is_paused() && self.bar.stage() != Stage::Ending
    }

    pub fn escaped(&self) {
        match self.bar.stage() {
            Stage::Asking => self.bar.set_stage(Stage::Watching),
            Stage::Ending => {}
            _ if self.marks.borrow().is_empty() => super::stop(),
            _ => self.bar.set_stage(Stage::Asking),
        }
    }

    fn pressed(&self, p: Press) {
        match p {
            Press::Undo => {
                let last = self.marks.borrow().last().map(|m| m.id);
                last.into_iter().for_each(|id| self.undo(id));
            }
            Press::Pause => {
                self.bar.set_paused(!self.bar.is_paused());
                crate::push_changed_shortcuts();
            }
            Press::Done => super::finish(),
            Press::Discard => super::stop(),
            Press::Back => self.bar.set_stage(Stage::Watching),
        }
    }

    // ---- Clicks ----

    fn clicked(&self, c: &Click) {
        if self.bar.is_paused() || self.bar.stage() != Stage::Watching {
            return;
        }
        let press = if c.is_right { StepPress::Right } else { StepPress::Click };
        let within = gtk::Settings::default().map_or(400, |s| s.gtk_double_click_time());
        let mut marks = self.marks.borrow_mut();
        if let Some(m) = marks.last_mut().filter(|m| !c.is_right && m.press != StepPress::Right && is_double(m.last, (c.at, c.time_ms), within.into())) {
            (m.press, m.last) = (StepPress::Double, (c.at, c.time_ms));
            return;
        }
        marks.push(Mark { id: c.number, press, last: (c.at, c.time_ms), step: None, words: None, is_settled: false });
        let n = marks.len();
        drop(marks);
        self.bar.set_count(n);
        watch::pop(c.at, &n.to_string());
    }

    fn mark<T>(&self, id: u32, f: impl FnOnce(&mut Mark) -> T) -> Option<T> {
        self.marks.borrow_mut().iter_mut().find(|m| m.id == id).map(f)
    }

    fn pictured(self: &Rc<Self>, p: Picture) {
        let Some(at) = self.mark(p.number, |m| m.last.0).filter(|_| !self.is_over.get()) else {
            // Of the second half of a double click, or while it was paused.
            p.file.into_iter().for_each(|f| drop(std::fs::remove_file(f)));
            return;
        };
        let kept = p.file.as_ref().and_then(|f| self.folder.keep(f, p.number).map_err(|e| eprintln!("capio: a step was not kept: {e}")).ok());
        let Some(file) = kept else {
            self.lost(p.number);
            return;
        };
        let click = Point::new(f64::from(at.0) - p.frame.x, f64::from(at.1) - p.frame.y);
        let (me, size) = (Rc::downgrade(self), p.frame.size());
        glib::spawn_future_local(async move {
            let taken = gio::spawn_blocking(move || reading::take(file, size, click)).await.ok().flatten();
            let Some(run) = me.upgrade().filter(|r| !r.is_over.get()) else { return };
            let Some(Taken { shot, busy, small, piece }) = taken else {
                run.lost(p.number);
                return;
            };
            run.mark(p.number, |m| m.step = Some(GuideStep::new(m.id, m.press, shot, click, &p.app, busy)));
            run.fly(p.number, pin::texture(&small).upcast(), at);
            drop(run);
            let words = gio::spawn_blocking(move || reading::words(&piece, click)).await.ok().flatten();
            if let Some(run) = me.upgrade() {
                run.mark(p.number, |m| (m.words, m.is_settled) = (words, true));
            }
        });
    }

    fn fly(self: &Rc<Self>, id: u32, small: gdk::Texture, at: (i32, i32)) {
        if self.mark(id, |_| ()).is_none() || self.bar.stage() == Stage::Ending {
            return;
        }
        let (me, picture) = (Rc::downgrade(self), small.clone());
        self.sparks.fly(small, Point::new(at.0.into(), at.1.into()), self.bar.landing(), move || {
            if let Some(run) = me.upgrade().filter(|r| r.mark(id, |_| ()).is_some()) {
                run.bar.land(id, picture);
            }
        });
    }

    /// No picture for this click: the step goes, and that is told. At the end all of them are told at once.
    fn lost(&self, id: u32) {
        eprintln!("capio: no picture for a step");
        if self.bar.stage() == Stage::Ending {
            self.mark(id, |m| m.is_settled = true);
        } else if self.mark(id, |_| ()).is_some() {
            self.undo(id);
            tell_missing(1);
        }
    }

    fn undo(&self, id: u32) {
        let gone: Vec<Mark> = self.marks.borrow_mut().extract_if(.., |m| m.id == id).collect();
        for step in gone.into_iter().filter_map(|m| m.step) {
            let _ = std::fs::remove_file(&step.shot.file);
        }
        self.bar.remove(id);
        self.bar.set_count(self.marks.borrow().len());
    }

    // ---- The end ----

    pub fn is_empty(&self) -> bool {
        self.marks.borrow().is_empty()
    }

    pub fn ask(&self) {
        self.bar.set_stage(Stage::Asking);
    }

    /// Nothing is watched any more and the bar goes.
    pub fn end(&self) {
        self.is_over.set(true);
        self.watch.take();
        self.bar.close();
        self.sparks.close();
        reading::sweep();
        // One that was on its way.
        glib::timeout_add_local_once(Duration::from_secs(3), || {
            if !super::is_running() {
                reading::sweep();
            }
        });
    }

    /// Done with clicking: waits for the last pictures. None when no step is left.
    pub async fn finish(self: Rc<Self>) -> Option<Made> {
        self.bar.set_stage(Stage::Ending);
        self.bar.close();
        let start = Instant::now();
        while start.elapsed() < PATIENCE && !self.marks.borrow().iter().all(|m| m.is_settled) {
            glib::timeout_future(LOOK_AGAIN).await;
        }
        let marks = self.marks.take();
        self.end();
        let clicks = marks.len();
        let (mut steps, mut words) = (Vec::new(), HashMap::new());
        for m in marks {
            let Some(step) = m.step else { continue };
            m.words.into_iter().for_each(|w| drop(words.insert(m.id, w)));
            // A double click is only known at its second click.
            steps.push(GuideStep { press: m.press, ..step });
        }
        if steps.len() < clicks {
            tell_missing(clicks - steps.len());
        }
        (!steps.is_empty()).then(|| (StepModel::new(steps, words), self.folder.clone()))
    }
}

fn tell_missing(n: usize) {
    let (title, detail) = missing(n);
    toast::show_error(&title, &detail);
}
