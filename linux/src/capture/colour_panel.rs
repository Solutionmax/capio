//! Mirrors Capio/ColourPanel.swift: the colour of every tool, in a sheet of glass at the colour dot. Capio's five, the
//! last three of your own, a field and a strip to mix one, and its code. Opens and closes with `DrawModel::show_colours`.
use super::draw_model::DrawModel;
use super::glass::{self, Look, Moved, PickRow, animate, melt, tip};
use super::icons;
use super::tools::{colour_disc, show_picked, tool_face};
use crate::core::annotation::{Palette, Rgba};
use crate::core::geometry::{Point, Rect, Size};
use crate::core::look::{ToolInks, from_hsb, hex_text, parse_hex};
use crate::core::spring::Spring;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const WIDTH: f64 = 296.0;
const PAD: f64 = 12.0;
/// Between the dot and the panel, and between the panel and the sides.
const GAP: f64 = 12.0;
const EDGE: f64 = 10.0;

const CSS: &str = r#"
.capio-hud.capio-colours { border-radius: 26px; padding: 12px 0; }
.capio-colours .tabs { margin: 0 12px; padding: 2px; border-radius: 23px; background-color: rgba(255,255,255,0.12); }
.capio-colours .tabs button.capio-btn { min-width: 0; min-height: 42px; border-radius: 21px; }
.capio-colours .title { font-size: 16px; font-weight: 600; }
.capio-colours .code {
  min-height: 34px; min-width: 106px; padding: 0 9px; border-radius: 17px; background-color: rgba(255,255,255,0.12);
  font-size: 13.5px; font-weight: 500; font-feature-settings: "tnum";
}
.capio-colours .code:focus-within { box-shadow: inset 0 0 0 1.5px @accent_lit; }
.capio-colours .code text { background: none; color: inherit; caret-color: @accent_lit; min-width: 0; min-height: 0; }
.capio-colours .code text selection { background-color: alpha(@accent_lit, 0.35); color: inherit; }
.capio-colours button.swatch { all: unset; }
.capio-colours button.swatch:focus-visible { outline: 2px solid @accent_lit; border-radius: 17px; }
/* The swatches and the field are closer than the room their rings and knobs need. */
.capio-colours .mixer { margin-top: -5px; }
.capio-colours button.all { margin: 0 12px; min-height: 38px; background-color: rgba(255,255,255,0.12); }
.capio-colours button.all:hover { background-color: rgba(255,255,255,0.2); }
"#;

thread_local! {
    static LOADED: Cell<bool> = const { Cell::new(false) };
}

struct Panel {
    root: gtk::Overlay,
    dot: gtk::Widget,
    host: Moved,
    /// 0 is closed, 100 is open.
    open: Cell<Spring>,
    runs: Cell<bool>,
}

/// The panel of `model` in `root`, at `dot` (the one of `tools::row`), which has to be somewhere in `root`.
pub fn attach(root: &gtk::Overlay, model: &Rc<DrawModel>, dot: &impl IsA<gtk::Widget>) {
    glass::load();
    if !LOADED.with(|l| l.replace(true)) {
        crate::ui::style::add(CSS);
    }
    let host = Moved::new(&content(model));
    host.set_widget_name("capio-colours");
    host.set_halign(gtk::Align::Start);
    host.set_valign(gtk::Align::Start);
    host.set_visible(false);
    host.update_property(&[gtk::accessible::Property::Label("Colours")]);
    root.add_overlay(&host);
    let panel = Rc::new(Panel {
        root: root.clone(),
        dot: dot.clone().upcast(),
        host,
        open: Cell::new(Spring::new(0.0)),
        runs: Cell::new(false),
    });
    let (weak, p) = (Rc::downgrade(model), panel.clone());
    model.watch(move || {
        if let Some(m) = weak.upgrade() {
            p.show(m.shows_colours());
        }
    });
    // A press anywhere but here and in the row of the dot puts it away; it still does what it was for.
    let press = gtk::GestureClick::new();
    press.set_button(0);
    press.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(model);
    press.connect_pressed(move |_, _, x, y| {
        let Some(m) = weak.upgrade().filter(|m| m.shows_colours()) else { return };
        if !panel.is_near(Point::new(x, y)) {
            m.show_colours(false);
        }
    });
    root.add_controller(press);
}

