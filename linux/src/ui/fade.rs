//! A list that scrolls and fades out where it goes on, instead of being cut off (`mask` in UpdateView.swift and
//! SettingsView.swift). GTK has no
//! CSS for that: a colour over the end of the list would show on a window that is no single colour.
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

/// How high the soft part is, at the top and at the bottom.
const SOFT: f32 = 18.0;

mod imp {
    use super::*;
    use gtk::{gdk, graphene, gsk};
    use std::cell::OnceCell;

    #[derive(Default)]
    pub struct Fade {
        pub scroller: OnceCell<gtk::ScrolledWindow>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Fade {
        const NAME: &'static str = "CapioFade";
        type Type = super::Fade;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for Fade {
        fn dispose(&self) {
            if let Some(s) = self.scroller.get() {
                s.unparent();
            }
        }
    }

    impl WidgetImpl for Fade {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let (Some(scroller), h) = (self.scroller.get(), widget.height() as f32) else { return };
            let at = scroller.vadjustment();
            // As much as is hidden there, so it comes in softly with the first bit of scrolling.
            let above = (at.value() - at.lower()).clamp(0.0, SOFT.into()) as f32;
            let below = (at.upper() - at.page_size() - at.value()).clamp(0.0, SOFT.into()) as f32;
            if h <= 2.0 * SOFT || (above <= 0.0 && below <= 0.0) {
                return widget.snapshot_child(scroller, snapshot);
            }
            let stop = |y: f32, alpha: f32| gsk::ColorStop::new(y / h, gdk::RGBA::new(0.0, 0.0, 0.0, alpha));
            let all = graphene::Rect::new(0.0, 0.0, widget.width() as f32, h);
            snapshot.push_mask(gsk::MaskMode::Alpha);
            snapshot.append_linear_gradient(
                &all,
                &graphene::Point::new(0.0, 0.0),
                &graphene::Point::new(0.0, h),
                &[stop(0.0, 1.0 - above / SOFT), stop(SOFT, 1.0), stop(h - SOFT, 1.0), stop(h, 1.0 - below / SOFT)],
            );
            snapshot.pop();
            widget.snapshot_child(scroller, snapshot);
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct Fade(ObjectSubclass<imp::Fade>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Fade {
    pub fn new(scroller: &gtk::ScrolledWindow) -> Fade {
        let fade: Fade = glib::Object::new();
        scroller.set_parent(&fade);
        fade.set_vexpand(true);
        let me = fade.downgrade();
        scroller.vadjustment().connect_value_changed(move |_| {
            if let Some(f) = me.upgrade() {
                f.queue_draw();
            }
        });
        let me = fade.downgrade();
        scroller.vadjustment().connect_changed(move |_| {
            if let Some(f) = me.upgrade() {
                f.queue_draw();
            }
        });
        let _ = fade.imp().scroller.set(scroller.clone());
        fade
    }
}
