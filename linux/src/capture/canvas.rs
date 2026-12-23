//! Mirrors Capio/Canvas.swift without the window: selection, drawing and keys, in view points with a top left origin, same
//! as the frozen picture. The overlay feeds it mouse and keys and acts on the result.
use super::hide_model::{self, HideModel};
use super::hide_pill::Ask;
use super::reading::Reading;
use super::{Mode, export};
use crate::core::annotation::{Annotation, Palette, Rgba, Tool};
use crate::core::geometry::{Handle, Point, Rect, SelectionMath};
use crate::core::look::ToolInks;
use crate::core::private_details::{CoverChoice, PrivateDetail};
use crate::core::spring::SpringRect;
use image::RgbaImage;
use std::rc::Rc;
use std::sync::Arc;

/// What is made of the selection when the overlays go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayAction {
    Capture,
    FullPage,
    /// Only the words in it, or what a code says.
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    None,
    Selecting(Point),
    Moving(Point, Rect),
    Resizing(Handle),
    Drawing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Return,
    Tab,
    Left,
    Right,
    Up,
    Down,
    /// Ctrl and a letter.
    Ctrl(char),
    Char(char),
}

/// What the overlay does after a mouse press.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Down {
    Ignore,
    Redraw,
    /// The selection or the drag changed: place the bar again.
    Layout,
    /// A new selection starts here: the other screens drop theirs.
    BeganSelection,
    BeginText(Point),
}

/// What the overlay does after a key, or when the mouse is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ignored,
    Layout,
    /// Take or record what is selected.
    Go,
    Back,
    /// The next kind in the bar, or the one before it.
    Kind(isize),
    /// The next time of the timer.
    Timer,
}

/// What the pointer is on while nothing is selected.
#[derive(Clone, Debug, PartialEq)]
pub struct Hover {
    pub rect: Rect,
    pub name: String,
    pub is_window: bool,
    /// Words or a code: `Text` goes to those.
    pub is_text: bool,
}

impl Hover {
    pub fn radius(&self) -> f64 {
        if self.is_text { TEXT_RADIUS } else if self.is_window { WINDOW_RADIUS } else { 0.0 }
    }
}

/// What was selected before a drag that may turn out to be a click.
#[derive(Clone, Copy)]
struct Before {
    selection: Rect,
    picked: bool,
    frame: Option<Rect>,
}

pub struct Canvas {
    pub bounds: Rect,
    picture: Arc<RgbaImage>,
    scale: f64,
    /// What will be made of the selection. Marks only show on a screenshot, they are not part of anything else.
    pub mode: Mode,
    /// Hands off: another screen has the selection of a recording.
    pub locked: bool,
    /// The countdown runs; it draws an edge of its own.
    pub counting: bool,
    /// Quick screenshot: letting go of the mouse takes the picture, no bar.
    pub quick: bool,
    pub selection: Option<Rect>,
    /// The edge as it is on screen now: on its way to the selection, or to what the pointer is on.
    pub shown: SpringRect,
    pub hover: Option<Hover>,
    pub tool: Option<Tool>,
    pub annotations: Vec<Annotation>,
    /// The colour of every tool.
    pub inks: ToolInks,
    pub current: Option<Annotation>,
    pub drag: Drag,
    /// The selection came from a click (a window or the whole screen), not from a drag. Dragging in it draws a new
    /// selection instead of moving it: a picked screen fills everything, so there would be no place left to start one.
    pub picked: bool,
    /// The window a click picked, cut to the screen; None when the click took the whole screen.
    picked_frame: Option<Rect>,
    /// A click next to the area of a recording must not lose it.
    before: Option<Before>,
    /// What stands on the picture, when it was read.
    pub reading: Option<Rc<Reading>>,
    /// The private details in the selection.
    pub hide: HideModel,
    /// For Text: the blocks and codes that a click takes.
    pub(super) blocks: Vec<Hover>,
    /// It is the area of the last time.
    is_again: bool,
}

/// The corners of an area, of a window and of a block of text.
pub const AREA_RADIUS: f64 = 10.0;
pub const WINDOW_RADIUS: f64 = 12.0;
const TEXT_RADIUS: f64 = 14.0;

impl Canvas {
    pub fn new(bounds: Rect, picture: Arc<RgbaImage>, scale: f64, inks: ToolInks) -> Canvas {
        Canvas {
            bounds,
            picture,
            scale,
            mode: Mode::Capture,
            locked: false,
            counting: false,
            quick: false,
            selection: None,
            shown: SpringRect::new(bounds, 0.0),
            hover: None,
            tool: None,
            annotations: Vec::new(),
            inks,
            current: None,
            drag: Drag::None,
            picked: false,
            picked_frame: None,
            before: None,
            reading: None,
            hide: HideModel::new(CoverChoice::Label),
            blocks: Vec::new(),
            is_again: false,
        }
    }

