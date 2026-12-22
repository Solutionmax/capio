//! Mirrors Capio/CameraBubble.swift: the webcam in a corner of the recorded area; it is in the video. You drag or throw it
//! to another corner. With the pointer on it a strip of buttons shows. It lies over what it is in (the overlay, or the
//! window of a recording) and only takes the mouse where there is something of it.
use super::webcam::Camera;
use crate::capture::canvas_drawing::graphene;
use crate::capture::glass::{self, Glyph, PickRow, animate};
use crate::capture::icons::Icon;
use crate::core::geometry::{Point, Rect, Size};
use crate::core::place::cam;
use crate::core::spring::SpringRect;
use crate::prefs;
use crate::ui::style::{self, moves};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const CSS: &str = r#"
.capio-hud.cam-strip { padding: 5px; border-radius: 22px; opacity: 0; transition: opacity 160ms ease-out; }
.capio-hud.cam-strip.shown { opacity: 1; }
.cam-strip button.capio-btn { min-width: 34px; min-height: 34px; border-radius: 17px; }
.cam-strip button.capio-btn.picked { background: none; }
.cam-strip button.capio-btn.soft-on { background-color: rgba(255,255,255,0.12); }
.capio-cam { color: white; font-size: 11px; font-weight: 600; }
"#;
const STRIP_HEIGHT: f64 = 44.0;
/// Between the bubble and the strip, and between the strip and the sides of the screen.
const STRIP_GAP: f64 = 10.0;
/// Moving from the bubble to the strip must not lose it.
const LINGER: Duration = Duration::from_millis(280);
/// The voice ring is at most this wide.
const LOUDEST: f64 = 9.0;

type Run = Rc<dyn Fn()>;

mod imp {
    use super::*;

    pub struct Bubble {
        pub camera: OnceCell<Rc<Camera>>,
        /// The recorded area, and the screen it is on.
        pub area: Cell<Rect>,
        pub bounds: Cell<Rect>,
        pub corner: Cell<cam::Corner>,
        pub place: Cell<SpringRect>,
        /// Where in the bubble it is held, and the last places of the pointer for the speed it is let go with.
        pub hold: Cell<Option<Point>>,
        pub trail: RefCell<Vec<(Instant, Point)>>,
        pub voice: Cell<f64>,
        pub is_aside: Cell<bool>,
        pub is_over: Cell<bool>,
        pub strip: OnceCell<Strip>,
        pub strip_at: Cell<Point>,
        pub has_strip: Cell<bool>,
        pub runs: Cell<bool>,
        pub on_close: RefCell<Option<Run>>,
        pub on_frames: RefCell<Option<Run>>,
    }

