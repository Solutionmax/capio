//! Mirrors `CanvasView` in Capio/Overlay.swift without the window: selection, drawing and keys, in view points
//! with a top left origin, same as the frozen picture. The overlay feeds it mouse and keys and acts on the result.
use super::export;
use crate::core::annotation::{Annotation, Palette, Rgba, Tool};
use crate::core::geometry::{Handle, Point, Rect, SelectionMath};
use image::RgbaImage;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayAction {
    Cancel,
    Capture,
    Pin,
    Screencast,
    Gif,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    None,
    Selecting(Point),
    Moving(Point, Rect),
    Resizing(Handle),
    Drawing,
}

/// Selecting as always; ready: the ready bar is up and the area can still move and change size;
/// countdown: hands off until the recording starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Selecting,
    Ready,
    Countdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKey {
    Start,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Return,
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Ignored,
    Layout,
    Finish(OverlayAction),
    Stage(StageKey),
}

pub struct Canvas {
    pub bounds: Rect,
    picture: Arc<RgbaImage>,
    scale: f64,
    pub stage: Stage,
    /// Another screen holds the ready step: this one only dims and ignores the mouse.
    pub locked: bool,
    /// Quick screenshot: letting go of the mouse takes the picture, no buttons.
    pub quick: bool,
    /// What Return does.
    pub primary: OverlayAction,
    pub selection: Option<Rect>,
    pub tool: Option<Tool>,
    pub annotations: Vec<Annotation>,
    pub color: Rgba,
    pub current: Option<Annotation>,
    pub drag: Drag,
    pub hover_window: Option<Rect>,
    /// The selection came from a click (a window or the whole screen), not from a drag. Dragging in it draws a new
    /// selection instead of moving it: a picked screen fills everything, so there would be no place left to start one.
    picked: bool,
    /// The window a click picked, cut to the screen; None when the click took the whole screen.
    picked_frame: Option<Rect>,
}

impl Canvas {
    pub fn new(bounds: Rect, picture: Arc<RgbaImage>, scale: f64, color: Rgba) -> Canvas {
        Canvas {
            bounds,
            picture,
            scale,
            stage: Stage::Selecting,
            locked: false,
            quick: false,
            primary: OverlayAction::Capture,
            selection: None,
            tool: None,
            annotations: Vec::new(),
            color,
            current: None,
            drag: Drag::None,
            hover_window: None,
            picked: false,
            picked_frame: None,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag != Drag::None
    }

    pub fn can_undo(&self) -> bool {
        !self.annotations.is_empty()
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.picked = false;
        self.picked_frame = None;
        self.annotations.clear();
        self.tool = None;
    }

    /// Into or out of the ready step. Drawings stay, but are hidden: they are not part of a video.
    pub fn set_stage(&mut self, next: Stage) {
        self.stage = next;
        if next != Stage::Selecting {
            self.tool = None;
        }
    }

    /// The window frame under the mouse, while nothing is selected yet. True when the highlight changed.
    pub fn hover(&mut self, frame: Option<Rect>) -> bool {
        if self.selection.is_some() || self.locked || self.stage == Stage::Countdown || frame == self.hover_window {
            return false;
        }
        self.hover_window = frame;
        true
    }

    /// The CSS cursor name for the mouse at `p`.
    pub fn cursor(&self, p: Point) -> &'static str {
        if self.locked || self.stage == Stage::Countdown {
            return "default";
        }
        let Some(s) = self.selection else { return "crosshair" };
        if let Drag::Moving(..) = self.drag {
            return "grabbing";
        }
        if self.tool.is_some() && s.contains(p) {
            return if self.tool == Some(Tool::Text) { "text" } else { "crosshair" };
        }
        if let Some(h) = SelectionMath::handle(p, &s) {
            return h.cursor();
        }
        if self.stage == Stage::Ready {
            return if s.contains(p) { "grab" } else { "default" };
        }
        if s.contains(p) && !(self.picked && self.annotations.is_empty()) { "grab" } else { "crosshair" }
    }

