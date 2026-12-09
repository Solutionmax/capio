//! Mirrors `ToolStrip` and `StripButton` in Capio/ActionBar.swift: the drawing tools above the selection, there as
//! soon as an area is chosen: seven tools, five colours, undo. Also the top of the Edit Image window.
use super::icons::{self, Icon};
use super::render;
use crate::core::annotation::{Palette, Rgba, Tool};
use crate::core::geometry::{Point, Rect, Size};
use gtk::cairo;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StripPick {
    Tool(Tool),
    Color(Rgba),
    Undo,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Tool(Tool),
    Dot(usize),
    Undo,
}

/// Room around the strip for its shadow.
pub const MARGIN: f64 = 12.0;

struct State {
    tool: Option<Tool>,
    color: Rgba,
    can_undo: bool,
    pressed: Option<usize>,
}

pub struct ToolStrip {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<State>>,
}

/// Each button's square and what it is, plus the x of the two dividers. Same steps as the Mac.
fn layout() -> (Vec<(Rect, Kind)>, Vec<f64>, Size) {
    let mut x = 5.0;
    let mut buttons = Vec::new();
    let mut dividers = Vec::new();
    let mut place = |kind: Kind, x: &mut f64| {
        let w = if matches!(kind, Kind::Dot(_)) { 24.0 } else { 30.0 };
        buttons.push((Rect::new(*x, 5.0, w, 30.0), kind));
        *x += w + 2.0;
    };
    Tool::ALL.iter().for_each(|t| place(Kind::Tool(*t), &mut x));
    dividers.push(x + 4.0);
    x += 11.0;
    (0..Palette::ALL.len()).for_each(|i| place(Kind::Dot(i), &mut x));
    dividers.push(x + 4.0);
    x += 11.0;
    place(Kind::Undo, &mut x);
    (buttons, dividers, Size::new(x + 3.0, 40.0))
}

/// The strip's size, without the shadow margin.
pub fn size() -> Size {
    layout().2
}

fn hit(p: Point) -> Option<usize> {
    layout().0.iter().position(|(r, _)| r.contains(p))
}

fn icon(t: Tool) -> Icon {
    match t {
        Tool::Arrow => Icon::Arrow,
        Tool::Rectangle => Icon::Rectangle,
        Tool::Pen => Icon::Pen,
        Tool::Text => Icon::Text,
        Tool::Highlight => Icon::Highlight,
        Tool::Number => Icon::Number,
        Tool::Obfuscate => Icon::Obfuscate,
    }
}

fn tip(kind: Kind) -> String {
    match kind {
        Kind::Tool(t) => format!("{} ({})", t.title(), t.key().to_ascii_uppercase()),
        Kind::Dot(i) => format!("{} ({})", Palette::ALL[i].0, i + 1),
        Kind::Undo => "Undo the last drawing (Ctrl Z)".into(),
    }
}

impl ToolStrip {
    pub fn new(on_pick: impl Fn(StripPick) + 'static) -> ToolStrip {
        let area = gtk::DrawingArea::new();
        area.set_widget_name("strip");
        area.set_cursor_from_name(Some("default"));
        let s = size();
        area.set_size_request((s.w + 2.0 * MARGIN) as i32, (s.h + 2.0 * MARGIN) as i32);
        let state = Rc::new(RefCell::new(State { tool: None, color: Palette::INDIGO, can_undo: false, pressed: None }));
        let st = state.clone();
        area.set_draw_func(move |_, cr, _, _| draw(cr, &st.borrow()));
        let strip = ToolStrip { area, state };
        strip.connect_clicks(Rc::new(on_pick));
        strip.connect_tooltips();
        strip
    }

    pub fn show(&self, tool: Option<Tool>, color: Rgba, can_undo: bool) {
        {
            let mut s = self.state.borrow_mut();
            s.tool = tool;
            s.color = color;
            s.can_undo = can_undo;
        }
        self.area.queue_draw();
    }

