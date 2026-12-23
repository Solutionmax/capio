//! Mirrors Capio/ToastView.swift: what the window at the top right shows. The card with the picture just taken and its
//! buttons, or a small notice when there are only words. `toast` decides which, when, and for how long.
use super::sheet::{self, Paint};
use super::style;
use super::toast::{self, Phase};
use crate::capture::{again, icons};
use crate::core::annotation::Rgba;
use crate::core::geometry::Rect;
use crate::core::history::{CaptureKind, CaptureRecord, naming};
use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene, gsk};
use std::cell::Cell;
use std::rc::Rc;

pub const WIDTH: i32 = 300;
pub const RADIUS: f64 = 22.0;
/// The white edge around the picture.
pub const EDGE: f64 = 3.0;
pub const BAR: i32 = 46;
const NOTICE: i32 = 330;
/// A picture dragged out hangs under the pointer this wide.
const DRAGGED: f64 = 180.0;

const CSS: &str = r#"
.capio-card { font-family: Inter, "Adwaita Sans", Cantarell, Ubuntu, sans-serif; }
.capio-card .shot { opacity: 0; }
.capio-card.landed .shot { opacity: 1; }
.capio-card .earlier { opacity: 0; transition: opacity 200ms ease-out 120ms, transform 460ms cubic-bezier(0.3, 1.5, 0.5, 1) 120ms; }
.capio-card.landed .earlier { opacity: 1; transform: translate(-13px, 9px) rotate(-3.5deg); }
.calm .capio-card .earlier { transition: none; }
.capio-card .tag { font-size: 12px; font-weight: 600; color: white; background-color: rgba(12,18,25,0.84);
  border-radius: 13px; padding: 4px 10px; margin: 9px; font-feature-settings: "tnum"; }
.capio-card .tag .ok { color: @hud_ok; }
.capio-card .capio-hud { border-radius: 23px; padding: 0 3px; }
.capio-card .drop { opacity: 0; transform: translate(40px, -22px) scale(0.7);
  transition: opacity 180ms ease-out, transform 420ms cubic-bezier(0.3, 1.4, 0.5, 1); }
.capio-card .drop.right { transform: translate(-40px, -22px) scale(0.7); }
.shown .capio-card .drop { opacity: 1; transform: none; transition-delay: 160ms; }
.shown .capio-card .drop.right { transition-delay: 210ms; }
.calm .capio-card .drop { transition: none; transform: none; opacity: 1; }
button.capio-link { all: unset; min-height: 46px; border-radius: 23px; font-size: 14.5px; font-weight: 600; color: white;
  font-feature-settings: "tnum"; background: linear-gradient(@accent_high, @accent 50%, @accent_low);
  box-shadow: 0 6px 18px alpha(@accent, 0.32); transition: filter 120ms ease-out; }