    pub fn is_selecting(&self) -> bool {
        matches!(self.drag, Drag::Selecting(_))
    }

    fn hands_off(&self) -> bool {
        self.locked || self.counting
    }

    /// Whether what you draw is part of what will be made.
    pub fn shows_marks(&self) -> bool {
        self.mode == Mode::Capture
    }

    fn active_tool(&self) -> Option<Tool> {
        self.tool.filter(|_| self.shows_marks())
    }

    pub fn can_undo(&self) -> bool {
        !self.annotations.is_empty() || self.hide.is_on()
    }

    /// Something of its own is in the picture when it is saved now.
    pub fn is_marked(&self) -> bool {
        !self.annotations.is_empty() || self.hide.covered() > 0
    }

    /// Something was done in it that a stray click must not throw away.
    fn is_worked_on(&self) -> bool {
        self.shows_marks() && (!self.annotations.is_empty() || (self.hide.is_on() && !self.hide.is_auto))
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.hover = None;
        self.picked = false;
        self.picked_frame = None;
        self.annotations.clear();
        self.hide.reset();
    }

    /// The same area as last time: the edge comes in from a little outside. Nobody can move it any more.
    pub fn snap(&mut self, r: Rect) {
        self.locked = true;
        self.is_again = true;
        self.selection = Some(r);
        self.shown = SpringRect::new(r.inset(-34.0, -34.0), AREA_RADIUS);
        self.glide(r, AREA_RADIUS, 0.26, 0.62, 0.0);
    }

    /// Another picture of the same screen, for one that is taken later. Blur marks are made from it again.
    pub fn refreeze(&mut self, picture: Arc<RgbaImage>, scale: f64) {
        self.picture = picture;
        self.scale = scale;
        self.reading = None;
        self.blocks.clear();
        self.annotations = self.annotations.iter().map(|a| if a.tool == Tool::Obfuscate { self.pixelated(a) } else { a.clone() }).collect();
    }

    // MARK: the edge

    /// Corners of what is selected: an area has them, a window its own, a screen none.
    fn radius(&self) -> f64 {
        match (self.picked, self.selection) {
            (false, _) => AREA_RADIUS,
            (true, Some(s)) if s == self.bounds => 0.0,
            _ => WINDOW_RADIUS,
        }
    }

    fn glide(&mut self, r: Rect, radius: f64, response: f64, damping: f64, kick: f64) {
        self.shown = self.shown.going(r, radius, response, damping, kick, (0.0, 0.0));
    }

    /// The edge is where the mouse is: no spring in between, that would feel late.
    fn follow(&mut self, r: Rect, radius: f64) {
        self.selection = Some(r);
        self.shown = SpringRect::new(r, radius.min(r.w / 2.0).min(r.h / 2.0));
    }

    /// Puts the selection somewhere else, the edge glides there (Full page takes the window around it, and back).
    pub fn place(&mut self, r: Rect, picked: bool) {
        self.selection = Some(r);
        self.picked = picked;
        self.picked_frame = picked.then_some(r).filter(|r| *r != self.bounds);
        self.glide(r, self.radius(), 0.42, 0.74, 0.0);
    }

    /// The window under the pointer (`None`: the whole screen), while nothing is selected. True when that changed.
    pub fn hover(&mut self, window: Option<(Rect, String)>) -> bool {
        if !self.wants_hover() {
            return false;
        }
        let next = match window.map(|(r, name)| (r.intersection(&self.bounds), name)).filter(|(r, _)| !r.is_empty()) {
            Some((rect, name)) => Hover { rect, name, is_window: true, is_text: false },
            None => Hover { rect: self.bounds, name: "Whole screen".into(), is_window: false, is_text: false },
        };
        self.point_at(next)
    }

    /// The edge goes to what is under the pointer. True when that is something else than before.
    pub(super) fn point_at(&mut self, next: Hover) -> bool {
        if self.hover.as_ref() == Some(&next) {
            return false;
        }
        // Coming from another screen everything is dark: the edge starts at the sides of this one.
        if self.hover.is_none() {
            self.shown = SpringRect::new(self.bounds, 0.0);
        }
        self.glide(next.rect, next.radius(), 0.32, 0.78, 0.0);
        self.hover = Some(next);
        true
    }

