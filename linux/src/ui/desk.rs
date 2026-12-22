//! Where the monitors are, in the numbers Capio and its helper use: a monitor begins where GNOME says it begins, and what
//! is on it counts in points of GTK from there. GTK's own places are of no use on Ubuntu 24.04 with a screen at 200%:
//! GNOME counts in real pixels then, GTK divides the place of every monitor by its own scale, and two of them overlap.
use crate::core::geometry::Rect;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// How long the answer of GNOME counts: it changes when someone turns fractional scaling on.
const FRESH: Duration = Duration::from_secs(5);

/// The monitor at its place, in points.
pub fn frame(m: &gdk::Monitor) -> gdk::Rectangle {
    let (g, scale) = (m.geometry(), m.scale());
    if scale <= 1.0 || !in_pixels() {
        return g;
    }
    // GTK divided whole pixels by the scale, so this is right to a pixel.
    let begins = |v: i32| (f64::from(v) * scale).round() as i32;
    gdk::Rectangle::new(begins(g.x()), begins(g.y()), g.width(), g.height())
}

/// Every monitor at its place; the first one is the primary.
pub fn monitors() -> Vec<(gdk::Monitor, gdk::Rectangle)> {
    let Some(display) = gdk::Display::default() else { return Vec::new() };
    display.monitors().iter::<gdk::Monitor>().flatten().map(|m| (m.clone(), frame(&m))).collect()
}

/// The monitor with a point on it.
pub fn at((x, y): (i32, i32)) -> Option<gdk::Rectangle> {
    monitors().into_iter().map(|(_, g)| g).find(|g| g.contains_point(x, y))
}

/// Where a monitor lies in a picture of all of them, `size` large, and its pixels per point. `all`: every monitor together.
pub fn pixels(frame: &Rect, scale: f64, all: &Rect, size: (u32, u32), in_pixels: bool) -> (Rect, f64) {
    let local = frame.offset(-all.x, -all.y);
    if in_pixels {
        return (Rect::new(local.x, local.y, (local.w * scale).round(), (local.h * scale).round()), scale);
    }
    // GNOME draws them all at the largest scale of the screens.
    let drawn = if all.w <= 0.0 { 1.0 } else { f64::from(size.0) / all.w };
    (crate::core::geometry::SelectionMath::pixel_rect(&local, drawn), drawn)
}

/// Whether GNOME counts in real pixels and leaves the scale to the apps: its "physical" layout.
pub fn in_pixels() -> bool {
    thread_local! { static KNOWN: Cell<Option<(bool, Instant)>> = const { Cell::new(None) }; }
    if let Some((known, _)) = KNOWN.get().filter(|(_, at)| at.elapsed() < FRESH) {
        return known;
    }
    let now = ask().unwrap_or(false);
    KNOWN.set(Some((now, Instant::now())));
    now
}

fn ask() -> Option<bool> {
    const NAME: &str = "org.gnome.Mutter.DisplayConfig";
    const PHYSICAL: u32 = 2;
    let state = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .and_then(|b| {
            let (path, none) = ("/org/gnome/Mutter/DisplayConfig", gio::Cancellable::NONE);
            b.call_sync(Some(NAME), path, NAME, "GetCurrentState", None, None, gio::DBusCallFlags::NONE, 1000, none)
        })
        .map_err(|e| eprintln!("capio: how GNOME counts: {e}"))
        .ok()?;
    let about = glib::VariantDict::new(Some(&state.try_child_value(3)?));
    Some(about.lookup::<u32>("layout-mode").ok().flatten() == Some(PHYSICAL))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monitor_is_found_in_the_picture_of_all() {
        let r = Rect::new;
        // Drawn by GNOME at the largest scale: 100% on the left, 200% on the right.
        let (a, b, all) = (r(0.0, 0.0, 1920.0, 1080.0), r(1920.0, 0.0, 1280.0, 720.0), r(0.0, 0.0, 3200.0, 1080.0));
        assert_eq!(pixels(&a, 1.0, &all, (6400, 2160), false), (r(0.0, 0.0, 3840.0, 2160.0), 2.0));
        assert_eq!(pixels(&b, 2.0, &all, (6400, 2160), false), (r(3840.0, 0.0, 2560.0, 1440.0), 2.0));
        // Real pixels, the same two screens: every one at its own scale.
        let all = a.union(&b);
        assert_eq!(pixels(&a, 1.0, &all, (4480, 1440), true), (r(0.0, 0.0, 1920.0, 1080.0), 1.0));
        assert_eq!(pixels(&b, 2.0, &all, (4480, 1440), true), (r(1920.0, 0.0, 2560.0, 1440.0), 2.0));
        // A screen left of the first one.
        let (left, all) = (r(-1280.0, 200.0, 1280.0, 720.0), r(-1280.0, 0.0, 3200.0, 1080.0));
        assert_eq!(pixels(&a, 1.0, &all, (3200, 1080), false).0, r(1280.0, 0.0, 1920.0, 1080.0));
        assert_eq!(pixels(&left, 1.0, &all, (3200, 1080), false).0, r(0.0, 200.0, 1280.0, 720.0));
    }
}