button.capio-link:hover { filter: brightness(1.06); }
button.capio-link:active { filter: brightness(0.94); }
button.capio-link:focus-visible { outline: 2px solid @accent_lit; outline-offset: 2px; }
button.capio-link .rim { border-radius: 23px; box-shadow: inset 0 1px 0 rgba(255,255,255,0.5), inset 0 0 0 1px rgba(255,255,255,0.14); }
.capio-card .capio-hud.pair { padding: 0; }
.shown .capio-card .drop.pair { transition-delay: 260ms; }
button.capio-pair { all: unset; min-height: 46px; border-radius: 23px; font-size: 14px; font-weight: 600; }
button.capio-pair:hover { background-color: rgba(255,255,255,0.12); }
button.capio-pair:focus-visible { outline: 2px solid @accent_lit; outline-offset: 2px; }
button.capio-link.done { color: #0C5A2A; background: linear-gradient(#DDF6E5, #BFEACB); box-shadow: 0 6px 18px rgba(18,115,56,0.24); }
button.capio-link.plain { background: #333D4A; box-shadow: 0 6px 18px rgba(0,0,0,0.3); }
.capio-notice { border-radius: 22px; padding: 13px 18px 14px 14px; }
.capio-notice .title { font-size: 14px; font-weight: 600; }
.capio-notice .detail { font-size: 12.5px; }
.capio-notice button.capio-go { min-height: 34px; border-radius: 17px; }
"#;

pub fn load() {
    crate::record::windows::load_css(CSS);
}

pub type Glyph = &'static [(&'static str, bool)];
const LINK: Glyph = &[("M8.5 11.5a3 3 0 0 0 4.3 0l2.5-2.5a3 3 0 0 0-4.3-4.3l-1 1M11.5 8.5a3 3 0 0 0-4.3 0L4.7 11a3 3 0 0 0 4.3 4.3l1-1", false)];
const CHECK: Glyph = &[("M4.5 10.5l3.7 3.7 7.3-8", false)];
const PENCIL: &str = "M4 16l.8-3.5L13 4.3l2.7 2.7-8.2 8.2z";
const PAIR: Glyph = &[("M4.8 3.4h10.4a1.3 1.3 0 0 1 1.3 1.3v2.9a1.3 1.3 0 0 1-1.3 1.3H4.8a1.3 1.3 0 0 1-1.3-1.3V4.7a1.3 1.3 0 0 1 1.3-1.3zM4.8 11.1h10.4a1.3 1.3 0 0 1 1.3 1.3v2.9a1.3 1.3 0 0 1-1.3 1.3H4.8a1.3 1.3 0 0 1-1.3-1.3v-2.9a1.3 1.3 0 0 1 1.3-1.3z", false)];
const DRAW: Glyph = &[(PENCIL, true), (PENCIL, false)];
const TRIM: Glyph = &[("M4 14.5a2 2 0 1 0 4 0a2 2 0 1 0-4 0M12 14.5a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7.2 12.9 13.5 4M12.8 12.9 6.5 4", false)];
const FOLDED: &str = "M3 6.3a1.8 1.8 0 0 1 1.8-1.8h3l1.8 2h5.6A1.8 1.8 0 0 1 17 8.3v5.4a1.8 1.8 0 0 1-1.8 1.8H4.8A1.8 1.8 0 0 1 3 13.7z";
const FOLDER: Glyph = &[(FOLDED, true), (FOLDED, false)];
const PIN: Glyph = &[("M7 3.5h6l-.7 5 2.2 2.5h-9l2.2-2.5z", true), ("M7 3.5h6l-.7 5 2.2 2.5h-9l2.2-2.5zM10 11v5.5", false)];
pub const TRASH: Glyph =
    &[("M5.3 6l.7 9.8h8l.7-9.8z", true), ("M3.8 6h12.4M8 6V4.2h4V6M5.3 6l.7 9.8h8l.7-9.8", false)];
pub const CLOSE: Glyph = &[("M5.5 5.5l9 9M14.5 5.5l-9 9", false)];

/// A line icon (20 x 20, soft fill behind the lines) in the colour of the text around it.
pub fn glyph(parts: Glyph, size: i32, line: f64) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(size, size);
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.set_can_target(false);
    area.set_draw_func(move |a, cr, _, _| {
        let c = a.color();
        cr.scale(f64::from(size) / 20.0, f64::from(size) / 20.0);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.set_line_width(line);
        for (d, soft) in parts {
            let alpha = f64::from(c.alpha()) * if *soft { 0.26 } else { 1.0 };
            cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), alpha);
            icons::path(cr, d);
            let _ = if *soft { cr.fill() } else { cr.stroke() };
        }
    });
    area
}

// MARK: the card

/// The size on the card of a picture this large.
pub fn size_of(w: f64, h: f64) -> (i32, i32) {
    if w <= 0.0 || h <= 0.0 {
        return (WIDTH, 150);
    }
    (WIDTH, (f64::from(WIDTH) * h / w).round().clamp(110.0, 216.0) as i32)
}

