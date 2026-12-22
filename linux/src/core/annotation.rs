//! Mirrors CapioCore/Annotation.swift. OWNER: capture agent (B).
//! The tools, the five colours and one mark on a capture. The drawing itself (Swift's `AnnotationRenderer`) is in
//! `capture/render.rs`, because it needs cairo and pango; the shapes and rules live here.
use crate::core::geometry::{Point, Rect};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Arrow,
    Rectangle,
    Pen,
    Text,
    Highlight,
    Number,
    Obfuscate,
}

impl Tool {
    pub const ALL: [Tool; 7] =
        [Tool::Arrow, Tool::Rectangle, Tool::Pen, Tool::Text, Tool::Highlight, Tool::Number, Tool::Obfuscate];

    /// The name in Settings, the same as on the Mac.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Arrow => "arrow",
            Tool::Rectangle => "rectangle",
            Tool::Pen => "pen",
            Tool::Text => "text",
            Tool::Highlight => "highlight",
            Tool::Number => "number",
            Tool::Obfuscate => "obfuscate",
        }
    }

    /// Single letter shortcut, as in the tool tip.
    pub fn key(self) -> char {
        match self {
            Tool::Arrow => 'a',
            Tool::Rectangle => 'r',
            Tool::Pen => 'p',
            Tool::Text => 't',
            Tool::Highlight => 'h',
            Tool::Number => 'n',
            Tool::Obfuscate => 'b',
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Tool::Arrow => "Arrow",
            Tool::Rectangle => "Rectangle",
            Tool::Pen => "Pen",
            Tool::Text => "Text",
            Tool::Highlight => "Highlight",
            Tool::Number => "Number",
            Tool::Obfuscate => "Blur",
        }
    }

    pub fn for_key(k: &str) -> Option<Tool> {
        let mut chars = k.chars();
        let c = chars.next()?.to_ascii_lowercase();
        if chars.next().is_some() {
            return None;
        }
        // O is what blur was called before 1.0 (obfuscate); it keeps working.
        if c == 'o' { Some(Tool::Obfuscate) } else { Tool::ALL.into_iter().find(|t| t.key() == c) }
    }
}

/// A colour, 0 to 1 per channel, sRGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub const fn new(r: f64, g: f64, b: f64, a: f64) -> Rgba {
        Rgba { r, g, b, a }
    }

    pub const fn hex(hex: u32) -> Rgba {
        Rgba {
            r: ((hex >> 16) & 0xFF) as f64 / 255.0,
            g: ((hex >> 8) & 0xFF) as f64 / 255.0,
            b: (hex & 0xFF) as f64 / 255.0,
            a: 1.0,
        }
    }

    pub const fn gray(white: f64, a: f64) -> Rgba {
        Rgba { r: white, g: white, b: white, a }
    }

    pub fn with_alpha(self, a: f64) -> Rgba {
        Rgba { a, ..self }
    }

    /// Perceived brightness, 0 to 1.
    pub fn luminance(&self) -> f64 {
        0.299 * self.r + 0.587 * self.g + 0.114 * self.b
    }

    /// So light that white next to it can not be read: such a mark gets dark around it.
    pub fn is_pale(&self) -> bool {
        self.luminance() > 0.647
    }
}

pub struct Palette;

impl Palette {
    pub const INDIGO: Rgba = Rgba::hex(0x5B5CF0);
    pub const RED: Rgba = Rgba::hex(0xF2364A);
    pub const YELLOW: Rgba = Rgba::hex(0xFFD23F);
    pub const GREEN: Rgba = Rgba::hex(0x22C993);
    pub const PINK: Rgba = Rgba::hex(0xFF3D8B);
    pub const ALL: [(&'static str, Rgba); 5] = [
        ("Indigo", Self::INDIGO),
        ("Red", Self::RED),
        ("Yellow", Self::YELLOW),
        ("Green", Self::GREEN),
        ("Pink", Self::PINK),
    ];
    pub const OUTLINE: Rgba = Rgba::hex(0x17181B);

    /// The colour to start with, from Settings (an index into the five); a stale index is indigo.
    pub fn stored(index: usize) -> Rgba {
        Self::ALL.get(index).map(|(_, c)| *c).unwrap_or(Self::INDIGO)
    }
}

/// One mark on a capture, in view points (top left origin).
#[derive(Clone, Debug)]
pub struct Annotation {
    pub tool: Tool,
    pub color: Rgba,
    /// arrow, rectangle, highlight, obfuscate: start and end. pen: the stroke. text, number: the anchor.
    pub points: Vec<Point>,
    pub text: String,
    pub number: u32,
    /// obfuscate: the pixelated patch that covers `rect`.
    pub image: Option<Arc<image::RgbaImage>>,
}

impl Annotation {
    pub fn new(tool: Tool, color: Rgba, points: Vec<Point>) -> Annotation {
        Annotation { tool, color, points, text: String::new(), number: 0, image: None }
    }

