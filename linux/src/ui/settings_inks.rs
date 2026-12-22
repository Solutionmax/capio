//! The colours for drawing in Settings (`ColourWells` in SettingsLook.swift): a button per drawing tool with its colour
//! under it. A press opens the same colour panel as under a selection, for that tool.
use crate::capture::colour_panel;
use crate::capture::draw_model::DrawModel;
use crate::capture::icons::rounded;
use crate::core::annotation::Tool;
use crate::core::look::ToolInks;
use crate::prefs;
use crate::ui::glyphs::{self, Glyph};
use crate::ui::settings_parts::{say, when_gone};
use gtk::accessible::Property;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::rc::Rc;

pub const CSS: &str = r#"
button.set-well { all: unset; min-width: 46px; min-height: 42px; border-radius: 16px; background-color: alpha(@pane_ink, 0.08);
  transition: background-color 120ms ease-out, transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1); }
button.set-well:hover { background-color: alpha(@pane_ink, 0.14); }
button.set-well:active { transform: scale(0.94); }
button.set-well:focus-visible { outline: 2px solid @accent_text; outline-offset: 2px; }
popover.set-ink-pop, popover.set-ink-pop > contents { background: none; border: none; box-shadow: none; padding: 0; }
"#;

/// The popover is this large, so the panel and its shadow fit; what is empty is clear.
const ROOM: (i32, i32) = (376, 470);
/// The panel shrinks away before its popover goes.
const CLOSES_IN: std::time::Duration = std::time::Duration::from_millis(150);

struct Wells {
    line: gtk::Box,
    buttons: Vec<(Tool, gtk::Button)>,
    inks: RefCell<ToolInks>,
}

pub fn wells() -> gtk::Widget {
    let line = gtk::Box::builder().spacing(4).accessible_role(gtk::AccessibleRole::Group).build();
    line.update_property(&[Property::Label("Colours for drawing")]);
    let buttons = ToolInks::TOOLS.map(|t| (t, gtk::Button::new())).to_vec();
    let wells = Rc::new(Wells { line: line.clone(), buttons, inks: RefCell::new(prefs::inks()) });
    for (tool, b) in &wells.buttons {
        b.add_css_class("set-well");
        b.set_child(Some(&face(&wells, *tool)));
        say(b, &format!("Colour of {}", tool.title().to_lowercase()), tool.title());
        let (me, tool) = (Rc::downgrade(&wells), *tool);
        b.connect_clicked(move |b| {
            if let Some(w) = me.upgrade() {
                w.open(tool, b);
            }
        });
        line.append(b);
    }
    // The line keeps them; the buttons only look at them.
    when_gone(&line, move || drop(wells));
    line.upcast()
}

fn glyph(tool: Tool) -> Glyph {
    match tool {
        Tool::Arrow | Tool::Obfuscate => Glyph::Arrow,
        Tool::Rectangle => Glyph::Rectangle,
        Tool::Pen => Glyph::Pen,
        Tool::Text => Glyph::Text,
        Tool::Highlight => Glyph::Highlight,
        Tool::Number => Glyph::Number,
    }
}

/// The sign of the tool, with a dash in its colour under it.
fn face(wells: &Rc<Wells>, tool: Tool) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().width_request(46).height_request(42).can_target(false).build();
    let me = Rc::downgrade(wells);
    area.set_draw_func(move |area, cr, w, h| {
        let Some(wells) = me.upgrade() else { return };
        let (w, h, ink) = (f64::from(w), f64::from(h), wells.inks.borrow().get(tool));
        glyphs::draw(cr, glyph(tool), (w - 20.0) / 2.0, (h - 20.0) / 2.0 - 3.0, 20.0, glyphs::rgba(area.color()));
        rounded(cr, w / 2.0 - 8.0, h - 7.5, 16.0, 3.5, 1.75);
        cr.set_source_rgb(ink.r, ink.g, ink.b);
        let _ = cr.fill();
    });
    area
}

impl Wells {
    fn show(&self, inks: ToolInks) {
        *self.inks.borrow_mut() = inks;
        self.buttons.iter().filter_map(|(_, b)| b.child()).for_each(|c| c.queue_draw());
    }

    /// With a model and a panel of its own every time: the colours may have changed under a selection meanwhile.
    fn open(self: &Rc<Self>, tool: Tool, button: &gtk::Button) {
        let model = DrawModel::new(|_, _| {});
        let me = Rc::downgrade(self);
        let seen = Rc::downgrade(&model);
        model.watch(move || {
            if let (Some(w), Some(m)) = (me.upgrade(), seen.upgrade()) {
                w.show(m.inks());
            }
        });
        let root = gtk::Overlay::new();
        root.set_size_request(ROOM.0, ROOM.1);
        let dot = gtk::Box::builder().width_request(1).height_request(1).build();
        dot.set_halign(gtk::Align::End);
        dot.set_valign(gtk::Align::Start);
        root.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
        root.add_overlay(&dot);
        colour_panel::attach(&root, &model, &dot);

        // Next to the button and not under it: there it can move up and down, and a popover that does not fit closes at once.
        let pop = gtk::Popover::builder().child(&root).has_arrow(false).position(gtk::PositionType::Left).build();
        pop.add_css_class("set-ink-pop");
        pop.set_parent(&self.line);
        if let Some(b) = button.compute_bounds(&self.line) {
            pop.set_pointing_to(Some(&gdk::Rectangle::new(b.x() as i32, 0, b.width() as i32, b.height() as i32)));
        }
        model.show(tool);
        let (m, p) = (Rc::downgrade(&model), pop.downgrade());
        model.watch(move || {
            // The panel put itself away: its popover follows. The first time it only is not open yet.
            if let (Some(m), Some(p)) = (m.upgrade(), p.upgrade())
                && p.is_visible()
                && p.has_css_class("opened")
                && !m.shows_colours()
            {
                glib::timeout_add_local_once(CLOSES_IN, move || p.popdown());
            }
        });
        go_with(&pop, model.clone(), root);
        pop.popup();
        // The panel looks where it goes, so only once there is a size.
        glib::idle_add_local_once(move || {
            pop.add_css_class("opened");
            model.show_colours(true);
        });
    }
}

/// The popover owns the model, and both go once it is closed.
fn go_with(pop: &gtk::Popover, model: Rc<DrawModel>, root: gtk::Overlay) {
    let keep = RefCell::new(Some((model, root)));
    pop.connect_closed(move |p| {
        let (p, kept) = (p.clone(), keep.take());
        glib::idle_add_local_once(move || {
            // What listens for presses holds the panel, and the panel its root: cut that, or neither ever goes.
            if let Some((_, root)) = &kept {
                let listeners: Vec<_> = root.observe_controllers().iter::<glib::Object>().flatten().collect();
                listeners.iter().filter_map(|c| c.downcast_ref::<gtk::EventController>()).for_each(|c| root.remove_controller(c));
            }
            drop(kept);
            p.unparent();
        });
    });
}