impl Panel {
    fn bounds(&self, w: &impl IsA<gtk::Widget>) -> Option<Rect> {
        let b = w.compute_bounds(&self.root)?;
        Some(Rect::new(b.x().into(), b.y().into(), b.width().into(), b.height().into()))
    }

    fn is_near(&self, p: Point) -> bool {
        self.bounds(&self.host).is_some_and(|b| b.contains(p))
            || self.bounds(&self.dot).is_some_and(|d| d.inset(-2000.0, -10.0).contains(p))
    }

    fn show(self: &Rc<Self>, on: bool) {
        let target = if on { 100.0 } else { 0.0 };
        if self.open.get().target == target {
            return;
        }
        if on {
            let Some(dot) = self.bounds(&self.dot) else { return };
            self.host.set_visible(true);
            let (_, natural) = self.host.preferred_size();
            let (at, origin) = place(&dot, natural.height().into(), Size::new(self.root.width().into(), self.root.height().into()));
            self.host.set_margin_start(at.x.round() as i32);
            self.host.set_margin_top(at.y.round() as i32);
            self.host.set_look(Look { origin, ..self.host.look() });
        }
        self.host.set_can_target(on);
        self.open.set(if on { self.open.get().going(100.0, 0.32, 0.74, 0.0) } else { self.open.get().going(0.0, 0.14, 0.999, 0.0) });
        if self.runs.replace(true) {
            return;
        }
        let p = self.clone();
        animate(&self.root, move |dt| p.step(dt));
    }

    fn step(&self, dt: f64) -> bool {
        let s = self.open.get().stepped(dt);
        self.open.set(s);
        let part = s.value / 100.0;
        self.host.set_look(Look { scale: 0.6 + 0.4 * part, opacity: part.clamp(0.0, 1.0), ..self.host.look() });
        if !s.is_at_rest() {
            return false;
        }
        self.host.set_visible(s.target > 0.0);
        self.runs.set(false);
        true
    }
}

/// Where the panel goes in `room`: under the dot, above it when there is no room, and the point it grows from.
fn place(dot: &Rect, height: f64, room: Size) -> (Point, (f64, f64)) {
    let x = (dot.mid_x() - WIDTH / 2.0).min(room.w - WIDTH - EDGE).max(EDGE);
    let is_above = dot.max_y() + GAP + height > room.h - EDGE;
    let y = if is_above { dot.min_y() - GAP - height } else { dot.max_y() + GAP };
    (Point::new(x, y.max(EDGE)), (dot.mid_x() - x, if is_above { height + GAP } else { -GAP }))
}

// MARK: what is in it

fn content(model: &Rc<DrawModel>) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.add_css_class("capio-hud");
    column.add_css_class("capio-colours");
    column.set_size_request(WIDTH as i32, -1);
    column.set_overflow(gtk::Overflow::Hidden);
    column.append(&tabs(model));
    column.append(&heading(model));
    column.append(&swatches(model));
    column.append(&mixer(model));
    let all = glass::button(&gtk::Label::new(Some("Use for all tools")), "Gives every tool this colour");
    all.add_css_class("all");
    let weak = Rc::downgrade(model);
    all.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            m.use_for_all();
        }
    });
    column.append(&all);
    column
}

/// Which tool the panel is about. It does not pick the tool.
fn tabs(model: &Rc<DrawModel>) -> gtk::Overlay {
    let row = PickRow::new(0, "patch-light");
    row.widget.add_css_class("tabs");
    row.spread();
    let mut all = Vec::new();
    for tool in ToolInks::TOOLS {
        let (area, ink) = tool_face(tool, 42, 5.0);
        area.set_hexpand(true);
        let b = glass::button(&area, tool.title());
        let weak = Rc::downgrade(model);
        b.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.show(tool);
            }
        });
        row.append(&b);
        all.push((tool, b, area, ink));
    }
    let (weak, slider) = (Rc::downgrade(model), row.clone());
    model.watch(move || {
        let Some(m) = weak.upgrade() else { return };
        let inks = m.inks();
        for (tool, b, area, ink) in &all {
            ink.set(Some(inks.get(*tool)));
            area.queue_draw();
            show_picked(b, m.ink_tool() == *tool);
            if m.ink_tool() == *tool {
                slider.pick(Some(b.upcast_ref()));
            }
        }
    });
    row.widget
}

