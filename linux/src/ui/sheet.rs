//! A widget that draws itself with a closure, on the graphics card: for what moves or fills every frame. And the picture
//! with its round corners and white edge, which looks the same on the card, in the air and under the pointer.
use crate::core::geometry::Rect;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::RefCell;

type Draw = Box<dyn Fn(&gtk::Snapshot, f64, f64)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Paint {
        pub draw: RefCell<Option<Draw>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Paint {
        const NAME: &'static str = "CapioSheet";
        type Type = super::Paint;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Paint {}

    impl WidgetImpl for Paint {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (w, h) = (f64::from(self.obj().width()), f64::from(self.obj().height()));
            if let Some(draw) = self.draw.borrow().as_ref().filter(|_| w > 0.0 && h > 0.0) {
                draw(snapshot, w, h);
            }
        }
    }
}

glib::wrapper! {
    pub struct Paint(ObjectSubclass<imp::Paint>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Paint {
    /// `draw` gets the size of the widget. Clicks go through it.
    pub fn new(w: i32, h: i32, draw: impl Fn(&gtk::Snapshot, f64, f64) + 'static) -> Paint {
        let p: Paint = glib::Object::new();
        p.set_size_request(w, h);
        p.set_can_target(false);
        p.imp().draw.replace(Some(Box::new(draw)));
        p
    }
}

pub fn bounds(r: &Rect) -> graphene::Rect {
    graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

/// How a picture covers a place: as wide as it, or wider when it would end too soon; the top in view.
pub fn cover(picture: (f64, f64), r: &Rect) -> Rect {
    let k = (r.w / picture.0.max(1.0)).max(r.h / picture.1.max(1.0));
    let w = picture.0 * k;
    Rect::new(r.x + (r.w - w) / 2.0, r.y, w, picture.1 * k)
}

/// The picture in `r` with round corners, `edge` of white around it, and a shadow as strong as `shadow` (0 to 1).
pub fn sheet(s: &gtk::Snapshot, picture: &gdk::Texture, r: &Rect, radius: f64, edge: f64, shadow: f64) {
    let outer = gsk::RoundedRect::from_rect(bounds(&r.inset(-edge, -edge)), (radius + edge) as f32);
    if shadow > 0.0 {
        s.append_outset_shadow(&outer, &gdk::RGBA::new(0.0, 0.0, 0.0, shadow as f32), 0.0, 18.0, 0.0, 44.0);
        s.append_outset_shadow(&outer, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.25), 0.0, 0.0, 0.5, 0.0);
    }
    s.push_rounded_clip(&outer);
    s.append_color(&gdk::RGBA::WHITE, outer.bounds());
    s.pop();
    s.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds(r), radius as f32));
    let place = cover((f64::from(picture.width()), f64::from(picture.height())), r);
    s.append_scaled_texture(picture, gsk::ScalingFilter::Trilinear, &bounds(&place));
    s.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_covers_its_place_and_shows_its_top() {
        let r = Rect::new(10.0, 20.0, 300.0, 200.0);
        assert_eq!(cover((600.0, 3000.0), &r), Rect::new(10.0, 20.0, 300.0, 1500.0), "a long one runs on below");
        assert_eq!(cover((3000.0, 1000.0), &r), Rect::new(-140.0, 20.0, 600.0, 200.0), "a wide one is cut left and right");
    }
}