    pub fn mouse_down(&mut self, p: Point) -> Down {
        if self.locked || self.stage == Stage::Countdown {
            return Down::Ignore;
        }
        if self.stage == Stage::Ready {
            // Move or resize only: the area stays, a click beside it does nothing.
            let Some(s) = self.selection else { return Down::Ignore };
            if let Some(h) = SelectionMath::handle(p, &s) {
                self.picked = false;
                self.drag = Drag::Resizing(h);
                return Down::Layout;
            }
            if s.contains(p) {
                self.drag = Drag::Moving(p, s);
                return Down::Layout;
            }
            return Down::Ignore;
        }
        if let (Some(s), Some(tool)) = (self.selection, self.tool) {
            if s.contains(p) && SelectionMath::handle(p, &s).is_none() {
                return self.start_mark(tool, p);
            }
        }
        if let Some(s) = self.selection {
            if let Some(h) = SelectionMath::handle(p, &s) {
                self.picked = false;
                self.drag = Drag::Resizing(h);
                return Down::Layout;
            }
            if s.contains(p) && !(self.picked && self.annotations.is_empty()) {
                self.drag = Drag::Moving(p, s);
                return Down::Layout;
            }
            if !self.annotations.is_empty() {
                return Down::Ignore; // keep the drawings: a stray click must not throw them away
            }
        }
        self.selection = None;
        self.hover_window = None;
        self.drag = Drag::Selecting(p);
        Down::BeganSelection
    }

