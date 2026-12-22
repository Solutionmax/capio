//! Mirrors `CameraStage` in Capio/SettingsRecording.swift: how you look in a video, the webcam in the corner of a small
//! screen with its shapes and sizes. The camera is only on while this can be seen, and never while a capture is being made.
use crate::capture::icons::rounded;
use crate::core::annotation::Rgba;
use crate::core::geometry::Size;
use crate::core::place::cam;
use crate::prefs;
use crate::record::webcam::{self, Frame};
use crate::ui::background;
use crate::ui::glyphs::{self, Glyph};
use crate::ui::scenery;
use crate::ui::settings_parts::{say, signs, when_gone};
use gst::prelude::*;
use gtk::accessible::Property;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const CSS: &str = r#"
.cam-stage { border-radius: 20px; box-shadow: 0 0 0 1px rgba(8,22,30,0.22); }
.cam-bubble { border: 3px solid white; background: linear-gradient(#4D6B78, #213845);
  box-shadow: 0 0 0 1px rgba(0,0,0,0.2), 0 5px 14px rgba(0,0,0,0.3);
  transition: min-width 360ms cubic-bezier(0.3, 1.4, 0.5, 1), min-height 360ms cubic-bezier(0.3, 1.4, 0.5, 1), border-radius 360ms ease-out; }
.cam-bubble > overlay, .cam-bubble picture { border-radius: inherit; }
.cam-bubble picture { opacity: 0; transition: opacity 260ms ease-out; }
.cam-bubble picture.live { opacity: 1; }
.cam-bubble picture.turned { transform: scaleX(-1); }
.capio-hud.cam-hud { border-radius: 22px; padding: 3px; }
.capio-hud.cam-hud button.capio-btn { min-width: 38px; min-height: 38px; border-radius: 19px; }
.capio-hud.cam-note { border-radius: 20px; padding: 0 16px; min-height: 40px; font-size: 14px; font-weight: 600; }
"#;

const HEIGHT: i32 = 216;
/// The three sizes as they are in this picture.
const SIZES: [f64; 3] = [84.0, 108.0, 132.0];
/// How often it looks if the camera should be on or off.
const LOOKS_EVERY: std::time::Duration = std::time::Duration::from_millis(500);
/// Looks before it tries again to find a camera: one may be plugged in meanwhile.
const LOOKS_BEFORE_RETRY: u32 = 6;
/// Looks before a camera that sends nothing says so.
const LOOKS_BEFORE_NOTE: u32 = 6;

/// The size of the bubble for every shape and size, as CSS classes; the change from one to another is an animation.
pub fn bubble_css() -> String {
    let all = cam::Shape::ALL.into_iter().flat_map(|s| (0..SIZES.len()).map(move |i| (s, i)));
    all.map(|(shape, i)| {
        let (b, radius) = cam::bubble(shape, SIZES[i], Size::new(2000.0, 2000.0));
        let name = shape.name();
        format!(".cam-bubble.{name}{i} {{ min-width: {}px; min-height: {}px; border-radius: {radius}px; }}\n", b.w - 6.0, b.h - 6.0)
    })
    .collect()
}

enum Camera {
    Off,
    /// Asked for; the number tells which time.
    Opening(u32),
    /// There is none, or it does not start.
    Missing,
    On(gst::Pipeline),
}

pub struct Stage {
    pub widget: gtk::Overlay,
    bubble: gtk::Box,
    picture: gtk::Picture,
    notice: gtk::Label,
    camera: RefCell<Camera>,
    asked: Cell<u32>,
    looks: Cell<u32>,
    has_picture: Cell<bool>,
}

impl Stage {
    pub fn new() -> Rc<Stage> {
        let widget = gtk::Overlay::builder().overflow(gtk::Overflow::Hidden).child(&screen()).build();
        widget.add_css_class("cam-stage");
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).overflow(gtk::Overflow::Hidden).build();
        let face = gtk::Overlay::builder().child(&nobody()).hexpand(true).vexpand(true).overflow(gtk::Overflow::Hidden).build();
        face.add_overlay(&picture);
        let bubble = gtk::Box::builder().halign(gtk::Align::End).valign(gtk::Align::End).margin_end(70).margin_bottom(14).build();
        bubble.set_accessible_role(gtk::AccessibleRole::Img);
        bubble.set_overflow(gtk::Overflow::Hidden);
        bubble.append(&face);
        // A little to the left: the largest bubble is on the right.
        let notice = gtk::Label::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).margin_end(150).visible(false).build();
        notice.add_css_class("capio-hud");
        notice.add_css_class("cam-note");
        let stage = Rc::new(Stage {
            widget,
            bubble,
            picture,
            notice,
            camera: RefCell::new(Camera::Off),
            asked: Cell::new(0),
            looks: Cell::new(0),
            has_picture: Cell::new(false),
        });
        stage.widget.add_overlay(&stage.bubble);
        stage.widget.add_overlay(&buttons(&stage));
        stage.widget.add_overlay(&stage.notice);
        stage.show_look();
        stage.say_state("");
        stage
    }

    /// Shape, size and mirror as they are in the settings.
    pub fn show_look(&self) {
        let p = prefs::get();
        let i = cam::SIZES.iter().position(|s| *s == cam::size(p.cam_size)).unwrap_or(1);
        self.bubble.set_css_classes(&["cam-bubble", &format!("{}{i}", cam::Shape::stored(&p.cam_shape).name())]);
        // The camera comes mirrored, so without the mirror it is turned back.
        if p.cam_mirror { self.picture.remove_css_class("turned") } else { self.picture.add_css_class("turned") }
    }

    /// Looks every now and then whether the camera should be on. `busy`: a capture needs it.
    pub fn follow(self: &Rc<Self>) {
        let is_seen = self.widget.is_mapped() && !is_out_of_sight(&self.widget) && !crate::record::is_recording() && !crate::capture::is_busy();
        self.looks.set(self.looks.get() + 1);
        if !is_seen {
            return self.stop();
        }
        let next = match &*self.camera.borrow() {
            Camera::Off => true,
            Camera::Missing => self.looks.get() >= LOOKS_BEFORE_RETRY,
            Camera::Opening(_) => false,
            Camera::On(_) => {
                if !self.has_picture.get() && self.looks.get() >= LOOKS_BEFORE_NOTE {
                    self.say_state("No picture from this camera");
                }
                false
            }
        };
        if next {
            self.start();
        }
    }

    /// Another camera was chosen.
    pub fn restart(self: &Rc<Self>) {
        self.stop();
        self.follow();
    }

    /// Lets go of the camera.
    pub fn stop(&self) {
        if let Camera::On(pipeline) = self.camera.replace(Camera::Off) {
            close(pipeline);
        }
        self.has_picture.set(false);
        self.picture.remove_css_class("live");
        self.say_state("");
    }

    /// Off the main thread: a camera takes its time to start.
    fn start(self: &Rc<Self>) {
        let turn = self.asked.get() + 1;
        self.asked.set(turn);
        self.looks.set(0);
        *self.camera.borrow_mut() = Camera::Opening(turn);
        let name = prefs::get().cam_device;
        let opened = background::spawn(move || webcam::open_chosen(&name));
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let found = opened.recv().await.unwrap_or(Err("This camera does not open"));
            let stage = me.upgrade().filter(|s| matches!(&*s.camera.borrow(), Camera::Opening(t) if *t == turn));
            match (stage, found) {
                (Some(s), Ok((pipeline, frames))) => {
                    s.looks.set(0);
                    *s.camera.borrow_mut() = Camera::On(pipeline);
                    s.say_state("");
                    show_frames(Rc::downgrade(&s), turn, frames);
                }
                (Some(s), Err(why)) => {
                    s.looks.set(0);
                    *s.camera.borrow_mut() = Camera::Missing;
                    s.say_state(why);
                }
                // The page went away while it started.
                (None, Ok((pipeline, _))) => close(pipeline),
                (None, Err(_)) => {}
            }
        });
    }

    fn say_state(&self, text: &str) {
        self.notice.set_text(text);
        self.notice.set_visible(!text.is_empty());
        let is_on = matches!(&*self.camera.borrow(), Camera::On(_));
        self.bubble.update_property(&[Property::Label(if is_on { "How you look in a video" } else { "The camera is off" })]);
    }
}

