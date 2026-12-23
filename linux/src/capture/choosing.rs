//! Mirrors Capio/Choosing.swift: from the shortcut until something is made, over all screens. Which kind is picked, which
//! overlay has the selection, and what the bar, the big button and the keys do with it. The overlays themselves are in the
//! state of `capture`; the bar is one per screen, they all show the same kind.
use super::bar::{Bar, Press, Stage};
use super::canvas::{OverlayAction, Outcome};
use super::countdown::{Count, RED};
use super::frozen::{Frozen, GrabError};
use super::overlay::Overlay;
use super::ready::ReadyStep;
use super::timed_shot::TimedShot;
use super::{Mode, overlay, overlays};
use crate::core::geometry::{Point, Rect};
use crate::core::history::CaptureKind;
use crate::core::place::page_around;
use crate::{helper, record};
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// What was selected before Full page took the window around it, and that window.
struct BeforePage {
    area: Rect,
    picked: bool,
    page: Rect,
}

#[derive(Default)]
struct Choice {
    mode: Mode,
    /// The overlay with the selection.
    active: Option<usize>,
    before_page: Option<BeforePage>,
    ready: Option<Rc<ReadyStep>>,
    timed: Option<Rc<TimedShot>>,
}

/// So long you see where the same area is before it is taken.
const SEEN: Duration = Duration::from_millis(420);

thread_local! {
    static NOW: RefCell<Choice> = RefCell::new(Choice::default());
}

/// The overlays are up, nothing is selected yet.
pub fn begin(mode: Mode) {
    NOW.replace(Choice { mode, ..Choice::default() });
}

fn active() -> Option<Rc<Overlay>> {
    NOW.with_borrow(|n| n.active).and_then(overlay)
}

fn ready() -> Option<Rc<ReadyStep>> {
    NOW.with_borrow(|n| n.ready.clone())
}

pub fn with_ready(f: impl FnOnce(&Rc<ReadyStep>)) {
    if let Some(step) = ready() {
        f(&step);
    }
}

// MARK: canvas

/// A new selection on one screen: the others drop theirs, and that screen takes the keyboard.
pub fn began(index: usize) {
    for o in overlays() {
        if o.index == index {
            o.focus();
            o.model.pick(None);
        } else {
            o.clear_selection();
        }
    }
    NOW.with_borrow_mut(|n| n.before_page = None);
}

pub fn changed(index: usize) {
    let Some(o) = overlay(index) else { return };
    let (selection, is_drawn, quick, bounds) = {
        let c = o.canvas.borrow();
        (c.selection, c.is_selecting(), c.quick, c.bounds)
    };
    o.follow();
    let Some(selection) = selection.filter(|_| !is_drawn) else {
        if NOW.with_borrow(|n| n.active.is_none_or(|a| a == index)) {
            o.bar.hide();
            with_ready(|step| step.step_aside(true));
        }
        return;
    };
    let mode = NOW.with_borrow_mut(|n| {
        n.active = Some(index);
        n.mode
    });
    if quick {
        return;
    }
    set_up_recording(mode);
    o.bar.show(selection, bounds);
    with_ready(|step| {
        step.step_aside(false);
        step.selection_moved();
    });
}

/// What the keys and the mouse decided on one screen.
pub fn act(index: usize, outcome: Outcome) {
    match outcome {
        Outcome::Go => {
            NOW.with_borrow_mut(|n| n.active = Some(index));
            go();
        }
        Outcome::Back => back(),
        Outcome::Kind(step) if active().is_some_and(|o| o.bar.is_shown()) => {
            let next = NOW.with_borrow(|n| n.mode).next(step);
            // Full page that does not work now says why, and Tab goes on to the kind after it.
            let is_shut = next == Mode::FullPage && !helper::can_scroll();
            switch(if is_shut { next.next(step) } else { next });
        }
        Outcome::Timer => with_bar(|bar| bar.set_timer(bar.next_timer())),
        Outcome::Kind(_) | Outcome::Ignored | Outcome::Layout => {}
    }
}

