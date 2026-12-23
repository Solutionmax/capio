//! Mirrors `OverlayWindow` and `OverlayRoot` in Capio/Overlay.swift: one full screen window per monitor with the frozen
//! picture, the canvas and the bar. What the mouse and the keys do to the selection is in `Canvas`, what they do to the
//! capture in `choosing`; this file wires GTK to both.
use super::bar::{Bar, OnPress};
use super::canvas::{Canvas, Down, Key, Outcome};
use super::canvas_drawing::{self, Scene};
use super::countdown::{self, Count};
use super::draw_model::{DrawEvent, DrawModel};
use super::frozen::Frozen;
use super::hide_pill::HidePill;
use super::reading::Reader;
use super::{Mode, choosing, colour_panel, glass, style, taking};
use crate::core::annotation::Tool;
use crate::core::geometry::{Point, Rect, SelectionMath};
use crate::core::look::dim_alpha;
use crate::core::private_details::{CoverChoice, PrivateChoice};
use crate::helper;
use crate::record::bubble::Bubble;
use crate::ui::style::moves;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, gsk};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// How often the window under the mouse is asked for while choosing (a D-Bus call each time).
const HOVER_EVERY: Duration = Duration::from_millis(40);

#[path = "overlay_text.rs"]
mod text;

pub struct Overlay {
    pub index: usize,
    pub frozen: Frozen,
    pub window: gtk::Window,
    root: gtk::Overlay,
    picture: gtk::Picture,
    scene: Scene,
    pub bar: Bar,
    pub model: Rc<DrawModel>,
    pub canvas: RefCell<Canvas>,
    text: RefCell<Option<(gtk::Entry, Point)>>,
    count: Cell<Option<Count>>,
    /// The webcam of a video that is being set up.
    bubble: RefCell<Option<Bubble>>,
    /// Where the mouse is, and whether the window there still has to be asked for.
    mouse: Cell<Point>,
    asks: Cell<bool>,
    runs: Cell<bool>,
    cursor: Cell<&'static str>,
    me: Weak<Overlay>,
    /// What stands on the picture (`read_step`): who reads it, the pill about what is private, when Hide at once covers it,
    /// and the words for Text.
    pub(super) reader: Rc<Reader>,
    pub(super) pill: Rc<HidePill>,
    pub(super) soon: Cell<Option<glib::SourceId>>,
    pub(super) words: RefCell<Option<gsk::RenderNode>>,
    /// It is gone from the screen, but its picture is still read: the covers have to be in what is saved.
    pub(super) is_kept: Cell<bool>,
}

impl Overlay {
    pub fn new(index: usize, frozen: Frozen, mode: Mode, quick: bool, on_press: OnPress) -> Rc<Overlay> {
        style::load();
        let bounds = Rect::new(0.0, 0.0, frozen.frame.w, frozen.frame.h);
        let mut canvas = Canvas::new(bounds, frozen.image.clone(), frozen.scale, crate::prefs::inks());
        canvas.mode = mode;
        canvas.quick = quick;
        canvas.hide.style = CoverChoice::from_stored(&crate::prefs::get().covers);
        canvas.hide.is_auto = taking::choice() == PrivateChoice::Hide;
        let root = gtk::Overlay::new();
        let overlay = Rc::new_cyclic(|me: &Weak<Overlay>| {
            let (at, asks) = (me.clone(), me.clone());
            let model = DrawModel::new(move |model, event| {
                if let Some(o) = at.upgrade() {
                    o.drawn(model, event);
                }
            });
            let pill = HidePill::new(&root, move |ask| {
                if let Some(o) = asks.upgrade() {
                    o.asked(ask);
                }
            });
            Overlay {
                index,
                window: super::app_window(gtk::Window::builder().decorated(false).build()),
                root,
                picture: picture(&frozen),
                scene: Scene::new(),
                bar: Bar::new(mode, Some(&model), on_press),
                model,
                frozen,
                canvas: RefCell::new(canvas),
                text: RefCell::new(None),
                count: Cell::new(None),
                bubble: RefCell::new(None),
                mouse: Cell::new(Point::default()),
                asks: Cell::new(false),
                runs: Cell::new(false),
                cursor: Cell::new("crosshair"),
                me: me.clone(),
                reader: Rc::default(),
                pill,
                soon: Cell::new(None),
                words: RefCell::new(None),
                is_kept: Cell::new(false),
            }
        });
        overlay.build();
        overlay
    }

