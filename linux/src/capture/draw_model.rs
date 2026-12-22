//! Mirrors Capio/DrawModel.swift: which tool is picked and which colour every tool has, behind the drawing buttons under
//! a selection and those of the large view of a capture. The colours are the same everywhere and stay after a restart.
//!
//! Who shows a model owns it. The widgets of `tools` and `colour_panel` are kept alive by the model they belong to and
//! only look at it weakly, so all of it goes when the owner lets go of the model.
use super::canvas::Key;
use crate::core::annotation::{Palette, Rgba, Tool};
use crate::core::look::{ToolInks, from_hsb, hex_text, to_hsb};
use crate::prefs;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the owner of the model has to act on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawEvent {
    Tool(Option<Tool>),
    /// A tool got another colour: its newest mark, or the words being typed, take it at once.
    Color(Tool, Rgba),
    Undo,
}

pub struct DrawModel {
    tool: Cell<Option<Tool>>,
    inks: RefCell<ToolInks>,
    can_undo: Cell<bool>,
    shows_colours: Cell<bool>,
    /// Hue, saturation and brightness in the colour panel.
    mix: Cell<(f64, f64, f64)>,
    /// Dragging or typing: the colour is not stored yet.
    is_mixing: Cell<bool>,
    /// The colour of your own that is being mixed now: while you look for it, it is one and the same in the row.
    mixed: Cell<Option<Rgba>>,
    /// What the colour dot and the digits are about: the picked tool, else the last one that has a colour.
    ink_tool: Cell<Tool>,
    store: fn(&ToolInks),
    watchers: RefCell<Vec<Rc<dyn Fn()>>>,
    on_event: Box<dyn Fn(&DrawModel, DrawEvent)>,
}

impl DrawModel {
    /// With the colours of the settings.
    pub fn new(on_event: impl Fn(&DrawModel, DrawEvent) + 'static) -> Rc<DrawModel> {
        Self::with(prefs::inks(), prefs::set_inks, on_event)
    }

    fn with(inks: ToolInks, store: fn(&ToolInks), on_event: impl Fn(&DrawModel, DrawEvent) + 'static) -> Rc<DrawModel> {
        let mix = to_hsb(inks.get(Tool::Arrow));
        Rc::new(DrawModel {
            tool: Cell::new(None),
            inks: RefCell::new(inks),
            can_undo: Cell::new(false),
            shows_colours: Cell::new(false),
            mix: Cell::new(mix),
            is_mixing: Cell::new(false),
            mixed: Cell::new(None),
            ink_tool: Cell::new(Tool::Arrow),
            store,
            watchers: RefCell::new(Vec::new()),
            on_event: Box::new(on_event),
        })
    }

    /// Runs `f` after every change, and once now.
    pub fn watch(&self, f: impl Fn() + 'static) {
        f();
        self.watchers.borrow_mut().push(Rc::new(f));
    }

    fn changed(&self) {
        let all = self.watchers.borrow().clone();
        all.iter().for_each(|f| f());
    }

    pub fn tool(&self) -> Option<Tool> {
        self.tool.get()
    }

    pub fn inks(&self) -> ToolInks {
        self.inks.borrow().clone()
    }

    pub fn ink_tool(&self) -> Tool {
        self.ink_tool.get()
    }

    pub fn color(&self) -> Rgba {
        self.inks.borrow().get(self.ink_tool.get())
    }

    pub fn mix(&self) -> (f64, f64, f64) {
        self.mix.get()
    }

    pub fn is_mixing(&self) -> bool {
        self.is_mixing.get()
    }

    pub fn can_undo(&self) -> bool {
        self.can_undo.get()
    }

    pub fn set_can_undo(&self, on: bool) {
        if self.can_undo.replace(on) != on {
            self.changed();
        }
    }

    pub fn shows_colours(&self) -> bool {
        self.shows_colours.get()
    }

    pub fn show_colours(&self, on: bool) {
        if self.shows_colours.replace(on) == on {
            return;
        }
        if on {
            self.start();
        }
        self.changed();
    }

    /// A second click on the picked tool puts it away.
    pub fn toggle(&self, t: Tool) {
        self.pick(if self.tool.get() == Some(t) { None } else { Some(t) });
    }

    pub fn pick(&self, t: Option<Tool>) {
        if let Some(t) = t.filter(|t| ToolInks::TOOLS.contains(t)) {
            self.ink_tool.set(t);
            self.start();
        }
        self.tool.set(t);
        (self.on_event)(self, DrawEvent::Tool(t));
        self.changed();
    }

    /// The tabs of the colour panel: about another tool, without picking it.
    pub fn show(&self, t: Tool) {
        if ToolInks::TOOLS.contains(&t) {
            self.ink_tool.set(t);
            self.start();
            self.changed();
        }
    }

    /// `done` is false while the user drags through the colour field: only then is a mixed colour not remembered yet.
    pub fn set(&self, color: Rgba, done: bool) {
        let (h, s, b) = self.mix.get();
        if hex_text(color) != hex_text(from_hsb(h, s, b)) {
            self.mix.set(to_hsb(color));
        }
        let tool = self.ink_tool.get();
        let next = self.inks.borrow().setting(color, tool);
        let next = if done { next.remembering(color, self.mixed.get()) } else { next };
        if done && next.own().first() == Some(&color) {
            self.mixed.set(Some(color));
        }
        self.is_mixing.set(!done);
        if done {
            (self.store)(&next);
        }
        *self.inks.borrow_mut() = next;
        (self.on_event)(self, DrawEvent::Color(tool, color));
        self.changed();
    }