    pub fn wants_hover(&self) -> bool {
        self.selection.is_none() && !self.hands_off() && self.drag == Drag::None
    }

    /// The pointer went to another screen.
    pub fn leave(&mut self) -> bool {
        self.wants_hover() && self.hover.take().is_some()
    }

    // MARK: mouse

    /// A picked window or screen does not move, a drag in it draws a new selection.
    fn can_move(&self) -> bool {
        !self.picked || self.is_worked_on()
    }

    /// The CSS cursor name for the mouse at `p`.
    pub fn cursor(&self, p: Point) -> &'static str {
        if self.hands_off() {
            return "default";
        }
        let Some(s) = self.selection else { return "crosshair" };
        if let Drag::Moving(..) = self.drag {
            return "grabbing";
        }
        let tool = self.active_tool();
        if let Some(h) = SelectionMath::handle(p, &s, tool.is_none()) {
            return h.cursor();
        }
        match (tool, s.contains(p)) {
            (Some(Tool::Text), true) => "text",
            (None, true) if self.shows_marks() && self.hide.is_over(p) => "pointer",
            (None, true) if self.can_move() => "grab",
            _ => "crosshair",
        }
    }

    pub fn mouse_down(&mut self, p: Point) -> Down {
        if self.hands_off() {
            return Down::Ignore;
        }
        if let Some(s) = self.selection {
            let tool = self.active_tool();
            if let Some(h) = SelectionMath::handle(p, &s, tool.is_none()) {
                self.picked = false;
                self.drag = Drag::Resizing(h);
                return Down::Layout;
            }
            if let Some(tool) = tool.filter(|_| s.contains(p)) {
                return self.start_mark(tool, p);
            }
            if self.shows_marks() && s.contains(p) && self.hide.toggle(p) {
                return Down::Redraw;
            }
            if s.contains(p) && self.can_move() {
                self.drag = Drag::Moving(p, s);
                return Down::Layout;
            }
            if self.is_worked_on() {
                return Down::Ignore;
            }
            self.before = Some(Before { selection: s, picked: self.picked, frame: self.picked_frame });
        }
        self.selection = None;
        self.hover = None;
        self.hide.reset();
        self.drag = Drag::Selecting(p);
        self.shown = SpringRect::new(Rect::new(p.x, p.y, 0.0, 0.0), 0.0);
        Down::BeganSelection
    }

    pub fn mouse_dragged(&mut self, p: Point) -> bool {
        match self.drag {
            Drag::Selecting(start) => self.follow(SelectionMath::rect(start, p, &self.bounds), AREA_RADIUS),
            Drag::Moving(start, original) => {
                self.follow(SelectionMath::move_by(&original, p.x - start.x, p.y - start.y, &self.bounds), self.radius());
            }
            Drag::Resizing(h) => {
                let Some(s) = self.selection else { return false };
                self.follow(SelectionMath::resize(&s, h, p, &self.bounds), AREA_RADIUS);
            }
            Drag::Drawing => {
                let (Some(c), Some(s)) = (self.current.as_ref(), self.selection) else { return false };
                let q = SelectionMath::clamp(p, &s);
                let points = if c.tool == Tool::Pen { [c.points.clone(), vec![q]].concat() } else { vec![c.points[0], q] };
                self.current = Some(c.with_points(points));
            }
            Drag::None => return false,
        }
        true
    }

    /// `window_at`: the window under the mouse right now (from the helper), for a click without a drag.
    pub fn mouse_up(&mut self, p: Point, window_at: Option<Rect>) -> Outcome {
        let ended = std::mem::replace(&mut self.drag, Drag::None);
        match ended {
            Drag::Selecting(_) => self.end_selecting(p, window_at),
            Drag::Resizing(_) => {
                if let Some(s) = self.selection.filter(|s| s.w < SelectionMath::MIN_SIZE || s.h < SelectionMath::MIN_SIZE) {
                    self.follow(Rect::new(s.x, s.y, s.w.max(20.0), s.h.max(20.0)).intersection(&self.bounds), AREA_RADIUS);
                }
            }
            Drag::Drawing => {
                if let Some(c) = self.current.take().filter(Annotation::is_meaningful) {
                    let mark = if c.tool == Tool::Obfuscate { self.pixelated(&c) } else { c };
                    self.annotations.push(mark);
                }
            }
            Drag::Moving(..) | Drag::None => {}
        }
        if self.quick && matches!(ended, Drag::Selecting(_)) && self.selection.is_some() { Outcome::Go } else { Outcome::Layout }
    }

    /// A drag is an area, a click takes the window under it or the screen. Next to the area of a recording a click does
    /// nothing: that area was placed with care, and the screen behind is live by now.
    fn end_selecting(&mut self, p: Point, window_at: Option<Rect>) {
        let before = self.before.take();
        if let Some(s) = self.selection.filter(|s| s.w >= SelectionMath::MIN_SIZE && s.h >= SelectionMath::MIN_SIZE) {
            self.picked = false;
            self.glide(s, AREA_RADIUS, 0.3, 0.6, 160.0);
            return;
        }
        if let Some(b) = before.filter(|_| self.mode.is_recorded()) {
            self.selection = Some(b.selection);
            self.picked = b.picked;
            self.picked_frame = b.frame;
            self.glide(b.selection, self.radius(), 0.3, 0.8, 0.0);
            return;
        }
        if let Some(block) = self.block_at(p) {
            self.selection = Some(block.rect);
            self.picked = false;
            self.glide(block.rect, TEXT_RADIUS, 0.3, 0.6, 0.0);
            return;
        }
        let windows: Vec<Rect> = window_at.into_iter().collect();
        let pick = SelectionMath::pick(&windows, p, &self.bounds);
        self.picked_frame = windows.iter().find(|w| w.contains(p)).map(|w| w.intersection(&self.bounds));
        self.selection = Some(pick);
        self.picked = true;
        self.glide(pick, self.radius(), 0.3, 0.6, 0.0);
    }

    /// Edit Image: every press on the picture draws with the active tool; there are no handles to grab.
    pub fn press_to_draw(&mut self, p: Point) -> Down {
        match self.tool {
            Some(t) => self.start_mark(t, SelectionMath::clamp(p, &self.bounds)),
            None => Down::Ignore,
        }
    }

    fn start_mark(&mut self, tool: Tool, p: Point) -> Down {
        match tool {
            Tool::Number => {
                let next = self.annotations.iter().filter(|a| a.tool == Tool::Number).count() as u32 + 1;
                self.annotations.push(Annotation::number(self.inks.get(tool), p, next));
                Down::Redraw
            }
            Tool::Text => Down::BeginText(p),
            _ => {
                self.current = Some(Annotation::new(tool, self.inks.get(tool), vec![p, p]));
                self.drag = Drag::Drawing;
                Down::Redraw
            }
        }
    }

    fn pixelated(&self, a: &Annotation) -> Annotation {
        export::pixelated(a, &self.picture, self.scale, &self.selection.unwrap_or(self.bounds))
    }

    /// The text typed at `anchor`, as a mark (blank text is dropped).
    pub fn commit_text(&mut self, anchor: Point, text: &str) {
        let a = Annotation::text(self.inks.get(Tool::Text), anchor, text);
        if a.is_meaningful() {
            self.annotations.push(a);
        }
    }

    /// The keys about the selection. Those about drawing go to the `DrawModel` first; the letters and digits here are
    /// for Edit Image, which has no model.
    pub fn key(&mut self, key: Key, shift: bool) -> Outcome {
        match key {
            Key::Escape if self.hide.shows_menu() => {
                self.hide.show_menu(false);
                Outcome::Layout
            }
            Key::Escape => Outcome::Back,
            Key::Return => Outcome::Go,
            _ if self.hands_off() => Outcome::Ignored,
            Key::Tab => Outcome::Kind(if shift { -1 } else { 1 }),
            Key::Left | Key::Right | Key::Up | Key::Down => self.nudge(key, shift),
            _ if self.selection.is_none() || !self.shows_marks() => Outcome::Ignored,
            Key::Ctrl('z') => self.undo_last(),
            Key::Ctrl('c') => Outcome::Go,
            Key::Ctrl(_) => Outcome::Ignored,
            Key::Char('w') => Outcome::Timer,
            Key::Char(c) => {
                if let Some(t) = Tool::for_key(&c.to_string()) {
                    self.tool = Some(t);
                    return Outcome::Layout;
                }
                match c.to_digit(10).map(|n| n as usize) {
                    Some(n) if (1..=Palette::ALL.len()).contains(&n) => self.pick_color(Palette::ALL[n - 1].1),
                    _ => Outcome::Ignored,
                }
            }
        }
    }

    /// One point, ten with Shift.
    fn nudge(&mut self, key: Key, shift: bool) -> Outcome {
        let Some(s) = self.selection else { return Outcome::Ignored };
        let step = if shift { 10.0 } else { 1.0 };
        let (dx, dy) = match key {
            Key::Left => (-step, 0.0),
            Key::Right => (step, 0.0),
            Key::Down => (0.0, step),
            _ => (0.0, -step),
        };
        self.picked = false;
        self.follow(SelectionMath::move_by(&s, dx, dy, &self.bounds), AREA_RADIUS);
        Outcome::Layout
    }

    pub fn pick_color(&mut self, c: Rgba) -> Outcome {
        self.inks = self.inks.setting_all(c);
        Outcome::Layout
    }

    /// A tool got another colour: its newest mark takes it at once. Older ones keep theirs.
    pub fn recolor(&mut self, tool: Tool, color: Rgba, inks: ToolInks) {
        self.inks = inks;
        if let Some(a) = self.annotations.iter_mut().rev().find(|a| a.tool == tool) {
            a.color = color;
        }
    }

    pub fn picture(&self) -> (Arc<RgbaImage>, f64) {
        (self.picture.clone(), self.scale)
    }

    /// The buttons of the pill about private details.
    pub fn asked(&mut self, ask: Ask) {
        match ask {
            Ask::Hide => self.hide.hide(self.annotations.len()),
            Ask::Aim(on) => self.hide.aim(on),
            Ask::Menu(on) => self.hide.show_menu(on),
            Ask::Kind(kind, on) => self.hide.set(kind, on),
        }
    }

    /// X, and the digits while the list of what is hidden is open. They go before the keys of the tools.
    pub fn hide_key(&mut self, key: Key) -> bool {
        matches!(key, Key::Char(c) if self.shows_marks() && !self.hands_off() && self.hide.pressed(c, self.annotations.len()))
    }

    pub fn undo_last(&mut self) -> Outcome {
        if self.shows_marks() && self.hide.undo(self.annotations.len()) {
            return Outcome::Layout;
        }
        self.annotations.pop();
        Outcome::Layout
    }

    /// The window the selection came from when it was picked with a click and still matches that window exactly.
    pub fn picked_window(&self) -> Option<Rect> {
        let s = self.selection?;
        (self.picked && self.picked_frame == Some(s)).then_some(s)
    }

    /// What is covered in the selection when it is saved now.
    fn covers(&self, s: &Rect) -> Vec<PrivateDetail> {
        self.reading.as_ref().map_or_else(Vec::new, |r| self.hide.covers(hide_model::inside(s, &r.details)))
    }

    /// The selection with its drawings and covers, at full pixel size.
    pub fn export(&self) -> Option<RgbaImage> {
        let s = self.selection?;
        export::render(&self.picture, &s, self.scale, &self.annotations, &self.covers(&s), self.hide.style)
    }

    /// Everything that moves in it, `dt` seconds later. True when it all rests.
    pub fn step(&mut self, dt: f64) -> bool {
        self.shown = self.shown.stepped(dt);
        self.hide.step(dt);
        self.is_at_rest()
    }

    pub fn is_at_rest(&self) -> bool {
        self.shown.is_at_rest() && self.hide.is_at_rest()
    }

    /// The marks to draw now: the finished ones and the one being drawn.
    pub fn marks(&self) -> Vec<Annotation> {
        self.annotations.iter().cloned().chain(self.current.clone()).collect()
    }
}