    fn build(self: &Rc<Self>) {
        let w = &self.window;
        w.add_css_class("capio-clear");
        helper::tag(w, &format!("overlay-{}", self.index));
        w.set_default_size(self.frozen.frame.w as i32, self.frozen.frame.h as i32);
        self.root.set_child(Some(&self.picture));
        self.scene.set_cursor_from_name(Some("crosshair"));
        // It has the keyboard, or GTK would give that to the first button of the bar.
        self.scene.set_focusable(true);
        self.scene.update_property(&[gtk::accessible::Property::Label("Drag to select an area, click to take a window")]);
        self.scene.insert_before(&self.root, Some(&self.pill.widget));
        // Above the bar: the menu of the pill can come over it.
        self.root.add_overlay(&self.bar.widget);
        self.bar.widget.insert_before(&self.root, Some(&self.pill.widget));
        if let Some(dot) = self.bar.dot() {
            colour_panel::attach(&self.root, &self.model, dot);
        }
        let me = Rc::downgrade(self);
        self.bar.widget.on_frames(move || {
            if let Some(o) = me.upgrade().filter(|o| o.canvas.borrow().counting) {
                o.reach_bar();
            }
        });
        let me = Rc::downgrade(self);
        self.root.connect_get_child_position(move |_, child| {
            let o = me.upgrade()?;
            if o.pill.widget.upcast_ref::<gtk::Widget>() == child {
                return o.pill.place();
            }
            let (entry, at) = o.text.borrow().clone()?;
            if entry.upcast_ref::<gtk::Widget>() != child {
                return None;
            }
            let (_, natural) = child.preferred_size();
            let tag = o.typing_tag()?;
            let y = tag.mid_y() - f64::from(natural.height()) / 2.0;
            Some(gdk::Rectangle::new(at.x.round() as i32, y.round() as i32, natural.width(), natural.height()))
        });
        w.set_child(Some(&self.root));
        let me = Rc::downgrade(self);
        self.scene.set_draw(move |s| {
            if let Some(o) = me.upgrade() {
                o.draw(s);
            }
        });
        self.connect_mouse();
        self.connect_keys();
        self.keep_keyboard();
        self.scene.grab_focus();
    }

