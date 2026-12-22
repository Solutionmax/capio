//! Mirrors Capio/ToolsPod.swift: the drawing tools, the colour and undo as one group of glass, under a selection and in
//! the large view of a capture. The colour panel (`colour_panel`) opens at its dot.
use super::draw_model::DrawModel;
use super::glass::{self, Glyph, PickRow, melt, tip};
use super::icons::{self, Icon};
use crate::core::annotation::{Rgba, Tool};
use crate::core::look::ToolInks;
use gtk::cairo;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const BUTTON: i32 = 40;
const GLYPH: f64 = 20.0;

/// The buttons without the glass, and the colour dot the panel belongs to.
pub struct ToolsRow {
    pub widget: gtk::Box,
    pub dot: gtk::Button,
}

/// The group of glass, for a place where nothing else is around it: the large view of a capture.
#[cfg_attr(not(test), allow(dead_code))]
pub fn pod(model: &Rc<DrawModel>) -> ToolsRow {
    let row = row(model);
    row.widget.add_css_class("capio-hud");
    row.widget.add_css_class("capio-pod");
    row
}

pub fn row(model: &Rc<DrawModel>) -> ToolsRow {
    glass::load();
    let widget = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    widget.append(&tools(model));
    let dot = colour_dot(model);
    melt(&dot, Tool::ALL.len());
    widget.append(&dot);
    let undo = glass::button(&Glyph::new(Icon::Undo, GLYPH).area, "Undo  Ctrl Z");
    melt(&undo, Tool::ALL.len() + 1);
    let (weak, button) = (Rc::downgrade(model), undo.clone());
    model.watch(move || {
        if let Some(m) = weak.upgrade() {
            button.set_sensitive(m.can_undo());
        }
    });
    let weak = Rc::downgrade(model);
    undo.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            m.undo();
        }
    });
    widget.append(&undo);
    ToolsRow { widget, dot }
}

fn tools(model: &Rc<DrawModel>) -> gtk::Overlay {
    let row = PickRow::new(3, "patch-accent");
    let mut buttons = Vec::new();
    for (i, tool) in Tool::ALL.into_iter().enumerate() {
        let (area, ink) = tool_face(tool, BUTTON, 4.0);
        let b = glass::button(&area, &format!("{}  {}", tool.title(), tool.key().to_ascii_uppercase()));
        melt(&b, i);
        let weak = Rc::downgrade(model);
        b.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.toggle(tool);
            }
        });
        row.append(&b);
        buttons.push((tool, b, area, ink));
    }
    let (weak, slider) = (Rc::downgrade(model), row.clone());
    model.watch(move || {
        let Some(m) = weak.upgrade() else { return };
        let inks = m.inks();
        let mut picked = None;
        for (tool, b, area, ink) in &buttons {
            let is_on = m.tool() == Some(*tool);
            show_picked(b, is_on);
            if is_on {
                picked = Some(b.clone().upcast::<gtk::Widget>());
            }
            if ToolInks::TOOLS.contains(tool) && ink.replace(Some(inks.get(*tool))) != Some(inks.get(*tool)) {
                area.queue_draw();
            }
        }
        slider.pick(picked.as_ref());
    });
    row.widget
}

/// White on the patch, and said to a screen reader.
pub(crate) fn show_picked(b: &gtk::Button, is_on: bool) {
    if is_on {
        b.add_css_class("picked");
    } else {
        b.remove_css_class("picked");
    }
    b.update_state(&[gtk::accessible::State::Pressed(if is_on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False })]);
}

/// The glyph of a tool with a dash in its colour under it, `low` from the bottom.
pub(super) fn tool_face(tool: Tool, height: i32, low: f64) -> (gtk::DrawingArea, Rc<Cell<Option<Rgba>>>) {
    let area = gtk::DrawingArea::new();
    area.set_size_request(BUTTON, height);
    area.set_can_target(false);
    let ink = Rc::new(Cell::new(None));
    let shown = ink.clone();
    area.set_draw_func(move |a, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        let up = if shown.get().is_some() { 3.0 } else { 0.0 };
        icons::draw(cr, tool.into(), (w - GLYPH) / 2.0, (h - GLYPH) / 2.0 - up, GLYPH, glass::color_of(a));
        if let Some(c) = shown.get() {
            dash(cr, w / 2.0 - 8.0, h - low - 3.5, c);
        }
    });
    (area, ink)
}

fn dash(cr: &cairo::Context, x: f64, y: f64, c: Rgba) {
    icons::rounded(cr, x, y, 16.0, 3.5, 1.75);
    cr.set_source_rgba(c.r, c.g, c.b, 1.0);
    let _ = cr.fill();
    icons::rounded(cr, x - 1.0, y - 1.0, 18.0, 5.5, 2.75);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.55);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}

/// A round colour with a white ring round it.
pub(super) fn colour_disc(cr: &cairo::Context, x: f64, y: f64, radius: f64, ring: f64, c: Rgba) {
    cr.arc(x, y, radius, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(c.r, c.g, c.b, 1.0);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(1.0, 1.0, 1.0, 1.0);
    cr.set_line_width(ring);
    let _ = cr.stroke();
}

/// The colour of the picked tool; opens the colour panel.
fn colour_dot(model: &Rc<DrawModel>) -> gtk::Button {
    let area = gtk::DrawingArea::new();
    area.set_size_request(BUTTON, BUTTON);
    area.set_can_target(false);
    let b = glass::button(&area, "Colour  C");
    let weak = Rc::downgrade(model);
    area.set_draw_func(move |_, cr, w, h| {
        if let Some(m) = weak.upgrade() {
            colour_disc(cr, f64::from(w) / 2.0, f64::from(h) / 2.0, 12.0, 2.0, m.color());
        }
    });
    let weak = Rc::downgrade(model);
    b.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            m.show_colours(!m.shows_colours());
        }
    });
    let (weak, button) = (Rc::downgrade(model), b.clone());
    model.watch(move || {
        area.queue_draw();
        if let Some(m) = weak.upgrade() {
            tip(&button, "Colour  C");
            let name = format!("Colour of {}", m.ink_tool().title().to_lowercase());
            button.update_property(&[gtk::accessible::Property::Label(&name)]);
        }
    });
    b
}