pub fn press(what: Press) {
    match what {
        Press::Kind(mode) => switch(mode),
        Press::Go => go(),
        Press::Back => back(),
        Press::Timer => with_bar(|bar| bar.open_timer()),
        Press::Wait(seconds) => {
            with_bar(|bar| bar.set_timer(seconds));
            if let Some(o) = active() {
                o.focus();
            }
        }
    }
}

/// The bar at the selection, while it is there.
fn with_bar(f: impl FnOnce(&Bar)) {
    if let Some(o) = active().filter(|o| o.bar.is_shown()) {
        f(&o.bar);
    }
}

// MARK: what will be made

fn switch(mode: Mode) {
    let Some(o) = active().filter(|_| NOW.with_borrow(|n| n.mode) != mode) else { return };
    // Scrolling needs the helper of this version: it says so, and the kind stays.
    if mode == Mode::FullPage && !helper::can_scroll() {
        return;
    }
    let before = NOW.with_borrow_mut(|n| {
        n.mode = mode;
        n.before_page.take()
    });
    overlays().iter().for_each(|o| o.set_mode(mode));
    if let Some(old) = before.filter(|b| o.canvas.borrow().selection == Some(b.page)) {
        o.canvas.borrow_mut().place(old.area, old.picked);
    }
    if mode == Mode::FullPage {
        take_page(&o);
    }
    changed(o.index);
    o.redraw();
    o.focus();
}

/// A page is as large as its window: the edge glides to the window around the selection.
fn take_page(o: &Overlay) {
    let (area, picked, bounds) = {
        let c = o.canvas.borrow();
        (c.selection, c.picked, c.bounds)
    };
    let Some(area) = area else { return };
    let under = o.window_at(Point::new(area.mid_x(), area.mid_y())).map(|(r, _)| r);
    let page = page_around(&area, picked, under.as_slice(), &bounds);
    if page != area {
        NOW.with_borrow_mut(|n| n.before_page = Some(BeforePage { area, picked, page }));
        o.canvas.borrow_mut().place(page, true);
    }
}

/// A video or GIF is set up over the live screen, with its sources in the bar; anything else over the frozen picture.
fn set_up_recording(mode: Mode) {
    let Some(o) = active() else { return };
    let kind = match mode {
        Mode::Screencast => Some(CaptureKind::Screencast),
        Mode::Gif => Some(CaptureKind::Gif),
        Mode::Capture | Mode::FullPage | Mode::Text => None,
    };
    let now = ready();
    if now.as_ref().map(|s| (s.kind, s.overlay.index)) == kind.map(|k| (k, o.index)) {
        return;
    }
    if let Some(old) = now {
        old.shut_down();
    }
    let step = kind.map(|k| ReadyStep::new(k, o.clone()));
    NOW.with_borrow_mut(|n| n.ready = step.clone());
    let is_live = step.is_some() && helper::shows_live();
    for w in overlays() {
        w.set_live(is_live);
        w.set_locked(step.is_some() && w.index != o.index);
    }
    if let Some(step) = step {
        step.begin();
    }
}

fn go() {
    let Some(o) = active().filter(|o| o.canvas.borrow().selection.is_some()) else { return };
    if let Some(step) = ready() {
        step.go();
        return;
    }
    if let Some(shot) = timed() {
        shot.take();
        return;
    }
    let action = match NOW.with_borrow(|n| n.mode) {
        Mode::FullPage => OverlayAction::FullPage,
        Mode::Text => OverlayAction::Text,
        _ if o.bar.timer() > 0 => return count(&o),
        _ => OverlayAction::Capture,
    };
    super::finished(o.index, action);
}

