//! Three small widgets the panes are built from: `Painted`, which draws whatever its closure draws (a cropped picture, an
//! icon, marks), straight on the graphics card; `Edges`, whose child fades out at both ends; and `Tilt`,
//! whose child leans towards the pointer.
//! Plus the icons of the panes: line icons with a soft fill, 20 by 20, in the colour of the text around them.
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::RefCell;

type Draw = Box<dyn Fn(&Painted, &gtk::Snapshot, f32, f32)>;

mod painted {
    use super::*;

    #[derive(Default)]
    pub struct Painted {
        pub draw: RefCell<Option<Draw>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Painted {
        const NAME: &'static str = "CapioPainted";
        type Type = super::Painted;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Painted {}

    impl WidgetImpl for Painted {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let me = self.obj();
            if let Some(draw) = self.draw.borrow().as_ref() {
                draw(&me, snapshot, me.width() as f32, me.height() as f32);
            }
        }
    }
}

glib::wrapper! {
    pub struct Painted(ObjectSubclass<painted::Painted>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Painted {
    /// `draw` gets the snapshot and the size of the widget. Call `queue_draw` when it would draw something else.
    pub fn new(width: i32, height: i32, draw: impl Fn(&Painted, &gtk::Snapshot, f32, f32) + 'static) -> Painted {
        Painted::with_role(gtk::AccessibleRole::Generic, width, height, draw)
    }

    /// For something a screen reader has to know.
    pub fn with_role(
        role: gtk::AccessibleRole, width: i32, height: i32, draw: impl Fn(&Painted, &gtk::Snapshot, f32, f32) + 'static,
    ) -> Painted {
        let me: Painted = glib::Object::builder().property("accessible-role", role).build();
        me.set_size_request(width, height);
        me.set_can_target(false);
        me.imp().draw.replace(Some(Box::new(draw)));
        me
    }
}

mod edges {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    pub struct Edges {
        /// Down instead of sideways, and how long the start and the end take to fade.
        pub fade: Cell<(bool, f32, f32)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Edges {
        const NAME: &'static str = "CapioEdges";
        type Type = super::Edges;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for Edges {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Edges {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (me, clear) = (self.obj(), gdk::RGBA::TRANSPARENT);
            let ((down, start, end), w, h) = (self.fade.get(), me.width() as f32, me.height() as f32);
            let long = if down { h } else { w };
            let Some(child) = me.first_child().filter(|_| long > start + end) else { return };
            snapshot.push_mask(gsk::MaskMode::Alpha);
            snapshot.append_linear_gradient(
                &graphene::Rect::new(0.0, 0.0, w, h),
                &graphene::Point::new(0.0, 0.0),
                &if down { graphene::Point::new(0.0, h) } else { graphene::Point::new(w, 0.0) },
                &[
                    gsk::ColorStop::new(0.0, clear),
                    gsk::ColorStop::new(start / long, gdk::RGBA::BLACK),
                    gsk::ColorStop::new(1.0 - end / long, gdk::RGBA::BLACK),
                    gsk::ColorStop::new(1.0, clear),
                ],
            );
            snapshot.pop();
            me.snapshot_child(&child, snapshot);
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct Edges(ObjectSubclass<edges::Edges>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Edges {
    /// For what goes on to the left and the right.
    pub fn new(child: &impl IsA<gtk::Widget>) -> Edges {
        Edges::fading(child, (false, 20.0, 46.0))
    }

    /// For a list that goes on above and below.
    pub fn list(child: &impl IsA<gtk::Widget>) -> Edges {
        Edges::fading(child, (true, 6.0, 14.0))
    }

    fn fading(child: &impl IsA<gtk::Widget>, fade: (bool, f32, f32)) -> Edges {
        let me: Edges = glib::Object::new();
        me.imp().fade.set(fade);
        me.set_overflow(gtk::Overflow::Hidden);
        child.set_parent(&me);
        me
    }
}

mod tilt {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    pub struct Tilt {
        pub lean: Cell<(f32, f32, f32)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Tilt {
        const NAME: &'static str = "CapioTilt";
        type Type = super::Tilt;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Tilt {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Tilt {
        fn measure(&self, orientation: gtk::Orientation, other: i32) -> (i32, i32, i32, i32) {
            self.obj().first_child().map_or((0, 0, -1, -1), |c| c.measure(orientation, other))
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            const DEPTH: f32 = 800.0;
            let Some(child) = self.obj().first_child() else { return };
            let (up, turn, nod) = self.lean.get();
            let middle = graphene::Point::new(width as f32 / 2.0, height as f32 / 2.0);
            // The renderer without a graphics card knows no perspective: it would paint the whole card pink.
            let plain = self.obj().native().and_then(|n| n.renderer()).is_some_and(|r| r.is::<gsk::CairoRenderer>());
            // Without a lean the picture is drawn pixel for pixel, not through a turned copy.
            let flat = plain || (turn == 0.0 && nod == 0.0);
            let leaned = if flat {
                gsk::Transform::new().translate(&graphene::Point::new(0.0, -up))
            } else {
                gsk::Transform::new()
                    .translate(&graphene::Point::new(middle.x(), middle.y() - up))
                    .perspective(DEPTH)
                    .rotate_3d(nod, &graphene::Vec3::x_axis())
                    .rotate_3d(turn, &graphene::Vec3::y_axis())
                    .translate(&graphene::Point::new(-middle.x(), -middle.y()))
            };
            child.allocate(width, height, baseline, Some(leaned));
        }
    }
}

glib::wrapper! {
    pub struct Tilt(ObjectSubclass<tilt::Tilt>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Tilt {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Tilt {
        let me: Tilt = glib::Object::new();
        child.set_parent(&me);
        me
    }

    /// `up` in points, `turn` to the side and `nod` forward in degrees.
    pub fn lean(&self, up: f64, turn: f64, nod: f64) {
        self.imp().lean.set((up as f32, turn as f32, nod as f32));
        self.queue_allocate();
    }
}

/// The icons of the panes, from the icon set of the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Again,
    Camera,
    Check,
    Code,
    Copy,
    Gif,
    Link,
    Options,
    Page,
    Pause,
    Picture,
    Pin,
    Play,
    Scissors,
    Search,
    Settings,
    Steps,
    Text,
    Trash,
    Video,
    Words,
}

/// A part of an icon: a line, a line with the soft fill inside, or a full shape.
enum Part {
    Line(&'static str),
    Soft(&'static str),
    Full(&'static str),
    Circle(f32, f32, f32),
    Round(f32, f32, f32, f32, f32),
}

impl Glyph {
    fn parts(self) -> Vec<Part> {
        use Part::*;
        match self {
            Glyph::Again => vec![Line("M15.6 7.4A6.3 6.3 0 1 0 16.3 10M16 3.6v4h-4")],
            Glyph::Steps => vec![Line("M8.5 5h8M8.5 10h8M8.5 15h8M3.4 4.2l1.2 -0.8v3.4M3.2 8.9c0.4 -0.8 2 -0.7 2 0.3 0 0.8 -2 1.3 -2 2.2h2.1M3.3 13.6h1.9l-1.1 1.2c1.7 0 1.6 2 0 2 -0.5 0 -0.8 -0.2 -1 -0.4")],
            Glyph::Words => vec![Line("M3 6.2V4.6A1.6 1.6 0 0 1 4.6 3h1.6M13.8 3h1.6A1.6 1.6 0 0 1 17 4.6v1.6M17 13.8v1.6a1.6 1.6 0 0 1 -1.6 1.6h-1.6M6.2 17H4.6A1.6 1.6 0 0 1 3 15.4v-1.6M6.5 7.4h7M6.5 10h7M6.5 12.6h4")],
            Glyph::Camera => vec![
                Soft("M2.8 7.6a2 2 0 0 1 2 -2h1.4L7.6 3.8h4.8l1.4 1.8h1.4a2 2 0 0 1 2 2v6.3a2 2 0 0 1 -2 2H4.8a2 2 0 0 1 -2 -2z"),
                Circle(10.0, 10.5, 2.8),
            ],
            Glyph::Check => vec![Line("M4.5 10.5l3.7 3.7 7.3 -8")],
            Glyph::Code => vec![Line("M6.5 6L2.8 10l3.7 4M13.5 6l3.7 4 -3.7 4M11.6 4.5l-3.2 11")],
            Glyph::Copy => vec![
                Round(7.0, 7.0, 9.5, 9.5, 2.5),
                Line("M13 7V5.8A2.3 2.3 0 0 0 10.7 3.5H5.8a2.3 2.3 0 0 0 -2.3 2.3v4.9A2.3 2.3 0 0 0 5.8 13H7"),
            ],
            Glyph::Gif => vec![
                Round(2.2, 4.3, 15.6, 11.4, 3.2),
                Line("M8 8.7a1.7 1.7 0 1 0 0 2.6V10H6.9M10.3 8.2v3.6M12.5 11.8V8.2h2.2M12.5 10.2h1.7"),
            ],
            Glyph::Link => vec![Line(
                "M8.5 11.5a3 3 0 0 0 4.3 0l2.5 -2.5a3 3 0 0 0 -4.3 -4.3l-1 1M11.5 8.5a3 3 0 0 0 -4.3 0L4.7 11a3 3 0 0 0 4.3 4.3l1 -1",
            )],
            Glyph::Options => vec![Line("M3.5 6h13M6 10h8M8.5 14h3")],
            Glyph::Page => vec![Line("M5.5 3h6l3 3v11h-9zM8 10h4M8 13h4")],
            Glyph::Pause => vec![Full("M5.6 5h2.8v10h-2.8zM11.6 5h2.8v10h-2.8z")],
            Glyph::Picture => vec![
                Round(2.8, 3.8, 14.4, 12.4, 3.0),
                Circle(7.2, 8.0, 1.3),
                Line("M3.4 14.2l3.9 -3.6 2.7 2.4 3.2 -3.4 3.6 3.8"),
            ],
            Glyph::Pin => vec![Soft("M7 3.5h6l-0.7 5 2.2 2.5h-9l2.2 -2.5z"), Line("M10 11v5.5")],
            Glyph::Play => vec![Full("M6.5 4.5v11l9 -5.5z")],
            Glyph::Scissors => {
                vec![Circle(5.5, 5.8, 2.1), Circle(5.5, 14.2, 2.1), Line("M7.3 7L16.5 13.6M7.3 13L16.5 6.4")]
            }
            Glyph::Search => vec![Circle(9.0, 9.0, 5.2), Line("M13 13l3.5 3.5")],
            Glyph::Settings => {
                vec![Line("M3 6h7M14.5 6H17M3 14h2.5M10 14h7"), Circle(12.2, 6.0, 2.3), Circle(7.8, 14.0, 2.3)]
            }
            Glyph::Text => vec![Line("M4.5 6.8V4.5h11v2.3M10 4.5v11M7.8 15.5h4.4")],
            Glyph::Trash => vec![Soft("M5.3 6l0.7 9.8h8l0.7 -9.8z"), Line("M3.8 6h12.4M8 6V4.2h4V6")],
            Glyph::Video => vec![Round(2.2, 4.8, 10.8, 10.4, 3.0), Line("M13 9l4.6 -2.7v7.4L13 11")],
        }
    }

    fn draw(self, snapshot: &gtk::Snapshot, side: f32, color: &gdk::RGBA) {
        const SOFT: f32 = 0.26;
        const LINE: f32 = 1.6;
        let soft = color.with_alpha(color.alpha() * SOFT);
        let stroke = gsk::Stroke::builder(LINE).line_cap(gsk::LineCap::Round).line_join(gsk::LineJoin::Round).build();
        snapshot.save();
        snapshot.scale(side / 20.0, side / 20.0);
        for part in self.parts() {
            let fills = match part {
                Part::Line(_) => None,
                Part::Full(_) => Some(color),
                // The lens, the handles: an outline is enough on something this small.
                Part::Circle(..) => None,
                Part::Soft(_) | Part::Round(..) => Some(&soft),
            };
            let full = matches!(part, Part::Full(_));
            let Some(path) = path(&part) else { continue };
            if let Some(fill) = fills {
                snapshot.append_fill(&path, gsk::FillRule::Winding, fill);
            }
            if !full {
                snapshot.append_stroke(&path, &stroke, color);
            }
        }
        snapshot.restore();
    }

    /// The icon as a widget of `side` points, in the text colour of where it stands.
    pub fn image(self, side: i32) -> Painted {
        let w = Painted::new(side, side, move |me, snapshot, w, _| self.draw(snapshot, w, &me.color()));
        w.set_halign(gtk::Align::Center);
        w.set_valign(gtk::Align::Center);
        w
    }
}

fn path(part: &Part) -> Option<gsk::Path> {
    let build = gsk::PathBuilder::new();
    match *part {
        Part::Line(d) | Part::Soft(d) | Part::Full(d) => return gsk::Path::parse(d).ok(),
        Part::Circle(x, y, r) => build.add_circle(&graphene::Point::new(x, y), r),
        Part::Round(x, y, w, h, r) => {
            build.add_rounded_rect(&gsk::RoundedRect::from_rect(graphene::Rect::new(x, y, w, h), r));
        }
    }
    Some(build.to_path())
}