/// The name of the tool, and its colour as text to type or paste another. It works from the sixth digit on.
fn heading(model: &Rc<DrawModel>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.set_margin_top(13);
    row.set_margin_bottom(13 - 5);
    row.set_margin_start((PAD + 6.0) as i32);
    row.set_margin_end((PAD + 4.0) as i32);
    let title = gtk::Label::new(None);
    title.add_css_class("title");
    title.set_xalign(0.0);
    title.set_hexpand(true);
    row.append(&title);
    row.append(&code(model));
    let weak = Rc::downgrade(model);
    model.watch(move || {
        let Some(name) = weak.upgrade().map(|m| m.ink_tool().title()).filter(|n| title.text() != *n) else { return };
        title.set_text(name);
    });
    row
}

fn code(model: &Rc<DrawModel>) -> gtk::Box {
    let pill = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    pill.add_css_class("code");
    let dot = gtk::DrawingArea::new();
    dot.set_size_request(20, 20);
    dot.set_valign(gtk::Align::Center);
    let weak = Rc::downgrade(model);
    dot.set_draw_func(move |_, cr, w, h| {
        if let Some(m) = weak.upgrade() {
            colour_disc(cr, f64::from(w) / 2.0, f64::from(h) / 2.0, 9.0, 2.0, m.color());
        }
    });
    let text = gtk::Text::new();
    text.set_max_length(9);
    text.set_max_width_chars(8);
    text.set_width_chars(8);
    text.set_hexpand(true);
    tip(&text, "Type a colour code");
    pill.append(&dot);
    pill.append(&text);
    let typing = Rc::new(Cell::new(false));

    let (weak, field, is_typing) = (Rc::downgrade(model), text.clone(), typing.clone());
    model.watch(move || {
        dot.queue_draw();
        let Some(hex) = weak.upgrade().map(|m| hex_text(m.color())).filter(|_| !is_typing.get()) else { return };
        if field.text() != hex {
            field.set_text(&hex);
        }
    });
    let (weak, is_typing) = (Rc::downgrade(model), typing.clone());
    text.connect_changed(move |t| {
        // The short form only counts after Return: three digits can be the start of six.
        let long = t.text().chars().filter(char::is_ascii_hexdigit).count() == 6;
        let color = parse_hex(&t.text()).filter(|_| long && is_typing.get());
        if let (Some(m), Some(c)) = (weak.upgrade(), color) {
            m.set(c, false);
        }
    });
    let focus = gtk::EventControllerFocus::new();
    let (field, is_typing) = (text.clone(), typing.clone());
    focus.connect_enter(move |_| {
        is_typing.set(true);
        field.select_region(0, -1);
    });
    let (weak, field) = (Rc::downgrade(model), text.clone());
    focus.connect_leave(move |_| {
        typing.set(false);
        let Some(m) = weak.upgrade() else { return };
        match parse_hex(&field.text()) {
            Some(c) if hex_text(c) != hex_text(m.color()) || m.is_mixing() => m.set(c, true),
            _ => field.set_text(&hex_text(m.color())),
        }
    });
    text.add_controller(focus);
    // Return and Esc give the keyboard back to the window, which ends the typing.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(|c, key, _, _| {
        if !matches!(key, gdk::Key::Escape | gdk::Key::Return | gdk::Key::KP_Enter) {
            return glib::Propagation::Proceed;
        }
        if let Some(root) = c.widget().and_then(|w| w.root()) {
            root.set_focus(None::<&gtk::Widget>);
        }
        glib::Propagation::Stop
    });
    text.add_controller(keys);
    pill
}

/// Capio's five and your own: the picked one a little smaller in a white ring.
fn swatches(model: &Rc<DrawModel>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.set_margin_start((PAD + 5.0 - RING_ROOM) as i32);
    let shown: RefCell<Vec<(Rgba, Rc<Swatch>)>> = RefCell::new(Vec::new());
    let (weak, holder) = (Rc::downgrade(model), row.clone());
    model.watch(move || {
        let Some(m) = weak.upgrade() else { return };
        let inks = m.inks();
        let want: Vec<Rgba> = Palette::ALL.iter().map(|(_, c)| *c).chain(inks.own().iter().copied()).collect();
        let mut shown = shown.borrow_mut();
        // The colour of your own changes with every step while it is being mixed: the same swatch, another colour.
        while shown.len() > want.len() {
            if let Some((_, s)) = shown.pop() {
                holder.remove(&s.button);
            }
        }
        for (i, c) in want.into_iter().enumerate() {
            if i == shown.len() {
                let s = Swatch::new(&weak);
                holder.append(&s.button);
                shown.push((c, s));
            }
            shown[i].0 = c;
            let name = Palette::ALL.get(i).map_or_else(|| format!("My colour {}", hex_text(c)), |(n, _)| format!("{n}  {}", i + 1));
            shown[i].1.show(c, &name, hex_text(c) == hex_text(m.color()));
        }
    });
    row
}