    impl Default for Bubble {
        fn default() -> Bubble {
            Bubble {
                camera: OnceCell::new(),
                area: Cell::default(),
                bounds: Cell::default(),
                corner: Cell::new(cam::START),
                place: Cell::new(SpringRect::new(Rect::default(), 0.0)),
                hold: Cell::new(None),
                trail: RefCell::default(),
                voice: Cell::new(0.0),
                is_aside: Cell::new(false),
                is_over: Cell::new(false),
                strip: OnceCell::new(),
                strip_at: Cell::default(),
                has_strip: Cell::new(true),
                runs: Cell::new(false),
                on_close: RefCell::default(),
                on_frames: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Bubble {
        const NAME: &'static str = "CapioBubble";
        type Type = super::Bubble;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Bubble {
        fn dispose(&self) {
            if let Some(s) = self.strip.get() {
                s.widget.unparent();
            }
        }
    }

    impl WidgetImpl for Bubble {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        fn contains(&self, x: f64, y: f64) -> bool {
            !self.is_aside.get() && self.place.get().rect().contains(Point::new(x, y))
        }

        fn size_allocate(&self, _: i32, _: i32, _: i32) {
            let Some(strip) = self.strip.get() else { return };
            let (_, natural) = strip.widget.preferred_size();
            let at = self.strip_at.get();
            let to = gsk::Transform::new().translate(&graphene::Point::new(at.x as f32, at.y as f32));
            strip.widget.allocate(natural.width(), natural.height(), -1, Some(to));
        }

        fn snapshot(&self, s: &gtk::Snapshot) {
            if self.is_aside.get() {
                return;
            }
            self.obj().draw(s);
            if let Some(strip) = self.strip.get() {
                self.obj().snapshot_child(&strip.widget, s);
            }
        }
    }
}

glib::wrapper! {
    pub struct Bubble(ObjectSubclass<imp::Bubble>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

fn shape() -> cam::Shape {
    cam::Shape::stored(&prefs::get().cam_shape)
}

impl Bubble {
    /// In its corner of `area`, as large and in the shape it had last time.
    pub fn new(camera: Rc<Camera>, area: Rect, bounds: Rect) -> Bubble {
        super::windows::load_css(CSS);
        glass::load();
        let b: Bubble = glib::Object::new();
        b.add_css_class("capio-cam");
        b.update_property(&[gtk::accessible::Property::Label("Webcam, drag it to another corner")]);
        camera.watch(&b);
        let imp = b.imp();
        let _ = imp.camera.set(camera);
        imp.area.set(area);
        imp.bounds.set(bounds);
        let strip = Strip::new(&b);
        strip.widget.set_parent(&b);
        let _ = imp.strip.set(strip);
        b.go_home((0.0, 0.0), false);
        b.connect_mouse();
        b
    }

    /// The same camera in the same corner, for the window that takes over.
    pub fn twin(&self) -> Bubble {
        let imp = self.imp();
        let b = Bubble::new(self.camera(), imp.area.get(), imp.bounds.get());
        b.imp().corner.set(imp.corner.get());
        b.imp().place.set(imp.place.get());
        b.go_home((0.0, 0.0), true);
        b
    }

    pub fn camera(&self) -> Rc<Camera> {
        self.imp().camera.get().expect("set in new").clone()
    }

    /// How large it is, and how round its corners are.
    pub fn size(&self) -> (Size, f64) {
        let place = self.imp().place.get();
        (place.rect().size(), place.corner())
    }

    /// The cross on the strip.
    pub fn on_close(&self, f: impl Fn() + 'static) {
        *self.imp().on_close.borrow_mut() = Some(Rc::new(f));
    }

    /// Runs after every move, for a window that only takes clicks where there is something.
    pub fn on_frames(&self, f: impl Fn() + 'static) {
        *self.imp().on_frames.borrow_mut() = Some(Rc::new(f));
    }

    /// Where it takes the mouse now.
    pub fn frames(&self) -> Vec<Rect> {
        let imp = self.imp();
        let mut all = vec![imp.place.get().rect()];
        if let Some(s) = imp.strip.get().filter(|s| s.is_shown()) {
            let size = s.widget.preferred_size().1;
            let at = imp.strip_at.get();
            all.push(Rect::new(at.x, at.y, size.width().into(), size.height().into()));
        }
        all
    }

    /// The strip would be in the video: while it records there is none.
    pub fn set_has_strip(&self, on: bool) {
        self.imp().has_strip.set(on);
        self.look();
    }

    /// The area moved or changed size: the bubble goes along at once.
    pub fn follow(&self, area: Rect) {
        if self.imp().area.replace(area) != area {
            self.go_home((0.0, 0.0), false);
        }
    }

    /// Out of sight while a new area is being drawn; the camera stays on.
    pub fn step_aside(&self, on: bool) {
        if self.imp().is_aside.replace(on) != on {
            self.queue_draw();
        }
    }

    /// The ring around the bubble grows with how loud the microphone is.
    pub fn hear(&self, level: f32) {
        let imp = self.imp();
        let to = f64::from(level.clamp(0.0, 1.0)) * LOUDEST;
        // The levels come ten times a second; this is called three times as often.
        let next = imp.voice.get() + (to - imp.voice.get()) * 0.45;
        if (imp.voice.replace(next) - next).abs() > 0.05 {
            self.queue_draw();
        }
    }

    // MARK: shape, size, place

    fn change(&self, shape: Option<cam::Shape>, size: Option<f64>) {
        prefs::set(|p| {
            if let Some(s) = shape {
                p.cam_shape = s.name().to_string();
            }
            if let Some(s) = size {
                p.cam_size = s;
            }
        });
        self.go_home((0.0, 0.0), true);
        self.imp().strip.get().inspect(|s| s.show_choices());
    }

    /// To its corner, with the speed it has.
    fn go_home(&self, speed: (f64, f64), glides: bool) {
        let imp = self.imp();
        let area = imp.area.get();
        let (size, radius) = cam::bubble(shape(), cam::size(prefs::get().cam_size), area.size());
        let to = cam::frame(size, &area, imp.corner.get());
        if !glides || !moves() {
            imp.place.set(SpringRect::new(to, radius));
            self.moved();
            return;
        }
        imp.place.set(imp.place.get().going(to, radius, 0.42, 0.7, 0.0, speed));
        if imp.runs.replace(true) {
            return;
        }
        let me = self.downgrade();
        animate(self, move |dt| {
            let Some(b) = me.upgrade() else { return true };
            let imp = b.imp();
            if imp.hold.get().is_none() {
                imp.place.set(imp.place.get().stepped(dt));
                b.moved();
            }
            let rests = imp.hold.get().is_some() || imp.place.get().is_at_rest();
            imp.runs.set(!rests);
            rests
        });
    }

    fn moved(&self) {
        self.queue_allocate();
        self.queue_draw();
        let told = self.imp().on_frames.borrow().clone();
        if let Some(f) = told {
            f();
        }
    }

    // MARK: mouse

    fn connect_mouse(&self) {
        let drag = gtk::GestureDrag::new();
        let me = self.downgrade();
        drag.connect_drag_begin(move |g, x, y| {
            let Some(b) = me.upgrade() else { return };
            let r = b.imp().place.get().rect();
            if !r.contains(Point::new(x, y)) {
                g.set_state(gtk::EventSequenceState::Denied); // a button of the strip
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            b.imp().hold.set(Some(Point::new(x - r.x, y - r.y)));
            *b.imp().trail.borrow_mut() = vec![(Instant::now(), Point::new(x, y))];
            b.set_cursor_from_name(Some("grabbing"));
            b.look();
        });
        let me = self.downgrade();
        drag.connect_drag_update(move |g, dx, dy| {
            let (Some(b), Some((x, y))) = (me.upgrade(), g.start_point()) else { return };
            b.dragged(Point::new(x + dx, y + dy));
        });
        let me = self.downgrade();
        drag.connect_drag_end(move |_, _, _| {
            if let Some(b) = me.upgrade() {
                b.let_go();
            }
        });
        self.add_controller(drag);
        let motion = gtk::EventControllerMotion::new();
        for on in [true, false] {
            let me = self.downgrade();
            let went = move || {
                let Some(b) = me.upgrade() else { return };
                b.imp().is_over.set(on);
                if on {
                    b.look();
                    return;
                }
                let me = b.downgrade();
                glib::timeout_add_local_once(LINGER, move || {
                    if let Some(b) = me.upgrade() {
                        b.look();
                    }
                });
            };
            if on {
                motion.connect_enter(move |_, _, _| went());
            } else {
                motion.connect_leave(move |_| went());
            }
        }
        self.add_controller(motion);
    }

    fn dragged(&self, p: Point) {
        let imp = self.imp();
        let Some(hold) = imp.hold.get() else { return };
        let mut trail = imp.trail.borrow_mut();
        trail.push((Instant::now(), p));
        let old = trail.len().saturating_sub(5);
        trail.drain(..old);
        drop(trail);
        let now = imp.place.get();
        let r = now.rect();
        let to = cam::clamp(&Rect::new(p.x - hold.x, p.y - hold.y, r.w, r.h), &imp.area.get());
        imp.place.set(SpringRect::new(to, now.corner()));
        self.moved();
    }

    /// It slides on to the corner it was thrown at.
    fn let_go(&self) {
        let imp = self.imp();
        if imp.hold.take().is_none() {
            return;
        }
        self.set_cursor(None);
        let trail = imp.trail.take();
        let speed = trail.first().zip(trail.last()).map_or((0.0, 0.0), |(first, last)| speed(*first, (Instant::now(), last.1)));
        imp.corner.set(cam::corner(&imp.place.get().rect(), speed, &imp.area.get()));
        self.go_home(speed, true);
        let me = self.downgrade();
        glib::timeout_add_local_once(LINGER, move || {
            if let Some(b) = me.upgrade() {
                b.look();
            }
        });
    }

    /// The strip shows with the pointer on the bubble or on the strip.
    fn look(&self) {
        let imp = self.imp();
        let Some(strip) = imp.strip.get() else { return };
        let on = imp.is_over.get() && imp.has_strip.get() && imp.hold.get().is_none() && !imp.is_aside.get();
        if on == strip.is_shown() {
            return;
        }
        if on {
            strip.show_choices();
            let width = f64::from(strip.widget.preferred_size().1.width());
            imp.strip_at.set(strip_place(&imp.place.get().target(), width, &imp.bounds.get()));
        }
        strip.show(on);
        self.moved();
    }

    fn draw(&self, s: &gtk::Snapshot) {
        let imp = self.imp();
        let Some(camera) = imp.camera.get() else { return };
        let (r, corner) = (imp.place.get().rect(), imp.place.get().corner());
        let round = |r: &Rect, radius: f64| gsk::RoundedRect::from_rect(graphene(r), radius.min(r.w / 2.0).min(r.h / 2.0) as f32);
        let ring = |s: &gtk::Snapshot, r: &Rect, radius: f64, width: f64, c: gdk::RGBA| {
            s.append_border(&round(r, radius), &[width as f32; 4], &[c; 4]);
        };
        // One less than a full circle: GTK draws dark hairlines at its four ends otherwise.
        let soft = corner.min(r.w.min(r.h) / 2.0 - 1.0);
        s.append_outset_shadow(&round(&r, soft), &gdk::RGBA::new(0.0, 0.0, 0.0, 0.4), 0.0, 4.0, 0.0, 14.0);
        let voice = imp.voice.get();
        if voice > 0.2 {
            let lit = style::accent().shades().lit;
            let lit = gdk::RGBA::new(lit.r as f32, lit.g as f32, lit.b as f32, 0.8);
            ring(s, &r.inset(-voice, -voice), corner + voice, voice + 1.0, lit);
        }
        camera.draw(s, &r, corner.min(r.w / 2.0).min(r.h / 2.0));
        ring(s, &r, corner, 3.0, gdk::RGBA::WHITE);
        if camera.is_silent() {
            let words = self.create_pango_layout(Some("No picture from this camera"));
            let width = (r.w - 28.0).max(40.0);
            words.set_width((width * f64::from(gtk::pango::SCALE)) as i32);
            words.set_alignment(gtk::pango::Alignment::Center);
            let top = r.mid_y() - f64::from(words.pixel_size().1) / 2.0;
            s.save();
            s.translate(&graphene::Point::new((r.mid_x() - width / 2.0) as f32, top as f32));
            s.append_layout(&words, &gdk::RGBA::WHITE);
            s.restore();
        }
    }
}

/// Points a second between two moments.
fn speed(first: (Instant, Point), last: (Instant, Point)) -> (f64, f64) {
    let dt = last.0.duration_since(first.0).as_secs_f64().max(0.016);
    ((last.1.x - first.1.x) / dt, (last.1.y - first.1.y) / dt)
}

/// Above the bubble, below it without room, never off the screen.
fn strip_place(b: &Rect, width: f64, bounds: &Rect) -> Point {
    let above = b.y - STRIP_GAP - STRIP_HEIGHT;
    let x = (b.mid_x() - width / 2.0).min(bounds.max_x() - width - STRIP_GAP).max(bounds.x + STRIP_GAP);
    Point::new(x.round(), if above >= bounds.y + STRIP_GAP { above } else { b.max_y() + STRIP_GAP }.round())
}

/// The buttons that belong to the bubble.
pub struct Strip {
    widget: gtk::Box,
    row: PickRow,
    shapes: Vec<(cam::Shape, gtk::Button)>,
    smaller: gtk::Button,
    bigger: gtk::Button,
    mirror: gtk::Button,
}

impl Strip {
    fn new(bubble: &Bubble) -> Strip {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        for class in ["capio-hud", "cam-strip"] {
            widget.add_css_class(class);
        }
        widget.set_can_target(false);
        let button = |icon: Icon, tip: &str, run: Box<dyn Fn(&Bubble)>| {
            let b = glass::button(&Glyph::new(icon, 18.0).area, tip);
            b.set_focusable(false);
            let me = bubble.downgrade();
            b.connect_clicked(move |_| {
                if let Some(bubble) = me.upgrade() {
                    run(&bubble);
                }
            });
            b
        };
        let row = PickRow::new(2, "patch-light");
        let shapes = cam::Shape::ALL.map(|s| {
            let icon = match s {
                cam::Shape::Circle => Icon::Circle,
                cam::Shape::Soft => Icon::Soft,
                cam::Shape::Tall => Icon::Tall,
            };
            let b = button(icon, s.title(), Box::new(move |b| b.change(Some(s), None)));
            row.append(&b);
            (s, b)
        });
        let step = |bigger: bool| {
            let run = move |b: &Bubble| b.change(None, Some(cam::next(cam::size(prefs::get().cam_size), bigger)));
            if bigger { button(Icon::More, "Bigger", Box::new(run)) } else { button(Icon::Less, "Smaller", Box::new(run)) }
        };
        let (smaller, bigger) = (step(false), step(true));
        let mirror = button(
            Icon::Mirror,
            "Mirror",
            Box::new(|b| {
                prefs::set(|p| p.cam_mirror = !p.cam_mirror);
                b.imp().strip.get().inspect(|s| s.show_choices());
                b.queue_draw();
            }),
        );
        let off = button(
            Icon::Close,
            "Turn camera off",
            Box::new(|b| {
                let close = b.imp().on_close.borrow().clone();
                if let Some(f) = close {
                    f();
                }
            }),
        );
        widget.append(&row.widget);
        [&smaller, &bigger, &mirror, &off].iter().for_each(|b| widget.append(*b));
        Strip { widget, row, shapes: shapes.into(), smaller, bigger, mirror }
    }

    fn is_shown(&self) -> bool {
        self.widget.has_css_class("shown")
    }

    fn show(&self, on: bool) {
        self.widget.set_can_target(on);
        if on {
            self.widget.add_css_class("shown");
        } else {
            self.widget.remove_css_class("shown");
        }
    }

    fn show_choices(&self) {
        let (p, now) = (prefs::get(), shape());
        for (s, b) in &self.shapes {
            crate::capture::tools::show_picked(b, *s == now);
            if *s == now {
                self.row.pick(Some(b.upcast_ref()));
            }
        }
        let size = cam::size(p.cam_size);
        self.smaller.set_sensitive(cam::next(size, false) != size);
        self.bigger.set_sensitive(cam::next(size, true) != size);
        if p.cam_mirror {
            self.mirror.add_css_class("soft-on");
        } else {
            self.mirror.remove_css_class("soft-on");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_goes_above_the_bubble_and_stays_on_the_screen() {
        let screen = Rect::new(0.0, 0.0, 1280.0, 800.0);
        assert_eq!(strip_place(&Rect::new(600.0, 400.0, 164.0, 164.0), 260.0, &screen), Point::new(552.0, 346.0));
        assert_eq!(strip_place(&Rect::new(1100.0, 20.0, 164.0, 164.0), 260.0, &screen), Point::new(1010.0, 194.0));
    }

    #[test]
    fn a_throw_has_a_speed() {
        let start = Instant::now();
        let at = |ms: u64, x: f64| (start + Duration::from_millis(ms), Point::new(x, 0.0));
        assert_eq!(speed(at(0, 0.0), at(100, 50.0)), (500.0, 0.0));
        assert_eq!(speed(at(0, 0.0), at(0, 0.0)), (0.0, 0.0));
    }
}
