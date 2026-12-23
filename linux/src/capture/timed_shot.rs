//! Mirrors Capio/TimedShot.swift: a screenshot with a timer. The screen goes live and answers to clicks, so a menu can be
//! opened, and at zero the area is taken as it is then.
use super::countdown::Count;
use super::frozen::{self, Frozen, GrabError};
use super::overlay::Overlay;
use super::{choosing, style};
use crate::core::recording_choices::countdown;
use crate::ui::toast;
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The overlay has to be off the screen before the picture is taken.
const VANISH: Duration = Duration::from_millis(120);

pub struct TimedShot {
    pub overlay: Rc<Overlay>,
    seconds: u32,
    start: Instant,
    /// Not while the picture is taken, and not after it was stopped.
    counts: Cell<bool>,
    is_stopped: Cell<bool>,
}

impl TimedShot {
    /// `is_live`: the overlay can go see through. Otherwise it goes altogether, and a notice says what happens.
    pub fn new(seconds: u32, overlay: Rc<Overlay>, is_live: bool) -> Rc<TimedShot> {
        let shot = Rc::new(TimedShot { overlay, seconds, start: Instant::now(), counts: Cell::new(true), is_stopped: Cell::new(false) });
        if is_live {
            shot.show(0.0);
            let me = shot.clone();
            shot.overlay.window.add_tick_callback(move |_, _| if me.count() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break });
            return shot;
        }
        toast::show_hint(&format!("The screenshot is taken in {seconds} seconds"), "Open what has to be in the picture.");
        let me = shot.clone();
        glib::timeout_add_local_once(Duration::from_secs(seconds.into()), move || me.take());
        shot
    }

    fn show(&self, gone: f64) {
        let now = countdown::state(self.seconds, gone);
        let all = gone / f64::from(self.seconds);
        self.overlay.set_countdown(Some(Count { number: now.number, second: now.progress, all, line: style::accent() }));
    }

    fn count(self: &Rc<Self>) -> bool {
        if !self.counts.get() {
            return false;
        }
        let gone = self.start.elapsed().as_secs_f64();
        if countdown::state(self.seconds, gone).done {
            self.take();
            return false;
        }
        self.show(gone);
        true
    }

    /// At zero, or Return and Take now before that.
    pub fn take(self: &Rc<Self>) {
        if !self.counts.replace(false) {
            return;
        }
        toast::hide(); // the notice is not what has to be in it
        self.overlay.vanish(true);
        let me = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future(VANISH).await;
            let shot = frozen::grab_screen().await;
            if me.is_stopped.get() {
                return;
            }
            let monitor = &me.overlay.frozen.monitor;
            let fresh = shot.and_then(|s| {
                let mine = |f: &Frozen| f.monitor == *monitor;
                frozen::split(&s).into_iter().find(mine).ok_or_else(|| GrabError::Failed("The screen is no longer there.".into()))
            });
            choosing::was_timed(fresh);
        });
    }

    /// Nothing counts any more.
    pub fn stop(&self) {
        self.counts.set(false);
        self.is_stopped.set(true);
        self.overlay.vanish(false);
        self.overlay.set_countdown(None);
    }
}
