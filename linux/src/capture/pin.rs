//! Mirrors Capio/PinWindow.swift: a capture floating above everything, to compare or keep in view. Drag to move, double
//! click or Esc to close, right click for Copy and Close. A screencast plays on and on without sound, a GIF moves.
use super::{export, flight, frozen};
use crate::core::geometry::{Rect, Size};
use crate::core::history::{CaptureKind, CaptureRecord};
use crate::ui::card;
use crate::{helper, library, ui};
use gtk::prelude::*;
use gtk::{cairo, gdk, gdk_pixbuf, gio, glib};
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Room around the picture for its shadow; clicks there go to the window below.
const ROOM: i32 = 48;
const RADIUS: f64 = 18.0;
const MAX_WIDTH: f64 = 480.0;
/// From the right edge and the top of the screen, and how much further in every next one is.
const PLACE: (f64, f64) = (60.0, 90.0);
const NEXT: (f64, f64) = (34.0, 40.0);

const CSS: &str = r#"
.capio-pin { border-radius: 18px; background-color: white; box-shadow: 0 0 0 3px white, 0 0 0 3.5px rgba(0,0,0,0.25),
  0 12px 34px rgba(0,0,0,0.32); }
.capio-pin button { all: unset; min-width: 32px; min-height: 32px; border-radius: 16px; margin: 8px; color: white;
  background-color: rgba(12,18,25,0.8); opacity: 0; transition: opacity 120ms; }
.capio-pin button.shown, .capio-pin button:focus-visible { opacity: 1; }
"#;

thread_local! {
    static COUNT: Cell<u32> = const { Cell::new(0) };
    // Weak: GTK keeps an open window, and one that is held here would never really go.
    static OPEN: RefCell<Vec<glib::WeakRef<gtk::Window>>> = const { RefCell::new(Vec::new()) };
}

/// The picture's size on screen: its own size in points, at most 480 wide and 60 percent of the screen high.
pub fn fitted(picture: Size, screen: Size) -> Size {
    if picture.w <= 0.0 || picture.h <= 0.0 {
        return picture;
    }
    let fit = 1f64.min(MAX_WIDTH / picture.w).min(screen.h * 0.6 / picture.h);
    Size::new((picture.w * fit).round(), (picture.h * fit).round())
}

/// The place of the `n`th pin at the right, a little further in every time.
fn place(size: Size, screen: &Rect, n: usize) -> Rect {
    let n = (n % 4) as f64;
    let y = (screen.y + PLACE.1 + n * NEXT.1).min(screen.max_y() - size.h).max(screen.y);
    Rect::new(screen.max_x() - size.w - PLACE.0 - n * NEXT.0, y, size.w, size.h)
}

/// What was read off the disk: the picture (the first one of a GIF or a video) and its size in points.
struct Content {
    still: RgbaImage,
    size: Size,
}

fn load(path: &Path, kind: CaptureKind, screen_scale: f64) -> Option<Content> {
    if kind == CaptureKind::Screencast {
        let still = ui::thumbnails::video_frame(path)?;
        let size = Size::new(still.width().into(), still.height().into());
        return Some(Content { still, size });
    }
    let bytes = std::fs::read(path).ok()?;
    let still = if kind == CaptureKind::Gif { first_of_gif(path)? } else { image::load_from_memory(&bytes).ok()?.to_rgba8() };
    let scale = if kind == CaptureKind::Gif { 1.0 } else { export::density_scale(&bytes).unwrap_or(screen_scale).max(1.0) };
    let size = Size::new(f64::from(still.width()) / scale, f64::from(still.height()) / scale);
    Some(Content { still, size })
}

fn first_of_gif(path: &Path) -> Option<RgbaImage> {
    let p = gdk_pixbuf::Pixbuf::from_file(path).ok()?;
    let p = p.add_alpha(false, 0, 0, 0).ok()?;
    let (w, h, stride) = (p.width() as usize, p.height() as usize, p.rowstride() as usize);
    let bytes = p.read_pixel_bytes();
    let rows: Vec<u8> = (0..h).flat_map(|y| bytes[y * stride..y * stride + w * 4].iter().copied()).collect();
    RgbaImage::from_raw(w as u32, h as u32, rows)
}