/// As large as the card can show it, on a screen with two pixels to a point. For the saving thread.
pub fn small(picture: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
    let k = 2.0 * (f64::from(WIDTH) / w.max(1.0)).max(110.0 / h.max(1.0));
    if k >= 1.0 {
        return picture.clone();
    }
    image::imageops::thumbnail(picture, (w * k).ceil() as u32, (h * k).ceil() as u32)
}

/// Where the picture is while it shows itself: a long one goes past once, down and back up. `far`: how much sticks out.
fn pan(t: f64, far: f64) -> f64 {
    const WAIT: f64 = 1.2;
    const TURN: f64 = 1.7;
    let ease = |x: f64| x * x * (3.0 - 2.0 * x);
    let down = ease(((t - WAIT) / TURN).clamp(0.0, 1.0));
    let back = ease(((t - WAIT - TURN) / TURN).clamp(0.0, 1.0));
    far * (down - back)
}

pub struct Card {
    pub widget: gtk::Box,
    said: gtk::Box,
    link: LinkButton,
}

impl Card {
    pub fn new(phase: &Phase, record: &CaptureRecord, picture: Option<&gdk::Texture>) -> Card {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 11);
        widget.add_css_class("capio-card");
        let shot = gtk::Overlay::new();
        shot.add_css_class("shot");
        shot.set_child(Some(&view(record, picture)));
        let size = gtk::Label::new(Some(&size_text(record)));
        size.add_css_class("tag");
        size.set_halign(gtk::Align::End);
        size.set_valign(if record.kind == CaptureKind::Screenshot { gtk::Align::End } else { gtk::Align::Start });
        shot.add_overlay(&size);
        let said = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        said.add_css_class("tag");
        said.set_halign(gtk::Align::Start);
        said.set_valign(gtk::Align::End);
        shot.add_overlay(&said);
        connect_drag(&shot, record, picture);
        connect_menu(&shot, record);
        let before = again::shot_before(record.id).map(|b| b.picture);
        match before.as_ref().zip(picture) {
            Some((before, picture)) => widget.append(&over(&shot, before, picture)),
            None => widget.append(&shot),
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        let link = LinkButton::new(record);
        row.append(&link.button);
        row.append(&others(record));
        widget.append(&row);
        if before.is_some() {
            widget.append(&pair_button(record));
        }
        let card = Card { widget, said, link };
        card.set(phase, record);
        card
    }

    /// The same capture, one step further: uploading, or with its link.
    pub fn set(&self, phase: &Phase, record: &CaptureRecord) {
        while let Some(c) = self.said.first_child() {
            self.said.remove(&c);
        }
        if let Phase::TrimmedLink(_, detail) = phase {
            self.said.append(&gtk::Label::new(Some(detail)));
        } else {
            fill_copied(&self.said);
        }
        let spoken = match phase {
            Phase::Saved(title, detail) | Phase::TrimmedLink(title, detail) => format!("{title}. {detail}"),
            _ => format!("{}, {}", record.kind.title(), size_text(record)),
        };
        self.widget.update_property(&[gtk::accessible::Property::Label(&spoken)]);
        self.link.set(phase, record);
    }

    pub fn progress(&self, p: f64, record: &CaptureRecord) {
        self.link.progress(p, record);
    }
}

/// The picture of this area before this one peeks out behind it, a little turned.
fn over(shot: &gtk::Overlay, before: &gdk::Texture, picture: &gdk::Texture) -> gtk::Overlay {
    let (w, h) = size_of(picture.width().into(), picture.height().into());
    let before = before.clone();
    let earlier = Paint::new(w, h, move |s, w, h| sheet::sheet(s, &before, &Rect::new(0.0, 0.0, w, h), RADIUS, EDGE, 0.3));
    earlier.add_css_class("earlier");
    let both = gtk::Overlay::new();
    both.set_child(Some(&earlier));
    both.add_overlay(shot);
    both
}

