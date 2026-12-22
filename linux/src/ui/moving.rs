//! A video or GIF that plays: on a card under the pointer (without sound), and in the large view. Whoever shows it draws
//! `paintable` and is told when that changed.
use crate::core::history::CaptureKind;
use crate::ui::player::Player;
use gtk::prelude::*;
use gtk::{gdk, gdk_pixbuf, glib};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

pub struct Moving {
    /// None for a GIF, which only plays round and round.
    pub video: Option<Player>,
    frame: RefCell<Option<gdk::Paintable>>,
    stopped: Cell<bool>,
}

impl Moving {
    /// Plays at once. None when the file cannot be read; `changed` runs for every new picture.
    pub fn start(path: &Path, kind: CaptureKind, changed: impl Fn() + 'static) -> Option<Rc<Moving>> {
        match kind {
            CaptureKind::Screenshot => None,
            CaptureKind::Screencast => Some(video(path, changed)),
            CaptureKind::Gif => gif(path, changed),
        }
    }

    pub fn paintable(&self) -> Option<gdk::Paintable> {
        self.frame.borrow().clone()
    }

    pub fn stop(&self) {
        self.stopped.set(true);
        if let Some(v) = &self.video {
            v.close();
        }
    }
}

impl Drop for Moving {
    fn drop(&mut self) {
        self.stop();
    }
}

fn video(path: &Path, changed: impl Fn() + 'static) -> Rc<Moving> {
    let media = Player::open(path);
    media.connect_invalidate_contents(move |_| changed());
    media.play();
    let frame = RefCell::new(Some(media.clone().upcast()));
    Rc::new(Moving { video: Some(media), frame, stopped: Cell::new(false) })
}

// The one class that reads a GIF picture by picture; newer versions of its library ask for another one, which 24.04 does
// not have.
#[allow(deprecated)]
fn gif(path: &Path, changed: impl Fn() + 'static) -> Option<Rc<Moving>> {
    let animation = gdk_pixbuf::PixbufAnimation::from_file(path).ok()?;
    let steps = animation.iter(Some(SystemTime::now()));
    let first = gdk::Texture::for_pixbuf(&steps.pixbuf()).upcast();
    let me = Rc::new(Moving { video: None, frame: RefCell::new(Some(first)), stopped: Cell::new(false) });
    if !animation.is_static_image() {
        next(Rc::downgrade(&me), steps, Rc::new(changed));
    }
    Some(me)
}

#[allow(deprecated)]
fn next(me: std::rc::Weak<Moving>, steps: gdk_pixbuf::PixbufAnimationIter, changed: Rc<dyn Fn()>) {
    // A GIF may ask for no wait at all; browsers do not give it that either.
    let wait = steps.delay_time().unwrap_or(Duration::from_millis(100)).max(Duration::from_millis(20));
    glib::timeout_add_local_once(wait, move || {
        let Some(m) = me.upgrade().filter(|m| !m.stopped.get()) else { return };
        if steps.advance(SystemTime::now()) {
            m.frame.replace(Some(gdk::Texture::for_pixbuf(&steps.pixbuf()).upcast()));
            changed();
        }
        drop(m);
        next(me, steps, changed);
    });
}