/// Off the main thread too: a camera with pictures GStreamer cannot read never lets go, and the window has to go on.
fn close(pipeline: gst::Pipeline) {
    background::spawn(move || {
        let _ = pipeline.set_state(gst::State::Null);
    });
}

fn show_frames(stage: std::rc::Weak<Stage>, turn: u32, frames: async_channel::Receiver<Frame>) {
    glib::spawn_future_local(async move {
        while let Ok((w, h, stride, bytes)) = frames.recv().await {
            let Some(s) = stage.upgrade().filter(|s| s.asked.get() == turn && matches!(&*s.camera.borrow(), Camera::On(_))) else { break };
            let texture = gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(bytes), stride);
            s.picture.set_paintable(Some(&texture));
            if !s.has_picture.replace(true) {
                s.picture.add_css_class("live");
                s.say_state("");
            }
        }
    });
}

/// Minimised, or all of it behind something else: GNOME tells.
pub fn is_out_of_sight(w: &impl IsA<gtk::Widget>) -> bool {
    w.root().and_downcast::<gtk::Window>().is_none_or(|w| w.is_suspended())
}

/// Keeps `stage` going while its page is there.
pub fn run(stage: &Rc<Stage>) {
    let me = Rc::downgrade(stage);
    glib::timeout_add_local(LOOKS_EVERY, move || {
        let Some(s) = me.upgrade() else { return glib::ControlFlow::Break };
        s.follow();
        glib::ControlFlow::Continue
    });
    let me = Rc::downgrade(stage);
    stage.widget.connect_unmap(move |_| {
        if let Some(s) = me.upgrade() {
            s.stop();
        }
    });
    let kept = stage.clone();
    when_gone(&stage.widget, move || drop(kept));
}

