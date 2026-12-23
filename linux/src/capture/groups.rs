//! The moving half of Capio/BarView.swift: up to four groups of glass next to each other. A group that comes splits off
//! from the middle, one that goes melts back into it, and one that shows something else takes its new width while the old
//! buttons fade. It fills what it is in, but only its groups take clicks; what lies between them belongs to what is under it.
use crate::core::geometry::Rect;
use crate::core::place::bar;
use crate::core::spring::Spring;
use crate::ui::style::moves;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene, gsk};
use std::cell::{Cell, RefCell};

/// The places in the bar, from left to right.
pub const LEFT: usize = 0;
pub const MIDDLE: usize = 1;
/// The timer, beside the big button.
pub const BESIDE: usize = 2;
pub const RIGHT: usize = 3;

/// What a group shows: `key` says whether it is the same as before.
pub struct Content {
    pub key: &'static str,
    pub widget: gtk::Widget,
    /// The big button has a colour of its own, everything else lies on smoked glass.
    pub is_glass: bool,
}

struct Slot {
    place: usize,
    key: &'static str,
    pod: Pod,
    mid: Spring,
    width: Spring,
    /// From 0 (in the middle of the bar) to 100 (in its place).
    open: Spring,
    goes: bool,
}

impl Slot {
    fn step(&mut self, dt: f64) {
        self.mid = self.mid.stepped(dt);
        self.width = self.width.stepped(dt);
        self.open = self.open.stepped(dt);
    }

    fn rests(&self) -> bool {
        self.mid.is_at_rest() && self.width.is_at_rest() && self.open.is_at_rest()
    }
}