/// The whole width of the card: what changed, in one picture.
fn pair_button(record: &CaptureRecord) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    words.set_halign(gtk::Align::Center);
    words.append(&glyph(PAIR, 18, 1.6));
    words.append(&gtk::Label::new(Some("Before and after")));
    let b = gtk::Button::builder().child(&words).hexpand(true).build();
    b.add_css_class("capio-pair");
    b.set_tooltip_text(Some("Both pictures of this area in one, as a new screenshot"));
    b.update_property(&[gtk::accessible::Property::Label("Before and after")]);
    let r = record.clone();
    b.connect_clicked(move |_| again::pair(crate::library::record(r.id).as_ref().unwrap_or(&r)));
    let pod = gtk::Box::default();
    ["capio-hud", "drop", "pair"].iter().for_each(|c| pod.add_css_class(c));
    pod.append(&b);
    pod
}

fn fill_copied(tag: &gtk::Box) {
    let check = glyph(CHECK, 14, 2.6);
    check.add_css_class("ok");
    tag.append(&check);
    tag.append(&gtk::Label::new(Some("Copied")));
}

/// It is on the clipboard.
pub fn copied_tag() -> gtk::Box {
    let tag = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    tag.add_css_class("tag");
    fill_copied(&tag);
    tag
}

fn size_text(r: &CaptureRecord) -> String {
    if r.kind != CaptureKind::Screenshot {
        return r.duration.map(naming::duration).unwrap_or_else(|| r.kind.title().into());
    }
    let ext = std::path::Path::new(&r.file_name).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
    let ext = if ext == "JPEG" { "JPG".into() } else { ext };
    format!("{}{} × {} {ext}", if r.is_long() { "Full page  " } else { "" }, r.pixel_width, r.pixel_height)
}

/// The picture with its white edge. The shadow falls outside the widget.
fn view(record: &CaptureRecord, picture: Option<&gdk::Texture>) -> gtk::Widget {
    let Some(picture) = picture.cloned() else {
        let empty = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        empty.set_size_request(WIDTH, 150);
        empty.add_css_class("capio-hud");
        return empty.upcast();
    };
    let natural = (f64::from(picture.width()), f64::from(picture.height()));
    let (w, h) = size_of(natural.0, natural.1);
    let shift = Rc::new(Cell::new(0.0));
    let at = shift.clone();
    let paint = Paint::new(w, h, move |s, w, h| {
        let r = Rect::new(0.0, 0.0, w, h);
        sheet::sheet(s, &picture, &r, RADIUS, EDGE, 0.36);
        if at.get() > 0.0 {
            // ponytail: drawn over the still one; the card is small and this lasts five seconds.
            s.push_rounded_clip(&gsk::RoundedRect::from_rect(sheet::bounds(&r), RADIUS as f32));
            let place = sheet::cover(natural, &r).offset(0.0, -at.get());
            s.append_scaled_texture(&picture, gsk::ScalingFilter::Trilinear, &sheet::bounds(&place));
            s.pop();
        }
    });
    let far = sheet::cover(natural, &Rect::new(0.0, 0.0, f64::from(w), f64::from(h))).h - f64::from(h);
    if record.is_long() && far > 0.0 && style::moves() {
        let start = Cell::new(None::<i64>);
        paint.add_tick_callback(move |p, clock| {
            let now = clock.frame_time();
            let t = (now - start.get().unwrap_or(now)) as f64 / 1e6;
            start.set(Some(start.get().unwrap_or(now)));
            let to = pan(t, far);
            if shift.replace(to) != to {
                p.queue_draw();
            }
            if t > 5.0 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
        });
    }
    paint.upcast()
}

