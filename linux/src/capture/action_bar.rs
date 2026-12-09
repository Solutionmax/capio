//! Mirrors Capio/ActionBar.swift: the row under the selection, laid out by `BarLayout`: the size on the left, then
//! the wide purple Screenshot pill with Return, the small white video and GIF circles, the pin and settings.
//! One drawing area, so the buttons look exactly like the Mac's; `MARGIN` leaves room for their shadows.
use super::icons::{self, Icon};
use super::{render, style};
use crate::core::annotation::{Palette, Rgba};
use crate::core::geometry::{BarLayout, Point, Rect, Size};
use gtk::prelude::*;
use gtk::{cairo, pango};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    Screenshot,
    Screencast,
    Gif,
    Pin,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    White,
    Small,
    Ghost,
    Wide,
}

struct Item {
    style: Style,
    icon: Option<Icon>,
    label: Option<&'static str>,
    tip: &'static str,
    action: BarAction,
}

const ITEMS: [Item; 5] = [
    Item { style: Style::Wide, icon: Some(Icon::Camera), label: Some("Screenshot"), tip: "Screenshot (Return)", action: BarAction::Screenshot },
    Item { style: Style::Small, icon: Some(Icon::Video), label: None, tip: "Screencast", action: BarAction::Screencast },
    Item { style: Style::Small, icon: None, label: Some("GIF"), tip: "GIF", action: BarAction::Gif },
    Item { style: Style::Ghost, icon: Some(Icon::Pin), label: None, tip: "Pin to screen", action: BarAction::Pin },
    Item { style: Style::White, icon: Some(Icon::Gear), label: None, tip: "Settings", action: BarAction::Settings },
];

/// Room around the bar for the button shadows, outside the Mac's own frame.
pub const MARGIN: f64 = 12.0;
const LABEL_FILL: Rgba = Rgba::new(0.227, 0.231, 0.247, 1.0);

struct State {
    width: f64,
    size: String,
    primary: Option<BarAction>,
    pressed: Option<usize>,
}

pub struct ActionBar {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<State>>,
}

fn shape(style: Style) -> Size {
    match style {
        Style::White => Size::new(BarLayout::WHITE, BarLayout::WHITE),
        Style::Small => Size::new(BarLayout::SMALL, BarLayout::SMALL),
        Style::Ghost => Size::new(BarLayout::GHOST, BarLayout::GHOST),
        Style::Wide => Size::new(BarLayout::WIDE, BarLayout::PRIME),
    }
}

/// The button shapes, in the bar's own points (without `MARGIN`).
fn bodies(width: f64) -> Vec<Rect> {
    let height = BarLayout::PRIME + 2.0 * BarLayout::PAD;
    BarLayout::slots(width)
        .iter()
        .skip(1)
        .zip(ITEMS.iter())
        .map(|(slot, item)| {
            let s = shape(item.style);
            let frame_w = s.w + 2.0 * BarLayout::PAD;
            Rect::new(slot + (frame_w - s.w) / 2.0, (height - s.h) / 2.0, s.w, s.h)
        })
        .collect()
}

/// Inside a rounded rect whose corners are half its short side.
pub fn pill_contains(r: &Rect, p: Point) -> bool {
    let radius = r.w.min(r.h) / 2.0;
    let cx = p.x.clamp(r.x + radius, r.max_x() - radius);
    let cy = p.y.clamp(r.y + radius, r.max_y() - radius);
    (p.x - cx).hypot(p.y - cy) <= radius
}

fn hit(width: f64, p: Point) -> Option<usize> {
    bodies(width).iter().position(|b| pill_contains(&b.inset(-2.0, -2.0), p))
}

impl ActionBar {
    pub fn new(on_action: impl Fn(BarAction) + 'static) -> ActionBar {
        let area = gtk::DrawingArea::new();
        area.set_widget_name("bar");
        area.set_cursor_from_name(Some("default"));
        let state = Rc::new(RefCell::new(State { width: BarLayout::MIN_WIDTH, size: String::new(), primary: None, pressed: None }));
        let s = state.clone();
        area.set_draw_func(move |_, cr, _, _| draw(cr, &s.borrow()));
        let bar = ActionBar { area, state };
        bar.connect_clicks(Rc::new(on_action));
        bar.connect_tooltips();
        bar.layout(BarLayout::MIN_WIDTH);
        bar
    }