/// The same area as last time: it snaps in from a little outside, and is taken as soon as you have seen where.
pub fn again(screen: &str, area: Rect) {
    let Some(o) = overlays().into_iter().find(|o| super::again::name_of(&o.frozen.monitor) == screen) else {
        super::close_softly();
        return;
    };
    NOW.with_borrow_mut(|n| n.active = Some(o.index));
    o.snap(area);
    o.read();
    let me = Rc::downgrade(&o);
    glib::timeout_add_local_once(SEEN, move || {
        let is_here = |o: &Rc<Overlay>| active().is_some_and(|a| Rc::ptr_eq(&a, o));
        if me.upgrade().as_ref().is_some_and(is_here) {
            go();
        }
    });
}

// MARK: timer

fn timed() -> Option<Rc<TimedShot>> {
    NOW.with_borrow(|n| n.timed.clone())
}

/// The real screen comes back and answers to clicks. What is under a cover may move by then, so covers are looked for again
/// in the picture that is taken at the end.
fn count(o: &Rc<Overlay>) {
    o.model.pick(None);
    let is_live = helper::shows_live();
    if is_live {
        overlays().iter().for_each(|w| w.set_live(true));
        o.bar.set_stage(Stage::Counting);
    } else {
        overlays().iter().for_each(|w| w.window.set_visible(false));
    }
    let shot = TimedShot::new(o.bar.timer(), o.clone(), is_live);
    NOW.with_borrow_mut(|n| n.timed = Some(shot));
    if is_live {
        let_clicks_through(true);
    }
}

/// The picture at the end of the timer, or why there is none.
pub fn was_timed(fresh: Result<Frozen, GrabError>) {
    let Some(shot) = NOW.with_borrow_mut(|n| n.timed.take()) else { return };
    match fresh {
        Ok(fresh) => {
            shot.overlay.refreeze(&fresh);
            super::finished(shot.overlay.index, OverlayAction::Capture);
        }
        Err(e) => {
            super::close();
            if let GrabError::Failed(e) = e {
                crate::ui::toast::error("Could not capture the screen", &e);
            }
        }
    }
}

/// Esc while it counts: back to the selection, with the picture as it was.
fn stop_timer(shot: &TimedShot) {
    let_clicks_through(false);
    overlays().iter().for_each(|w| w.set_live(false));
    shot.overlay.bar.set_stage(Stage::Choosing);
    shot.stop();
    shot.overlay.focus();
}

/// Esc: out of the countdown, else out of everything.
fn back() {
    if let Some(shot) = NOW.with_borrow_mut(|n| n.timed.take()) {
        stop_timer(&shot);
        return;
    }
    let step = NOW.with_borrow_mut(|n| n.ready.take_if(|s| !s.is_counting()));
    if let Some(step) = step {
        step.shut_down();
    } else if let Some(step) = ready() {
        step.stop_countdown();
        return;
    }
    super::close_softly();
}

/// While the countdown runs everything but the bar lets clicks through. The app that gets one comes to the front, but not
/// over the count.
pub fn let_clicks_through(on: bool) {
    for o in overlays() {
        if on { o.reach_bar() } else { o.set_reach(None) }
        helper::keep_above(&o.window, on);
        helper::look_again_under_the_mouse(&o.window);
    }
}

/// The countdown is over. The overlays stay until the recording has a window of its own on the screen, so the bar and the
/// webcam do not blink.
pub fn recording_starts(step: &Rc<ReadyStep>) {
    let Some(rect) = step.selection() else { return };
    let o = step.overlay.clone();
    if let Some(area) = o.canvas.borrow().selection {
        super::again::keep(&area, &o.frozen.monitor);
    }
    o.set_countdown(Some(Count { number: 0, second: 1.0, all: 1.0, line: RED }));
    let kept = step.clone();
    record::start(record::Request {
        kind: step.kind,
        monitor: o.frozen.monitor.clone(),
        rect,
        options: step.options(),
        camera: step.bubble(),
        cover: Box::new(move || {
            NOW.with_borrow_mut(|n| n.ready = None);
            kept.shut_down();
            super::close();
        }),
    });
}
