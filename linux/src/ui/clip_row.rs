//! One copied thing in the clipboard list (ClipRow in Capio/ClipboardView.swift): what it is at a glance, its first line,
//! where it came from, and the key that takes it.
use crate::clips;
use crate::core::clip_look::ClipLook;
use crate::core::clips::Clip;
use crate::ui::paint::{Glyph, Painted};
use crate::ui::pane_parts::label;
use chrono::{Local, Utc};
use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene, gsk};
use std::cell::RefCell;
use std::collections::HashMap;

pub const CSS: &str = "
.clip-row { padding: 0 12px 0 10px; border-radius: 18px; }
.clip-row .title { font-size: 14.5px; font-weight: 600; }
.clip-row .title.code { font-family: monospace; font-size: 13.5px; }
.clip-row .place { font-size: 12.5px; }
.clip-row .key { min-width: 24px; min-height: 24px; border-radius: 8px; font-size: 13px; font-weight: 500; color: @pane_mute; }
.clip-row.picked .key { color: white; background: @accent; font-weight: 700; }
.clip-sign { color: white; border-radius: 11px; }
.clip-sign.text { background: linear-gradient(#8896A3, #55636F); }
.clip-sign.code { background: linear-gradient(#46535F, #1F2A33); }
.clip-sign.link { background: linear-gradient(#5FA8B8, #1C5F70); }
.clip-sign.image { background: linear-gradient(#F0876A, #CF5239); }
.clip-sign.small { border-radius: 7px; }
@keyframes clip-in { from { opacity: 0; transform: translateY(26px); } }
";
const TILE: i32 = 38;
const RADIUS: f32 = 11.0;

pub struct Row {
    pub root: gtk::Box,
    pub clip: Clip,
    key: gtk::Label,
}

impl Row {
    pub fn new(clip: &Clip) -> Row {
        let (root, look) = (gtk::Box::new(gtk::Orientation::Horizontal, 12), clip.look());
        root.add_css_class("clip-row");
        root.append(&tile(clip, look));
        let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
        words.set_hexpand(true);
        words.set_valign(gtk::Align::Center);
        let (title, place) = (clip.headline(), clip.place(Utc::now(), &Local));
        words.append(&label(&title, if look == ClipLook::Code { "title code" } else { "title" }));
        words.append(&label(&place, "place dim"));
        root.append(&words);
        if clip.pinned {
            let pin = Glyph::Pin.image(13);
            pin.add_css_class("dim");
            root.append(&pin);
        }
        let key = gtk::Label::new(None);
        key.add_css_class("key");
        key.set_valign(gtk::Align::Center);
        root.append(&key);
        root.update_property(&[gtk::accessible::Property::Label(&spoken(clip))]);
        Row { root, clip: clip.clone(), key }
    }

    /// Whether it is the picked one, and the digit that takes it.
    pub fn show(&self, is_picked: bool, digit: Option<usize>) {
        let set = if is_picked { WidgetExt::add_css_class } else { WidgetExt::remove_css_class };
        set(&self.root, "picked");
        self.key.set_text(&digit.map_or("\u{23CE}".into(), |d| d.to_string()));
        self.key.set_visible(is_picked || digit.is_some());
    }
}

pub fn spoken(clip: &Clip) -> String {
    let pinned = if clip.pinned { ", pinned" } else { "" };
    format!("{}, {}{pinned}", clip.headline(), clip.place(Utc::now(), &Local))
}

/// The colour, the picture, or the sign for its kind. Never the logo of an app: a text from a web page is not about the
/// browser.
fn tile(clip: &Clip, look: ClipLook) -> gtk::Widget {
    let view: gtk::Widget = match look {
        ClipLook::Text | ClipLook::Code | ClipLook::Link => sign(look, TILE, 19).upcast(),
        ClipLook::Color(c) => {
            let color = gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, 1.0);
            square(move |snapshot, whole| snapshot.append_color(&color, whole)).upcast()
        }
        ClipLook::Image => {
            let texture = std::rc::Rc::new(RefCell::new(None::<gdk::Texture>));
            let shown = texture.clone();
            let view = square(move |snapshot, whole| {
                snapshot.append_color(&gdk::RGBA::WHITE, whole);
                if let Some(t) = shown.borrow().as_ref() {
                    snapshot.append_scaled_texture(t, gsk::ScalingFilter::Trilinear, &covering(t, whole));
                }
            });
            let target = view.downgrade();
            picture(clip, TILE as u32 * 2, move |t| {
                texture.replace(t);
                if let Some(v) = target.upgrade() {
                    v.queue_draw();
                }
            });
            view.upcast()
        }
    };
    view.set_valign(gtk::Align::Center);
    view
}

/// The sign for a kind of copy, each with a colour of its own. Nothing is fetched for a link: an address you copied stays on
/// this computer.
pub fn sign(look: ClipLook, side: i32, icon: i32) -> gtk::CenterBox {
    let (class, glyph) = match look {
        ClipLook::Text => ("text", Glyph::Text),
        ClipLook::Code => ("code", Glyph::Code),
        ClipLook::Link => ("link", Glyph::Link),
        ClipLook::Image | ClipLook::Color(_) => ("image", Glyph::Picture),
    };
    let art = gtk::CenterBox::new();
    art.set_size_request(side, side);
    art.set_css_classes(&["clip-sign", class]);
    art.set_center_widget(Some(&glyph.image(icon)));
    art
}

/// A small square with round corners and a thin line around it.
fn square(draw: impl Fn(&gtk::Snapshot, &graphene::Rect) + 'static) -> Painted {
    Painted::new(TILE, TILE, move |_, snapshot, w, h| {
        let whole = graphene::Rect::new(0.0, 0.0, w, h);
        let shape = gsk::RoundedRect::from_rect(whole, RADIUS);
        snapshot.push_rounded_clip(&shape);
        draw(snapshot, &whole);
        snapshot.pop();
        snapshot.append_border(&shape, &[0.5; 4], &[gdk::RGBA::BLACK.with_alpha(0.2); 4]);
    })
}

/// A picture that fills `room` and hangs out of it on both sides where it is longer.
fn covering(t: &gdk::Texture, room: &graphene::Rect) -> graphene::Rect {
    let (w, h) = (t.width() as f32, t.height() as f32);
    let k = (room.width() / w).max(room.height() / h);
    graphene::Rect::new((room.width() - w * k) / 2.0, (room.height() - h * k) / 2.0, w * k, h * k)
}

thread_local! {
    /// The small pictures by file name: a row is built again each time it comes in sight.
    static SMALL: RefCell<HashMap<String, gdk::Texture>> = RefCell::default();
}

/// The picture of a clip with its short side at least `side` pixels, made on another thread. None when its file is gone.
pub fn picture(clip: &Clip, side: u32, done: impl FnOnce(Option<gdk::Texture>) + 'static) {
    /// Past the longest list Settings allows it starts over.
    const MOST: usize = 256;
    let is_small = side == TILE as u32 * 2;
    if let Some(t) = SMALL.with(|s| s.borrow().get(&clip.image).cloned()).filter(|_| is_small) {
        return done(Some(t));
    }
    let (name, path) = (clip.image.clone(), clips::image_path(clip));
    glib::spawn_future_local(async move {
        let made = gio::spawn_blocking(move || {
            let i = image::open(&path).map_err(|e| eprintln!("capio: clipboard picture: {e}")).ok()?;
            let k = f64::from(side) / f64::from(i.width().min(i.height()).max(1));
            let to = |v: u32| (f64::from(v) * k).ceil() as u32;
            let i = if k < 1.0 { i.thumbnail_exact(to(i.width()), to(i.height())) } else { i }.to_rgba8();
            let (w, h) = i.dimensions();
            let bytes = glib::Bytes::from_owned(i.into_raw());
            let texture = gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, w as usize * 4);
            Some(texture.upcast::<gdk::Texture>())
        });
        let texture = made.await.ok().flatten();
        if let Some(t) = texture.as_ref().filter(|_| is_small) {
            SMALL.with(|s| {
                let mut s = s.borrow_mut();
                if s.len() >= MOST {
                    s.clear();
                }
                s.insert(name, t.clone());
            });
        }
        done(texture);
    });
}
