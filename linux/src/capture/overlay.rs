//! Mirrors `OverlayWindow` and `OverlayRoot` in Capio/Overlay.swift: one undecorated full screen window per monitor
//! with the frozen picture, the canvas (dim, selection, drawings), the action bar and tool strip, and during a
//! screencast or GIF set up the ready bar and the countdown. The logic is in `Canvas`; this file wires GTK to it.
use super::action_bar::{self, ActionBar, BarAction};
use super::canvas::{size_text, hint_parts, Canvas, Down, Drag, Key, OverlayAction, Outcome, Stage};
use super::frozen::Frozen;
use super::tool_strip::{self, StripPick, ToolStrip};
use super::{countdown, icons, render, style};
use crate::core::annotation::{self, Palette, Rgba};
use crate::core::geometry::{BarLayout, Handle, Point, Rect, SelectionMath, Size};
use crate::helper;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, pango};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

const DIM: Rgba = Rgba::gray(0.0, 0.45);
/// How often the window under the mouse is asked for while choosing (a D-Bus call each time).
const HOVER_EVERY: Duration = Duration::from_millis(40);

pub struct Overlay {
    pub index: usize,
    pub frozen: Frozen,
    pub window: gtk::Window,
    root: gtk::Overlay,
    picture: gtk::Picture,
    area: gtk::DrawingArea,
    bar: ActionBar,
    strip: ToolStrip,
    pub canvas: RefCell<Canvas>,
    /// Where the floating parts go, by widget name.
    spots: Rc<RefCell<HashMap<String, Point>>>,
    text: RefCell<Option<(gtk::Entry, Point)>>,
    ready_bar: RefCell<Option<gtk::Widget>>,
    countdown: Cell<Option<(u32, f64)>>,
    /// After every placement, with the selection: the ready step follows it (estimate, webcam).
    on_place: RefCell<Option<Rc<dyn Fn(Option<Rect>)>>>,
    last_hover: Cell<Option<Instant>>,
    cursor: Cell<&'static str>,
}

