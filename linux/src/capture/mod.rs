//! Mirrors Capio/CaptureController.swift, Overlay.swift, ActionBar.swift, ReadyStep.swift, ReadyBar.swift,
//! Countdown.swift and the Exporter in Library.swift.
//! OWNER: capture agent (B). The functions below are called from main and the overview; keep their signatures.
pub(crate) mod bar;
pub(crate) mod canvas;
pub(crate) mod canvas_drawing;
mod choosing;
pub(crate) mod colour_panel;
mod countdown;
pub(crate) mod draw_model;
pub(crate) mod export;
pub(crate) mod flight;
pub(crate) mod frozen;
pub(crate) mod glass;
mod groups;
pub(crate) mod icons;
mod overlay;
pub(crate) mod page;
mod page_view;
mod pin;
#[cfg(test)]
mod preview;
mod ready;
pub(crate) mod ready_bar;
pub(crate) mod render;
pub(crate) mod style;
pub(crate) mod tools;

use crate::core::geometry::Rect;
use crate::core::history::CaptureRecord;
use crate::{helper, library, prefs, record};
use canvas::OverlayAction;
use frozen::GrabError;
use gtk::prelude::*;
use gtk::{gio, glib};
use overlay::Overlay;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Capture,
    FullPage,
    Screencast,
    Gif,
}

/// One capture at a time: the overlays, and whether a grab is under way. What is chosen on them is in `choosing`.
#[derive(Default)]
struct State {
    overlays: Vec<Rc<Overlay>>,
    starting: bool,
    /// The picture is taken; the overlays only wait for it to hang in its place.
    leaving: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// True while an area is being chosen (overlays up), a capture is starting, or a page scrolls by.
pub fn is_busy() -> bool {
    page::is_running() || STATE.with(|s| {
        let s = s.borrow();
        s.starting || !s.overlays.is_empty()
    })
}

fn set_starting(on: bool) {
    STATE.with(|s| s.borrow_mut().starting = on);
}

fn overlays() -> Vec<Rc<Overlay>> {
    STATE.with(|s| s.borrow().overlays.clone())
}

/// The overlay with this index, for callbacks that must not keep it alive.
fn overlay(index: usize) -> Option<Rc<Overlay>> {
    STATE.with(|s| s.borrow().overlays.iter().find(|o| o.index == index).cloned())
}

/// Freezes the screen and starts a selection. `quick`: drag and let go saves at once; a click takes the window.
/// While recording, the shortcut stops the recording instead.
pub fn start(mode: Mode, quick: bool) {
    if record::is_recording() {
        record::stop();
        return;
    }
    if is_busy() || (mode == Mode::FullPage && !helper::can_scroll()) {
        return;
    }
    set_starting(true);
    crate::ui::toast::hide();
    glib::spawn_future_local(async move {
        let shot = frozen::grab_screen().await;
        set_starting(false);
        match shot {
            Ok(shot) => open_overlays(&shot, mode, quick),
            Err(GrabError::Cancelled) => {}
            Err(GrabError::Failed(e)) => {
                eprintln!("capio: capture failed: {e}");
                crate::ui::toast::error("Could not capture the screen", &e);
            }
        }
    });
}

fn open_overlays(shot: &frozen::Shot, mode: Mode, quick: bool) {
    let list: Vec<Rc<Overlay>> = frozen::split(shot)
        .into_iter()
        .enumerate()
        .map(|(i, f)| Overlay::new(i, f, mode, quick, Rc::new(choosing::press)))
        .collect();
    if list.is_empty() {
        return;
    }
    let mouse = helper::pointer().map(|(x, y)| crate::core::geometry::Point::new(x.into(), y.into()));
    let key = mouse.and_then(|m| list.iter().position(|o| o.frozen.frame.contains(m))).unwrap_or(0);
    STATE.with(|s| s.borrow_mut().overlays = list.clone());
    choosing::begin(mode);
    // The key window last, so it ends up in front with the keyboard.
    list.iter().enumerate().filter(|(i, _)| *i != key).for_each(|(_, o)| o.present(false));
    list[key].present(true);
}

fn finished(index: usize, action: OverlayAction) {
    let Some(o) = overlay(index).filter(|_| !STATE.with(|s| s.borrow().leaving)) else { return };
    let scale = o.frozen.scale;
    let image = (action == OverlayAction::Capture).then(|| o.export()).flatten();
    let radius = if o.canvas.borrow().picked_window().is_some() { WINDOW_RADIUS } else { AREA_RADIUS };
    let window = o.canvas.borrow().picked_window().filter(|_| prefs::get().window_shadow);
    let origin = o.frozen.frame.origin();
    let selection = o.canvas.borrow().selection.map(|s| s.offset(origin.x, origin.y));
    let seen = selection.unwrap_or(o.frozen.frame);
    let under = helper::window_at(seen.mid_x(), seen.mid_y());
    if let (OverlayAction::Capture, Some(image)) = (action, image) {
        let app = under.map(|(_, app)| app);
        // The overlay goes once the picture hangs in its place, so the screen never blinks.
        STATE.with(|s| s.borrow_mut().leaving = true);
        flight::shoot(&image, seen, radius, close);
        save(image, scale, window.is_some(), app);
        return;
    }
    close();
    match action {
        OverlayAction::Capture => crate::ui::toast::error("Could not save the screenshot", "The picture could not be made. Try again."),
        OverlayAction::FullPage => {
            let app = under.map(|(_, app)| app);
            page::start(page::Request { monitor: o.frozen.monitor.clone(), frame: o.frozen.frame, area: seen, app }, |_| {});
        }
    }
}

/// Saves a screenshot; a clicked window gets the shadow (off the main thread, it blurs a large picture).
fn save(image: image::RgbaImage, scale: f64, shadow: bool, app: Option<library::SourceApp>) {
    if !shadow {
        library::save_screenshot(image, scale, app);
        return;
    }
    let work = library::saving();
    glib::spawn_future_local(async move {
        let _work = work;
        let flat = prefs::get().image_format != "png";
        let out = gio::spawn_blocking(move || with_shadow(image, scale, flat)).await;
        match out {
            Ok(out) => library::save_screenshot(out, scale, app),
            Err(_) => eprintln!("capio: window shadow failed"),
        }
    });
}

/// The corners of a picture in the air: of an area, and of a window.
const AREA_RADIUS: f64 = 10.0;
const WINDOW_RADIUS: f64 = 12.0;

/// The roundest window corner Capio looks for, in points (GNOME has 12 to 15).
const MAX_WINDOW_RADIUS: f64 = 24.0;

/// The window on a see through canvas with the soft shadow; on white for formats without transparency.
fn with_shadow(window: image::RgbaImage, scale: f64, flat: bool) -> image::RgbaImage {
    let radii = export::corner_radii(&window, MAX_WINDOW_RADIUS * scale);
    let window = export::round_corners(window, radii);
    let Some(shadowed) = export::WindowShadow::add(&window, scale) else { return window };
    if flat { export::on_white(&shadowed) } else { shadowed }
}

/// Called from inside an overlay's own event handling: the windows go once that has returned.
fn close() {
    let old = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.leaving = false;
        std::mem::take(&mut s.overlays)
    });
    old.iter().for_each(|o| o.close());
}