    /// A notice that opens over it can take the keyboard (it does with the helper of 0.9.6): Tab, Return and Esc would
    /// do nothing until it is gone. The overlay asks for it back.
    fn keep_keyboard(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |w| {
            if w.is_active() {
                return;
            }
            let me = me.clone();
            // GTK tells who lost it before it tells who has it.
            glib::timeout_add_local_once(Duration::from_millis(60), move || {
                let is_notice = |w: &gtk::Widget| {
                    w.downcast_ref::<gtk::Window>().is_some_and(|w| w.is_active() && w.title().is_some_and(|t| t == "capio:toast"))
                };
                if let Some(o) = me.upgrade().filter(|o| o.window.is_visible() && gtk::Window::list_toplevels().iter().any(is_notice)) {
                    o.focus();
                }
            });
        });
    }

    /// Full screen on its monitor; `key` also gets the keyboard (Wayland needs the helper for that).
    pub fn present(&self, key: bool) {
        self.window.fullscreen_on_monitor(&self.frozen.monitor);
        self.fade(0.0, 1.0, 0.16, || {});
        self.window.present();
        if key {
            self.focus();
        }
    }

    pub fn focus(&self) {
        helper::focus(&self.window);
    }

    pub(super) fn weak(&self) -> Weak<Overlay> {
        self.me.clone()
    }

    /// Off screen at once, gone after the event that closed it has been handled.
    pub fn close(&self) {
        self.stop_reading();
        self.window.set_visible(false);
        let w = self.window.clone();
        glib::idle_add_local_once(move || w.destroy());
    }

    /// The same when nothing behind it has to be photographed: the dim fades first.
    pub fn close_softly(&self) {
        if !moves() {
            self.close();
            return;
        }
        self.bar.hide();
        self.pill.hide();
        self.stop_reading();
        self.model.show_colours(false);
        self.set_reach(Some(&[]));
        let w = self.window.clone();
        self.fade(self.scene.opacity(), 0.0, 0.18, move || w.destroy());
    }

    fn fade(&self, from: f64, to: f64, seconds: f64, then: impl Fn() + 'static) {
        let (scene, gone) = (self.scene.clone(), Cell::new(0.0));
        scene.set_opacity(if moves() { from } else { to });
        glass::animate(&self.scene, move |dt| {
            gone.set(gone.get() + dt / seconds);
            scene.set_opacity(from + (to - from) * gone.get().min(1.0));
            if gone.get() >= 1.0 {
                then();
            }
            gone.get() >= 1.0
        });
    }

    fn connect_mouse(self: &Rc<Self>) {
        let drag = gtk::GestureDrag::new();
        drag.set_button(1);
        let me = Rc::downgrade(self);
        drag.connect_drag_begin(move |_, x, y| {
            if let Some(o) = me.upgrade() {
                o.down(Point::new(x, y));
            }
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_update(move |g, dx, dy| {
            let (Some(o), Some((x, y))) = (me.upgrade(), g.start_point()) else { return };
            o.dragged(Point::new(x + dx, y + dy));
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_end(move |g, dx, dy| {
            let (Some(o), Some((x, y))) = (me.upgrade(), g.start_point()) else { return };
            o.up(Point::new(x + dx, y + dy));
        });
        self.scene.add_controller(drag);
        let motion = gtk::EventControllerMotion::new();
        let me = Rc::downgrade(self);
        motion.connect_enter(move |_, x, y| {
            if let Some(o) = me.upgrade() {
                o.moved(Point::new(x, y));
            }
        });
        let me = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(o) = me.upgrade() {
                o.moved(Point::new(x, y));
            }
        });
        let me = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            if let Some(o) = me.upgrade()
                && o.canvas.borrow_mut().leave()
            {
                o.redraw();
            }
        });
        self.scene.add_controller(motion);
    }

    fn connect_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        // Before GTK takes Tab and the arrows to walk through the buttons.
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, keyval, _, state| {
            let (Some(o), Some(key)) = (me.upgrade(), map_key(keyval, state)) else { return glib::Propagation::Proceed };
            o.key(key, state.contains(gdk::ModifierType::SHIFT_MASK))
        });
        self.window.add_controller(keys);
    }

    fn key(&self, key: Key, shift: bool) -> glib::Propagation {
        // Words are being typed (a mark, or the code of a colour), or a menu of the bar is open.
        let is_elsewhere = |f: gtk::Widget| f.is::<gtk::Text>() || f.ancestor(gtk::Popover::static_type()).is_some();
        if gtk::prelude::GtkWindowExt::focus(&self.window).is_some_and(is_elsewhere) {
            return glib::Propagation::Proceed;
        }
        let draws = {
            let c = self.canvas.borrow();
            c.selection.is_some() && c.shows_marks() && !c.locked && !c.counting
        };
        if draws && self.canvas.borrow_mut().hide_key(key) {
            self.changed();
            return glib::Propagation::Stop;
        }
        if draws && self.model.key(key, shift) {
            return glib::Propagation::Stop;
        }
        let out = self.canvas.borrow_mut().key(key, shift);
        self.after(out)
    }

    // MARK: events

    fn down(&self, p: Point) {
        self.commit_text();
        self.model.show_colours(false);
        self.scene.grab_focus();
        let out = self.canvas.borrow_mut().mouse_down(p);
        match out {
            Down::Ignore => {}
            Down::Redraw => self.changed(),
            Down::Layout => self.redraw(),
            Down::BeganSelection => {
                choosing::began(self.index);
                self.changed();
            }
            Down::BeginText(at) => self.begin_text(at),
        }
        self.update_cursor(p);
    }

    fn dragged(&self, p: Point) {
        let moved = self.canvas.borrow_mut().mouse_dragged(p);
        if moved {
            self.changed();
        }
    }

    fn up(&self, p: Point) {
        let window_at = if self.canvas.borrow().is_selecting() { self.window_at(p).map(|(r, _)| r) } else { None };
        let out = self.canvas.borrow_mut().mouse_up(p, window_at);
        self.after(out);
        self.update_cursor(p);
    }

    /// While nothing is selected the edge goes to the window under the mouse, else round the whole screen.
    fn moved(self: &Rc<Self>, p: Point) {
        self.mouse.set(p);
        self.update_cursor(p);
        if self.canvas.borrow().mode == Mode::Text {
            self.read(); // the pointer came from another screen
        }
        if !self.canvas.borrow().wants_hover() || self.asks.replace(true) {
            return;
        }
        self.look_under();
        // Once more after a moment: the mouse may have gone on in the meantime.
        let me = Rc::downgrade(self);
        glib::timeout_add_local_once(HOVER_EVERY, move || {
            if let Some(o) = me.upgrade() {
                o.asks.set(false);
                if o.mouse.get() != p {
                    o.moved(o.mouse.get());
                }
            }
        });
    }

    /// The words are there, or something else is made of what is under the pointer. Not when that is on another screen.
    pub(super) fn look_again(&self) {
        if self.canvas.borrow().hover.is_some() {
            self.look_under();
        }
    }

    fn look_under(&self) {
        let block = self.canvas.borrow_mut().hover_block(self.mouse.get());
        if let Some(is_new) = block {
            if is_new {
                self.redraw();
            }
            return;
        }
        let under = self.window_at(self.mouse.get());
        if self.canvas.borrow_mut().hover(under) {
            self.redraw();
        }
    }

    /// The window at a point of this screen and the name of its app (a helper from before 1.0 has no names).
    pub fn window_at(&self, p: Point) -> Option<(Rect, String)> {
        let origin = self.frozen.frame.origin();
        let (r, name) = match helper::window_at(p.x + origin.x, p.y + origin.y) {
            Some((r, app)) => (r, app.name),
            None => (helper::window_frame_under_pointer()?, String::new()),
        };
        Some((SelectionMath::local(&r, origin), name))
    }

    fn update_cursor(&self, p: Point) {
        let name = self.canvas.borrow().cursor(p);
        if self.cursor.replace(name) != name {
            self.scene.set_cursor_from_name(Some(name));
        }
    }

    /// Acts on what the canvas decided.
    fn after(&self, out: Outcome) -> glib::Propagation {
        match out {
            Outcome::Ignored => return glib::Propagation::Proceed,
            Outcome::Layout => self.changed(),
            Outcome::Go | Outcome::Back | Outcome::Kind(_) | Outcome::Timer => {
                self.commit_text();
                self.redraw();
                choosing::act(self.index, out);
            }
        }
        glib::Propagation::Stop
    }

    /// From the buttons and keys about drawing.
    fn drawn(&self, model: &DrawModel, event: DrawEvent) {
        match event {
            DrawEvent::Tool(t) => {
                self.commit_text();
                self.canvas.borrow_mut().tool = t;
                self.update_cursor(self.mouse.get());
            }
            DrawEvent::Color(Tool::Text, c) if self.text.borrow().is_some() => {
                self.canvas.borrow_mut().inks = model.inks();
                if let Some((entry, _)) = self.text.borrow().as_ref() {
                    text::dress(entry, c);
                }
            }
            DrawEvent::Color(tool, c) => self.canvas.borrow_mut().recolor(tool, c, model.inks()),
            DrawEvent::Undo => {
                self.canvas.borrow_mut().undo_last();
                self.changed();
            }
        }
        self.redraw();
    }

    // MARK: state from the controller

    /// Draws again, and lets the edge go on to where it has to be.
    pub fn redraw(&self) {
        self.scene.queue_draw();
        if self.canvas.borrow().is_at_rest() || self.runs.replace(true) {
            return;
        }
        let me = self.weak();
        glass::animate(&self.scene, move |dt| {
            let Some(o) = me.upgrade() else { return true };
            let rests = o.canvas.borrow_mut().step(dt);
            o.runs.set(!rests);
            o.scene.queue_draw();
            rests
        });
    }

    pub(super) fn changed(&self) {
        self.tell_undo();
        self.redraw();
        choosing::changed(self.index);
    }

    fn tell_undo(&self) {
        let can = self.canvas.borrow().can_undo();
        self.model.set_can_undo(can);
    }

    /// Another screen has the selection now.
    pub fn clear_selection(&self) {
        self.drop_text();
        self.canvas.borrow_mut().clear_selection();
        self.model.show_colours(false);
        self.bar.hide();
        self.follow();
        self.tell_undo();
        self.redraw();
    }

    /// The same area as last time.
    pub fn snap(&self, area: Rect) {
        self.canvas.borrow_mut().snap(area);
        self.redraw();
    }

    /// Another picture of the same screen, taken just now.
    pub fn refreeze(&self, fresh: &Frozen) {
        self.reader.reset();
        self.canvas.borrow_mut().refreeze(fresh.image.clone(), fresh.scale);
    }

    /// See through, for a picture of what is behind it. It stays where it is: a menu that is open would close. With this
    /// name the helper keeps it out of the picture too: a slow screen may not have drawn it without the count yet.
    pub fn vanish(&self, on: bool) {
        helper::tag(&self.window, &if on { format!("overlay-flight-{}", self.index) } else { format!("overlay-{}", self.index) });
        self.root.set_opacity(if on { 0.0 } else { 1.0 });
    }

    pub fn set_mode(&self, mode: Mode) {
        self.commit_text();
        self.canvas.borrow_mut().mode = mode;
        self.model.show_colours(false);
        self.model.pick(None);
        self.bar.set_mode(mode);
        self.words_came();
    }

    /// Live: the frozen picture goes, so the dim lies over the real screen (a recording shows what is there now).
    pub fn set_live(&self, live: bool) {
        self.picture.set_visible(!live);
    }

    pub fn set_locked(&self, locked: bool) {
        self.commit_text();
        self.canvas.borrow_mut().locked = locked;
    }

    /// Only these places take the mouse, the rest lets it through; `None`: all of it does.
    pub fn set_reach(&self, places: Option<&[Rect]>) {
        let Some(surface) = self.window.surface() else { return };
        let region = places.map(|all| {
            let whole = |r: &Rect| cairo::RectangleInt::new(r.x as i32, r.y as i32, r.w.ceil() as i32, r.h.ceil() as i32);
            cairo::Region::create_rectangles(&all.iter().map(whole).collect::<Vec<_>>())
        });
        surface.set_input_region(region.as_ref());
        self.scene.queue_draw(); // GTK only tells the shell with the next frame
    }

    /// Only the bar takes the mouse.
    pub fn reach_bar(&self) {
        self.set_reach(Some(&self.bar.widget.frames()));
    }

    /// Over the picture, under the bar.
    pub fn set_bubble(&self, bubble: Option<&Bubble>) {
        if let Some(old) = self.bubble.replace(bubble.cloned()) {
            self.root.remove_overlay(&old);
        }
        if let Some(b) = bubble {
            self.root.add_overlay(b);
            b.insert_before(&self.root, Some(&self.bar.widget));
        }
    }

    pub fn set_countdown(&self, count: Option<Count>) {
        self.count.set(count);
        let is_new = self.canvas.borrow().counting != count.is_some();
        self.canvas.borrow_mut().counting = count.is_some();
        if is_new {
            self.follow();
        }
        self.redraw();
    }

    /// The selection with its drawings, at full pixel size.
    pub fn export(&self) -> Option<image::RgbaImage> {
        self.commit_text();
        self.canvas.borrow().export()
    }

    fn draw(&self, s: &gtk::Snapshot) {
        let c = self.canvas.borrow();
        canvas_drawing::draw(s, &c, dim_alpha(&crate::prefs::get().dim), self.typing_tag(), self.words.borrow().as_ref());
        if let Some((now, area)) = self.count.get().zip(c.selection) {
            countdown::draw(s, &area, c.shown.corner(), &c.bounds, now, moves());
        }
    }
}