impl Overlay {
    pub fn new(index: usize, frozen: Frozen, primary: OverlayAction, quick: bool) -> Rc<Overlay> {
        style::load();
        let bounds = Rect::new(0.0, 0.0, frozen.frame.w, frozen.frame.h);
        let color = Palette::stored(crate::prefs::get().draw_color);
        let mut canvas = Canvas::new(bounds, frozen.image.clone(), frozen.scale, color);
        canvas.primary = primary;
        canvas.quick = quick;
        let overlay = Rc::new_cyclic(|me: &Weak<Overlay>| {
            let bar_me = me.clone();
            let bar = ActionBar::new(move |a| {
                if let Some(o) = bar_me.upgrade() {
                    o.bar_tapped(a);
                }
            });
            let strip_me = me.clone();
            let strip = ToolStrip::new(move |pick| {
                if let Some(o) = strip_me.upgrade() {
                    o.strip_picked(pick);
                }
            });
            Overlay {
                index,
                window: crate::capture::app_window(gtk::Window::builder().decorated(false).build()),
                root: gtk::Overlay::new(),
                picture: picture(&frozen),
                area: gtk::DrawingArea::new(),
                bar,
                strip,
                frozen,
                canvas: RefCell::new(canvas),
                spots: Rc::new(RefCell::new(HashMap::new())),
                text: RefCell::new(None),
                ready_bar: RefCell::new(None),
                countdown: Cell::new(None),
                on_place: RefCell::new(None),
                last_hover: Cell::new(None),
                cursor: Cell::new("crosshair"),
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
        self.area.set_widget_name("canvas");
        self.area.set_cursor_from_name(Some("crosshair"));
        self.root.add_overlay(&self.area);
        self.root.add_overlay(&self.bar.area);
        self.root.add_overlay(&self.strip.area);
        self.bar.area.set_visible(false);
        self.strip.area.set_visible(false);
        let primary = self.canvas.borrow().primary;
        self.bar.set_primary(match primary {
            OverlayAction::Screencast => BarAction::Screencast,
            OverlayAction::Gif => BarAction::Gif,
            _ => BarAction::Screenshot,
        });
        let spots = self.spots.clone();
        self.root.connect_get_child_position(move |_, child| {
            let at = *spots.borrow().get(child.widget_name().as_str())?;
            let (_, natural) = child.preferred_size();
            Some(gdk::Rectangle::new(at.x.round() as i32, at.y.round() as i32, natural.width(), natural.height()))
        });
        w.set_child(Some(&self.root));
        let me = Rc::downgrade(self);
        self.area.set_draw_func(move |_, cr, _, _| {
            if let Some(o) = me.upgrade() {
                o.draw(cr);
            }
        });
        self.connect_mouse();
        self.connect_keys();
    }

    /// Full screen on its monitor; `key` also gets the keyboard (Wayland needs the helper for that).
    pub fn present(&self, key: bool) {
        self.window.fullscreen_on_monitor(&self.frozen.monitor);
        self.window.present();
        if key {
            self.focus();
        }
    }

    pub fn focus(&self) {
        helper::focus(&self.window);
    }

    /// Off screen at once, gone after the event that closed it has been handled.
    pub fn close(&self) {
        self.window.set_visible(false);
        let w = self.window.clone();
        glib::idle_add_local_once(move || w.destroy());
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
        self.area.add_controller(drag);
        let motion = gtk::EventControllerMotion::new();
        let me = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(o) = me.upgrade() {
                o.moved(Point::new(x, y));
            }
        });
        self.area.add_controller(motion);
    }

    fn connect_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, keyval, _, state| {
            let (Some(o), Some(key)) = (me.upgrade(), map_key(keyval, state)) else { return glib::Propagation::Proceed };
            let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
            let out = o.canvas.borrow_mut().key(key, shift);
            o.after(out)
        });
        self.window.add_controller(keys);
    }

    // MARK: events

    fn down(&self, p: Point) {
        self.commit_text();
        let out = self.canvas.borrow_mut().mouse_down(p);
        match out {
            Down::Ignore => {}
            Down::Redraw => self.redraw(),
            Down::Layout => self.relayout(),
            Down::BeganSelection => {
                super::began_selection(self.index);
                self.relayout();
            }
            Down::BeginText(at) => self.begin_text(at),
        }
        self.update_cursor(p);
    }

    fn dragged(&self, p: Point) {
        if self.canvas.borrow_mut().mouse_dragged(p) {
            self.redraw();
        }
    }

    fn up(&self, p: Point) {
        let selecting = matches!(self.canvas.borrow().drag, Drag::Selecting(_));
        let window_at = if selecting { self.window_at_pointer() } else { None };
        let out = self.canvas.borrow_mut().mouse_up(p, window_at);
        self.after(out);
        self.update_cursor(p);
    }

    /// While nothing is selected: the window under the mouse lights up, like on the Mac.
    fn moved(&self, p: Point) {
        let wants_hover = {
            let c = self.canvas.borrow();
            c.selection.is_none() && !c.locked && c.stage == Stage::Selecting && !c.is_dragging()
        };
        let due = self.last_hover.get().is_none_or(|t| t.elapsed() >= HOVER_EVERY);
        if wants_hover && due && helper::available() {
            self.last_hover.set(Some(Instant::now()));
            let frame = self.window_at_pointer();
            if self.canvas.borrow_mut().hover(frame) {
                self.redraw();
            }
        }
        self.update_cursor(p);
    }

    /// The window under the mouse, on this monitor's coordinates.
    fn window_at_pointer(&self) -> Option<Rect> {
        helper::window_frame_under_pointer().map(|r| SelectionMath::local(&r, self.frozen.frame.origin()))
    }

    fn update_cursor(&self, p: Point) {
        let name = self.canvas.borrow().cursor(p);
        if self.cursor.replace(name) != name {
            self.area.set_cursor_from_name(Some(name));
        }
    }

    /// Acts on what the canvas decided.
    fn after(&self, out: Outcome) -> glib::Propagation {
        match out {
            Outcome::Ignored => return glib::Propagation::Proceed,
            Outcome::Layout => self.relayout(),
            Outcome::Finish(action) => self.finish(action),
            Outcome::Stage(key) => super::stage_key(self.index, key),
        }
        glib::Propagation::Stop
    }

    fn finish(&self, action: OverlayAction) {
        self.commit_text();
        super::finished(self.index, action);
    }

    fn bar_tapped(&self, action: BarAction) {
        self.finish(match action {
            BarAction::Screenshot => OverlayAction::Capture,
            BarAction::Screencast => OverlayAction::Screencast,
            BarAction::Gif => OverlayAction::Gif,
            BarAction::Pin => OverlayAction::Pin,
            BarAction::Settings => OverlayAction::Settings,
        });
    }

    fn strip_picked(&self, pick: StripPick) {
        let out = {
            let mut c = self.canvas.borrow_mut();
            match pick {
                StripPick::Tool(t) => c.pick_tool(t),
                StripPick::Color(color) => c.pick_color(color),
                StripPick::Undo => c.undo_last(),
            }
        };
        if let (StripPick::Color(color), Some((entry, _))) = (pick, self.text.borrow().as_ref()) {
            entry.set_attributes(&style::entry_attributes(annotation::TEXT_SIZE, color));
        }
        self.after(out);
    }

    // MARK: state from the controller

    pub fn redraw(&self) {
        self.area.queue_draw();
    }

    fn relayout(&self) {
        self.redraw();
        self.place_bar();
    }

    pub fn clear_selection(&self) {
        self.drop_text();
        self.canvas.borrow_mut().clear_selection();
        self.relayout();
    }

    pub fn set_stage(&self, stage: Stage) {
        self.commit_text();
        self.canvas.borrow_mut().set_stage(stage);
        self.relayout();
    }

    /// Live: the frozen picture goes, so the dim lies over the real screen (a recording shows what is there now).
    pub fn set_live(&self, live: bool) {
        self.picture.set_visible(!live);
    }

    pub fn set_locked(&self, locked: bool) {
        self.canvas.borrow_mut().locked = locked;
        self.relayout();
    }

    /// While the countdown runs the overlay lets every click through.
    pub fn set_click_through(&self, on: bool) {
        let Some(surface) = self.window.surface() else { return };
        if on {
            surface.set_input_region(Some(&cairo::Region::create()));
        } else {
            surface.set_input_region(None);
        }
    }

    pub fn set_ready_bar(&self, bar: Option<gtk::Widget>) {
        if let Some(old) = self.ready_bar.borrow_mut().take() {
            self.root.remove_overlay(&old);
        }
        if let Some(bar) = &bar {
            bar.set_widget_name("ready");
            self.root.add_overlay(bar);
        }
        *self.ready_bar.borrow_mut() = bar;
        self.place_bar();
    }

    pub fn set_countdown(&self, state: Option<(u32, f64)>) {
        self.countdown.set(state);
        self.redraw();
    }

    pub fn set_on_place(&self, f: Option<Rc<dyn Fn(Option<Rect>)>>) {
        *self.on_place.borrow_mut() = f;
    }

    /// The selection with its drawings, at full pixel size.
    pub fn export(&self) -> Option<image::RgbaImage> {
        self.commit_text();
        self.canvas.borrow().export()
    }

    // MARK: placement

    /// The bar and strip where the selection is (or the ready bar while a recording is set up).
    pub fn place_bar(&self) {
        let selecting = self.canvas.borrow().stage == Stage::Selecting;
        let selection = if selecting { self.place_tools() } else { self.place_ready() };
        let hook = self.on_place.borrow().clone();
        if let Some(f) = hook {
            f(selection);
        }
    }

    fn put(&self, name: &str, at: Point) {
        self.spots.borrow_mut().insert(name.to_string(), at);
        self.root.queue_allocate();
    }

    fn place_tools(&self) -> Option<Rect> {
        if let Some(r) = self.ready_bar.borrow().as_ref() {
            r.set_visible(false);
        }
        let c = self.canvas.borrow();
        let Some(s) = c.selection.filter(|_| !c.is_dragging()) else {
            self.bar.area.set_visible(false);
            self.strip.area.set_visible(false);
            return c.selection;
        };
        self.bar.layout(BarLayout::width(&s, &c.bounds));
        let (bar_at, strip_at) = SelectionMath::tools(&s, self.bar.size(), tool_strip::size(), &c.bounds, 10.0);
        self.bar.show_size(&size_text(&s));
        self.strip.show(c.tool, c.color, c.can_undo());
        self.put("bar", Point::new(bar_at.x - action_bar::MARGIN, bar_at.y - action_bar::MARGIN));
        self.put("strip", Point::new(strip_at.x - tool_strip::MARGIN, strip_at.y - tool_strip::MARGIN));
        self.bar.area.set_visible(true);
        self.strip.area.set_visible(true);
        Some(s)
    }

    /// The ready bar where the round buttons were (no tool strip); while counting down only the countdown.
    fn place_ready(&self) -> Option<Rect> {
        self.bar.area.set_visible(false);
        self.strip.area.set_visible(false);
        let c = self.canvas.borrow();
        let resting = c.selection.filter(|_| !c.is_dragging());
        if let Some(bar) = self.ready_bar.borrow().as_ref() {
            bar.set_visible(c.stage == Stage::Ready && resting.is_some());
            if let Some(s) = resting {
                let (_, natural) = bar.preferred_size();
                let size = Size::new(natural.width().into(), natural.height().into());
                self.put("ready", SelectionMath::bar_origin(&s, size, &c.bounds, 8.0));
            }
        }
        self.redraw();
        c.selection
    }

    // MARK: text

    fn begin_text(self: &Self, at: Point) {
        let color = self.canvas.borrow().color;
        let entry = gtk::Entry::new();
        entry.set_widget_name("text");
        entry.add_css_class("capio-text");
        entry.set_has_frame(false);
        entry.set_attributes(&style::entry_attributes(annotation::TEXT_SIZE, color));
        entry.set_placeholder_text(Some("Type, then Return"));
        entry.set_size_request(280, 32);
        self.put("text", Point::new(at.x - 3.0, at.y - 3.0));
        self.root.add_overlay(&entry);
        let window = self.window.clone();
        let index = self.index;
        entry.connect_activate(move |_| {
            if let Some(o) = super::overlay(index) {
                o.commit_text();
            }
            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        });
        entry.connect_changed(move |e| fit_entry(e, annotation::TEXT_SIZE));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, keyval, _, _| {
            if keyval != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            // Esc while typing drops the text and goes back to the canvas.
            if let Some(o) = super::overlay(index) {
                o.drop_text();
            }
            glib::Propagation::Stop
        });
        entry.add_controller(keys);
        entry.grab_focus();
        *self.text.borrow_mut() = Some((entry, at));
    }

    fn commit_text(&self) {
        let Some((entry, anchor)) = self.text.borrow_mut().take() else { return };
        self.canvas.borrow_mut().commit_text(anchor, &entry.text());
        self.root.remove_overlay(&entry);
        gtk::prelude::GtkWindowExt::set_focus(&self.window, None::<&gtk::Widget>);
        self.relayout();
    }

    fn drop_text(&self) {
        let Some((entry, _)) = self.text.borrow_mut().take() else { return };
        self.root.remove_overlay(&entry);
        gtk::prelude::GtkWindowExt::set_focus(&self.window, None::<&gtk::Widget>);
    }

    // MARK: drawing

    fn draw(&self, cr: &cairo::Context) {
        let c = self.canvas.borrow();
        let b = c.bounds;
        set(cr, DIM);
        if c.locked && c.selection.is_none() {
            cr.rectangle(b.x, b.y, b.w, b.h);
            let _ = cr.fill();
            return;
        }
        cr.set_fill_rule(cairo::FillRule::EvenOdd);
        cr.rectangle(b.x, b.y, b.w, b.h);
        let Some(s) = c.selection else {
            if let Some(w) = c.hover_window {
                cr.rectangle(w.x, w.y, w.w, w.h);
            }
            let _ = cr.fill();
            if let Some(w) = c.hover_window.map(|w| w.inset(1.5, 1.5)) {
                set(cr, Palette::INDIGO);
                cr.set_line_width(3.0);
                cr.rectangle(w.x, w.y, w.w, w.h);
                let _ = cr.stroke();
            }
            draw_hint(cr, &b, c.quick, c.hover_window.is_some());
            return;
        };
        cr.rectangle(s.x, s.y, s.w, s.h);
        let _ = cr.fill();
        cr.set_fill_rule(cairo::FillRule::Winding);
        if c.stage == Stage::Selecting {
            let _ = cr.save();
            cr.rectangle(s.x, s.y, s.w, s.h);
            cr.clip();
            render::draw_all(cr, &c.marks());
            let _ = cr.restore();
        }
        set(cr, Rgba::gray(1.0, 0.95));
        cr.set_line_width(1.0);
        let edge = s.inset(-0.5, -0.5);
        cr.rectangle(edge.x, edge.y, edge.w, edge.h);
        let _ = cr.stroke();
        if !matches!(c.drag, Drag::Selecting(_)) {
            draw_handles(cr, &s);
        }
        if c.is_dragging() {
            draw_size_label(cr, &s, &b);
        }
        if let Some((number, progress)) = self.countdown.get() {
            countdown::draw(cr, &s, &b, number, progress);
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

/// A text entry as wide as its text, never narrower than 120.
pub fn fit_entry(entry: &gtk::Entry, size: f64) {
    let layout = entry.create_pango_layout(Some(&entry.text()));
    layout.set_font_description(Some(&style::font(size, pango::Weight::Bold)));
    let (w, _) = style::size(&layout);
    let (_, h) = entry.size_request();
    entry.set_size_request(((w + 20.0).max(120.0)).ceil() as i32, h);
}

fn map_key(keyval: gdk::Key, state: gdk::ModifierType) -> Option<Key> {
    match keyval {
        gdk::Key::Escape => return Some(Key::Escape),
        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => return Some(Key::Return),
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

fn set(cr: &cairo::Context, c: Rgba) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
}

/// White squares with a hairline.
fn draw_handles(cr: &cairo::Context, s: &Rect) {
    for h in Handle::ALL {
        let p = SelectionMath::point(h, s);
        let r = Rect::new(p.x - 4.0, p.y - 4.0, 8.0, 8.0);
        set(cr, Rgba::gray(1.0, 1.0));
        cr.rectangle(r.x, r.y, r.w, r.h);
        let _ = cr.fill();
        let e = r.inset(-0.5, -0.5);
        set(cr, Rgba::gray(0.0, 0.35));
        cr.set_line_width(1.0);
        cr.rectangle(e.x, e.y, e.w, e.h);
        let _ = cr.stroke();
    }
}

/// Dark label above the top right corner while dragging: a frame glyph and the size in points.
fn draw_size_label(cr: &cairo::Context, s: &Rect, bounds: &Rect) {
    let layout = style::layout(cr, &size_text(s), &style::font(15.0, pango::Weight::Bold));
    style::tabular(&layout);
    let (tw, th) = style::size(&layout);
    let glyph = 15.0;
    let bw = tw + glyph + 8.0 + 28.0;
    let y = if s.min_y() - 40.0 >= 4.0 { s.min_y() - 40.0 } else { s.min_y() + 10.0 };
    let x = (s.max_x() - bw).max(4.0).min(bounds.max_x() - bw - 4.0);
    icons::rounded(cr, x, y, bw, 30.0, 4.0);
    set(cr, Rgba::new(0.227, 0.231, 0.247, 1.0));
    let _ = cr.fill();
    icons::draw(cr, icons::Icon::Viewfinder, x + 14.0, y + 15.0 - glyph / 2.0, glyph, Rgba::gray(1.0, 0.7), Palette::INDIGO);
    cr.move_to(x + 14.0 + glyph + 8.0, y + 15.0 - th / 2.0);
    set(cr, Rgba::gray(1.0, 1.0));
    pangocairo::functions::show_layout(cr, &layout);
}

/// The start hint at the bottom: what a drag and a click do. Gone as soon as there is a selection.
fn draw_hint(cr: &cairo::Context, bounds: &Rect, quick: bool, over_window: bool) {
    let font = style::font(14.0, pango::Weight::Medium);
    let sep = style::layout(cr, "    |    ", &font);
    let parts: Vec<pango::Layout> = hint_parts(quick, over_window).iter().map(|t| style::layout(cr, t, &font)).collect();
    let sep_w = style::size(&sep).0;
    let total: f64 = parts.iter().map(|p| style::size(p).0).sum::<f64>() + sep_w * (parts.len() - 1) as f64;
    let th = style::size(&parts[0]).1;
    let r = Rect::new(bounds.mid_x() - total / 2.0 - 22.0, bounds.max_y() - 132.0, total + 44.0, 38.0);
    icons::rounded(cr, r.x, r.y, r.w, r.h, 19.0);
    set(cr, Rgba::new(0.12, 0.125, 0.14, 0.96));
    let _ = cr.fill();
    let mut x = r.x + 22.0;
    let y = r.mid_y() - th / 2.0;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            cr.move_to(x, y);
            set(cr, Rgba::gray(1.0, 0.28));
            pangocairo::functions::show_layout(cr, &sep);
            x += sep_w;
        }
        cr.move_to(x, y);
        set(cr, Rgba::gray(1.0, 1.0));
        pangocairo::functions::show_layout(cr, part);
        x += style::size(part).0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_like_the_mac() {
        let none = gdk::ModifierType::empty();
        assert_eq!(map_key(gdk::Key::Escape, none), Some(Key::Escape));
        assert_eq!(map_key(gdk::Key::KP_Enter, none), Some(Key::Return));
        assert_eq!(map_key(gdk::Key::A, none), Some(Key::Char('a')));
        assert_eq!(map_key(gdk::Key::z, gdk::ModifierType::CONTROL_MASK), Some(Key::Ctrl('z')));
        assert_eq!(map_key(gdk::Key::_3, none), Some(Key::Char('3')));
        assert_eq!(map_key(gdk::Key::a, gdk::ModifierType::SUPER_MASK), None);
    }
}