/// Dragged into another app it is the saved file.
fn connect_drag(shot: &gtk::Overlay, record: &CaptureRecord, picture: Option<&gdk::Texture>) {
    let source = gtk::DragSource::new();
    source.set_actions(gdk::DragAction::COPY);
    let r = record.clone();
    source.connect_prepare(move |_, _, _| {
        let file = crate::library::path(&r);
        let list = file.exists().then(|| gdk::FileList::from_array(&[gio::File::for_path(file)]))?;
        Some(gdk::ContentProvider::for_value(&list.to_value()))
    });
    let picture = picture.cloned();
    source.connect_drag_begin(move |source, _| {
        toast::set_dragging(true);
        let Some(p) = &picture else { return };
        let (w, h) = size_of(p.width().into(), p.height().into());
        let r = Rect::new(2.0, 2.0, DRAGGED - 4.0, DRAGGED * f64::from(h) / f64::from(w) - 4.0);
        let s = gtk::Snapshot::new();
        sheet::sheet(&s, p, &r, 14.0, 2.0, 0.0);
        let size = graphene::Size::new(DRAGGED as f32, (r.h + 4.0) as f32);
        let icon = s.to_paintable(Some(&size));
        source.set_icon(icon.as_ref(), (DRAGGED / 2.0) as i32, (r.h / 2.0) as i32);
    });
    source.connect_drag_end(|_, _, _| toast::set_dragging(false));
    source.connect_drag_cancel(|_, _, _| {
        toast::set_dragging(false);
        false
    });
    shot.add_controller(source);
    shot.set_cursor_from_name(Some("grab"));
}

/// Right click on the picture.
fn connect_menu(shot: &gtk::Overlay, record: &CaptureRecord) {
    let group = gio::SimpleActionGroup::new();
    let add = |name: &str, run: fn(&CaptureRecord)| {
        let (action, id, old) = (gio::SimpleAction::new(name, None), record.id, record.clone());
        action.connect_activate(move |_, _| run(crate::library::record(id).as_ref().unwrap_or(&old)));
        group.add_action(&action);
    };
    add("copy", |r| super::clipboard::copy_file(&crate::library::path(r)));
    add("show", |r| super::desktop::show_in_folder(&crate::library::path(r)));
    add("open", |r| {
        if let Some(l) = &r.link {
            super::desktop::open_uri(l);
        }
    });
    add("unlink", crate::library::delete_upload);
    shot.insert_action_group("card", Some(&group));
    let (right, id) = (gtk::GestureClick::new(), record.id);
    right.set_button(gdk::BUTTON_SECONDARY);
    right.connect_pressed(move |g, _, x, y| {
        let Some(shot) = g.widget() else { return };
        let menu = gio::Menu::new();
        menu.append(Some("Copy"), Some("card.copy"));
        menu.append(Some("Show in Folder"), Some("card.show"));
        if crate::library::record(id).is_some_and(|r| r.link.is_some()) {
            let link = gio::Menu::new();
            link.append(Some("Open Link"), Some("card.open"));
            link.append(Some("Delete Link"), Some("card.unlink"));
            menu.append_section(None, &link);
        }
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.set_parent(&shot);
        popover.set_has_arrow(false);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        toast::set_dragging(true); // it stays as long as the menu is open
        popover.connect_closed(|p| {
            toast::set_dragging(false);
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent()); // after the action it runs
        });
        popover.popup();
    });
    shot.add_controller(right);
}

fn round(parts: Glyph, tip: &str, closes: bool, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("capio-btn");
    b.set_valign(gtk::Align::Center);
    b.set_child(Some(&glyph(parts, 20, 1.6)));
    b.set_tooltip_text(Some(tip));
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    // The action first: it may still need the place of the card.
    b.connect_clicked(move |_| {
        action();
        if closes {
            toast::hide();
        }
    });
    b
}