/// "1280 × 720": the size of a selection in points.
pub fn size_text(s: &Rect) -> String {
    format!("{} × {}", s.w.round() as i64, s.h.round() as i64)
}

impl Canvas {
    /// The words in the tag on the selection, and its size.
    pub fn tag(&self) -> (String, String) {
        let r = self.selection.or(self.hover.as_ref().map(|h| h.rect)).unwrap_or_else(|| self.shown.rect());
        let name = match (&self.selection, &self.hover) {
            (Some(_), _) if self.mode == Mode::FullPage => "Full page".to_string(),
            (Some(_), _) if self.mode == Mode::Text => "Text".to_string(),
            (Some(_), _) if self.is_again => "Same area".to_string(),
            (None, Some(h)) if !self.is_selecting() => h.name.clone(),
            _ => String::new(),
        };
        (name, size_text(&r))
    }

    /// The hint at the bottom while nothing is selected: what a drag and a click do.
    pub fn hint(&self) -> [String; 3] {
        let target = if self.hover.as_ref().is_some_and(|h| h.is_window) { "this window" } else { "the whole screen" };
        if self.mode == Mode::Text {
            return self.text_hint(target);
        }
        let (drag, click) = if self.quick { ("capture", "capture") } else { ("select", "take") };
        [format!("Drag to {drag} an area"), format!("Click to {click} {target}"), "Esc to cancel".to_string()]
    }
}

#[cfg(test)]
#[path = "canvas_tests.rs"]
mod tests;
