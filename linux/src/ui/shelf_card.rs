//! One capture in the overview (Capio/ShelfCard.swift): the picture, and under it where it came from; under the pointer
//! that turns into what you can do with it.
use crate::core::history::{CaptureKind, CaptureRecord, naming};
use crate::core::shelf_plan::{self, FACE, clock, day_title};
use crate::core::spring::Spring;
use crate::ui::paint::{Glyph, Tilt};
use crate::ui::pane_parts::{app_badge, label, menu, round, tick};
use crate::ui::shelf_art::Art;
use crate::ui::style;
use crate::library;
use chrono::{Local, Utc};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::Cell;
use std::rc::Rc;
use uuid::Uuid;

pub const CSS: &str = "
.shelf-face { border-radius: 20px; background: white; transition: box-shadow 240ms ease-out;
  box-shadow: 0 0 0 0.5px rgba(8,22,30,0.32), 0 5px 14px rgba(8,22,30,0.17); }
.shelf-card:hover .shelf-face { box-shadow: 0 0 0 0.5px rgba(8,22,30,0.32), 0 14px 30px rgba(8,22,30,0.3); }
.shelf-card.picked .shelf-face { box-shadow: 0 0 0 1.5px @pane_top, 0 0 0 4.5px @accent, 0 5px 14px rgba(8,22,30,0.17); }
.shelf-card.away .shelf-face { opacity: 0; }
.shelf-tag { min-height: 24px; padding: 0 10px; margin: 8px; border-radius: 12px; font-size: 12.5px; font-weight: 600;
  color: white; background: rgba(20,26,33,0.78); }
.shelf-tag.public { background: @accent; }
.shelf-tag.size { opacity: 0; transition: opacity 160ms ease-out; }
.shelf-card:hover .shelf-tag.size, .shelf-tag.size.on { opacity: 1; }
.shelf-cap { font-size: 13px; margin: 10px 3px 0 3px; transition: opacity 120ms ease-out; }
.shelf-cap .app { font-weight: 600; }
.shelf-acts { opacity: 0; transform: translateY(-4px);
  transition: opacity 120ms ease-out, transform 300ms cubic-bezier(0.25, 1.5, 0.45, 1); }
.shelf-card:hover .shelf-cap, .shelf-card:focus-within .shelf-cap { opacity: 0; }
.shelf-card:hover .shelf-acts, .shelf-card:focus-within .shelf-acts { opacity: 1; transform: none; }
button.capio-btn.act { min-width: 36px; min-height: 36px; border-radius: 18px; }
button.capio-btn.act.link { color: white; background-color: @accent; }
button.capio-btn.act.link:hover { background-color: @accent_low; }
button.capio-btn.act.link.capio-ok { background-color: @pane_ok; }
@keyframes shelf-fall { from { opacity: 0; transform: translateY(-46px); } }
@keyframes shelf-come { from { opacity: 0; transform: scale(0.86); } }
.shelf-card.fall { opacity: 0; }
.capio-glass.shown .shelf-card.fall { opacity: 1; animation: shelf-fall 460ms cubic-bezier(0.3, 1.45, 0.5, 1) backwards; }
.shelf-card.come { animation: shelf-come 300ms cubic-bezier(0.3, 1.3, 0.5, 1) backwards; }
.shelf-card.leave { opacity: 0; transform: scale(0.9); transition: opacity 160ms ease-out, transform 160ms ease-out; }
.shelf-card.drop { opacity: 0; transform: translateY(26px); transition: opacity 240ms ease-out, transform 240ms ease-in; }
";

/// What someone wants with a capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Look,
    Copy,
    OpenFile,
    ShowInFolder,
    CopyFile,
    CopyLink,
    OpenLink,
    DeleteLink,
    CreateLink,
    Pin,
    CopyText,
    Trim,
    Delete,
}

pub type OnWish = Rc<dyn Fn(Wish, Uuid)>;

/// What a card shows besides its capture. Another one of these means another card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub is_uploading: bool,
    pub is_trimming: bool,
    pub shows_size: bool,
}

pub struct Card {
    pub root: gtk::Box,
    pub record: CaptureRecord,
    pub shown: Shown,
    art: Rc<Art>,
    tilt: Tilt,
    /// How far up it is under the pointer, 0 to 100, and where the pointer is.
    up: Cell<Spring>,
    pointer: Cell<Option<(f64, f64)>>,
    width: f64,
    last: Cell<i64>,
    ticks: Cell<bool>,
    wish: OnWish,
}

