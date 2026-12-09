//! Mirrors Capio/EditImageWindow.swift and EditCanvas.swift: an older screenshot with the capture tool strip;
//! Save as New keeps the original. Drawings are kept in picture points (top left origin), the space the export
//! uses, so the saved file looks like the window at any size. The drawing logic is the overlay's `Canvas`, with
//! the whole picture as the selection.
use super::canvas::{Canvas, Down, Key, OverlayAction, Outcome};
use super::tool_strip::{self, StripPick, ToolStrip};
use super::{export, render, style};
use crate::core::annotation::{self, Palette, Rgba, Tool};
use crate::core::geometry::{Point, Rect, Size};
use crate::core::history::CaptureRecord;
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use uuid::Uuid;

const MIN: Size = Size::new(640.0, 420.0);
const SIDE: f64 = 24.0;
const TOP: f64 = 76.0;
const BOTTOM: f64 = 60.0;

thread_local! {
    static OPEN: RefCell<HashMap<Uuid, Rc<Editor>>> = RefCell::new(HashMap::new());
}

/// Opens the record in its own window, or brings its window forward when it is already open.
pub fn open(record: &CaptureRecord) {
    if let Some(e) = OPEN.with(|o| o.borrow().get(&record.id).cloned()) {
        e.window.present();
        return;
    }
    let path = crate::library::path(record);
    let record = record.clone();
    glib::spawn_future_local(async move {
        let loaded = gio::spawn_blocking(move || load(&path)).await.ok().flatten();
        let Some((image, scale)) = loaded else {
            crate::ui::toast::error(
                "Could not open the screenshot",
                "It was moved or deleted in Files, or it is not a picture.",
            );
            return;
        };
        let scale = scale.unwrap_or_else(screen_scale);
        if OPEN.with(|o| o.borrow().contains_key(&record.id)) {
            return;
        }
        let editor = Editor::new(&record, image, scale);
        editor.window.present();
        OPEN.with(|o| o.borrow_mut().insert(record.id, editor));
    });
}

