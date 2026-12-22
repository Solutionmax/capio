//! Mirrors Capio/Canvas.swift without the window: selection, drawing and keys, in view points with a top left origin, same
//! as the frozen picture. The overlay feeds it mouse and keys and acts on the result.
use super::{Mode, export};
use crate::core::annotation::{Annotation, Palette, Rgba, Tool};
use crate::core::geometry::{Handle, Point, Rect, SelectionMath};
use crate::core::look::ToolInks;
use crate::core::spring::SpringRect;
use image::RgbaImage;
use std::sync::Arc;

/// What is made of the selection when the overlays go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayAction {
    Capture,
    FullPage,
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
}

/// What the pointer is on while nothing is selected.
#[derive(Clone, Debug, PartialEq)]
pub struct Hover {
    pub rect: Rect,
    pub name: String,
    pub is_window: bool,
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
}

/// The corners of an area and of a window.
pub const AREA_RADIUS: f64 = 10.0;
pub const WINDOW_RADIUS: f64 = 12.0;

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
        !self.annotations.is_empty()
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.hover = None;
        self.picked = false;
        self.picked_frame = None;
        self.annotations.clear();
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
            Some((rect, name)) => Hover { rect, name, is_window: true },
            None => Hover { rect: self.bounds, name: "Whole screen".into(), is_window: false },
        };
        if self.hover.as_ref() == Some(&next) {
            return false;
        }
        // Coming from another screen everything is dark: the edge starts at the sides of this one.
        if self.hover.is_none() {
            self.shown = SpringRect::new(self.bounds, 0.0);
        }
        self.glide(next.rect, if next.is_window { WINDOW_RADIUS } else { 0.0 }, 0.32, 0.78, 0.0);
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
        !self.picked || (self.shows_marks() && !self.annotations.is_empty())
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
            if s.contains(p) && self.can_move() {
                self.drag = Drag::Moving(p, s);
                return Down::Layout;
            }
            if self.shows_marks() && !self.annotations.is_empty() {
                return Down::Ignore; // keep the drawings: a stray click must not throw them away
            }
            self.before = Some(Before { selection: s, picked: self.picked, frame: self.picked_frame });
        }
        self.selection = None;
        self.hover = None;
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
            Key::Escape => Outcome::Back,
            Key::Return => Outcome::Go,
            _ if self.hands_off() => Outcome::Ignored,
            Key::Tab => Outcome::Kind(if shift { -1 } else { 1 }),
            Key::Left | Key::Right | Key::Up | Key::Down => self.nudge(key, shift),
            _ if self.selection.is_none() || !self.shows_marks() => Outcome::Ignored,
            Key::Ctrl('z') => self.undo_last(),
            Key::Ctrl('c') => Outcome::Go,
            Key::Ctrl(_) => Outcome::Ignored,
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

    pub fn undo_last(&mut self) -> Outcome {
        self.annotations.pop();
        Outcome::Layout
    }

    /// The window the selection came from when it was picked with a click and still matches that window exactly.
    pub fn picked_window(&self) -> Option<Rect> {
        let s = self.selection?;
        (self.picked && self.picked_frame == Some(s)).then_some(s)
    }

    /// The selection with its drawings, at full pixel size.
    pub fn export(&self) -> Option<RgbaImage> {
        let s = self.selection?;
        export::render(&self.picture, &s, self.scale, &self.annotations)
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
            (None, Some(h)) if !self.is_selecting() => h.name.clone(),
            _ => String::new(),
        };
        (name, size_text(&r))
    }

    /// The hint at the bottom while nothing is selected: what a drag and a click do.
    pub fn hint(&self) -> [String; 3] {
        let target = if self.hover.as_ref().is_some_and(|h| h.is_window) { "this window" } else { "the whole screen" };
        let (drag, click) = if self.quick { ("capture", "capture") } else { ("select", "take") };
        [format!("Drag to {drag} an area"), format!("Click to {click} {target}"), "Esc to cancel".to_string()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inks() -> ToolInks {
        ToolInks::new(&std::collections::BTreeMap::new(), &[], Palette::INDIGO)
    }

    fn canvas() -> Canvas {
        let picture = Arc::new(RgbaImage::from_pixel(2000, 1200, image::Rgba([10, 20, 30, 255])));
        Canvas::new(Rect::new(0.0, 0.0, 1000.0, 600.0), picture, 2.0, inks())
    }

    fn drag(c: &mut Canvas, a: Point, b: Point) -> Outcome {
        c.mouse_down(a);
        c.mouse_dragged(b);
        c.mouse_up(b, None)
    }

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_drag_selects_and_a_click_takes_the_window_or_screen() {
        let mut c = canvas();
        assert_eq!(c.mouse_down(p(100.0, 100.0)), Down::BeganSelection);
        c.mouse_dragged(p(300.0, 250.0));
        assert_eq!(c.mouse_up(p(300.0, 250.0), None), Outcome::Layout);
        assert_eq!(c.selection, Some(Rect::new(100.0, 100.0, 200.0, 150.0)));
        assert_eq!(c.picked_window(), None);

        let mut c = canvas();
        let window = Rect::new(50.0, 40.0, 400.0, 300.0);
        c.mouse_down(p(60.0, 60.0));
        c.mouse_up(p(60.0, 60.0), Some(window));
        assert_eq!(c.selection, Some(window));
        assert_eq!(c.picked_window(), Some(window));
        assert_eq!(c.cursor(p(100.0, 100.0)), "crosshair", "a picked window draws a new selection, not a move");

        let mut c = canvas();
        c.mouse_down(p(800.0, 500.0));
        c.mouse_up(p(800.0, 500.0), Some(window));
        assert_eq!(c.selection, Some(c.bounds), "no window there: the whole screen");
    }

    #[test]
    fn quick_mode_takes_the_picture_on_release() {
        let mut c = canvas();
        c.quick = true;
        assert_eq!(drag(&mut c, p(10.0, 10.0), p(200.0, 200.0)), Outcome::Go);
    }

    #[test]
    fn the_edge_follows_the_mouse_and_glides_to_what_is_under_it() {
        let mut c = canvas();
        assert!(c.hover(None), "the whole screen");
        assert_eq!(c.tag(), ("Whole screen".into(), "1000 × 600".into()));
        assert!(!c.hover(None), "nothing new");
        let window = Rect::new(50.0, 40.0, 400.0, 300.0);
        assert!(c.hover(Some((window, "Files".into()))));
        assert_eq!((c.shown.rect(), c.shown.target()), (c.bounds, window), "on its way");
        assert_eq!(c.hint()[1], "Click to take this window");
        assert!(c.leave() && c.hover.is_none(), "the pointer is on another screen");
        c.mouse_down(p(100.0, 100.0));
        c.mouse_dragged(p(300.0, 250.0));
        assert_eq!(c.shown.rect(), Rect::new(100.0, 100.0, 200.0, 150.0), "no spring under the mouse");
        assert_eq!(c.tag(), (String::new(), "200 × 150".into()));
    }

    #[test]
    fn a_click_beside_a_recording_keeps_its_area_and_a_drag_makes_a_new_one() {
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
        c.mode = Mode::Screencast;
        let area = c.selection;
        assert_eq!(drag(&mut c, p(800.0, 500.0), p(800.0, 500.0)), Outcome::Layout);
        assert_eq!(c.selection, area);
        drag(&mut c, p(700.0, 100.0), p(900.0, 300.0));
        assert_eq!(c.selection, Some(Rect::new(700.0, 100.0, 200.0, 200.0)));
        c.mode = Mode::Capture;
        drag(&mut c, p(20.0, 500.0), p(20.0, 500.0));
        assert_eq!(c.selection, Some(c.bounds), "for a picture a click takes what is there");
    }

    #[test]
    fn a_page_goes_to_its_window_and_marks_only_belong_to_a_picture() {
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
        c.key(Key::Char('n'), false);
        c.mouse_down(p(200.0, 200.0));
        c.mouse_up(p(200.0, 200.0), None);
        assert!(c.shows_marks() && c.can_undo());
        c.mode = Mode::FullPage;
        c.place(Rect::new(50.0, 40.0, 600.0, 500.0), true);
        assert_eq!(c.tag().0, "Full page");
        assert_eq!(c.picked_window(), c.selection);
        assert_eq!(c.cursor(p(300.0, 300.0)), "crosshair", "a picked window does not move, and the number tool rests");
        assert_eq!(c.key(Key::Char('a'), false), Outcome::Ignored);
        assert_eq!(c.annotations.len(), 1, "it is there again for the next picture");
    }

    #[test]
    fn move_resize_and_nudge_stay_on_screen() {
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
        drag(&mut c, p(150.0, 150.0), p(1500.0, 150.0));
        assert_eq!(c.selection, Some(Rect::new(800.0, 100.0, 200.0, 100.0)));
        drag(&mut c, p(800.0, 100.0), p(998.0, 199.0));
        assert_eq!(c.selection, Some(Rect::new(998.0, 199.0, 2.0, 20.0)), "too small grows back, inside the screen");
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
        c.key(Key::Right, true);
        c.key(Key::Up, false);
        assert_eq!(c.selection, Some(Rect::new(110.0, 99.0, 200.0, 100.0)));
    }

    #[test]
    fn drawing_tools_marks_undo_and_keys() {
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
        assert_eq!(c.key(Key::Char('r'), false), Outcome::Layout);
        assert_eq!(c.tool, Some(Tool::Rectangle));
        drag(&mut c, p(150.0, 150.0), p(250.0, 250.0));
        assert_eq!(c.annotations.len(), 1);
        drag(&mut c, p(150.0, 150.0), p(151.0, 151.0));
        assert_eq!(c.annotations.len(), 1, "a stray click leaves no mark");
        c.key(Key::Char('n'), false);
        assert_eq!(c.mouse_down(p(200.0, 200.0)), Down::Redraw);
        c.mouse_up(p(200.0, 200.0), None);
        c.mouse_down(p(220.0, 200.0));
        c.mouse_up(p(220.0, 200.0), None);
        assert_eq!(c.annotations.iter().map(|a| a.number).collect::<Vec<_>>(), [0, 1, 2]);
        c.key(Key::Char('3'), false);
        assert_eq!(c.inks.get(Tool::Highlight), Palette::YELLOW);
        c.key(Key::Ctrl('z'), false);
        assert_eq!(c.annotations.len(), 2);
        c.key(Key::Char('t'), false);
        assert_eq!(c.mouse_down(p(300.0, 300.0)), Down::BeginText(p(300.0, 300.0)));
        c.commit_text(p(300.0, 300.0), "  ");
        c.commit_text(p(300.0, 300.0), "Here");
        assert_eq!(c.annotations.len(), 3);
        assert_eq!(c.mouse_down(p(900.0, 550.0)), Down::Ignore, "a stray click keeps the drawings");
    }

    #[test]
    fn marks_have_the_colour_of_their_tool_and_blur_is_pixelated() {
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
        c.key(Key::Char('h'), false);
        drag(&mut c, p(150.0, 150.0), p(250.0, 250.0));
        assert_eq!(c.annotations[0].color, Palette::YELLOW, "the marker starts yellow");
        c.recolor(Tool::Highlight, Palette::PINK, inks().setting(Palette::PINK, Tool::Highlight));
        assert_eq!(c.annotations[0].color, Palette::PINK, "the newest mark follows its colour");
        c.key(Key::Char('o'), false);
        drag(&mut c, p(150.0, 150.0), p(600.0, 250.0));
        let patch = c.annotations[1].image.as_ref().expect("patch");
        assert_eq!(c.annotations[1].rect(), Some(Rect::new(150.0, 150.0, 350.0, 100.0)), "cut to the selection");
        assert_eq!((patch.width(), patch.height()), (700, 200));
    }

    #[test]
    fn keys_take_leave_and_change_the_kind() {
        let mut c = canvas();
        assert_eq!(c.key(Key::Escape, false), Outcome::Back);
        assert_eq!(c.key(Key::Ctrl('c'), false), Outcome::Ignored, "nothing to copy yet");
        drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
        assert_eq!(c.key(Key::Return, false), Outcome::Go);
        assert_eq!(c.key(Key::Ctrl('c'), false), Outcome::Go);
        assert_eq!((c.key(Key::Tab, false), c.key(Key::Tab, true)), (Outcome::Kind(1), Outcome::Kind(-1)));
        c.counting = true;
        assert_eq!((c.key(Key::Tab, false), c.key(Key::Left, false)), (Outcome::Ignored, Outcome::Ignored));
        assert_eq!((c.key(Key::Return, false), c.key(Key::Escape, false)), (Outcome::Go, Outcome::Back));
        assert_eq!(c.mouse_down(p(150.0, 150.0)), Down::Ignore);
        assert_eq!(c.cursor(p(150.0, 150.0)), "default");
    }

    #[test]
    fn export_crops_at_full_pixels() {
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
        let img = c.export().expect("picture");
        assert_eq!((img.width(), img.height()), (400, 200));
    }

    #[test]
    fn texts_match_the_mac() {
        assert_eq!(size_text(&Rect::new(0.0, 0.0, 524.4, 274.6)), "524 × 275");
        let mut c = canvas();
        assert_eq!(c.hint()[0], "Drag to select an area");
        c.quick = true;
        assert_eq!(c.hint()[..2], ["Drag to capture an area", "Click to capture the whole screen"]);
    }
}