/// The same when nothing has to be photographed behind them: they fade.
fn close_softly() {
    let old = STATE.with(|s| std::mem::take(&mut s.borrow_mut().overlays));
    old.iter().for_each(|o| o.close_softly());
}

// MARK: window screenshot

/// Window screenshot: the window under the mouse, at once. No window there takes the whole screen.
pub fn capture_window() {
    if record::is_recording() {
        record::stop();
        return;
    }
    if is_busy() {
        return;
    }
    set_starting(true);
    glib::spawn_future_local(async {
        let result = if helper::available() { grab_window().await } else { pick_with_ubuntu().await };
        set_starting(false);
        match result {
            Ok(()) | Err(GrabError::Cancelled) => {}
            Err(GrabError::Failed(e)) => {
                eprintln!("capio: window capture failed: {e}");
                crate::ui::toast::error("Could not capture the screen", &e);
            }
        }
    });
}

/// With the helper: the window under the mouse (raised first), cut from a screenshot of everything.
async fn grab_window() -> Result<(), GrabError> {
    let window = helper::window_under_pointer().map(|(frame, _)| frame);
    if window.is_some() {
        // Give the raised window a frame to come to the front.
        glib::timeout_future(Duration::from_millis(120)).await;
    }
    let mouse = helper::pointer().map(|(x, y)| crate::core::geometry::Point::new(x.into(), y.into()));
    let shot = frozen::grab_screen().await?;
    let screens: Vec<Rect> = frozen::monitors().into_iter().map(|(_, f)| f).collect();
    let all = frozen::union(&screens).ok_or_else(|| GrabError::Failed("No screen found.".into()))?;
    let screen = screens.iter().copied().find(|f| mouse.is_some_and(|m| f.contains(m))).unwrap_or(screens[0]);
    let app = window.and_then(|w| helper::window_at(w.mid_x(), w.mid_y())).map(|(_, app)| app);
    let area = window.map(|w| w.intersection(&all)).filter(|w| !w.is_empty()).unwrap_or(screen);
    let (px, scale) = shot.pixels_of(&area);
    let shadow = window.is_some() && prefs::get().window_shadow;
    let flat = prefs::get().image_format != "png";
    let image = gio::spawn_blocking(move || {
        let crop = export::crop(&shot.image, &px)?;
        Some(if shadow { with_shadow(crop, scale, flat) } else { crop })
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| GrabError::Failed("The screenshot had no picture of that window.".into()))?;
    flight::shoot(&image, area, if window.is_some() { WINDOW_RADIUS } else { 0.0 }, || {});
    library::save_screenshot(image, scale, app);
    Ok(())
}

/// Without the helper Capio cannot see windows: Ubuntu's own screenshot picker chooses, Capio saves the result.
async fn pick_with_ubuntu() -> Result<(), GrabError> {
    let path = frozen::portal_screenshot(true).await?;
    let image = frozen::load(path).await.map_err(GrabError::Failed)?;
    let scale = frozen::monitors().first().map_or(1.0, |(m, _)| m.scale()).max(1.0);
    library::save_screenshot(image, scale, None);
    Ok(())
}

/// A capture in the large view, to draw on it: out of the card after a capture. The overview has its own way there.
pub fn edit_image(record: &CaptureRecord) {
    use crate::ui::{look, toast};
    look::open(record, look::Home { place: Box::new(toast::picture_rect), shown: Box::new(toast::hide), ..look::Home::default() });
}

/// Pin on screen. `from`: where the picture is now, such as on the card.
pub fn pin(record: &CaptureRecord, from: Option<Rect>) {
    pin::show(record, from);
}

/// Ties a window to the running Capio, so GNOME shows it as Capio and the helper finds it.
/// (The overlay must stay resizable: GNOME cannot make a fixed size window full screen.)
pub(crate) fn app_window(window: gtk::Window) -> gtk::Window {
    if let Some(app) = gtk::gio::Application::default().and_then(|a| a.downcast::<gtk::Application>().ok()) {
        window.set_application(Some(&app));
    }
    window
}