impl Card {
    pub fn new(plan: &shelf_plan::Card, shown: Shown, wish: OnWish) -> Rc<Card> {
        let record = plan.record.clone();
        let (art, width) = (Art::new(&record, plan.width), plan.width as i32);
        let face = gtk::Overlay::builder().child(&art.view).overflow(gtk::Overflow::Hidden);
        let face = face.accessible_role(gtk::AccessibleRole::Button).build();
        face.add_css_class("shelf-face");
        face.set_size_request(width, FACE as i32);
        face.update_property(&[gtk::accessible::Property::Label(&spoken(&record))]);
        tags(&record, plan.width, shown.shows_size).iter().for_each(|t| face.add_overlay(t));
        let (root, tilt) = (gtk::Box::new(gtk::Orientation::Vertical, 0), Tilt::new(&face));
        root.add_css_class("shelf-card");
        root.set_size_request(width, -1);
        root.append(&tilt);
        let card = Rc::new(Card {
            root,
            record,
            shown,
            art,
            tilt,
            up: Cell::new(Spring::new(0.0)),
            pointer: Cell::new(None),
            width: plan.width,
            last: Cell::new(0),
            ticks: Cell::new(false),
            wish,
        });
        card.root.append(&card.foot());
        card.connect_pointer(&face);
        card.connect_drag(&face);
        card
    }

    /// Marks what the search found in the picture.
    pub fn search(&self, query: &str) {
        self.art.search(query);
    }

    /// The caption, and the buttons that take its place.
    fn foot(self: &Rc<Self>) -> gtk::Overlay {
        let foot = gtk::Overlay::builder().child(&caption(&self.record)).build();
        foot.set_size_request(self.width as i32, 44);
        let acts = gtk::Box::new(gtk::Orientation::Horizontal, 1);
        acts.add_css_class("shelf-acts");
        acts.set_halign(gtk::Align::Start);
        acts.set_valign(gtk::Align::Start);
        acts.set_margin_top(4);
        let (is_busy, has_link) = (self.shown.is_uploading || self.shown.is_trimming, self.record.link.is_some());
        acts.append(&self.act(Glyph::Copy, "Copy", Wish::Copy, true));
        let link = if has_link {
            self.act(Glyph::Link, "Copy link", Wish::CopyLink, true)
        } else {
            self.act(Glyph::Link, "Create a public link", Wish::CreateLink, false)
        };
        link.add_css_class("link");
        // Off while the video is being trimmed: the link would get the old video.
        link.set_sensitive(!self.shown.is_uploading && (has_link || !self.shown.is_trimming));
        acts.append(&link);
        match self.record.kind {
            CaptureKind::Screenshot => acts.append(&self.act(Glyph::Pin, "Pin on screen", Wish::Pin, false)),
            CaptureKind::Screencast => {
                let trim = self.act(Glyph::Scissors, "Trim", Wish::Trim, false);
                trim.set_sensitive(!is_busy);
                acts.append(&trim);
            }
            CaptureKind::Gif => {}
        }
        acts.append(&self.act(Glyph::Trash, "Delete", Wish::Delete, false));
        foot.add_overlay(&acts);
        foot
    }

    fn act(&self, glyph: Glyph, tip: &str, wish: Wish, ticks: bool) -> gtk::Button {
        let b = round(glyph, 18, tip, "act");
        let (id, run) = (self.record.id, self.wish.clone());
        b.connect_clicked(move |b| {
            run(wish, id);
            if ticks {
                tick(b, glyph, 18);
            }
        });
        b
    }