/// `from`: where the picture is now in global logical pixels, such as on the card; it flies from there.
pub fn show(record: &CaptureRecord, from: Option<Rect>) {
    let (path, kind) = (library::path(record), record.kind);
    let monitors = frozen::monitors();
    let mouse = helper::pointer().map(|(x, y)| crate::core::geometry::Point::new(x.into(), y.into()));
    let hit = monitors.iter().find(|(_, f)| mouse.is_some_and(|m| f.contains(m))).or(monitors.first());
    let Some((scale, screen)) = hit.map(|(m, f)| (m.scale(), *f)) else { return };
    glib::spawn_future_local(async move {
        let p = path.clone();
        let Some(content) = gio::spawn_blocking(move || load(&p, kind, scale)).await.ok().flatten() else {
            ui::toast::error("Could not pin it", "The file was moved or deleted in Files.");
            return;
        };
        let at = place(fitted(content.size, screen.size()), &screen, open_pins());
        let open = move |picture: gdk::Texture| {
            let window = build(&picture, &path, kind, at.size());
            OPEN.with(|o| o.borrow_mut().push(window.downgrade()));
            let reach = cairo::RectangleInt::new(ROOM, ROOM, at.w as i32, at.h as i32);
            let w = window.clone();
            helper::present_at(&window, at.x.round() as i32 - ROOM, at.y.round() as i32 - ROOM, reach, move || flight::leave(&w));
        };
        let picture: gdk::Texture = texture(&content.still).upcast();
        let Some(from) = from else { return open(picture) };
        flight::launch(&content.still, from, card::RADIUS, || {});
        let landing = Cell::new(Some(open));
        let p = picture.clone();
        let opened = std::rc::Rc::new(landing);
        let o = opened.clone();
        let flies = flight::land(&at, RADIUS, move || {
            if let Some(open) = o.take() {
                open(p);
            }
        });
        if !flies && let Some(open) = opened.take() {
            open(picture);
        }
    });
}

fn open_pins() -> usize {
    OPEN.with(|o| {
        o.borrow_mut().retain(|w| w.upgrade().is_some());
        o.borrow().len()
    })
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

fn build(still: &gdk::Texture, path: &Path, kind: CaptureKind, size: Size) -> gtk::Window {
    crate::record::windows::load_css(CSS);
    let n = COUNT.with(|c| c.replace(c.get() + 1));
    let window = crate::record::windows::overlay_window(&format!("pin-{n}"));
    let picture = gtk::Picture::for_paintable(still);
    picture.set_content_fit(gtk::ContentFit::Cover);
    picture.set_can_shrink(true);
    match kind {
        CaptureKind::Screenshot => {}
        CaptureKind::Screencast => play(&picture, &window, path),
        CaptureKind::Gif => animate(&picture, path),
    }
    let sheet = gtk::Overlay::new();
    sheet.add_css_class("capio-pin");
    sheet.set_overflow(gtk::Overflow::Hidden);
    // The size comes from an empty box: a picture asks for all its pixels.
    let room = gtk::Box::new(gtk::Orientation::Vertical, 0);
    room.set_size_request(size.w as i32, size.h as i32);
    sheet.set_child(Some(&room));
    sheet.add_overlay(&picture);
    sheet.set_tooltip_text(Some("Drag to move · double click or Esc to close · right click for more"));
    sheet.update_property(&[gtk::accessible::Property::Label("Pinned capture")]);
    [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end]
        .iter()
        .for_each(|set| set(sheet.upcast_ref(), ROOM));
    let close = gtk::Button::new();
    close.set_child(Some(&card::glyph(card::CLOSE, 16, 2.4)));
    close.set_tooltip_text(Some("Close"));
    close.set_halign(gtk::Align::End);
    close.set_valign(gtk::Align::Start);
    let win = window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(w) = win.upgrade() {
            w.destroy();
        }
    });
    sheet.add_overlay(&close);
    let motion = gtk::EventControllerMotion::new();
    let c = close.clone();
    motion.connect_enter(move |_, _, _| c.add_css_class("shown"));
    motion.connect_leave(move |_| close.remove_css_class("shown"));
    sheet.add_controller(motion);
    window.set_child(Some(&sheet));
    connect_mouse(&window, &picture);
    connect_menu(&window, &sheet, (kind == CaptureKind::Screenshot).then_some(still));
    connect_keys(&window);
    window
}