    /// `width` is the span between the outer edges; the bar is `BarLayout::PAD` larger on every side.
    pub fn layout(&self, width: f64) {
        self.state.borrow_mut().width = width;
        let s = self.size();
        self.area.set_size_request((s.w + 2.0 * MARGIN).ceil() as i32, (s.h + 2.0 * MARGIN).ceil() as i32);
        self.area.queue_draw();
    }

    /// The Mac's frame of the bar, without the shadow margin.
    pub fn size(&self) -> Size {
        let w = self.state.borrow().width;
        Size::new(w + 2.0 * BarLayout::PAD, BarLayout::PRIME + 2.0 * BarLayout::PAD)
    }

    pub fn show_size(&self, text: &str) {
        if self.state.borrow().size != text {
            self.state.borrow_mut().size = text.to_string();
            self.area.queue_draw();
        }
    }

    /// Rings the recording button that Return will start; a plain screenshot needs no ring.
    pub fn set_primary(&self, action: BarAction) {
        let ring = matches!(action, BarAction::Screencast | BarAction::Gif).then_some(action);
        self.state.borrow_mut().primary = ring;
        self.area.queue_draw();
    }

    fn connect_clicks(&self, on_action: Rc<dyn Fn(BarAction)>) {
        let click = gtk::GestureClick::new();
        click.set_button(1);
        let state = self.state.clone();
        let area = self.area.clone();
        click.connect_pressed(move |g, _, x, y| {
            let width = state.borrow().width;
            let i = hit(width, Point::new(x - MARGIN, y - MARGIN));
            state.borrow_mut().pressed = i;
            if i.is_some() {
                g.set_state(gtk::EventSequenceState::Claimed);
            }
            area.queue_draw();
        });
        let state = self.state.clone();
        let area = self.area.clone();
        click.connect_released(move |_, _, x, y| {
            let (width, pressed) = {
                let s = state.borrow();
                (s.width, s.pressed)
            };
            state.borrow_mut().pressed = None;
            area.queue_draw();
            let i = hit(width, Point::new(x - MARGIN, y - MARGIN));
            if let Some(i) = i.filter(|i| Some(*i) == pressed) {
                on_action(ITEMS[i].action);
            }
        });
        let state = self.state.clone();
        let area = self.area.clone();
        click.connect_stopped(move |_| {
            if state.borrow_mut().pressed.take().is_some() {
                area.queue_draw();
            }
        });
        self.area.add_controller(click);
    }

    fn connect_tooltips(&self) {
        self.area.set_has_tooltip(true);
        let state = self.state.clone();
        self.area.connect_query_tooltip(move |_, x, y, _, tip| {
            let width = state.borrow().width;
            let Some(i) = hit(width, Point::new(f64::from(x) - MARGIN, f64::from(y) - MARGIN)) else { return false };
            tip.set_text(Some(ITEMS[i].tip));
            true
        });
    }
}

fn draw(cr: &cairo::Context, state: &State) {
    cr.translate(MARGIN, MARGIN);
    draw_size(cr, &state.size);
    for (i, (item, body)) in ITEMS.iter().zip(bodies(state.width)).enumerate() {
        let on = state.primary == Some(item.action);
        draw_button(cr, item, &body, state.pressed == Some(i), on);
    }
}

/// Dark label with a frame glyph and the size in points, where the eye starts reading the row.
fn draw_size(cr: &cairo::Context, text: &str) {
    if text.is_empty() {
        return;
    }
    let layout = style::layout(cr, text, &style::font(15.0, pango::Weight::Bold));
    style::tabular(&layout);
    let (tw, th) = style::size(&layout);
    let glyph = 15.0;
    let mid = (BarLayout::PRIME + 2.0 * BarLayout::PAD) / 2.0;
    let r = Rect::new(BarLayout::PAD, mid - 15.0, (tw + glyph + 8.0 + 28.0).min(BarLayout::LABEL), 30.0);
    icons::rounded(cr, r.x, r.y, r.w, r.h, 4.0);
    set(cr, LABEL_FILL);
    let _ = cr.fill();
    icons::draw(cr, Icon::Viewfinder, r.x + 14.0, r.mid_y() - glyph / 2.0, glyph, Rgba::gray(1.0, 0.7), Palette::INDIGO);
    let _ = cr.save();
    cr.rectangle(r.x, r.y, r.w, r.h);
    cr.clip();
    cr.move_to(r.x + 14.0 + glyph + 8.0, r.mid_y() - th / 2.0);
    set(cr, Rgba::gray(1.0, 1.0));
    pangocairo::functions::show_layout(cr, &layout);
    let _ = cr.restore();
}