// ---- The buttons on the picture ----

fn buttons(stage: &Rc<Stage>) -> gtk::Box {
    let hud = gtk::Box::builder().spacing(2).halign(gtk::Align::Start).valign(gtk::Align::End).margin_start(12).margin_bottom(12).build();
    hud.add_css_class("capio-hud");
    hud.add_css_class("cam-hud");
    let options = cam::Shape::ALL.map(|s| (s, s.title().to_string()));
    let me = Rc::downgrade(stage);
    let shapes = signs("Shape", &options, &cam::Shape::stored(&prefs::get().cam_shape), shape_face, move |s| {
        prefs::set(|p| p.cam_shape = s.name().to_string());
        if let Some(stage) = me.upgrade() {
            stage.show_look();
        }
    });
    shapes.add_css_class("on-hud");
    hud.append(&shapes);
    let (less, more) = (step(Glyph::Less, "Smaller"), step(Glyph::More, "Bigger"));
    let show = {
        let (less, more) = (less.downgrade(), more.downgrade());
        Rc::new(move || {
            let size = cam::size(prefs::get().cam_size);
            for (b, bigger) in [(&less, false), (&more, true)] {
                if let Some(b) = b.upgrade() {
                    b.set_sensitive(cam::next(size, bigger) != size);
                }
            }
        })
    };
    show();
    for (b, bigger) in [(&less, false), (&more, true)] {
        let (me, show) = (Rc::downgrade(stage), show.clone());
        b.connect_clicked(move |_| {
            prefs::set(|p| p.cam_size = cam::next(cam::size(p.cam_size), bigger));
            show();
            if let Some(stage) = me.upgrade() {
                stage.show_look();
            }
        });
        hud.append(b);
    }
    hud
}