/// Draw or Trim, Pin, Delete. Everything but a look in the folder is the end of the card.
fn others(record: &CaptureRecord) -> gtk::Box {
    let pod = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    ["capio-hud", "drop", "right"].iter().for_each(|c| pod.add_css_class(c));
    pod.set_size_request(-1, BAR);
    let on = |run: fn(&CaptureRecord)| {
        let r = record.clone();
        // The card may be older than the link it got meanwhile.
        move || run(crate::library::record(r.id).as_ref().unwrap_or(&r))
    };
    pod.append(&match record.kind {
        CaptureKind::Screenshot => round(DRAW, "Draw", true, on(crate::capture::edit_image)),
        CaptureKind::Screencast => round(TRIM, "Trim", true, on(crate::record::trim_window::open)),
        CaptureKind::Gif => {
            round(FOLDER, "Show in Folder", false, on(|r| super::desktop::show_in_folder(&crate::library::path(r))))
        }
    });
    pod.append(&round(PIN, "Pin on screen", true, on(|r| crate::capture::pin(r, toast::picture_rect()))));
    pod.append(&round(TRASH, "Delete", true, on(crate::library::delete)));
    pod
}

/// Copy link; while it uploads the button is the progress, then it says the link is on the clipboard.
struct LinkButton {
    button: gtk::Button,
    fill: Paint,
    symbol: gtk::Box,
    label: gtk::Label,
    /// How far the upload is; None when it does not run.
    done: Rc<Cell<Option<f64>>>,
    phase: Rc<std::cell::RefCell<Phase>>,
}

impl LinkButton {
    fn new(record: &CaptureRecord) -> LinkButton {
        let done = Rc::new(Cell::new(None));
        let d = done.clone();
        let fill = Paint::new(-1, BAR, move |s, w, h| {
            let Some(p) = d.get() else { return };
            let c = style::accent().shades();
            let color = |c: Rgba| gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, 1.0);
            s.push_rounded_clip(&gsk::RoundedRect::from_rect(graphene::Rect::new(0.0, 0.0, w as f32, h as f32), (h / 2.0) as f32));
            s.append_color(&color(c.track), &graphene::Rect::new(0.0, 0.0, w as f32, h as f32));
            let stops = [(0.0, c.high), (0.5, c.base), (1.0, c.low)].map(|(at, c)| gsk::ColorStop::new(at, color(c)));
            let part = graphene::Rect::new(0.0, 0.0, (w * p) as f32, h as f32);
            s.append_linear_gradient(&part, &graphene::Point::new(0.0, 0.0), &graphene::Point::new(0.0, h as f32), &stops);
            s.pop();
        });
        let rim = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        rim.add_css_class("rim");
        rim.set_can_target(false);
        let words = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        words.set_halign(gtk::Align::Center);
        words.set_valign(gtk::Align::Center);
        let (symbol, label) = (gtk::Box::new(gtk::Orientation::Horizontal, 0), gtk::Label::new(None));
        words.append(&symbol);
        words.append(&label);
        let all = gtk::Overlay::new();
        all.set_child(Some(&fill));
        [rim.upcast_ref::<gtk::Widget>(), words.upcast_ref()].iter().for_each(|w| all.add_overlay(*w));
        let button = gtk::Button::new();
        ["capio-link", "drop"].iter().for_each(|c| button.add_css_class(c));
        button.set_hexpand(true);
        button.set_child(Some(&all));
        let phase = Rc::new(std::cell::RefCell::new(Phase::Info(String::new(), String::new())));
        let (r, now) = (record.clone(), phase.clone());
        button.connect_clicked(move |_| {
            let phase = now.borrow().clone();
            let latest = crate::library::record(r.id).unwrap_or_else(|| r.clone());
            match phase {
                Phase::Uploading(..) => {}
                Phase::Link(link) => super::clipboard::copy_text(&link),
                Phase::TrimmedLink(..) => crate::library::delete_upload(&latest),
                _ => crate::library::upload_from_card(&latest),
            }
        });
        LinkButton { button, fill, symbol, label, done, phase }
    }

    fn set(&self, phase: &Phase, record: &CaptureRecord) {
        self.phase.replace(phase.clone());
        let (class, symbol, title, tip) = match phase {
            Phase::Uploading(_, p) => {
                self.symbol.set_visible(false);
                return self.progress(*p, record);
            }
            Phase::Link(link) => ("done", CHECK, "Link copied", format!("{link}\nClick to copy it again")),
            Phase::TrimmedLink(..) => ("plain", LINK, "Delete link", "The link shows the old video until you delete it".into()),
            _ => ("", LINK, "Copy link", "Upload it and copy a link that works for a week".into()),
        };
        self.done.set(None);
        self.fill.queue_draw();
        for c in ["done", "plain"] {
            if c == class { self.button.add_css_class(c) } else { self.button.remove_css_class(c) }
        }
        while let Some(c) = self.symbol.first_child() {
            self.symbol.remove(&c);
        }
        self.symbol.append(&glyph(symbol, 18, 2.0));
        self.symbol.set_visible(true);
        self.say(title, &tip);
    }

    fn progress(&self, p: f64, record: &CaptureRecord) {
        self.done.set(Some(p));
        self.fill.queue_draw();
        self.say(&format!("Uploading {}%", (p * 100.0).round() as i32), &naming::upload_progress(p, record.bytes));
    }

    fn say(&self, title: &str, tip: &str) {
        self.label.set_text(title);
        self.button.set_tooltip_text(Some(tip));
        self.button.update_property(&[gtk::accessible::Property::Label(title)]);
    }
}

