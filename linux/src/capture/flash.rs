//! Mirrors `Flash` in Capio/CaptureController.swift: a short accent frame around what was just captured, so a
//! screenshot without the overlay is still seen. Needs the helper to put it in place; without it, no flash.
use crate::core::annotation::Palette;
use crate::core::geometry::Rect;
use crate::helper;
use gtk::prelude::*;
use gtk::{cairo, glib};
use std::cell::RefCell;
use std::time::{Duration, Instant};

const FADE: f64 = 0.45;
const GONE_AFTER: Duration = Duration::from_millis(500);

thread_local! {
    static WINDOW: RefCell<Option<gtk::Window>> = const { RefCell::new(None) };
}

/// `rect` in global logical pixels. Shown after the picture is taken, so it is never in it.
pub fn show(rect: Rect) {
    if !helper::available() || rect.w < 1.0 || rect.h < 1.0 {
        return;
    }
    super::style::load();
    let w = crate::capture::app_window(gtk::Window::builder().decorated(false).resizable(false).build());
    w.add_css_class("capio-clear");
    helper::tag(&w, "flash");
    w.set_default_size(rect.w.round() as i32, rect.h.round() as i32);
    let area = gtk::DrawingArea::new();
    area.set_draw_func(|_, cr, width, height| {
        let a = Palette::INDIGO;
        cr.set_source_rgba(a.r, a.g, a.b, 1.0);
        cr.set_line_width(4.0);
        cr.rectangle(2.0, 2.0, f64::from(width) - 4.0, f64::from(height) - 4.0);
        let _ = cr.stroke();
    });
    w.set_child(Some(&area));
    w.connect_realize(|w| {
        if let Some(surface) = w.surface() {
            surface.set_input_region(Some(&cairo::Region::create()));
        }
    });
    if let Some(old) = WINDOW.with(|cell| cell.borrow_mut().replace(w.clone())) {
        old.destroy();
    }
    w.present();
    helper::place(&w, rect.x.round() as i32, rect.y.round() as i32);
    let started = Instant::now();
    glib::timeout_add_local(Duration::from_millis(16), move || {
        let t = started.elapsed();
        if t >= GONE_AFTER {
            w.destroy();
            WINDOW.with(|cell| {
                if cell.borrow().as_ref() == Some(&w) {
                    cell.borrow_mut().take();
                }
            });
            return glib::ControlFlow::Break;
        }
        w.set_opacity((1.0 - t.as_secs_f64() / FADE).max(0.0));
        glib::ControlFlow::Continue
    });
}