    /// The colour field and the hue strip. The hue stays where it was in grey and black, which have none of their own.
    pub fn mix_to(&self, h: f64, s: f64, b: f64, done: bool) {
        // The end of the strip is the same red as its start.
        let mix = (h.clamp(0.0, 0.999), s.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
        self.mix.set(mix);
        self.set(from_hsb(mix.0, mix.1, mix.2), done);
    }

    /// The arrow keys in the colour panel: a step through saturation and brightness, or along the hues. Down is `dy` 1.
    pub fn nudge(&self, dx: f64, dy: f64, hue: bool) {
        let (h, s, b) = self.mix.get();
        if hue {
            self.mix_to(h + (dx - dy) * 0.015, s, b, true);
        } else {
            self.mix_to(h, s + dx * 0.03, b - dy * 0.03, true);
        }
    }

    pub fn use_for_all(&self) {
        let c = self.color();
        let next = self.inks.borrow().setting_all(c);
        (self.store)(&next);
        *self.inks.borrow_mut() = next;
        ToolInks::TOOLS.into_iter().for_each(|t| (self.on_event)(self, DrawEvent::Color(t, c)));
        self.changed();
    }

    pub fn undo(&self) {
        (self.on_event)(self, DrawEvent::Undo);
    }

    /// The keys that are about drawing: C, a tool letter, 1 to 5, Ctrl Z, and with the colours open Esc and the arrows.
    /// True when it was one of those.
    pub fn key(&self, key: Key, shift: bool) -> bool {
        match key {
            Key::Escape if self.shows_colours() => self.show_colours(false),
            Key::Left if self.shows_colours() => self.nudge(-1.0, 0.0, shift),
            Key::Right if self.shows_colours() => self.nudge(1.0, 0.0, shift),
            Key::Up if self.shows_colours() => self.nudge(0.0, -1.0, shift),
            Key::Down if self.shows_colours() => self.nudge(0.0, 1.0, shift),
            Key::Ctrl('z') => self.undo(),
            Key::Char('c') => self.show_colours(!self.shows_colours()),
            Key::Char(c) => {
                if let Some(t) = Tool::for_key(&c.to_string()) {
                    self.toggle(t);
                } else {
                    let n = c.to_digit(10).map_or(0, |n| n as usize);
                    let Some((_, color)) = n.checked_sub(1).and_then(|i| Palette::ALL.get(i)) else { return false };
                    self.set(*color, true);
                }
            }
            _ => return false,
        }
        true
    }

    /// Another tool or a panel that opens again: from the colour that is there, and what is mixed next is a new one.
    fn start(&self) {
        self.mix.set(to_hsb(self.color()));
        self.mixed.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn model() -> (Rc<DrawModel>, Rc<RefCell<Vec<DrawEvent>>>) {
        let events: Rc<RefCell<Vec<DrawEvent>>> = Rc::default();
        let seen = events.clone();
        let inks = ToolInks::new(&BTreeMap::new(), &[], Palette::INDIGO);
        (DrawModel::with(inks, |_| {}, move |_, e| seen.borrow_mut().push(e)), events)
    }

    #[test]
    fn a_tool_goes_on_and_off_and_keeps_its_colour() {
        let (m, events) = model();
        m.key(Key::Char('t'), false);
        m.key(Key::Char('2'), false);
        m.key(Key::Char('t'), false);
        assert_eq!(m.tool(), None, "a second time puts it away");
        assert_eq!((m.ink_tool(), m.color()), (Tool::Text, Palette::RED), "the dot stays about the last tool");
        assert_eq!(m.inks().get(Tool::Arrow), Palette::INDIGO);
        let want = [DrawEvent::Tool(Some(Tool::Text)), DrawEvent::Color(Tool::Text, Palette::RED), DrawEvent::Tool(None)];
        assert_eq!(*events.borrow(), want);
        m.key(Key::Char('b'), false);
        assert_eq!(m.ink_tool(), Tool::Text, "blur has no colour");
        assert!(!m.key(Key::Char('9'), false) && !m.key(Key::Char('x'), false) && !m.key(Key::Escape, false));
    }

    #[test]
    fn mixing_keeps_the_hue_and_remembers_one_colour() {
        let (m, _) = model();
        m.key(Key::Char('c'), false);
        m.mix_to(0.5, 0.8, 0.9, false);
        assert!(m.is_mixing() && m.inks().own().is_empty(), "nothing is kept while dragging");
        m.mix_to(0.5, 0.0, 0.5, false);
        assert_eq!(m.mix().0, 0.5, "a grey keeps the hue it came from");
        m.mix_to(0.5, 0.8, 0.8, true);
        m.key(Key::Right, false);
        m.key(Key::Down, true);
        assert_eq!(m.inks().own().len(), 1, "still the same colour being looked for");
        m.key(Key::Escape, false);
        m.key(Key::Char('c'), false);
        m.nudge(1.0, 0.0, false);
        assert_eq!(m.inks().own().len(), 2, "a panel that opens again starts a new one");
    }

    #[test]
    fn one_colour_for_all_tools() {
        let (m, events) = model();
        m.show(Tool::Pen);
        m.set(Palette::GREEN, true);
        assert_eq!(m.tool(), None, "a tab does not pick the tool");
        events.borrow_mut().clear();
        m.use_for_all();
        assert!(ToolInks::TOOLS.iter().all(|t| m.inks().get(*t) == Palette::GREEN) && events.borrow().len() == 6);
    }
}
