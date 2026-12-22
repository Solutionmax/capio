//! Mirrors Capio/Glass.swift and Motion.swift: the small parts every group of glass is made of. Glyphs, buttons, the
//! patch that slides to the picked button, and a widget that can be moved, scaled and faded without a new layout.
//! The colours and the glass itself are classes of `ui::style`.
use super::icons::{self, Icon};
use crate::core::annotation::Rgba;
use crate::core::spring::Spring;
use crate::ui::style::moves;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CSS: &str = r#"
.capio-hud .patch-accent { color: @accent; }
.capio-hud .patch-light { color: rgba(255,255,255,0.24); }
@keyframes capio-melt { from { opacity: 0; transform: translateY(8px); } }
@keyframes capio-melt-again { from { opacity: 0; transform: translateY(8px); } }
.capio-hud .melt { animation: capio-melt 300ms cubic-bezier(0.2, 1.2, 0.4, 1) backwards; }
.capio-hud .melt.again { animation-name: capio-melt-again; }
.capio-hud .melt.m0 { animation-delay: 40ms; }
.capio-hud .melt.m1 { animation-delay: 62ms; }
.capio-hud .melt.m2 { animation-delay: 84ms; }
.capio-hud .melt.m3 { animation-delay: 106ms; }
.capio-hud .melt.m4 { animation-delay: 128ms; }
.capio-hud .melt.m5 { animation-delay: 150ms; }
.capio-hud .melt.m6 { animation-delay: 172ms; }
.capio-hud .melt.m7 { animation-delay: 194ms; }
.capio-hud .melt.m8 { animation-delay: 216ms; }
"#;

thread_local! {
    static LOADED: Cell<bool> = const { Cell::new(false) };
}

pub fn load() {
    if !LOADED.with(|l| l.replace(true)) {
        crate::ui::style::add(CSS);
    }
}

/// The parts of a group appear one after the other, every time the group comes. (GTK only starts an animation when the
/// name of it changes.)
pub fn melt(w: &impl IsA<gtk::Widget>, index: usize) {
    w.add_css_class("melt");
    w.connect_map(|w| if w.has_css_class("again") { w.remove_css_class("again") } else { w.add_css_class("again") });
    w.add_css_class(&format!("m{}", index.min(8)));
}

/// The tool tip, and the same words without the key ("Colour  C") for a screen reader.
pub fn tip(w: &impl IsA<gtk::Widget>, text: &str) {
    w.set_tooltip_text(Some(text));
    let label = text.split("  ").next().unwrap_or(text);
    w.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(label)]);
}

pub fn color_of(w: &impl IsA<gtk::Widget>) -> Rgba {
    let c = w.color();
    Rgba::new(c.red().into(), c.green().into(), c.blue().into(), c.alpha().into())
}

/// A glyph in the colour of the text around it, with a slash through it when it is off.
#[derive(Clone)]
pub struct Glyph {
    pub area: gtk::DrawingArea,
    state: Rc<Cell<(Icon, bool)>>,
}

impl Glyph {
    pub fn new(icon: Icon, size: f64) -> Glyph {
        let area = gtk::DrawingArea::new();
        area.set_size_request(size as i32, size as i32);
        area.set_halign(gtk::Align::Center);
        area.set_valign(gtk::Align::Center);
        area.set_can_target(false);
        let state = Rc::new(Cell::new((icon, false)));
        let st = state.clone();
        area.set_draw_func(move |a, cr, _, _| {
            let ((icon, off), color) = (st.get(), color_of(a));
            icons::draw(cr, icon, 0.0, 0.0, size, color);
            if off {
                icons::draw_slash(cr, 0.0, 0.0, size, color);
            }
        });
        Glyph { area, state }
    }

    pub fn set(&self, icon: Icon, off: bool) {
        if self.state.replace((icon, off)) != (icon, off) {
            self.area.queue_draw();
        }
    }
}

/// A button on glass around `child`. The keyboard stays with the window, a click does not take it.
pub fn button(child: &impl IsA<gtk::Widget>, text: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("capio-btn");
    b.set_child(Some(child));
    b.set_focus_on_click(false);
    tip(&b, text);
    b
}

