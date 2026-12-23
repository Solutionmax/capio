//! Mirrors Capio/StepGuide.swift: you click through something once, and every click becomes a step. `run` is the clicking,
//! `pane` the page that opens after it.
mod bar;
mod canvas;
mod export;
mod head;
mod page;
mod pane;
pub mod parts;
mod reading;
mod run;
mod saving;
mod sparks;
mod step_view;
mod tools;
mod typing;

use crate::helper;
use crate::ui::clear_window::at_quit;
use gtk::glib;
use pane::StepPane;
use run::StepRun;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    static RUN: RefCell<Option<Rc<StepRun>>> = const { RefCell::new(None) };
    static PANE: RefCell<Option<Rc<StepPane>>> = const { RefCell::new(None) };
    /// Between Done and the page: the last words are being read.
    static OPENING: Cell<bool> = const { Cell::new(false) };
}

fn run() -> Option<Rc<StepRun>> {
    RUN.with_borrow(Clone::clone)
}

fn pane() -> Option<Rc<StepPane>> {
    PANE.with_borrow(Clone::clone)
}

/// Esc is a shortcut only while a run wants it.
fn set_run(run: Option<Rc<StepRun>>) {
    let old = RUN.replace(run);
    crate::push_changed_shortcuts();
    drop(old);
}

/// Watching your clicks.
pub fn is_running() -> bool {
    RUN.with_borrow(Option::is_some)
}

/// Watching, or a guide is open that is not saved.
pub fn is_busy() -> bool {
    is_running() || OPENING.get() || pane().is_some_and(|p| p.has_unsaved())
}

pub fn start() {
    thread_local!(static WATCHED: Cell<bool> = const { Cell::new(false) });
    if is_running() || OPENING.get() || !helper::can_guide() || !leave() {
        return;
    }
    if !WATCHED.replace(true) {
        at_quit(|| {
            drop(RUN.take());
            drop(PANE.take());
        });
    }
    reading::sweep_all();
    set_run(StepRun::start());
}

/// Done with clicking: the guide opens.
pub fn finish() {
    let Some(run) = run() else { return };
    if run.is_empty() {
        return stop();
    }
    OPENING.set(true);
    set_run(None);
    glib::spawn_future_local(async move {
        let made = run.finish().await;
        OPENING.set(false);
        if let Some((model, folder)) = made {
            let pane = StepPane::new(model, folder);
            PANE.set(Some(pane.clone()));
            pane.open();
        }
    });
}

/// Without a guide.
fn stop() {
    if let Some(run) = run() {
        set_run(None);
        run.end();
    }
}

pub fn wants_escape() -> bool {
    run().is_some_and(|r| r.wants_escape())
}

pub fn escape() {
    run().into_iter().for_each(|r| r.escaped());
}

/// Closes it before something else starts. False when there is a guide that is not saved: then it asks first.
pub fn leave() -> bool {
    if let Some(run) = run() {
        if !run.is_empty() {
            run.ask();
            return false;
        }
        stop();
    }
    !OPENING.get() && pane().is_none_or(|p| p.leave())
}

/// The computer goes off and nobody can be asked: a guide that is not saved becomes a picture, clicking just stops.
pub fn keep() {
    stop();
    pane().into_iter().for_each(|p| p.keep());
}

/// The window of a guide is gone, and with it its pictures.
fn closed(p: &Rc<StepPane>) {
    if pane().is_some_and(|open| Rc::ptr_eq(&open, p)) {
        let old = PANE.take();
        // Not in the middle of its own signal.
        glib::idle_add_local_once(move || {
            if let Some(p) = &old {
                gtk::prelude::GtkWindowExt::destroy(p.window());
            }
        });
    }
}