/// The picture and its scale from its density (None when the file does not say).
fn load(path: &std::path::Path) -> Option<(image::RgbaImage, Option<f64>)> {
    let bytes = std::fs::read(path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some((image, export::density_scale(&bytes)))
}

fn screen_scale() -> f64 {
    super::frozen::monitors().first().map_or(2.0, |(m, _)| m.scale())
}

/// "Screenshot 30 Nov 10:42": a capture in a window title (CaptureNaming.title).
pub fn title(record: &CaptureRecord) -> String {
    let local = record.created_at.with_timezone(&chrono::Local);
    format!("{} {}", record.kind.title(), local.format("%-d %b %H:%M"))
}

/// Big enough for the picture at its own size, within most of the screen.
pub fn content_size(picture: Size, screen: Size) -> Size {
    let w = (picture.w + 2.0 * SIDE).max(MIN.w).min(screen.w * 0.85);
    let h = (picture.h + TOP + BOTTOM).max(MIN.h).min(screen.h * 0.85);
    Size::new(w.round(), h.round())
}

/// Where the picture sits in a view of `bounds`: fitted, centred, never enlarged.
pub fn picture_rect(picture: Size, bounds: Size) -> Rect {
    if picture.w <= 0.0 || picture.h <= 0.0 {
        return Rect::default();
    }
    let fit = (bounds.w / picture.w).min(bounds.h / picture.h).min(1.0);
    let (w, h) = ((picture.w * fit).round(), (picture.h * fit).round());
    Rect::new(((bounds.w - w) / 2.0).round(), ((bounds.h - h) / 2.0).round(), w, h)
}

struct Editor {
    window: gtk::Window,
    root: gtk::Overlay,
    area: gtk::DrawingArea,
    strip: ToolStrip,
    save: gtk::Button,
    canvas: RefCell<Canvas>,
    surface: Option<cairo::ImageSurface>,
    size: Size,
    scale: f64,
    text: RefCell<Option<(gtk::Entry, Point)>>,
    discarded: Cell<bool>,
}

impl Editor {
    fn new(record: &CaptureRecord, image: image::RgbaImage, scale: f64) -> Rc<Editor> {
        style::load();
        let scale = scale.max(1.0);
        let size = Size::new(f64::from(image.width()) / scale, f64::from(image.height()) / scale);
        let bounds = Rect::new(0.0, 0.0, size.w, size.h);
        let surface = export::to_surface(&image).ok();
        let mut canvas = Canvas::new(bounds, Arc::new(image), scale, Palette::stored(crate::prefs::get().draw_color));
        canvas.selection = Some(bounds);
        canvas.tool = Some(Tool::Arrow);
        let screen = super::frozen::monitors().first().map_or(Size::new(1440.0, 900.0), |(_, f)| f.size());
        let content = content_size(size, screen);
        let window = super::app_window(
            gtk::Window::builder()
                .title(format!("Edit Image · {}", title(record)))
                .default_width(content.w as i32)
                .default_height(content.h as i32)
                .build(),
        );
        let editor = Rc::new_cyclic(|me: &std::rc::Weak<Editor>| {
            let me = me.clone();
            Editor {
                window,
                root: gtk::Overlay::new(),
                area: gtk::DrawingArea::new(),
                strip: ToolStrip::new(move |pick| {
                    if let Some(e) = me.upgrade() {
                        e.picked(pick);
                    }
                }),
                save: gtk::Button::with_label("Save as New"),
                canvas: RefCell::new(canvas),
                surface,
                size,
                scale,
                text: RefCell::new(None),
                discarded: Cell::new(false),
            }
        });
        editor.build(record.id);
        editor.refresh();
        editor
    }

    fn build(self: &Rc<Self>, id: Uuid) {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.set_size_request(MIN.w as i32, MIN.h as i32);
        self.strip.area.set_halign(gtk::Align::Center);
        self.strip.area.set_margin_top((18.0 - tool_strip::MARGIN) as i32);
        column.append(&self.strip.area);
        // Margins on the holder, so the picture and the text field share one coordinate space.
        self.root.set_vexpand(true);
        self.root.set_hexpand(true);
        self.root.set_margin_start(SIDE as i32);
        self.root.set_margin_end(SIDE as i32);
        let strip_bottom = 18.0 + tool_strip::size().h + tool_strip::MARGIN;
        self.root.set_margin_top((TOP - strip_bottom) as i32);
        self.root.set_child(Some(&self.area));
        column.append(&self.root);
        column.append(&self.buttons());
        self.window.set_child(Some(&column));
        let me = Rc::downgrade(self);
        self.area.set_draw_func(move |_, cr, w, h| {
            if let Some(e) = me.upgrade() {
                e.draw(cr, Size::new(f64::from(w), f64::from(h)));
            }
        });
        let me = Rc::downgrade(self);
        self.root.connect_get_child_position(move |_, child| {
            let e = me.upgrade()?;
            let (entry, anchor) = e.text.borrow().clone()?;
            if entry.upcast_ref::<gtk::Widget>() != child {
                return None;
            }
            let v = e.to_view(anchor);
            let (_, natural) = child.preferred_size();
            Some(gdk::Rectangle::new((v.x - 3.0) as i32, (v.y - 3.0) as i32, natural.width(), natural.height()))
        });
        self.connect_mouse();
        self.connect_keys();
        let me = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            let Some(e) = me.upgrade() else { return glib::Propagation::Proceed };
            if e.has_changes() && !e.discarded.get() {
                e.ask_to_discard();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.window.connect_destroy(move |_| {
            OPEN.with(|o| o.borrow_mut().remove(&id));
        });
    }

    /// Cancel and Save as New, bottom right.
    fn buttons(self: &Rc<Self>) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.set_halign(gtk::Align::End);
        row.set_margin_end(16 + 2);
        row.set_margin_bottom(14 + 2);
        row.set_margin_top((BOTTOM - 14.0 - 2.0 - 28.0) as i32);
        let cancel = gtk::Button::with_label("Cancel");
        cancel.add_css_class("capio-win-btn");
        cancel.set_tooltip_text(Some("Close without saving (Esc)"));
        let me = Rc::downgrade(self);
        cancel.connect_clicked(move |_| {
            if let Some(e) = me.upgrade() {
                e.cancel();
            }
        });
        self.save.add_css_class("capio-win-btn");
        self.save.add_css_class("primary");
        self.save.set_tooltip_text(Some("Save as a new screenshot (Return); the original stays as it is"));
        let me = Rc::downgrade(self);
        self.save.connect_clicked(move |_| {
            if let Some(e) = me.upgrade() {
                e.save_as_new();
            }
        });
        for b in [&cancel, &self.save] {
            b.set_focus_on_click(false);
            row.append(b);
        }
        row
    }

    fn view_size(&self) -> Size {
        Size::new(f64::from(self.area.width()), f64::from(self.area.height()))
    }

    fn zoom(&self) -> f64 {
        let r = picture_rect(self.size, self.view_size());
        if self.size.w > 0.0 { r.w / self.size.w } else { 1.0 }
    }

    fn to_picture(&self, v: Point) -> Point {
        let r = picture_rect(self.size, self.view_size());
        let z = self.zoom();
        Point::new((v.x - r.x) / z, (v.y - r.y) / z)
    }

    fn to_view(&self, p: Point) -> Point {
        let r = picture_rect(self.size, self.view_size());
        let z = self.zoom();
        Point::new(r.x + p.x * z, r.y + p.y * z)
    }

    fn draw(&self, cr: &cairo::Context, bounds: Size) {
        let r = picture_rect(self.size, bounds);
        let Some(surface) = self.surface.as_ref() else { return };
        let _ = cr.save();
        cr.rectangle(r.x, r.y, r.w, r.h);
        cr.clip();
        cr.translate(r.x, r.y);
        let pixels = r.w / f64::from(surface.width().max(1));
        cr.scale(pixels, pixels);
        let _ = cr.set_source_surface(surface, 0.0, 0.0);
        cr.source().set_filter(cairo::Filter::Good);
        let _ = cr.paint();
        let _ = cr.restore();
        let _ = cr.save();
        cr.rectangle(r.x, r.y, r.w, r.h);
        cr.clip();
        cr.translate(r.x, r.y);
        cr.scale(self.zoom(), self.zoom());
        render::draw_all(cr, &self.canvas.borrow().marks());
        let _ = cr.restore();
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.25);
        cr.set_line_width(1.0);
        let e = r.inset(-0.5, -0.5);
        cr.rectangle(e.x, e.y, e.w, e.h);
        let _ = cr.stroke();
    }

    fn connect_mouse(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        drag.set_button(1);
        let me = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, y| {
            if let Some(e) = me.upgrade() {
                e.down(Point::new(x, y));
            }
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_update(move |g, dx, dy| {
            let (Some(e), Some((x, y))) = (me.upgrade(), g.start_point()) else { return };
            let p = e.to_picture(Point::new(x + dx, y + dy));
            if e.canvas.borrow_mut().mouse_dragged(p) {
                e.area.queue_draw();
            }
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_end(move |g, dx, dy| {
            let (Some(e), Some((x, y))) = (me.upgrade(), g.start_point()) else { return };
            let p = e.to_picture(Point::new(x + dx, y + dy));
            e.canvas.borrow_mut().mouse_up(p, None);
            e.refresh();
        });
        self.area.add_controller(drag);
        let motion = gtk::EventControllerMotion::new();
        let me = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            let Some(e) = me.upgrade() else { return };
            let over = picture_rect(e.size, e.view_size()).contains(Point::new(x, y));
            let text = e.canvas.borrow().tool == Some(Tool::Text);
            e.area.set_cursor_from_name(Some(match (over, text) {
                (false, _) => "default",
                (true, true) => "text",
                (true, false) => "crosshair",
            }));
        });
        self.area.add_controller(motion);
    }

    fn down(&self, v: Point) {
        self.commit_text();
        gtk::prelude::GtkWindowExt::set_focus(&self.window, None::<&gtk::Widget>);
        if !picture_rect(self.size, self.view_size()).contains(v) {
            return;
        }
        let out = self.canvas.borrow_mut().press_to_draw(self.to_picture(v));
        match out {
            Down::BeginText(at) => self.begin_text(at),
            _ => self.refresh(),
        }
    }

    fn connect_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, keyval, _, state| {
            let Some(e) = me.upgrade() else { return glib::Propagation::Proceed };
            e.key(keyval, state)
        });
        self.window.add_controller(keys);
    }

    /// The overlay's keys: a tool letter, 1 to 5 for a colour, Ctrl Z. Return saves, Esc cancels.
    fn key(&self, keyval: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        if self.text.borrow().is_some() {
            return glib::Propagation::Proceed;
        }
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let key = match keyval {
            gdk::Key::Escape => Key::Escape,
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => Key::Return,
            _ => match keyval.to_lower().to_unicode() {
                Some('z') if ctrl => Key::Ctrl('z'),
                Some(c) if !ctrl && !state.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK) => {
                    Key::Char(c)
                }
                _ => return glib::Propagation::Proceed,
            },
        };
        let out = self.canvas.borrow_mut().key(key, false);
        match out {
            Outcome::Ignored => return glib::Propagation::Proceed,
            Outcome::Finish(OverlayAction::Cancel) => self.cancel(),
            Outcome::Finish(_) => self.save_as_new(),
            _ => self.refresh(),
        }
        glib::Propagation::Stop
    }

    fn picked(&self, pick: StripPick) {
        match pick {
            // Unlike the overlay, a second click keeps the tool: there is no selection to move here.
            StripPick::Tool(t) => {
                self.commit_text();
                self.canvas.borrow_mut().tool = Some(t);
            }
            StripPick::Color(c) => {
                self.canvas.borrow_mut().pick_color(c);
                if let Some((entry, _)) = self.text.borrow().as_ref() {
                    entry.set_attributes(&style::entry_attributes(annotation::TEXT_SIZE * self.zoom(), c));
                }
            }
            StripPick::Undo => {
                self.canvas.borrow_mut().undo_last();
            }
        }
        self.refresh();
    }

    /// The strip and Save follow the canvas: active tool and colour, undo, something to save.
    fn refresh(&self) {
        {
            let c = self.canvas.borrow();
            self.strip.show(c.tool, c.color, c.can_undo());
        }
        self.save.set_sensitive(self.has_changes());
        self.area.queue_draw();
    }

    /// Something to save: a drawing, or text still being typed.
    fn has_changes(&self) -> bool {
        let typing = self.text.borrow().as_ref().is_some_and(|(e, _)| !e.text().trim().is_empty());
        self.canvas.borrow().can_undo() || typing
    }

    // MARK: text

    fn begin_text(&self, at: Point) {
        let color: Rgba = self.canvas.borrow().color;
        let size = annotation::TEXT_SIZE * self.zoom();
        let entry = gtk::Entry::new();
        entry.add_css_class("capio-text");
        entry.set_has_frame(false);
        entry.set_attributes(&style::entry_attributes(size, color));
        entry.set_placeholder_text(Some("Type, then Return"));
        entry.set_size_request(280, (size + 10.0) as i32);
        let win = self.window.downgrade();
        entry.connect_activate(move |_| {
            // Return ends the text; the editor commits it on the next press or here through the window.
            if let Some(w) = win.upgrade() {
                gtk::prelude::GtkWindowExt::set_focus(&w, None::<&gtk::Widget>);
            }
        });
        let id_window = self.window.clone();
        entry.connect_changed(move |e| {
            super::overlay::fit_entry(e, size);
            if let Some(editor) = editor_for(&id_window) {
                editor.save.set_sensitive(true);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let id_window = self.window.clone();
        keys.connect_key_pressed(move |_, keyval, _, _| {
            if keyval != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            if let Some(editor) = editor_for(&id_window) {
                editor.drop_text();
            }
            glib::Propagation::Stop
        });
        entry.add_controller(keys);
        let focus = gtk::EventControllerFocus::new();
        let id_window = self.window.clone();
        focus.connect_leave(move |_| {
            if let Some(editor) = editor_for(&id_window) {
                editor.commit_text();
            }
        });
        entry.add_controller(focus);
        *self.text.borrow_mut() = Some((entry.clone(), at));
        self.root.add_overlay(&entry);
        entry.grab_focus();
    }

    fn commit_text(&self) {
        let Some((entry, anchor)) = self.text.borrow_mut().take() else { return };
        self.canvas.borrow_mut().commit_text(anchor, &entry.text());
        self.root.remove_overlay(&entry);
        self.refresh();
    }

    fn drop_text(&self) {
        let Some((entry, _)) = self.text.borrow_mut().take() else { return };
        self.root.remove_overlay(&entry);
        gtk::prelude::GtkWindowExt::set_focus(&self.window, None::<&gtk::Widget>);
        self.refresh();
    }

    // MARK: cancel and save

    /// Cancel, Esc or the close button. Closes at once when nothing was drawn; new drawings are not thrown away unasked.
    fn cancel(&self) {
        if self.has_changes() {
            self.ask_to_discard();
        } else {
            self.window.close();
        }
    }

    /// Keep Editing is the default (Return); Discard closes without saving.
    fn ask_to_discard(&self) {
        let dialog = gtk::AlertDialog::builder()
            .message("Discard your drawings?")
            .detail("The screenshot stays as it was.")
            .buttons(["Keep Editing", "Discard"])
            .default_button(0)
            .cancel_button(0)
            .modal(true)
            .build();
        let window = self.window.clone();
        dialog.choose(Some(&self.window), gio::Cancellable::NONE, move |answer| {
            if answer != Ok(1) {
                return;
            }
            if let Some(editor) = editor_for(&window) {
                editor.discarded.set(true);
            }
            window.close();
        });
    }

    /// A new screenshot next to the original, through the usual steps: folder, clipboard, text, notice.
    fn save_as_new(&self) {
        self.commit_text();
        if !self.has_changes() {
            return;
        }
        let Some(out) = self.canvas.borrow().export() else {
            crate::ui::toast::error(
                "Could not save the picture",
                "The drawings could not be added. The original is unchanged.",
            );
            return;
        };
        crate::library::save_screenshot(out, self.scale);
        self.discarded.set(true);
        self.window.close();
    }
}

/// The editor that owns `window` (for callbacks that must not keep it alive).
fn editor_for(window: &gtk::Window) -> Option<Rc<Editor>> {
    OPEN.with(|o| o.borrow().values().find(|e| &e.window == window).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_and_picture_sizes_follow_the_mac() {
        let screen = Size::new(1440.0, 900.0);
        assert_eq!(content_size(Size::new(300.0, 200.0), screen), MIN, "at least 640 x 420");
        assert_eq!(content_size(Size::new(800.0, 500.0), screen), Size::new(848.0, 636.0));
        assert_eq!(content_size(Size::new(3000.0, 2000.0), screen), Size::new(1224.0, 765.0), "85 percent of the screen");
        assert_eq!(picture_rect(Size::new(200.0, 100.0), Size::new(400.0, 400.0)), Rect::new(100.0, 150.0, 200.0, 100.0));
        assert_eq!(picture_rect(Size::new(800.0, 400.0), Size::new(400.0, 400.0)), Rect::new(0.0, 100.0, 400.0, 200.0));
    }
}