fn shape_face(title: &str) -> gtk::Widget {
    let glyph = match title {
        "Wide" => Glyph::Wide,
        "Tall" => Glyph::Tall,
        _ => Glyph::Circle,
    };
    glyphs::image(glyph, 20).upcast()
}

fn step(glyph: Glyph, title: &str) -> gtk::Button {
    let b = gtk::Button::builder().child(&glyphs::image(glyph, 20)).build();
    b.add_css_class("capio-btn");
    say(&b, title, title);
    b
}

// ---- What is drawn ----

/// Somebody, while there is no picture.
fn nobody() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().hexpand(true).vexpand(true).accessible_role(gtk::AccessibleRole::Presentation).build();
    area.set_draw_func(|_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        let size = h * 0.56;
        glyphs::draw(cr, Glyph::Person, (w - size) / 2.0, (h - size) / 2.0, size, Rgba::hex(0xFFFFFF).with_alpha(0.55));
    });
    area
}

/// Something to record: a landscape with a page on it that has a picture, a name and a price.
fn screen() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().height_request(HEIGHT).hexpand(true).accessible_role(gtk::AccessibleRole::Presentation).build();
    area.set_draw_func(|_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        scenery::draw(cr, w, h, 1.5, (0.4, 0.4));
        draw_page(cr, (w * 0.09).round(), (h * 0.13).round(), (w * 0.82).round(), h * 0.94);
    });
    area
}

fn draw_page(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64) {
    let ink = Rgba::hex(0x12333B);
    let bar = |x: f64, y: f64, w: f64, h: f64, alpha: f64| {
        rounded(cr, x, y, w, h, h / 2.0);
        cr.set_source_rgba(ink.r, ink.g, ink.b, alpha);
        let _ = cr.fill();
    };
    for i in 0..16 {
        let out = f64::from(i) * 1.6;
        rounded(cr, x - out, y - out + 9.0, w + 2.0 * out, h + 2.0 * out, 14.0 + out);
        cr.set_source_rgba(0.0, 0.05, 0.08, 0.002 * f64::from(17 - i));
        let _ = cr.fill();
    }
    let paper = cairo::LinearGradient::new(x, y, x + w, y + h);
    paper.add_color_stop_rgb(0.0, 0.95, 0.98, 0.97);
    paper.add_color_stop_rgb(1.0, 0.78, 0.88, 0.87);
    rounded(cr, x, y, w, h, 14.0);
    let _ = cr.set_source(&paper);
    let _ = cr.fill();
    let _ = cr.save();
    rounded(cr, x + 24.0, y + 24.0, 218.0, 142.0, 14.0);
    cr.clip();
    cr.translate(x + 24.0, y + 24.0);
    scenery::draw(cr, 218.0, 142.0, 1.7, (0.7, 0.45));
    let _ = cr.restore();
    let (left, top) = (x + 24.0 + 218.0 + 26.0, y + 24.0 + 8.0);
    bar(left, top, 118.0, 15.0, 1.0);
    for (i, wide) in [164.0, 148.0, 86.0].into_iter().enumerate() {
        bar(left, top + 26.0 + 18.0 * i as f64, wide, 7.0, 0.24);
    }
    bar(left, top + 86.0, 84.0, 28.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_and_size_has_a_class() {
        let css = bubble_css();
        assert!(css.contains(".cam-bubble.circle1 { min-width: 102px; min-height: 102px; border-radius: 54px; }"), "{css}");
        assert!(css.contains(".cam-bubble.soft2 { min-width: 181px;") && css.contains(".cam-bubble.tall0 {"));
        assert_eq!(css.lines().count(), 9);
    }
}