    pub fn mouse_dragged(&mut self, p: Point) -> bool {
        match self.drag {
            Drag::Selecting(start) => self.selection = Some(SelectionMath::rect(start, p, &self.bounds)),
            Drag::Moving(start, original) => {
                self.selection = Some(SelectionMath::move_by(&original, p.x - start.x, p.y - start.y, &self.bounds));
            }
            Drag::Resizing(h) => {
                self.selection = self.selection.map(|s| SelectionMath::resize(&s, h, p, &self.bounds));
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
        let just_selected = matches!(self.drag, Drag::Selecting(_));
        match self.drag {
            Drag::Selecting(_) => match self.selection {
                Some(s) if s.w >= SelectionMath::MIN_SIZE && s.h >= SelectionMath::MIN_SIZE => self.picked = false,
                _ => {
                    let windows: Vec<Rect> = window_at.into_iter().collect();
                    let pick = SelectionMath::pick(&windows, p, &self.bounds);
                    self.picked_frame = windows.iter().find(|w| w.contains(p)).map(|w| w.intersection(&self.bounds));
                    self.selection = Some(pick);
                    self.picked = true;
                }
            },
            Drag::Resizing(_) => {
                if let Some(s) = self.selection.filter(|s| s.w < SelectionMath::MIN_SIZE || s.h < SelectionMath::MIN_SIZE) {
                    self.selection = Some(Rect::new(s.x, s.y, s.w.max(20.0), s.h.max(20.0)).intersection(&self.bounds));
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
        self.drag = Drag::None;
        if self.quick && just_selected && self.selection.is_some() {
            return Outcome::Finish(OverlayAction::Capture);
        }
        Outcome::Layout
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
                self.annotations.push(Annotation::number(self.color, p, next));
                Down::Redraw
            }
            Tool::Text => Down::BeginText(p),
            Tool::Highlight => {
                let color = if self.color == Palette::INDIGO { Palette::YELLOW } else { self.color };
                self.current = Some(Annotation::new(tool, color, vec![p, p]));
                self.drag = Drag::Drawing;
                Down::Redraw
            }
            _ => {
                self.current = Some(Annotation::new(tool, self.color, vec![p, p]));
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
        let a = Annotation::text(self.color, anchor, text);
        if a.is_meaningful() {
            self.annotations.push(a);
        }
    }

    pub fn key(&mut self, key: Key, shift: bool) -> Outcome {
        if self.stage != Stage::Selecting || self.locked {
            return match key {
                Key::Escape => Outcome::Stage(StageKey::Back),
                Key::Return => Outcome::Stage(StageKey::Start),
                Key::Left | Key::Right | Key::Up | Key::Down if self.stage == Stage::Ready => self.nudge(key, shift),
                _ => Outcome::Ignored,
            };
        }
        match key {
            Key::Escape => Outcome::Finish(OverlayAction::Cancel),
            Key::Return if self.selection.is_some() => Outcome::Finish(self.primary),
            Key::Return => Outcome::Ignored,
            Key::Left | Key::Right | Key::Up | Key::Down => self.nudge(key, shift),
            Key::Ctrl('z') => self.undo_last(),
            Key::Ctrl('c') if self.selection.is_some() => Outcome::Finish(OverlayAction::Capture),
            Key::Ctrl(_) => Outcome::Ignored,
            Key::Char(_) if self.selection.is_none() => Outcome::Ignored,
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

    fn nudge(&mut self, key: Key, shift: bool) -> Outcome {
        let Some(s) = self.selection else { return Outcome::Ignored };
        let step = if shift { 10.0 } else { 1.0 };
        let (dx, dy) = match key {
            Key::Left => (-step, 0.0),
            Key::Right => (step, 0.0),
            Key::Down => (0.0, step),
            _ => (0.0, -step),
        };
        self.selection = Some(SelectionMath::move_by(&s, dx, dy, &self.bounds));
        self.picked = false;
        Outcome::Layout
    }

    /// From the tool strip: a second click on the active tool goes back to moving the selection.
    pub fn pick_tool(&mut self, t: Tool) -> Outcome {
        self.tool = if self.tool == Some(t) { None } else { Some(t) };
        Outcome::Layout
    }

    pub fn pick_color(&mut self, c: Rgba) -> Outcome {
        self.color = c;
        Outcome::Layout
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

/// The start hint at the bottom: what a drag and a click do.
pub fn hint_parts(quick: bool, over_window: bool) -> [String; 3] {
    let target = if over_window { "this window" } else { "the whole screen" };
    let (drag, click) = if quick {
        ("Drag to capture an area".to_string(), format!("Click to capture {target}"))
    } else {
        ("Drag to select an area".to_string(), format!("Click to take {target}"))
    };
    [drag, click, "Esc to cancel".to_string()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Canvas {
        let picture = Arc::new(RgbaImage::from_pixel(2000, 1200, image::Rgba([10, 20, 30, 255])));
        Canvas::new(Rect::new(0.0, 0.0, 1000.0, 600.0), picture, 2.0, Palette::INDIGO)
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
        assert_eq!(drag(&mut c, p(10.0, 10.0), p(200.0, 200.0)), Outcome::Finish(OverlayAction::Capture));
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
        assert_eq!(c.color, Palette::YELLOW);
        c.key(Key::Ctrl('z'), false);
        assert_eq!(c.annotations.len(), 2);
        c.pick_tool(Tool::Number);
        assert_eq!(c.tool, None, "a second click on the active tool turns it off");
        c.key(Key::Char('t'), false);
        assert_eq!(c.mouse_down(p(300.0, 300.0)), Down::BeginText(p(300.0, 300.0)));
        c.commit_text(p(300.0, 300.0), "  ");
        c.commit_text(p(300.0, 300.0), "Here");
        assert_eq!(c.annotations.len(), 3);
        assert_eq!(c.mouse_down(p(900.0, 550.0)), Down::Ignore, "a stray click keeps the drawings");
    }

    #[test]
    fn highlight_on_indigo_is_yellow_and_obfuscate_is_pixelated() {
        let mut c = canvas();
        drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
        c.key(Key::Char('h'), false);
        drag(&mut c, p(150.0, 150.0), p(250.0, 250.0));
        assert_eq!(c.annotations[0].color, Palette::YELLOW);
        c.key(Key::Char('o'), false);
        drag(&mut c, p(150.0, 150.0), p(600.0, 250.0));
        let patch = c.annotations[1].image.as_ref().expect("patch");
        assert_eq!(c.annotations[1].rect(), Some(Rect::new(150.0, 150.0, 350.0, 100.0)), "cut to the selection");
        assert_eq!((patch.width(), patch.height()), (700, 200));
    }

    #[test]
    fn keys_follow_the_stage() {
        let mut c = canvas();
        assert_eq!(c.key(Key::Return, false), Outcome::Ignored);
        assert_eq!(c.key(Key::Escape, false), Outcome::Finish(OverlayAction::Cancel));
        drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
        c.primary = OverlayAction::Gif;
        assert_eq!(c.key(Key::Return, false), Outcome::Finish(OverlayAction::Gif));
        assert_eq!(c.key(Key::Ctrl('c'), false), Outcome::Finish(OverlayAction::Capture));
        c.set_stage(Stage::Ready);
        assert_eq!(c.key(Key::Return, false), Outcome::Stage(StageKey::Start));
        assert_eq!(c.key(Key::Escape, false), Outcome::Stage(StageKey::Back));
        assert_eq!(c.mouse_down(p(900.0, 500.0)), Down::Ignore, "beside the area does nothing while ready");
        c.set_stage(Stage::Countdown);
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
        assert_eq!(hint_parts(false, true)[1], "Click to take this window");
        assert_eq!(hint_parts(true, false)[0], "Drag to capture an area");
        assert_eq!(hint_parts(true, false)[1], "Click to capture the whole screen");
    }
}