/// Runs `step` for every frame of `w` with the seconds since the frame before, until it returns true. Without movement
/// (the user asked Ubuntu for less) it goes to the end at once.
pub fn animate(w: &impl IsA<gtk::Widget>, step: impl Fn(f64) -> bool + 'static) {
    if !moves() {
        // Twice: the first step arrives, the second one sees that it is there.
        let _ = step(60.0) || step(60.0);
        return;
    }
    let last = Cell::new(None::<i64>);
    w.add_tick_callback(move |_, clock| {
        let now = clock.frame_time();
        // A frame that came late must not make a spring jump.
        let dt = last.replace(Some(now)).map_or(1.0 / 60.0, |t| ((now - t) as f64 / 1e6).min(0.05));
        if step(dt) { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
}

/// Buttons in a row with a patch behind the picked one, which slides to the next: the front edge leads, the back edge
/// follows, so it stretches on the way.
#[derive(Clone)]
pub struct PickRow {
    pub widget: gtk::Overlay,
    row: gtk::Box,
    patch: gtk::DrawingArea,
    state: Rc<Patch>,
}

struct Patch {
    picked: RefCell<Option<gtk::Widget>>,
    left: Cell<Spring>,
    right: Cell<Spring>,
    /// Its size when it comes from nothing.
    grown: Cell<Spring>,
    runs: Cell<bool>,
}

impl PickRow {
    /// `class`: "patch-accent" or "patch-light".
    pub fn new(spacing: i32, class: &str) -> PickRow {
        let (widget, row) = (gtk::Overlay::new(), gtk::Box::new(gtk::Orientation::Horizontal, spacing));
        let patch = gtk::DrawingArea::new();
        patch.add_css_class(class);
        patch.set_can_target(false);
        widget.set_child(Some(&patch));
        widget.add_overlay(&row);
        widget.set_measure_overlay(&row, true);
        let state = Rc::new(Patch {
            picked: RefCell::new(None),
            left: Cell::new(Spring::new(0.0)),
            right: Cell::new(Spring::new(0.0)),
            grown: Cell::new(Spring::new(1.0)),
            runs: Cell::new(false),
        });
        let st = state.clone();
        patch.set_draw_func(move |a, cr, _, _| st.draw(a, cr));
        PickRow { widget, row, patch, state }
    }

    pub fn append(&self, w: &impl IsA<gtk::Widget>) {
        self.row.append(w);
    }

    /// All as wide, over the whole width.
    pub fn spread(&self) {
        self.row.set_homogeneous(true);
    }

    pub fn pick(&self, w: Option<&gtk::Widget>) {
        let before = self.state.picked.replace(w.cloned());
        if before.as_ref() == w {
            return;
        }
        let place = |w: &gtk::Widget| w.compute_bounds(&self.patch).map(|b| (f64::from(b.x()), f64::from(b.x() + b.width())));
        let s = &self.state;
        if let (Some(from), Some(to)) = (before.as_ref().and_then(place), w.and_then(place)) {
            // What is on its way goes on from where it is.
            let (l, r) = if s.runs.get() { (s.left.get(), s.right.get()) } else { (Spring::new(from.0), Spring::new(from.1)) };
            let (front, back) = (0.22, 0.36);
            let (lt, rt) = if to.0 > from.0 { (back, front) } else { (front, back) };
            s.left.set(l.going(to.0, lt, 0.82, 0.0));
            s.right.set(r.going(to.1, rt, 0.82, 0.0));
        } else if w.is_some() {
            s.grown.set(Spring::new(60.0).going(100.0, 0.24, 0.6, 0.0));
        }
        self.patch.queue_draw();
        if s.runs.replace(true) {
            return;
        }
        let (st, patch) = (s.clone(), self.patch.clone());
        animate(&self.patch, move |dt| {
            for c in [&st.left, &st.right, &st.grown] {
                c.set(c.get().stepped(dt));
            }
            patch.queue_draw();
            let done = [&st.left, &st.right, &st.grown].iter().all(|c| c.get().is_at_rest());
            st.runs.set(!done);
            done
        });
    }
}

impl Patch {
    fn draw(&self, area: &gtk::DrawingArea, cr: &gtk::cairo::Context) {
        let Some(b) = self.picked.borrow().as_ref().and_then(|w| w.compute_bounds(area)) else { return };
        let (y, h) = (f64::from(b.y()), f64::from(b.height()));
        let slides = !self.left.get().is_at_rest() || !self.right.get().is_at_rest();
        let (l, r) =
            if slides { (self.left.get().value, self.right.get().value) } else { (f64::from(b.x()), f64::from(b.x() + b.width())) };
        let small = (1.0 - self.grown.get().value / 100.0) / 2.0;
        let (dx, dy) = ((r - l) * small, h * small);
        let (w, h) = ((r - l - 2.0 * dx).max(1.0), h - 2.0 * dy);
        icons::rounded(cr, l + dx, y + dy, w, h, h / 2.0);
        let c = color_of(area);
        cr.set_source_rgba(c.r, c.g, c.b, c.a);
        let _ = cr.fill();
    }
}

/// How a `Moved` widget is drawn: moved by `x` and `y`, scaled around `origin` (in its own points) and faded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub origin: (f64, f64),
    pub opacity: f64,
}

impl Default for Look {
    fn default() -> Look {
        Look { x: 0.0, y: 0.0, scale: 1.0, origin: (0.0, 0.0), opacity: 1.0 }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Moved {
        pub look: Cell<Look>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Moved {
        const NAME: &'static str = "CapioMoved";
        type Type = super::Moved;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for Moved {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Moved {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (look, widget) = (self.look.get(), self.obj());
            let Some(child) = widget.first_child() else { return };
            if look.opacity <= 0.0 {
                return;
            }
            let (ox, oy) = look.origin;
            snapshot.save();
            snapshot.push_opacity(look.opacity.min(1.0));
            snapshot.translate(&graphene::Point::new((look.x + ox) as f32, (look.y + oy) as f32));
            snapshot.scale(look.scale as f32, look.scale as f32);
            snapshot.translate(&graphene::Point::new(-ox as f32, -oy as f32));
            widget.snapshot_child(&child, snapshot);
            snapshot.pop();
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    /// One child that can be drawn elsewhere, smaller or fainter than it is laid out. For things that come and go.
    pub struct Moved(ObjectSubclass<imp::Moved>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Moved {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Moved {
        let m: Moved = glib::Object::new();
        child.set_parent(&m);
        m
    }

    pub fn look(&self) -> Look {
        self.imp().look.get()
    }

    pub fn set_look(&self, look: Look) {
        if self.imp().look.replace(look) != look {
            self.queue_draw();
        }
    }
}