// MARK: the notice

fn words(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l.set_hexpand(true);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_max_width_chars(20); // or a long text makes the notice wider
    l
}

/// Only words: what went wrong, what is going on, or that Capio is new.
pub fn notice(phase: &Phase) -> gtk::Box {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 11);
    ["capio-hud", "capio-notice"].iter().for_each(|c| all.add_css_class(c));
    all.set_size_request(NOTICE, -1);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 11);
    let mark: gtk::Widget = match phase {
        Phase::Error(..) => gtk::Image::builder().icon_name("dialog-warning-symbolic").pixel_size(24).build().upcast(),
        Phase::Working(..) => gtk::Spinner::builder().spinning(true).build().upcast(),
        _ => gtk::Image::builder().icon_name("net.solutionmax.capio").pixel_size(30).build().upcast(),
    };
    mark.set_size_request(30, 30);
    mark.set_valign(gtk::Align::Start);
    head.append(&mark);
    let (title, detail) = phase.words();
    let text = gtk::Box::new(gtk::Orientation::Vertical, 3);
    text.append(&words(&title, "title"));
    let detail = words(&detail, "detail");
    detail.add_css_class("dim");
    text.append(&detail);
    head.append(&text);
    all.append(&head);
    if let Phase::Updated(version) = phase {
        let url = format!("https://github.com/Solutionmax/capio/releases/tag/v{version}");
        let new = gtk::Button::with_label("What's new");
        new.add_css_class("capio-go");
        new.connect_clicked(move |_| {
            toast::hide();
            super::desktop::open_uri(&url);
        });
        all.append(&new);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_as_high_as_its_picture_within_limits() {
        assert_eq!(size_of(1600.0, 1000.0), (300, 188));
        assert_eq!(size_of(3000.0, 200.0), (300, 110), "a strip keeps room for the words on it");
        assert_eq!(size_of(1200.0, 9000.0), (300, 216), "a long page shows its top");
        assert_eq!(size_of(0.0, 0.0), (300, 150));
        assert_eq!(small(&image::RgbaImage::new(1200, 9000)).dimensions(), (600, 4500));
        assert_eq!(small(&image::RgbaImage::new(3000, 200)).dimensions(), (3000, 200), "all of its height is needed");
    }

    #[test]
    fn a_long_picture_goes_down_and_comes_back() {
        assert_eq!(pan(1.0, 900.0), 0.0);
        assert!((pan(2.05, 900.0) - 450.0).abs() < 1.0);
        assert!((pan(2.9, 900.0) - 900.0).abs() < 0.001);
        assert_eq!(pan(4.7, 900.0), 0.0);
    }
}