    fn connect_pointer(self: &Rc<Self>, face: &gtk::Overlay) {
        let motion = gtk::EventControllerMotion::new();
        let me = Rc::downgrade(self);
        let moved = move |at: Option<(f64, f64)>| {
            let Some(c) = me.upgrade() else { return };
            let was = c.pointer.replace(at).is_some();
            if at.is_some() != was {
                c.up.set(c.up.get().going(if at.is_some() { 100.0 } else { 0.0 }, 0.3, 0.7, 0.0));
                c.art.hover(at.is_some());
            }
            c.art.shine(at.filter(|p| p.1 < FACE));
            c.run();
        };
        let moved = Rc::new(moved);
        let m = moved.clone();
        motion.connect_enter(move |_, x, y| m(Some((x, y))));
        let m = moved.clone();
        motion.connect_motion(move |_, x, y| m(Some((x, y))));
        motion.connect_leave(move |_| moved(None));
        self.root.add_controller(motion);

        let click = gtk::GestureClick::new();
        let me = Rc::downgrade(self);
        click.connect_released(move |click, n, x, y| {
            // Let go somewhere else is no click: a drag that a busy computer did not see in time.
            let is_on_it = click.widget().is_some_and(|w| w.contains(x, y));
            if let Some(c) = me.upgrade().filter(|_| n == 1 && is_on_it) {
                (c.wish)(Wish::Look, c.record.id);
            }
        });
        face.add_controller(click);
        let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let me = Rc::downgrade(self);
        click.connect_pressed(move |_, _, x, y| {
            if let Some(c) = me.upgrade() {
                c.menu((x, y));
            }
        });
        self.root.add_controller(click);
    }

    /// Dragged out of the overview it is the file, for a mail, a folder or a page.
    fn connect_drag(self: &Rc<Self>, face: &gtk::Overlay) {
        let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
        let record = self.record.clone();
        drag.connect_prepare(move |_, _, _| {
            let file = library::path(&record);
            let list = gdk::FileList::from_array(&[gio::File::for_path(&file)]);
            file.exists().then(|| gdk::ContentProvider::for_value(&list.to_value()))
        });
        let art = self.art.clone();
        drag.connect_drag_begin(move |source, _| {
            source.set_icon(art.small().as_ref(), 24, 24);
        });
        face.add_controller(drag);
    }

    /// Everything you can do with a capture, in words. Only Create External Link sends it to Amfora.
    pub fn menu(&self, at: (f64, f64)) {
        let r = &self.record;
        let entry = |words, wish, can: bool| {
            let (run, id) = (self.wish.clone(), r.id);
            (words, can.then(|| Box::new(move || run(wish, id)) as Box<dyn Fn()>))
        };
        let file = vec![
            entry("Open File", Wish::OpenFile, true),
            entry("Show in Folder", Wish::ShowInFolder, true),
            entry("Copy File", Wish::CopyFile, true),
        ];
        let link = if r.link.is_some() {
            vec![
                entry("Copy Link", Wish::CopyLink, true),
                entry("Open Link", Wish::OpenLink, true),
                entry("Delete External Link", Wish::DeleteLink, true),
            ]
        } else {
            vec![entry("Create External Link", Wish::CreateLink, !self.shown.is_trimming)]
        };
        let kind = match r.kind {
            CaptureKind::Screenshot => vec![
                entry("Edit Image", Wish::Look, true),
                entry("Pin to Screen", Wish::Pin, true),
                entry("Copy Text", Wish::CopyText, r.ocr_text.as_deref().is_some_and(|t| !t.is_empty())),
            ],
            CaptureKind::Screencast => vec![entry("Trim Video", Wish::Trim, true)],
            CaptureKind::Gif => vec![],
        };
        menu(&self.root, at, vec![file, link, kind, vec![entry("Delete", Wish::Delete, true)]]);
    }