/// The video, on and on, without sound.
fn play(picture: &gtk::Picture, window: &gtk::Window, path: &Path) {
    let media = crate::ui::player::Player::open(path);
    media.set_loop(true);
    media.set_muted(true);
    let p = picture.downgrade();
    // Until it has a picture the still one stays.
    media.connect_prepared_notify(move |m| {
        if let Some(p) = p.upgrade().filter(|_| m.is_prepared()) {
            p.set_paintable(Some(m));
        }
    });
    media.play();
    window.connect_destroy(move |_| media.close());
}

/// The pictures of a GIF one after the other, each as long as it says.
fn animate(picture: &gtk::Picture, path: &Path) {
    let Ok(movie) = gdk_pixbuf::PixbufAnimation::from_file(path) else { return };
    if movie.is_static_image() {
        return;
    }
    step(picture.downgrade(), movie.iter(Some(SystemTime::now())));
}

fn step(picture: glib::WeakRef<gtk::Picture>, frames: gdk_pixbuf::PixbufAnimationIter) {
    let wait = frames.delay_time().unwrap_or(Duration::from_millis(100)).max(Duration::from_millis(20));
    glib::timeout_add_local_once(wait, move || {
        let Some(p) = picture.upgrade() else { return };
        if frames.advance(SystemTime::now()) {
            p.set_paintable(Some(&gdk::Texture::for_pixbuf(&frames.pixbuf())));
        }
        step(picture, frames);
    });
}

fn connect_keys(window: &gtk::Window) {
    let (keys, win) = (gtk::EventControllerKey::new(), window.downgrade());
    keys.connect_key_pressed(move |_, key, _, _| {
        if key != gdk::Key::Escape {
            return glib::Propagation::Proceed;
        }
        if let Some(w) = win.upgrade() {
            w.destroy();
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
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
        let at = (x + f64::from(ROOM), y + f64::from(ROOM));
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

/// Right click: Copy (a picture) and Close.
fn connect_menu(window: &gtk::Window, sheet: &gtk::Overlay, still: Option<&gdk::Texture>) {
    let group = gio::SimpleActionGroup::new();
    let menu = gio::Menu::new();
    if let Some(texture) = still.cloned() {
        let copy = gio::SimpleAction::new("copy", None);
        copy.connect_activate(move |_, _| ui::clipboard::copy_texture(&texture, None));
        group.add_action(&copy);
        menu.append(Some("Copy"), Some("pin.copy"));
    }
    let close = gio::SimpleAction::new("close", None);
    let win = window.downgrade();
    close.connect_activate(move |_, _| {
        if let Some(w) = win.upgrade() {
            w.destroy();
        }
    });
    group.add_action(&close);
    menu.append(Some("Close"), Some("pin.close"));
    window.insert_action_group("pin", Some(&group));
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(sheet);
    popover.set_has_arrow(false);
    let p = popover.clone();
    window.connect_destroy(move |_| p.unparent());
    let right = gtk::GestureClick::new();
    right.set_button(3);
    right.connect_pressed(move |_, _, x, y| {
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        popover.popup();
    });
    sheet.add_controller(right);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_fit_beside_the_work_and_step_aside_for_each_other() {
        let screen = Rect::new(0.0, 0.0, 1440.0, 900.0);
        assert_eq!(fitted(Size::new(400.0, 300.0), screen.size()), Size::new(400.0, 300.0), "never enlarged");
        assert_eq!(fitted(Size::new(2880.0, 900.0), screen.size()), Size::new(480.0, 150.0));
        assert_eq!(fitted(Size::new(400.0, 5400.0), screen.size()), Size::new(40.0, 540.0));
        let size = Size::new(400.0, 300.0);
        assert_eq!(place(size, &screen, 0), Rect::new(980.0, 90.0, 400.0, 300.0));
        assert_eq!(place(size, &screen, 5), place(size, &screen, 1));
    }
}