/// Room for the ring in every swatch: the buttons touch, the circles are 10 apart.
const RING_ROOM: f64 = 5.0;

struct Swatch {
    button: gtk::Button,
    area: gtk::DrawingArea,
    color: Cell<Rgba>,
    /// 0 plain, 100 picked.
    on: Cell<Spring>,
}

impl Swatch {
    fn new(model: &std::rc::Weak<DrawModel>) -> Rc<Swatch> {
        let area = gtk::DrawingArea::new();
        area.set_can_target(false);
        let side = (24.0 + 2.0 * RING_ROOM) as i32;
        area.set_size_request(side, side);
        let button = gtk::Button::new();
        button.add_css_class("swatch");
        button.set_focus_on_click(false);
        button.set_child(Some(&area));
        melt(&button, 0);
        let s = Rc::new(Swatch { button, area, color: Cell::new(Palette::INDIGO), on: Cell::new(Spring::new(0.0)) });
        let me = Rc::downgrade(&s);
        s.area.set_draw_func(move |_, cr, w, h| {
            let Some(s) = me.upgrade() else { return };
            let (x, y, on, c) = (f64::from(w) / 2.0, f64::from(h) / 2.0, s.on.get().value / 100.0, s.color.get());
            cr.arc(x, y, 12.0 * (1.0 - 0.2 * on), 0.0, std::f64::consts::TAU);
            cr.set_source_rgba(c.r, c.g, c.b, 1.0);
            let _ = cr.fill();
            cr.arc(x, y, 14.75, 0.0, std::f64::consts::TAU);
            cr.set_source_rgba(1.0, 1.0, 1.0, on.clamp(0.0, 1.0));
            cr.set_line_width(2.5);
            let _ = cr.stroke();
        });
        let (me, model) = (Rc::downgrade(&s), model.clone());
        s.button.connect_clicked(move |_| {
            if let (Some(s), Some(m)) = (me.upgrade(), model.upgrade()) {
                m.set(s.color.get(), true);
            }
        });
        s
    }

    fn show(self: &Rc<Self>, c: Rgba, name: &str, is_on: bool) {
        self.color.set(c);
        tip(&self.button, name);
        show_picked(&self.button, is_on);
        self.area.queue_draw();
        let (before, target) = (self.on.get(), if is_on { 100.0 } else { 0.0 });
        if before.target == target {
            return;
        }
        self.on.set(before.going(target, 0.24, 0.6, 0.0));
        if !before.is_at_rest() {
            return; // still running
        }
        let s = self.clone();
        animate(&self.area, move |dt| {
            s.on.set(s.on.get().stepped(dt));
            s.area.queue_draw();
            s.on.get().is_at_rest()
        });
    }
}

// MARK: mixing

const FIELD_HEIGHT: f64 = 138.0;
const HUE_HEIGHT: f64 = 16.0;
/// Above the field and under the strip: a knob at the edge sticks out.
const AROUND: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Field,
    Hue,
}