fn pill(cr: &cairo::Context, r: &Rect) {
    cr.new_path();
    icons::rounded(cr, r.x, r.y, r.w, r.h, r.h.min(r.w) / 2.0);
}

/// A flat circle (or the wide Screenshot pill), one soft shadow, no gradient.
fn draw_button(cr: &cairo::Context, item: &Item, r: &Rect, pressed: bool, on: bool) {
    let wide = item.style == Style::Wide;
    if item.style != Style::Ghost {
        let fill = if wide { Palette::INDIGO } else { Rgba::gray(1.0, 1.0) };
        let body = *r;
        let _ = render::with_shadow(cr, (0.0, 3.0), 8.0, Rgba::gray(0.0, 0.35), &move |cr: &cairo::Context| {
            pill(cr, &body);
            set(cr, fill);
            cr.fill()
        });
        if pressed {
            pill(cr, r);
            set(cr, Rgba::gray(0.0, 0.14));
            let _ = cr.fill();
        }
        if on {
            pill(cr, &r.inset(-2.0, -2.0));
            cr.set_line_width(3.0);
            set(cr, if wide { Rgba::gray(1.0, 1.0) } else { Palette::INDIGO });
            let _ = cr.stroke();
        }
    }
    let fg = match item.style {
        Style::White => Rgba::gray(0.11, 1.0),
        Style::Small => Palette::INDIGO,
        _ => Rgba::gray(1.0, 1.0),
    };
    if wide {
        draw_wide(cr, item, r, fg);
        return;
    }
    if let Some(label) = item.label {
        let size = if item.style == Style::Small { 13.0 } else { 14.0 };
        let layout = style::layout(cr, label, &style::font(size, pango::Weight::Heavy));
        let (w, h) = style::size(&layout);
        cr.move_to(r.mid_x() - w / 2.0, r.mid_y() - h / 2.0);
        set(cr, fg);
        pangocairo::functions::show_layout(cr, &layout);
        return;
    }
    let Some(icon) = item.icon else { return };
    let g = 22.0;
    let (x, y) = (r.mid_x() - g / 2.0, r.mid_y() - g / 2.0);
    if item.style == Style::Ghost {
        let _ = render::shadow_only(cr, (0.0, 1.0), 3.0, Rgba::gray(0.0, 0.6), &move |cr: &cairo::Context| {
            icons::draw(cr, icon, x, y, g, fg, fg);
            Ok(())
        });
    }
    icons::draw(cr, icon, x, y, g, fg, Palette::INDIGO);
}

/// Camera, the word, and a light key cap with the Return glyph on the right.
fn draw_wide(cr: &cairo::Context, item: &Item, r: &Rect, fg: Rgba) {
    let mut x = r.x + 18.0;
    if let Some(icon) = item.icon {
        icons::draw(cr, icon, x, r.mid_y() - 12.0, 24.0, fg, Palette::INDIGO);
        x += 24.0 + 8.0;
    }
    if let Some(label) = item.label {
        let layout = style::layout(cr, label, &style::font(16.0, pango::Weight::Bold));
        let h = style::size(&layout).1;
        cr.move_to(x, r.mid_y() - h / 2.0);
        set(cr, fg);
        pangocairo::functions::show_layout(cr, &layout);
    }
    let cap = Rect::new(r.max_x() - 11.0 - 30.0, r.mid_y() - 14.0, 30.0, 28.0);
    icons::rounded(cr, cap.x, cap.y, cap.w, cap.h, 8.0);
    set(cr, Rgba::gray(1.0, 0.22));
    let _ = cr.fill();
    icons::draw(cr, Icon::Return, cap.mid_x() - 7.5, cap.mid_y() - 7.5, 15.0, fg, fg);
}

fn set(cr: &cairo::Context, c: Rgba) {
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_sit_on_their_slots_and_only_shapes_take_clicks() {
        let b = bodies(600.0);
        assert_eq!(b[0], Rect::new(166.0, 6.0, 200.0, 56.0), "wide Screenshot pill at slot 160 plus the pad");
        assert_eq!(b[4].max_x(), 600.0 + 6.0, "settings in the right corner");
        assert_eq!(hit(600.0, Point::new(266.0, 34.0)), Some(0));
        assert_eq!(hit(600.0, Point::new(b[1].mid_x(), b[1].mid_y())), Some(1));
        assert_eq!(hit(600.0, Point::new(b[1].x, b[1].y)), None, "the corner of a circle is not the button");
        assert_eq!(hit(600.0, Point::new(60.0, 34.0)), None, "the size label is no button");
    }
}