    /// Lifts and leans as long as something about that changes.
    fn run(self: &Rc<Self>) {
        if self.ticks.replace(true) {
            return;
        }
        self.last.set(0);
        let me = Rc::downgrade(self);
        self.root.add_tick_callback(move |_, clock| {
            let Some(c) = me.upgrade() else { return glib::ControlFlow::Break };
            let before = c.last.replace(clock.frame_time());
            let dt = if before == 0 { 0.0 } else { (clock.frame_time() - before).clamp(0, 50_000) as f64 / 1e6 };
            let up = if style::moves() { c.up.get().stepped(dt) } else { Spring::new(0.0) };
            c.up.set(up);
            c.lean(up.value / 100.0);
            let goes_on = !up.is_at_rest();
            c.ticks.set(goes_on);
            if goes_on { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    fn lean(&self, up: f64) {
        const LIFT: f64 = 3.0;
        let (turn, nod) = self.pointer.get().map_or((0.0, 0.0), |(x, y)| {
            ((x / self.width - 0.5) * 9.0, (0.5 - y.min(FACE) / FACE) * 7.0)
        });
        self.tilt.lean(LIFT * up, turn * up, nod * up);
    }
}

/// The app it came from and the time; the kind of capture when the app is not known.
fn caption(r: &CaptureRecord) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    row.add_css_class("shelf-cap");
    row.set_valign(gtk::Align::Start);
    let kind = match r.kind {
        CaptureKind::Screenshot => Glyph::Camera,
        CaptureKind::Screencast => Glyph::Video,
        CaptureKind::Gif => Glyph::Gif,
    };
    row.append(&app_badge(r.app.as_deref(), r.app_id.as_deref(), kind, 20));
    row.append(&label(r.app.as_deref().unwrap_or(r.kind.title()), "app"));
    let time = label(&clock(r.created_at, &Local), "dim num");
    time.set_ellipsize(gtk::pango::EllipsizeMode::None);
    row.append(&time);
    if r.link.is_some() {
        let link = Glyph::Link.image(14);
        link.add_css_class("dim");
        row.append(&link);
    }
    row
}

/// Recordings say how long they are, a full page that it is one, and what has a link for how long still.
fn tags(r: &CaptureRecord, width: f64, shows_size: bool) -> Vec<gtk::Widget> {
    /// A narrower card has room for the time only.
    const WIDE: f64 = 220.0;
    let tag = |text: &str, classes: &str, h, v| {
        let l = gtk::Label::new(Some(text));
        l.add_css_class("shelf-tag");
        l.add_css_class("num");
        classes.split_whitespace().for_each(|c| l.add_css_class(c));
        l.set_halign(h);
        l.set_valign(v);
        l.upcast::<gtk::Widget>()
    };
    let mut all: Vec<gtk::Widget> = badge(r).iter().map(|b| tag(b, "", gtk::Align::End, gtk::Align::Start)).collect();
    if let Some(left) = r.link_time_left(Utc::now()) {
        let words = if width >= WIDE { format!("Public, {left}") } else { left };
        let public = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        public.add_css_class("shelf-tag");
        public.add_css_class("public");
        public.set_halign(gtk::Align::Start);
        public.set_valign(gtk::Align::Start);
        public.append(&Glyph::Link.image(13));
        public.append(&gtk::Label::new(Some(&words)));
        public.set_tooltip_text(Some("The public link ends by itself a week after it was made"));
        all.push(public.upcast());
    }
    if r.bytes > 0 {
        let classes = if shows_size { "size on" } else { "size" };
        all.push(tag(&naming::size(r.bytes), classes, gtk::Align::End, gtk::Align::End));
    }
    all
}

fn badge(r: &CaptureRecord) -> Option<String> {
    let time = r.duration.map(naming::duration);
    match r.kind {
        CaptureKind::Screenshot => r.is_long().then(|| "Full page".into()),
        CaptureKind::Gif => Some(time.map_or("GIF".into(), |t| format!("GIF {t}"))),
        CaptureKind::Screencast => Some(time.unwrap_or_else(|| "Video".into())),
    }
}

pub fn spoken(r: &CaptureRecord) -> String {
    let now = Utc::now();
    let name = r.app.clone().unwrap_or_else(|| r.kind.title().into());
    [Some(name), Some(day_title(r.created_at, now, &Local)), Some(clock(r.created_at, &Local)), r.duration.map(naming::duration)]
        .into_iter()
        .flatten()
        .chain(r.link_time_left(now).map(|l| format!("public link, {l}")))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_say_what_a_recording_is() {
        let of = |kind, h, seconds| badge(&CaptureRecord::new("a".into(), kind, Utc::now(), 1, 800, h, seconds));
        assert_eq!(of(CaptureKind::Screenshot, 600, None), None);
        assert_eq!(of(CaptureKind::Screenshot, 6000, None).as_deref(), Some("Full page"));
        assert_eq!(of(CaptureKind::Gif, 600, Some(3.0)).as_deref(), Some("GIF 0:03"));
        assert_eq!(of(CaptureKind::Gif, 600, None).as_deref(), Some("GIF"));
        assert_eq!(of(CaptureKind::Screencast, 600, Some(747.0)).as_deref(), Some("12:27"));
        assert_eq!(of(CaptureKind::Screencast, 600, None).as_deref(), Some("Video"));
    }
}
