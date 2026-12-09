//! Mirrors `PinWindow` in Capio/CaptureController.swift: a capture floating above everything, to compare or keep
//! in view. Drag to move, double click or Esc to close, right click for Copy and Close.
use crate::core::geometry::{Rect, Size};
use crate::helper;
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use image::RgbaImage;
use std::cell::Cell;

/// Room around the picture for its shadow; clicks there go to the window below.
const MARGIN: i32 = 20;

thread_local! {
    static COUNT: Cell<u32> = const { Cell::new(0) };
}

/// The picture's size on screen: its own size in points, at most 60 percent of the screen.
pub fn fitted(picture: Size, screen: Size) -> Size {
    if picture.w <= 0.0 || picture.h <= 0.0 {
        return picture;
    }
    let fit = 1f64.min(screen.w * 0.6 / picture.w).min(screen.h * 0.6 / picture.h);
    Size::new((picture.w * fit).round(), (picture.h * fit).round())
}

/// Shows `image` (pixels at `scale`). `at`: where the selection was, in global logical pixels; otherwise centred
/// on the screen with the mouse.
pub fn show(image: &RgbaImage, scale: f64, at: Option<Rect>) {
    if image.width() == 0 || image.height() == 0 {
        return;
    }
    super::style::load();
    let screen = super::frozen::monitors()
        .into_iter()
        .map(|(_, f)| f)
        .find(|f| at.is_some_and(|a| f.contains(a.origin())))
        .or_else(|| super::frozen::monitors().first().map(|(_, f)| *f))
        .unwrap_or(Rect::new(0.0, 0.0, 1440.0, 900.0));
    let picture = Size::new(f64::from(image.width()) / scale.max(1.0), f64::from(image.height()) / scale.max(1.0));
    let size = fitted(picture, screen.size());
    let origin = at.map(|a| a.origin()).unwrap_or_else(|| {
        crate::core::geometry::Point::new(screen.mid_x() - size.w / 2.0, screen.mid_y() - size.h / 2.0)
    });
    let texture = texture(image);
    let window = build(&texture, size);
    window.present();
    helper::place(&window, origin.x.round() as i32 - MARGIN, origin.y.round() as i32 - MARGIN);
    helper::focus(&window);
}

pub fn texture(image: &RgbaImage) -> gdk::MemoryTexture {
    let bytes = glib::Bytes::from_owned(image.as_raw().clone());
    gdk::MemoryTexture::new(
        image.width() as i32,
        image.height() as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        image.width() as usize * 4,
    )
}

fn build(texture: &gdk::MemoryTexture, size: Size) -> gtk::Window {
    let n = COUNT.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    let window = crate::capture::app_window(gtk::Window::builder().decorated(false).resizable(false).build());
    window.add_css_class("capio-clear");
    helper::tag(&window, &format!("pin-{n}"));
    let picture = gtk::Picture::for_paintable(texture);
    picture.set_content_fit(gtk::ContentFit::Fill);
    picture.set_size_request(size.w as i32, size.h as i32);
    picture.add_css_class("capio-pin");
    picture.set_overflow(gtk::Overflow::Hidden);
    picture.set_margin_top(MARGIN);
    picture.set_margin_bottom(MARGIN);
    picture.set_margin_start(MARGIN);
    picture.set_margin_end(MARGIN);
    picture.set_tooltip_text(Some("Drag to move · double click or Esc to close · right click for more"));
    window.set_child(Some(&picture));
    let (w, h) = (size.w as i32, size.h as i32);
    window.connect_map(move |win| {
        if let Some(surface) = win.surface() {
            surface.set_input_region(Some(&cairo::Region::create_rectangle(&cairo::RectangleInt::new(MARGIN, MARGIN, w, h))));
        }
    });
    connect_mouse(&window, &picture);
    connect_menu(&window, &picture, texture);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|c, key, _, _| {
        if key != gdk::Key::Escape {
            return glib::Propagation::Proceed;
        }
        if let Some(w) = c.widget().and_then(|w| w.root()).and_downcast::<gtk::Window>() {
            w.destroy();
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
    window
}

/// A drag moves the window (the compositor does it); a double click closes it.
fn connect_mouse(window: &gtk::Window, picture: &gtk::Picture) {
    let drag = gtk::GestureDrag::new();
    drag.set_button(1);
    let moving = std::rc::Rc::new(Cell::new(false));
    let m = moving.clone();
    drag.connect_drag_begin(move |_, _, _| m.set(false));
    let win = window.downgrade();
    drag.connect_drag_update(move |g, dx, dy| {
        if moving.get() || dx.hypot(dy) < 3.0 {
            return;
        }
        let (Some(window), Some((x, y)), Some(device)) = (win.upgrade(), g.start_point(), g.device()) else { return };
        let Some(toplevel) = window.surface().and_downcast::<gdk::Toplevel>() else { return };
        moving.set(true);
        let at = (x + f64::from(MARGIN), y + f64::from(MARGIN));
        toplevel.begin_move(&device, 1, at.0, at.1, g.current_event_time());
        g.reset();
    });
    picture.add_controller(drag);
    let click = gtk::GestureClick::new();
    click.set_button(1);
    let win = window.downgrade();
    click.connect_pressed(move |_, n, _, _| {
        if n == 2 {
            if let Some(w) = win.upgrade() {
                w.destroy();
            }
        }
    });
    picture.add_controller(click);
}

/// Right click: Copy and Close.
fn connect_menu(window: &gtk::Window, picture: &gtk::Picture, texture: &gdk::MemoryTexture) {
    let group = gio::SimpleActionGroup::new();
    let copy = gio::SimpleAction::new("copy", None);
    let tex = texture.clone();
    copy.connect_activate(move |_, _| {
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_texture(&tex);
        }
    });
    let close = gio::SimpleAction::new("close", None);
    let win = window.downgrade();
    close.connect_activate(move |_, _| {
        if let Some(w) = win.upgrade() {
            w.destroy();
        }
    });
    group.add_action(&copy);
    group.add_action(&close);
    window.insert_action_group("pin", Some(&group));
    let menu = gio::Menu::new();
    menu.append(Some("Copy"), Some("pin.copy"));
    menu.append(Some("Close"), Some("pin.close"));
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(picture);
    popover.set_has_arrow(false);
    let p = popover.clone();
    window.connect_destroy(move |_| p.unparent());
    let right = gtk::GestureClick::new();
    right.set_button(3);
    right.connect_pressed(move |_, _, x, y| {
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        popover.popup();
    });
    picture.add_controller(right);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_fit_in_sixty_percent_of_the_screen() {
        let screen = Size::new(1440.0, 900.0);
        assert_eq!(fitted(Size::new(400.0, 300.0), screen), Size::new(400.0, 300.0), "never enlarged");
        assert_eq!(fitted(Size::new(2880.0, 900.0), screen), Size::new(864.0, 270.0));
    }
}
