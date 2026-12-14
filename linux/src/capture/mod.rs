//! Mirrors Capio/CaptureController.swift, Overlay.swift, ActionBar.swift, ReadyStep.swift, ReadyBar.swift,
//! Countdown.swift, EditCanvas.swift, EditImageWindow.swift and the Exporter in Library.swift.
//! OWNER: capture agent (B). The functions below are called from main and the overview; keep their signatures.
mod action_bar;
mod canvas;
mod countdown;
mod edit;
mod export;
mod flash;
pub(crate) mod frozen;
mod icons;
mod overlay;
mod pin;
mod ready;
mod ready_bar;
mod render;
mod style;
mod tool_strip;

use crate::core::history::{CaptureKind, CaptureRecord};
use crate::{helper, library, prefs, record};
use canvas::{OverlayAction, StageKey};
use frozen::GrabError;
use gtk::prelude::*;
use gtk::{gio, glib};
use overlay::Overlay;
use ready::ReadyStep;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Capture,
    Screencast,
    Gif,
}

/// One capture at a time: the overlays, whether a grab is under way, and the ready step of a recording.
#[derive(Default)]
struct State {
    overlays: Vec<Rc<Overlay>>,
    starting: bool,
    ready: Option<Rc<ReadyStep>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// True while an area is being chosen (overlays up) or a capture is starting.
pub fn is_busy() -> bool {
    STATE.with(|s| {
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
    if is_busy() {
        return;
    }
    set_starting(true);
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
    let primary = match mode {
        Mode::Capture => OverlayAction::Capture,
        Mode::Screencast => OverlayAction::Screencast,
        Mode::Gif => OverlayAction::Gif,
    };
    let list: Vec<Rc<Overlay>> = frozen::split(shot, frozen::monitors())
        .into_iter()
        .enumerate()
        .map(|(i, f)| Overlay::new(i, f, primary, quick))
        .collect();
    if list.is_empty() {
        return;
    }
    let mouse = helper::pointer().map(|(x, y)| crate::core::geometry::Point::new(x.into(), y.into()));
    let key = mouse.and_then(|m| list.iter().position(|o| o.frozen.frame.contains(m))).unwrap_or(0);
    STATE.with(|s| s.borrow_mut().overlays = list.clone());
    // The key window last, so it ends up in front with the keyboard.
    list.iter().enumerate().filter(|(i, _)| *i != key).for_each(|(_, o)| o.present(false));
    list[key].present(true);
}

/// A new selection on one screen clears the others, and that screen takes the keyboard.
fn began_selection(index: usize) {
    for o in overlays() {
        if o.index == index {
            o.focus();
        } else if o.canvas.borrow().selection.is_some() {
            o.clear_selection();
        }
    }
}

/// Return and Esc while the ready step is up.
fn stage_key(_index: usize, key: StageKey) {
    let step = STATE.with(|s| s.borrow().ready.clone());
    if let Some(step) = step {
        step.handle(key);
    }
}

fn finished(index: usize, action: OverlayAction) {
    let Some(o) = overlay(index) else { return };
    let has_selection = o.canvas.borrow().selection.is_some();
    let ready_up = STATE.with(|s| s.borrow().ready.is_some());
    // Video or GIF do not start at once: first the ready step, in the same overlay.
    if matches!(action, OverlayAction::Screencast | OverlayAction::Gif) && has_selection && !ready_up {
        let kind = if action == OverlayAction::Gif { CaptureKind::Gif } else { CaptureKind::Screencast };
        begin_ready(kind, o);
        return;
    }
    if let Some(step) = STATE.with(|s| s.borrow_mut().ready.take()) {
        step.shut_down();
    }
    let scale = o.frozen.scale;
    let image = matches!(action, OverlayAction::Capture | OverlayAction::Pin).then(|| o.export()).flatten();
    let window = o.canvas.borrow().picked_window().filter(|_| prefs::get().window_shadow);
    let origin = o.frozen.frame.origin();
    let selection = o.canvas.borrow().selection.map(|s| s.offset(origin.x, origin.y));
    close();
    match action {
        OverlayAction::Cancel | OverlayAction::Screencast | OverlayAction::Gif => {}
        OverlayAction::Capture => {
            if let Some(image) = image {
                save(image, scale, window.is_some());
            }
        }
        OverlayAction::Pin => {
            if let Some(image) = image {
                pin::show(&image, scale, selection);
            }
        }
        OverlayAction::Settings => crate::ui::settings_window::show(None),
    }
}

/// Saves a screenshot; a clicked window gets the shadow (off the main thread, it blurs a large picture).
fn save(image: image::RgbaImage, scale: f64, shadow: bool) {
    if !shadow {
        library::save_screenshot(image, scale);
        return;
    }
    glib::spawn_future_local(async move {
        let flat = prefs::get().image_format != "png";
        let out = gio::spawn_blocking(move || with_shadow(image, scale, flat)).await;
        match out {
            Ok(out) => library::save_screenshot(out, scale),
            Err(_) => eprintln!("capio: window shadow failed"),
        }
    });
}

/// The roundest window corner Capio looks for, in points (GNOME has 12 to 15).
const MAX_WINDOW_RADIUS: f64 = 24.0;

/// The window on a see through canvas with the soft shadow; on white for formats without transparency.
fn with_shadow(window: image::RgbaImage, scale: f64, flat: bool) -> image::RgbaImage {
    let radii = export::corner_radii(&window, MAX_WINDOW_RADIUS * scale);
    let window = export::round_corners(window, radii);
    let Some(shadowed) = export::WindowShadow::add(&window, scale) else { return window };
    if flat { export::on_white(&shadowed) } else { shadowed }
}

// MARK: ready step

fn begin_ready(kind: CaptureKind, o: Rc<Overlay>) {
    let step = ReadyStep::new(kind, o.clone());
    STATE.with(|s| s.borrow_mut().ready = Some(step.clone()));
    let live = crate::helper::shows_live();
    for w in overlays() {
        w.set_live(live);
        w.set_locked(w.index != o.index);
    }
    step.begin();
}

/// Back from the ready step to the selection with the round buttons, over the frozen picture again.
fn end_ready() {
    STATE.with(|s| s.borrow_mut().ready = None);
    for w in overlays() {
        w.set_live(false);
        w.set_locked(false);
        w.set_click_through(false);
    }
}

/// The countdown starts (true) or stops: the overlays let clicks through while it runs.
fn countdown_running(on: bool) {
    overlays().iter().for_each(|o| o.set_click_through(on));
}

/// The countdown is over (or Return): the overlay goes, the recording starts.
fn go() {
    let Some(step) = STATE.with(|s| s.borrow_mut().ready.take()) else { return };
    let Some(rect) = step.selection() else { return };
    let options = step.options();
    let camera = step.take_camera();
    step.shut_down();
    close();
    record::start(record::Request {
        kind: step.kind,
        monitor: step.overlay.frozen.monitor.clone(),
        rect,
        options,
        camera,
    });
}

/// Called from inside an overlay's own event handling: the windows go once that has returned.
fn close() {
    let old = STATE.with(|s| std::mem::take(&mut s.borrow_mut().overlays));
    old.iter().for_each(|o| o.close());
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
    let screen = frozen::monitors()
        .into_iter()
        .map(|(_, f)| f)
        .find(|f| mouse.is_some_and(|m| f.contains(m)))
        .unwrap_or(shot.union);
    let area = window.map(|w| w.intersection(&shot.union)).filter(|w| !w.is_empty()).unwrap_or(screen);
    let px = frozen::pixels_of(&area, &shot.union, shot.scale, shot.image.dimensions());
    let shadow = window.is_some() && prefs::get().window_shadow;
    let flat = prefs::get().image_format != "png";
    let scale = shot.scale;
    let image = gio::spawn_blocking(move || {
        let crop = export::crop(&shot.image, &px)?;
        Some(if shadow { with_shadow(crop, scale, flat) } else { crop })
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| GrabError::Failed("The screenshot had no picture of that window.".into()))?;
    flash::show(area);
    library::save_screenshot(image, scale);
    Ok(())
}

/// Without the helper Capio cannot see windows: Ubuntu's own screenshot picker chooses, Capio saves the result.
async fn pick_with_ubuntu() -> Result<(), GrabError> {
    let path = frozen::portal_screenshot(true).await?;
    let image = frozen::load(path).await.map_err(GrabError::Failed)?;
    let scale = frozen::monitors().first().map_or(1.0, |(m, _)| m.scale()).max(1.0);
    library::save_screenshot(image, scale);
    Ok(())
}

/// Edit Image from the overview: draw on an existing screenshot, save as a new one.
pub fn edit_image(record: &CaptureRecord) {
    edit::open(record);
}

/// Pin to Screen from the overview.
pub fn pin(record: &CaptureRecord) {
    let path = library::path(record);
    glib::spawn_future_local(async move {
        let loaded = gio::spawn_blocking(move || {
            let bytes = std::fs::read(&path).ok()?;
            let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
            Some((image, export::density_scale(&bytes)))
        })
        .await
        .ok()
        .flatten();
        let Some((image, scale)) = loaded else {
            crate::ui::toast::error("Could not open the screenshot", "It was moved or deleted in Files, or it is not a picture.");
            return;
        };
        let scale = scale.unwrap_or_else(|| frozen::monitors().first().map_or(1.0, |(m, _)| m.scale()));
        pin::show(&image, scale, None);
    });
}


/// Ties a window to the running Capio, so GNOME shows it as Capio and the helper finds it.
/// (The overlay must stay resizable: GNOME cannot make a fixed size window full screen.)
pub(crate) fn app_window(window: gtk::Window) -> gtk::Window {
    if let Some(app) = gtk::gio::Application::default().and_then(|a| a.downcast::<gtk::Application>().ok()) {
        window.set_application(Some(&app));
    }
    window
}