/// The frozen picture as a GPU texture under the canvas.
fn picture(frozen: &Frozen) -> gtk::Picture {
    let img = &frozen.image;
    let bytes = glib::Bytes::from_owned(img.as_raw().clone());
    let texture = gdk::MemoryTexture::new(
        img.width() as i32,
        img.height() as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        img.width() as usize * 4,
    );
    let picture = gtk::Picture::for_paintable(&texture);
    picture.set_content_fit(gtk::ContentFit::Fill);
    picture.set_can_shrink(true);
    picture.set_can_target(false);
    picture
}

fn map_key(keyval: gdk::Key, state: gdk::ModifierType) -> Option<Key> {
    match keyval {
        gdk::Key::Escape => return Some(Key::Escape),
        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => return Some(Key::Return),
        gdk::Key::Tab | gdk::Key::ISO_Left_Tab => return Some(Key::Tab),
        gdk::Key::Left | gdk::Key::KP_Left => return Some(Key::Left),
        gdk::Key::Right | gdk::Key::KP_Right => return Some(Key::Right),
        gdk::Key::Up | gdk::Key::KP_Up => return Some(Key::Up),
        gdk::Key::Down | gdk::Key::KP_Down => return Some(Key::Down),
        _ => {}
    }
    let c = keyval.to_lower().to_unicode()?;
    if state.contains(gdk::ModifierType::CONTROL_MASK) {
        return Some(Key::Ctrl(c));
    }
    if state.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK) {
        return None;
    }
    Some(Key::Char(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_like_the_mac() {
        let none = gdk::ModifierType::empty();
        assert_eq!(map_key(gdk::Key::Escape, none), Some(Key::Escape));
        assert_eq!(map_key(gdk::Key::KP_Enter, none), Some(Key::Return));
        assert_eq!(map_key(gdk::Key::ISO_Left_Tab, gdk::ModifierType::SHIFT_MASK), Some(Key::Tab));
        assert_eq!(map_key(gdk::Key::A, none), Some(Key::Char('a')));
        assert_eq!(map_key(gdk::Key::z, gdk::ModifierType::CONTROL_MASK), Some(Key::Ctrl('z')));
        assert_eq!(map_key(gdk::Key::_3, none), Some(Key::Char('3')));
        assert_eq!(map_key(gdk::Key::a, gdk::ModifierType::SUPER_MASK), None);
    }
}
