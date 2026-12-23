//! The end of Capio/CaptureController.swift: what is made of the selection once it is chosen. Reading takes a second or more,
//! so the overlays go first; nothing is saved before what has to be covered is covered.
use super::canvas::OverlayAction;
use super::overlay::Overlay;
use super::reading::Reading;
use super::{AREA_RADIUS, STATE, WINDOW_RADIUS, again, close, close_softly, export, flight, frozen::GrabError, page, shadowed};
use crate::core::geometry::Rect;
use crate::core::grabbed::GrabbedText;
use crate::core::history::CaptureRecord;
use crate::core::private_details::{CoverChoice, PrivateChoice};
use crate::ui::found::ReadJob;
use crate::library::{self, Save, SourceApp};
use crate::ui::{text_card, toast};
use crate::{clips, helper, prefs};
use gtk::{gdk, gio, glib};
use image::RgbaImage;
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

/// After so long it says what takes so long.
const PATIENCE: Duration = Duration::from_millis(1200);
const HIDING: &str = "Hiding private details";

pub fn choice() -> PrivateChoice {
    PrivateChoice::from_stored(&prefs::get().private_details)
}

/// Waits for something that is mostly quick.
pub async fn patiently<T>(title: &'static str, work: impl Future<Output = T>) -> T {
    let notice = glib::spawn_future_local(async move {
        glib::timeout_future(PATIENCE).await;
        toast::show_busy(title, "A large picture takes a moment to read.");
    });
    let out = work.await;
    notice.abort();
    toast::hide_busy(title);
    out
}

/// With Hide at once nothing is saved before what is private in it is covered: for what is taken without an overlay. Also
/// whether it could be read.
pub async fn covered(image: RgbaImage, scale: f64) -> Result<(RgbaImage, bool), GrabError> {
    if choice() != PrivateChoice::Hide {
        return Ok((image, true));
    }
    let style = CoverChoice::from_stored(&prefs::get().covers);
    let work = gio::spawn_blocking(move || {
        let read = Reading::read(&image, scale, &ReadJob::default());
        export::covered(image, scale, &read.details, style).map(|out| (out, !read.failed))
    });
    let made = patiently(HIDING, work).await.ok().flatten();
    made.ok_or_else(|| GrabError::Failed("Private details could not be covered.".into()))
}

/// The overlays go, and what was chosen on this one is made.
pub fn finish(o: Rc<Overlay>, action: OverlayAction) {
    match action {
        OverlayAction::Capture => take(o),
        OverlayAction::Text => copy_text(o),
        OverlayAction::FullPage => {
            let area = place(&o);
            let app = helper::window_at(area.mid_x(), area.mid_y()).map(|(_, app)| app);
            close();
            page::start(page::Request { monitor: o.frozen.monitor.clone(), frame: o.frozen.frame, area, app }, |_| {});
        }
    }
}

/// The selection on the desktop.
fn place(o: &Overlay) -> Rect {
    let origin = o.frozen.frame.origin();
    let selection = o.canvas.borrow().selection;
    selection.map_or(o.frozen.frame, |s| s.offset(origin.x, origin.y))
}

fn take(o: Rc<Overlay>) {
    let (hides, read) = {
        let c = o.canvas.borrow();
        (c.hide.wants_covers(), c.reading.clone())
    };
    match read {
        Some(read) if hides => save(&o, !read.failed, clips::turn()),
        None if hides => take_when_read(o),
        _ => save(&o, true, clips::turn()),
    }
}

/// Taken before the reading was done: the covers come first, then the picture.
fn take_when_read(o: Rc<Overlay>) {
    o.is_kept.set(true);
    o.start_reading();
    let (work, turn) = (library::saving(), clips::turn());
    close();
    glib::spawn_future_local(async move {
        let _work = work;
        let read = patiently(HIDING, o.reader.value()).await;
        o.canvas.borrow_mut().reading = Some(read.clone());
        save(&o, !read.failed, turn);
    });
}

/// The words of the selection to a card and the clipboard. Not a picture: nothing goes into the history.
fn copy_text(o: Rc<Overlay>) {
    o.is_kept.set(true);
    o.start_reading();
    let place = place(&o);
    if let Some(area) = o.canvas.borrow().selection {
        again::keep(&area, &o.frozen.monitor);
    }
    close_softly();
    glib::spawn_future_local(async move {
        let read = patiently("Reading the text", o.reader.value()).await;
        o.canvas.borrow_mut().reading = Some(read.clone());
        let c = o.canvas.borrow();
        let (Some(area), Some((lines, codes))) = (c.selection, c.grabbed()) else { return };
        let grabbed = GrabbedText::new(lines, codes, &area);
        let (picture, scale) = c.picture();
        match (read.failed, grabbed.is_empty()) {
            (true, _) => toast::error("Could not read the text", "Ubuntu could not read this picture. Try it once more."),
            (false, false) => text_card::show(grabbed, &text_card::Taken { picture: &picture, scale, area, place }),
            (false, true) => toast::show_info("No text here", "There are no words and no code in this area that Capio can read."),
        }
    });
}

/// `is_read` false: what had to be covered is not known.
fn save(o: &Rc<Overlay>, is_read: bool, turn: clips::Turn) {
    let area = place(o);
    let app = helper::window_at(area.mid_x(), area.mid_y()).map(|(_, app)| app);
    let is_window = o.canvas.borrow().picked_window().is_some();
    let Some(image) = o.export() else {
        close();
        toast::error("Could not save the screenshot", "The picture could not be made. Try again.");
        return;
    };
    // The overlay goes once the picture hangs in its place, so the screen never blinks.
    STATE.with(|s| s.borrow_mut().leaving = true);
    flight::shoot(&image, area, if is_window { WINDOW_RADIUS } else { AREA_RADIUS }, close);
    let (scale, has_shadow) = (o.canvas.borrow().picture().1, is_window && prefs::get().window_shadow);
    let (selection, monitor) = (o.canvas.borrow().selection, o.frozen.monitor.clone());
    if let Some(s) = selection {
        again::keep(&s, &monitor);
    }
    store(image, scale, has_shadow, app, Save { card: true, is_read, turn }, move |record, small| {
        if let Some(s) = selection {
            again::saved(record, small, &s, &monitor);
        }
    });
}

/// Saves a screenshot; a clicked window gets the shadow.
fn store(image: RgbaImage, scale: f64, shadow: bool, app: Option<SourceApp>, how: Save, then: impl FnOnce(&CaptureRecord, &gdk::Texture) + 'static) {
    if !shadow {
        library::save_and(image, scale, app, how, then);
        return;
    }
    let work = library::saving();
    glib::spawn_future_local(async move {
        let _work = work;
        match shadowed(image, scale).await {
            Ok(out) => library::save_and(out, scale, app, how, then),
            Err(e) => toast::error("Could not save the screenshot", &e.to_string()),
        }
    });
}