/// What the bar belongs to: a selection, and the screen it has to stay on.
type Around = (Rect, Rect);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Groups {
        pub(super) slots: RefCell<Vec<Slot>>,
        /// None: in the middle of the widget itself.
        pub around: Cell<Option<Around>>,
        /// The middle and the top of the bar.
        pub at: Cell<Option<(Spring, Spring)>>,
        pub runs: Cell<bool>,
        /// The next thing it shows is there at once.
        pub jumps: Cell<bool>,
        pub on_frames: RefCell<Option<Box<dyn Fn()>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Groups {
        const NAME: &'static str = "CapioGroups";
        type Type = super::Groups;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Groups {
        fn dispose(&self) {
            self.slots.borrow_mut().drain(..).for_each(|s| s.pod.unparent());
        }
    }

    impl WidgetImpl for Groups {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        /// The room between the groups is not the bar.
        fn contains(&self, _: f64, _: f64) -> bool {
            false
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            self.obj().aim(width, height);
            self.obj().put();
        }
    }

    #[derive(Default)]
    pub struct Pod {
        pub content: RefCell<Option<gtk::Widget>>,
        /// What it showed before, on its way out.
        pub old: RefCell<Option<gtk::Widget>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Pod {
        const NAME: &'static str = "CapioPod";
        type Type = super::Pod;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Pod {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Pod {
        /// As wide as what it shows, but it may be given less: on its way to a new width.
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let natural = self.content.borrow().as_ref().map_or(0, |c| c.measure(orientation, -1).1);
            (0, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let glass = self.obj().has_css_class("capio-pod");
            for child in [&self.content, &self.old].iter().filter_map(|c| c.borrow().clone()) {
                let natural = child.measure(gtk::Orientation::Horizontal, -1).1;
                // The big button is as wide as its group, buttons on glass stay as they are and the glass cuts them off.
                let w = if glass { natural } else { width.max(natural) };
                let x = (width - w) / 2;
                child.allocate(w, height, -1, Some(gsk::Transform::new().translate(&graphene::Point::new(x as f32, 0.0))));
            }
        }
    }
}

glib::wrapper! {
    pub struct Groups(ObjectSubclass<imp::Groups>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    pub struct Pod(ObjectSubclass<imp::Pod>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Pod {
    fn new(is_glass: bool) -> Pod {
        let pod: Pod = glib::Object::new();
        if is_glass {
            pod.add_css_class("capio-hud");
            pod.add_css_class("capio-pod");
            pod.set_overflow(gtk::Overflow::Hidden);
        }
        pod
    }

    fn show(&self, widget: &gtk::Widget) {
        let imp = self.imp();
        if let Some(gone) = imp.old.take() {
            gone.unparent();
        }
        if widget.parent().is_some() {
            widget.unparent();
        }
        widget.set_opacity(1.0);
        widget.set_can_target(true);
        let old = imp.content.replace(Some(widget.clone()));
        widget.insert_after(self, None::<&gtk::Widget>);
        let Some(old) = old.filter(|o| o.parent().is_some()) else { return };
        if !moves() {
            old.unparent();
            return;
        }
        old.set_can_target(false);
        imp.old.replace(Some(old.clone()));
        let (me, gone) = (self.downgrade(), Cell::new(0.0));
        super::glass::animate(self, move |dt| {
            gone.set(gone.get() + dt / 0.11);
            let Some(me) = me.upgrade() else { return true };
            // Shown again, or something else came in the meantime.
            if me.imp().old.borrow().as_ref() != Some(&old) {
                return true;
            }
            old.set_opacity(1.0 - gone.get());
            if gone.get() < 1.0 {
                return false;
            }
            me.imp().old.take();
            old.unparent();
            true
        });
    }
}

impl Default for Groups {
    fn default() -> Groups {
        Groups::new()
    }
}

impl Groups {
    pub fn new() -> Groups {
        let g: Groups = glib::Object::new();
        g.add_css_class("capio-bar");
        g
    }

    /// Runs after every move, for a window that only takes clicks where the groups are.
    pub fn on_frames(&self, f: impl Fn() + 'static) {
        *self.imp().on_frames.borrow_mut() = Some(Box::new(f));
    }

    /// The bar belongs to `selection` on a screen of `bounds`. It comes from a little lower when it was not there.
    pub fn go_with(&self, selection: Rect, bounds: Rect) {
        self.imp().around.set(Some((selection, bounds)));
        self.queue_allocate();
    }

    /// What it shows next is in its place at once: it takes over from another window.
    pub fn jump(&self) {
        self.imp().jumps.set(true);
    }

    pub fn is_empty(&self) -> bool {
        self.imp().slots.borrow().iter().all(|s| s.goes)
    }

    /// What is where from now on.
    pub fn show(&self, contents: Vec<(usize, Content)>) {
        let imp = self.imp();
        if self.is_empty() {
            imp.at.set(None);
        }
        let mut slots = imp.slots.borrow_mut();
        for s in slots.iter_mut().filter(|s| !s.goes && !contents.iter().any(|(p, _)| *p == s.place)) {
            s.goes = true;
            s.pod.set_can_target(false);
            s.mid = s.mid.going(0.0, SPLIT.0, SPLIT.1, 0.0);
            s.open = s.open.going(0.0, SPLIT.0, SPLIT.1, 0.0);
        }
        for (place, c) in contents {
            if let Some(s) = slots.iter_mut().find(|s| s.place == place && !s.goes && s.pod.has_css_class("capio-pod") == c.is_glass) {
                if s.key != c.key {
                    s.key = c.key;
                    s.pod.show(&c.widget);
                }
                continue;
            }
            let pod = Pod::new(c.is_glass);
            pod.show(&c.widget);
            pod.set_parent(self);
            slots.push(Slot { place, key: c.key, pod, mid: Spring::new(0.0), width: Spring::new(0.0), open: Spring::new(0.0), goes: false });
        }
        drop(slots);
        self.queue_resize();
        self.run();
    }

    /// Where everything has to go. Runs with every layout, so a button that gets wider moves the rest along by itself.
    fn aim(&self, width: i32, height: i32) {
        let imp = self.imp();
        let mut slots = imp.slots.borrow_mut();
        let mut order: Vec<&mut Slot> = slots.iter_mut().filter(|s| !s.goes).collect();
        order.sort_by_key(|s| s.place);
        let widths: Vec<f64> = order.iter().map(|s| f64::from(s.pod.measure(gtk::Orientation::Horizontal, -1).1)).collect();
        let mut starts = false;
        for (s, (mid, w)) in order.into_iter().zip(bar::pods(&widths)) {
            if s.width.target == w && s.mid.target == mid && s.open.target > 0.0 {
                continue;
            }
            starts = true;
            // A new one has its width at once and comes out of the middle.
            s.width = if s.open.target > 0.0 { s.width.going(w, SPLIT.0, SPLIT.1, 0.0) } else { Spring::new(w) };
            s.mid = s.mid.going(mid, SPLIT.0, SPLIT.1, 0.0);
            s.open = s.open.going(100.0, SPLIT.0, SPLIT.1, 0.0);
        }
        drop(slots);
        let total = widths.iter().sum::<f64>() + bar::POD_GAP * widths.len().saturating_sub(1) as f64;
        let to = match imp.around.get() {
            Some((selection, bounds)) => {
                let f = bar::frame(&selection, total, &bounds, bar::TOP);
                (f.mid_x(), f.y)
            }
            None => (f64::from(width) / 2.0, (f64::from(height) - bar::HEIGHT) / 2.0),
        };
        if !widths.is_empty() {
            starts |= self.head_for(to);
            if imp.jumps.take() {
                imp.slots.borrow_mut().iter_mut().for_each(|s| s.step(60.0));
                imp.at.set(imp.at.get().map(|(x, y)| (x.stepped(60.0), y.stepped(60.0))));
            }
        }
        if starts {
            self.run();
        }
    }

    fn head_for(&self, to: (f64, f64)) -> bool {
        let at = &self.imp().at;
        let lower = if self.imp().around.get().is_some() { 22.0 } else { 0.0 };
        let (x, y) = at.get().unwrap_or((Spring::new(to.0), Spring::new(to.1 + lower)));
        if at.get().is_some() && x.target == to.0 && y.target == to.1 {
            return false;
        }
        at.set(Some((x.going(to.0, 0.34, 0.8, 0.0), y.going(to.1, 0.36, 0.72, 0.0))));
        true
    }

    fn run(&self) {
        if self.imp().runs.replace(true) {
            return;
        }
        let me = self.downgrade();
        super::glass::animate(self, move |dt| {
            let Some(me) = me.upgrade() else { return true };
            let imp = me.imp();
            let mut rests = true;
            if let Some((x, y)) = imp.at.get() {
                let (x, y) = (x.stepped(dt), y.stepped(dt));
                imp.at.set(Some((x, y)));
                rests = x.is_at_rest() && y.is_at_rest();
            }
            let mut slots = imp.slots.borrow_mut();
            slots.iter_mut().for_each(|s| s.step(dt));
            let gone: Vec<Slot> = slots.extract_if(.., |s| s.goes && s.open.value < 1.0 && s.open.is_at_rest()).collect();
            rests &= slots.iter().all(Slot::rests);
            drop(slots);
            gone.into_iter().for_each(|s| s.pod.unparent());
            imp.runs.set(!rests);
            me.queue_allocate();
            rests
        });
    }

    /// Everything where its springs have it now.
    fn put(&self) {
        let imp = self.imp();
        let Some((x, y)) = imp.at.get() else { return };
        for s in imp.slots.borrow().iter() {
            let open = (s.open.value / 100.0).max(0.0);
            let (w, scale) = (s.width.value.round().max(1.0), 0.86 + 0.14 * open);
            let (left, top) = (x.value + s.mid.value - w / 2.0, y.value);
            // Whole points once it is there, or the words would be blurred.
            let (left, top) = if s.open.is_at_rest() { (left.round(), top.round()) } else { (left, top) };
            let point = |x: f64, y: f64| graphene::Point::new(x as f32, y as f32);
            let t = gsk::Transform::new()
                .translate(&point(left + w / 2.0, top + bar::HEIGHT / 2.0))
                .scale(scale as f32, scale as f32)
                .translate(&point(-w / 2.0, -bar::HEIGHT / 2.0));
            s.pod.set_opacity(open.min(1.0));
            // A widget has to be asked before it gets a place, also when the answer is known.
            let _ = s.pod.measure(gtk::Orientation::Vertical, -1);
            s.pod.allocate(w as i32, bar::HEIGHT as i32, -1, Some(t));
        }
        if let Some(f) = imp.on_frames.borrow().as_ref() {
            f();
        }
    }

    /// The groups as they are now, in the points of this widget.
    pub fn frames(&self) -> Vec<Rect> {
        let imp = self.imp();
        let Some((x, y)) = imp.at.get() else { return Vec::new() };
        let slots = imp.slots.borrow();
        slots.iter().filter(|s| !s.goes).map(|s| Rect::new(x.value + s.mid.value - s.width.value / 2.0, y.value, s.width.value, bar::HEIGHT)).collect()
    }
}

/// Response and damping of a group that comes, goes or changes its width.
const SPLIT: (f64, f64) = (0.38, 0.74);