/// Left to right stronger, up lighter; and under it all hues. One area as wide as the panel, for the knobs.
fn mixer(model: &Rc<DrawModel>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(WIDTH as i32, (AROUND + FIELD_HEIGHT + 13.0 + HUE_HEIGHT + AROUND) as i32);
    area.add_css_class("mixer");
    area.update_property(&[gtk::accessible::Property::Label("Colour field. The arrow keys mix, with Shift they change the hue")]);
    let weak = Rc::downgrade(model);
    area.set_draw_func(move |_, cr, _, _| {
        if let Some(m) = weak.upgrade() {
            draw_mixer(cr, m.mix(), m.color());
        }
    });
    area.set_has_tooltip(true);
    area.connect_query_tooltip(|_, _, y, _, t| {
        t.set_text(Some(match part_at(f64::from(y)) {
            Part::Field => "Drag to mix a colour. The arrow keys do it too",
            Part::Hue => "Hue. Shift and the arrow keys do it too",
        }));
        true
    });
    let drag = gtk::GestureDrag::new();
    let part = Rc::new(Cell::new(Part::Field));
    let (weak, held) = (Rc::downgrade(model), part.clone());
    let put = Rc::new(move |x: f64, y: f64, done: bool| {
        let Some(m) = weak.upgrade() else { return };
        let ((h, s, b), across) = (m.mix(), (x - PAD) / (WIDTH - 2.0 * PAD));
        match held.get() {
            Part::Field => m.mix_to(h, across, 1.0 - (y - AROUND) / FIELD_HEIGHT, done),
            Part::Hue => m.mix_to(across, s, b, done),
        }
    });
    let p = put.clone();
    drag.connect_drag_begin(move |g, x, y| {
        g.set_state(gtk::EventSequenceState::Claimed);
        part.set(part_at(y));
        p(x, y, false);
    });
    let p = put.clone();
    drag.connect_drag_update(move |g, dx, dy| {
        if let Some((x, y)) = g.start_point() {
            p(x + dx, y + dy, false);
        }
    });
    drag.connect_drag_end(move |g, dx, dy| {
        if let Some((x, y)) = g.start_point() {
            put(x + dx, y + dy, true);
        }
    });
    area.add_controller(drag);
    let a = area.clone();
    model.watch(move || a.queue_draw());
    area
}

fn part_at(y: f64) -> Part {
    if y < AROUND + FIELD_HEIGHT + 6.0 { Part::Field } else { Part::Hue }
}

fn draw_mixer(cr: &cairo::Context, (h, s, b): (f64, f64, f64), color: Rgba) {
    let width = WIDTH - 2.0 * PAD;
    let across = |stops: &[(f64, Rgba)]| {
        let g = cairo::LinearGradient::new(PAD, 0.0, PAD + width, 0.0);
        stops.iter().for_each(|(at, c)| g.add_color_stop_rgba(*at, c.r, c.g, c.b, c.a));
        g
    };
    let pure = from_hsb(h, 1.0, 1.0);
    icons::rounded(cr, PAD, AROUND, width, FIELD_HEIGHT, 16.0);
    let _ = cr.set_source(across(&[(0.0, Rgba::gray(1.0, 1.0)), (1.0, pure)]));
    let _ = cr.fill_preserve();
    let down = cairo::LinearGradient::new(0.0, AROUND, 0.0, AROUND + FIELD_HEIGHT);
    down.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.0);
    down.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 1.0);
    let _ = cr.set_source(&down);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.2);
    cr.set_line_width(0.75);
    let _ = cr.stroke();
    let top = AROUND + FIELD_HEIGHT + 13.0;
    icons::rounded(cr, PAD, top, width, HUE_HEIGHT, HUE_HEIGHT / 2.0);
    let hues: Vec<(f64, Rgba)> = (0..=6).map(|i| f64::from(i) / 6.0).map(|h| (h, from_hsb(h, 1.0, 1.0))).collect();
    let _ = cr.set_source(across(&hues));
    let _ = cr.fill();
    knob(cr, PAD + s * width, AROUND + (1.0 - b) * FIELD_HEIGHT, color);
    knob(cr, PAD + h * width, top + HUE_HEIGHT / 2.0, pure);
}

fn knob(cr: &cairo::Context, x: f64, y: f64, c: Rgba) {
    let shade = cairo::RadialGradient::new(x, y + 1.0, 11.0, x, y + 1.0, 18.0);
    shade.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.35);
    shade.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
    let _ = cr.set_source(&shade);
    cr.arc(x, y + 1.0, 18.0, 0.0, std::f64::consts::TAU);
    let _ = cr.fill();
    colour_disc(cr, x, y, 12.0, 3.0, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_opens_where_there_is_room() {
        let room = Size::new(1280.0, 800.0);
        let (at, from) = place(&Rect::new(600.0, 100.0, 40.0, 40.0), 380.0, room);
        assert_eq!((at, from), (Point::new(472.0, 152.0), (148.0, -12.0)), "under the dot, and it grows from there");
        let (at, from) = place(&Rect::new(100.0, 700.0, 40.0, 40.0), 380.0, room);
        assert_eq!((at, from), (Point::new(10.0, 308.0), (110.0, 392.0)), "above it, and never off the screen");
    }

    #[test]
    fn a_press_belongs_to_the_field_or_the_strip() {
        assert_eq!(part_at(AROUND), Part::Field);
        assert_eq!(part_at(AROUND + FIELD_HEIGHT + 13.0), Part::Hue);
    }
}
