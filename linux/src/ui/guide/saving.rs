//! The files of a guide (the last part of Capio/StepPane.swift): copied as one long picture, saved as that, or as PDF.
//! Made off the GTK thread; the guide counts as saved only when the file is really there.
use super::export::StepExport;
use super::pane::{Done, StepPane};
use crate::capture::{flight, style as fonts};
use crate::core::geometry::Rect;
use crate::core::private_details::CoverChoice;
use crate::core::step_page;
use crate::library::{self, SourceApp};
use crate::ui::{clipboard, desktop, style, toast};
use crate::{helper, prefs};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

const LOOK_AGAIN: Duration = Duration::from_millis(40);
/// The corners of the page.
const PAGE_RADIUS: f64 = 18.0;

impl StepPane {
    /// What goes to a file. None when hiding is on and a picture could not be read: never uncovered in silence.
    async fn export(self: &Rc<Self>) -> Option<(StepExport, u64)> {
        self.change(|m| m.end_typing());
        if self.model.borrow().hides {
            // Those that failed get another try. When they fail again `read` tells it.
            self.read();
            while self.is_reading() {
                glib::timeout_future(LOOK_AGAIN).await;
            }
        }
        let m = self.model.borrow();
        if !m.may_leave() || m.guide.steps.is_empty() {
            return None;
        }
        let export = StepExport {
            head: m.head(),
            items: m.items(),
            shots: m.guide.steps.iter().map(|s| (s.shot.clone(), s.part(), m.covered(s.id))).collect(),
            accent: style::accent().shades().base,
            choice: CoverChoice::from_stored(&prefs::get().covers),
            family: fonts::system_family(),
        };
        Some((export, m.version()))
    }

    /// Runs `work` for the guide as it is now, one at a time; `then` gets what it made and which version that was.
    fn make<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl FnOnce(StepExport) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&Rc<Self>, Result<T, String>, u64) + 'static,
    ) {
        if self.state.get().is_making || self.model.borrow().guide.steps.is_empty() {
            return;
        }
        self.set_state(|s| s.is_making = true);
        let (me, busy) = (self.clone(), library::saving());
        glib::spawn_future_local(async move {
            let _busy = busy;
            let Some((export, version)) = me.export().await else {
                me.set_state(|s| s.is_making = false);
                return;
            };
            let out = gio::spawn_blocking(move || work(export)).await.unwrap_or_else(|_| Err("it stopped halfway".into()));
            me.set_state(|s| s.is_making = false);
            then(&me, out, version);
        });
    }

    /// Too long for one picture: says so, the buttons for it are off already.
    fn fits(&self) -> bool {
        if self.state.get().is_too_long {
            toast::show_info("Too long for one picture", "Save this guide as a PDF, or take out some steps.");
        }
        !self.state.get().is_too_long
    }

    pub fn copy_picture(self: &Rc<Self>) {
        if !self.fits() {
            return;
        }
        let size = prefs::get().image_size;
        self.make(
            // PNG, also for who saves as JPEG: apps that paste a picture ask for that.
            move |e| e.image().and_then(|(image, scale)| library::encode(image, scale, "png", &size)),
            |me, out, version| match out {
                Ok((png, _)) if clipboard::copy_png(&png) => me.took(Done::Copied, version),
                Ok(_) => failed("Could not copy the guide", ""),
                Err(e) => failed("Could not copy the guide", &e),
            },
        );
    }

    /// Into the history like any screenshot: the card comes, with the link and the rest.
    pub fn save_picture(self: &Rc<Self>) {
        if !self.fits() {
            return;
        }
        self.make(StepExport::to_picture, |me, out, version| {
            let (image, scale) = match out {
                Ok(made) => made,
                Err(e) => return failed("Could not save the guide", &e),
            };
            flight::launch(&image, me.page().unwrap_or_default(), PAGE_RADIUS, || {});
            let app = me.model.borrow().app().map(|name| SourceApp { name: name.into(), id: String::new() });
            // Only saved when the file is there: closing asks until then.
            let me = me.clone();
            library::save_and(image, scale, app, library::Save::default(), move |_, _| me.took(Done::Picture, version));
        });
    }

    /// Next to the captures, not in the history: that is about pictures and videos.
    pub fn save_pdf(self: &Rc<Self>) {
        let folder = prefs::folder();
        self.make(
            move |e| write_pdf(&e, folder),
            |me, out, version| match out {
                Ok(file) => {
                    me.took(Done::Pdf, version);
                    desktop::show_in_folder(&file);
                }
                Err(e) => failed("Could not save the guide", &e),
            },
        );
    }

    fn took(self: &Rc<Self>, what: Done, version: u64) {
        self.model.borrow_mut().took(version);
        self.tick(what);
    }

    /// Where the page is on the screen, in global logical pixels.
    fn page(&self) -> Option<Rect> {
        let window = helper::frame(self.window())?;
        let b = self.canvas.root.compute_bounds(self.window())?;
        Some(Rect::new(b.x().into(), b.y().into(), b.width().into(), b.height().into()).offset(window.x, window.y))
    }

    /// Nobody can be asked any more: what is not saved becomes a file next to the captures.
    pub fn keep(self: &Rc<Self>) {
        if self.has_unsaved() {
            if self.state.get().is_too_long { self.save_pdf() } else { self.save_picture() }
        }
        self.set_free();
    }
}

impl StepExport {
    fn to_picture(self) -> Result<(image::RgbaImage, f64), String> {
        self.image()
    }
}

/// The name comes from the head as it is on the page: what is covered there is not in the name of the file either.
fn write_pdf(e: &StepExport, folder: PathBuf) -> Result<PathBuf, String> {
    let pdf = e.pdf()?;
    let file = folder.join(step_page::file_name(&e.head, chrono::Utc::now(), |name| folder.join(name).exists()));
    prefs::write_atomic(&file, &pdf).map_err(|e| e.to_string())?;
    Ok(file)
}

fn failed(title: &str, why: &str) {
    eprintln!("capio: {title}: {why}");
    let why = if why.is_empty() { String::new() } else { format!("{}. ", why.trim_end_matches('.')) };
    toast::show_error(title, &format!("{why}The guide is still open. Check the folder in Settings, or try the other way to save it."));
}