    fn connect_clicks(&self, on_pick: Rc<dyn Fn(StripPick)>) {
        // A click between the buttons is claimed too, so it never reaches the canvas.
        let click = gtk::GestureClick::new();
        click.set_button(1);
        let (state, area) = (self.state.clone(), self.area.clone());
        click.connect_pressed(move |g, _, x, y| {
            g.set_state(gtk::EventSequenceState::Claimed);
            state.borrow_mut().pressed = hit(Point::new(x - MARGIN, y - MARGIN));
            area.queue_draw();
        });
        let (state, area) = (self.state.clone(), self.area.clone());
        click.connect_released(move |_, _, x, y| {
            let (pressed, can_undo) = {
                let s = state.borrow();
                (s.pressed, s.can_undo)
            };
            state.borrow_mut().pressed = None;
            area.queue_draw();
            let Some(i) = hit(Point::new(x - MARGIN, y - MARGIN)).filter(|i| Some(*i) == pressed) else { return };
            match layout().0[i].1 {
                Kind::Tool(t) => on_pick(StripPick::Tool(t)),
                Kind::Dot(d) => on_pick(StripPick::Color(Palette::ALL[d].1)),
                Kind::Undo if can_undo => on_pick(StripPick::Undo),
                Kind::Undo => {}
            }
        });
        let (state, area) = (self.state.clone(), self.area.clone());
        click.connect_stopped(move |_| {
            if state.borrow_mut().pressed.take().is_some() {
                area.queue_draw();
            }
        });
        self.area.add_controller(click);
    }

    fn connect_tooltips(&self) {
        self.area.set_has_tooltip(true);
        self.area.connect_query_tooltip(|_, x, y, _, t| {
            let Some(i) = hit(Point::new(f64::from(x) - MARGIN, f64::from(y) - MARGIN)) else { return false };
            t.set_text(Some(&tip(layout().0[i].1)));
            true
        });
    }
}

fn draw(cr: &cairo::Context, state: &State) {
    let (buttons, dividers, size) = layout();
    cr.translate(MARGIN, MARGIN);
    let _ = render::with_shadow(cr, (0.0, 3.0), 8.0, Rgba::gray(0.0, 0.35), &move |cr: &cairo::Context| {
        cr.new_path();
        icons::rounded(cr, 0.0, 0.0, size.w, size.h, 10.0);
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.fill()
    });
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.14);
    for x in dividers {
        cr.rectangle(x, 10.0, 1.0, 20.0);
    }
    let _ = cr.fill();
    for (i, (r, kind)) in buttons.iter().enumerate() {
        let pressed = state.pressed == Some(i);
        match kind {
            Kind::Dot(d) => draw_dot(cr, r, Palette::ALL[*d].1, Palette::ALL[*d].1 == state.color),
            Kind::Tool(t) => draw_symbol(cr, r, icon(*t), state.tool == Some(*t), pressed, true),
            Kind::Undo => draw_symbol(cr, r, Icon::Undo, false, pressed && state.can_undo, state.can_undo),
        }
    }
}

fn draw_dot(cr: &cairo::Context, r: &Rect, color: Rgba, on: bool) {
    let tau = std::f64::consts::TAU;
    cr.new_path();
    cr.arc(r.mid_x(), r.mid_y(), 8.0, 0.0, tau);
    cr.set_source_rgba(color.r, color.g, color.b, 1.0);
    let _ = cr.fill();
    if on {
        cr.arc(r.mid_x(), r.mid_y(), 11.0, 0.0, tau);
        cr.set_line_width(2.0);
        let a = Palette::INDIGO;
        cr.set_source_rgb(a.r, a.g, a.b);
        let _ = cr.stroke();
    }
}

fn draw_symbol(cr: &cairo::Context, r: &Rect, icon: Icon, on: bool, pressed: bool, enabled: bool) {
    if on || pressed {
        cr.new_path();
        icons::rounded(cr, r.x, r.y, r.w, r.h, 7.0);
        let c = if on { Palette::INDIGO } else { Rgba::gray(0.0, 0.1) };
        cr.set_source_rgba(c.r, c.g, c.b, c.a);
        let _ = cr.fill();
    }
    let fg = if on { Rgba::gray(1.0, 1.0) } else { Rgba::gray(0.11, if enabled { 1.0 } else { 0.3 }) };
    let g = 18.0;
    icons::draw(cr, icon, r.mid_x() - g / 2.0, r.mid_y() - g / 2.0, g, fg, fg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_lays_out_like_the_mac() {
        let (buttons, dividers, size) = layout();
        assert_eq!(buttons.len(), 13);
        assert_eq!(size, Size::new(416.0, 40.0));
        assert_eq!(dividers, vec![233.0, 374.0]);
        assert_eq!(buttons[7].0, Rect::new(240.0, 5.0, 24.0, 30.0), "first colour dot after the divider");
        assert_eq!(tip(Kind::Tool(Tool::Obfuscate)), "Obfuscate (O)");
        assert_eq!(tip(Kind::Dot(2)), "Yellow (3)");
        assert_eq!(hit(Point::new(232.0, 20.0)), None, "between the groups");
    }
}