    pub fn text(color: Rgba, anchor: Point, text: &str) -> Annotation {
        Annotation { text: text.to_string(), ..Annotation::new(Tool::Text, color, vec![anchor]) }
    }

    pub fn number(color: Rgba, center: Point, number: u32) -> Annotation {
        Annotation { number, ..Annotation::new(Tool::Number, color, vec![center]) }
    }

    pub fn with_points(&self, points: Vec<Point>) -> Annotation {
        Annotation { points, ..self.clone() }
    }

    /// The rect between the first and the last point.
    pub fn rect(&self) -> Option<Rect> {
        let (a, b) = (self.points.first()?, self.points.last()?);
        Some(Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs()))
    }

    /// A stray click with a drag tool should not leave a dot behind.
    pub fn is_meaningful(&self) -> bool {
        match self.tool {
            Tool::Text => !self.text.trim().is_empty(),
            Tool::Number => !self.points.is_empty(),
            Tool::Pen => self.points.len() > 1,
            Tool::Arrow => match (self.points.first(), self.points.last()) {
                (Some(a), Some(b)) => (b.x - a.x).hypot(b.y - a.y) >= 8.0,
                _ => false,
            },
            Tool::Rectangle | Tool::Highlight | Tool::Obfuscate => {
                self.rect().is_some_and(|r| r.w >= 3.0 && r.h >= 3.0)
            }
        }
    }
}

/// Sizes the drawing uses, the same on screen and in the exported picture.
pub const LINE_WIDTH: f64 = 5.0;
/// The white around a line, seen as half of what is left on both sides.
pub const EDGE_WIDTH: f64 = 10.0;
pub const TEXT_SIZE: f64 = 20.0;
pub const NUMBER_RADIUS: f64 = 15.0;
/// Around the words of a text mark.
pub const TAG_PADDING: f64 = 11.0;
pub const TAG_HEIGHT: f64 = 32.0;
pub const TAG_RADIUS: f64 = 12.0;

/// The open head of an arrow from `p` to `q`: one wing, the point, the other wing. The shaft runs from `p` to `q`.
pub fn arrow_head(p: Point, q: Point) -> [Point; 3] {
    let (length, angle) = ((q.x - p.x).hypot(q.y - p.y), (q.y - p.y).atan2(q.x - p.x));
    let head = (8.0 + length * 0.14).min(24.0);
    let wing = |turn: f64| Point::new(q.x - (angle + turn).cos() * head, q.y - (angle + turn).sin() * head);
    [wing(0.56), q, wing(-0.56)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn letter_shortcuts() {
        assert_eq!(Tool::for_key("O"), Some(Tool::Obfuscate));
        assert_eq!(Tool::for_key("b"), Some(Tool::Obfuscate));
        assert_eq!(Tool::for_key("x"), None);
        assert_eq!(Tool::for_key("ar"), None);
        assert_eq!(Tool::ALL.map(Tool::key).iter().collect::<String>(), "arpthnb");
    }

    #[test]
    fn stray_clicks_leave_nothing() {
        let c = Palette::INDIGO;
        assert!(!Annotation::new(Tool::Arrow, c, vec![p(0.0, 0.0), p(3.0, 3.0)]).is_meaningful());
        assert!(Annotation::new(Tool::Arrow, c, vec![p(0.0, 0.0), p(30.0, 0.0)]).is_meaningful());
        assert!(!Annotation::text(c, p(0.0, 0.0), "  ").is_meaningful());
        assert!(!Annotation::new(Tool::Pen, c, vec![p(1.0, 1.0)]).is_meaningful());
        assert!(!Annotation::new(Tool::Rectangle, c, vec![p(0.0, 0.0), p(2.0, 40.0)]).is_meaningful());
        assert!(Annotation::number(c, p(5.0, 5.0), 1).is_meaningful());
    }

    #[test]
    fn arrow_ends_at_the_target_with_a_wide_open_head() {
        let [a, tip, b] = arrow_head(p(10.0, 10.0), p(110.0, 10.0));
        assert_eq!(tip, p(110.0, 10.0));
        assert!(a.x < 95.0 && b.x < 95.0 && (a.y - b.y).abs() > 20.0 && (a.y + b.y - 20.0).abs() < 1e-9);
        let short = arrow_head(p(0.0, 0.0), p(20.0, 0.0));
        assert!(short[0].x > 5.0, "a short arrow keeps a shaft");
    }

    #[test]
    fn pale_colours_get_dark_around_them() {
        assert!(!Palette::INDIGO.is_pale() && !Palette::RED.is_pale() && !Palette::GREEN.is_pale() && !Palette::PINK.is_pale());
        assert!(Palette::YELLOW.is_pale() && Rgba::hex(0xFFFFFF).is_pale());
        assert_eq!(Palette::stored(9), Palette::INDIGO);
    }

    #[test]
    fn rect_is_normalised() {
        let a = Annotation::new(Tool::Rectangle, Palette::RED, vec![p(50.0, 40.0), p(10.0, 10.0)]);
        assert_eq!(a.rect(), Some(Rect::new(10.0, 10.0, 40.0, 30.0)));
    }
}
