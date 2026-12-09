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

    /// Single letter shortcut, as in the tool menu.
    pub fn key(self) -> char {
        match self {
            Tool::Arrow => 'a',
            Tool::Rectangle => 'r',
            Tool::Pen => 'p',
            Tool::Text => 't',
            Tool::Highlight => 'h',
            Tool::Number => 'n',
            Tool::Obfuscate => 'o',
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
            Tool::Obfuscate => "Obfuscate",
        }
    }

    pub fn for_key(k: &str) -> Option<Tool> {
        let mut chars = k.chars();
        let c = chars.next()?.to_ascii_lowercase();
        if chars.next().is_some() {
            return None;
        }
        Tool::ALL.into_iter().find(|t| t.key() == c)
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
pub const LINE_WIDTH: f64 = 4.0;
pub const TEXT_SIZE: f64 = 22.0;
pub const NUMBER_RADIUS: f64 = 13.0;

/// A tapered arrow pointing from `p` to `q`: thin tail, solid head. The outline, closed.
pub fn arrow_outline(p: Point, q: Point) -> Vec<Point> {
    let length = (q.x - p.x).hypot(q.y - p.y).max(1.0);
    let head = (length * 0.4).max(12.0).min(26.0);
    let half = head * 0.52;
    let neck = 4.0;
    let shape = [
        (0.0, -1.5),
        (length - head + 3.0, -neck),
        (length - head, -half),
        (length, 0.0),
        (length - head, half),
        (length - head + 3.0, neck),
        (0.0, 1.5),
    ];
    let angle = (q.y - p.y).atan2(q.x - p.x);
    let (sin, cos) = angle.sin_cos();
    shape.iter().map(|(x, y)| Point::new(p.x + x * cos - y * sin, p.y + x * sin + y * cos)).collect()
}

#[cfg(test)]
/// Whether `p` lies inside a closed outline (non zero winding, like CGPath.contains).
pub fn outline_contains(outline: &[Point], p: Point) -> bool {
    let mut winding = 0i32;
    for (i, a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
        if a.y <= p.y && b.y > p.y && side > 0.0 {
            winding += 1;
        } else if a.y > p.y && b.y <= p.y && side < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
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
        assert_eq!(Tool::for_key("x"), None);
        assert_eq!(Tool::for_key("ar"), None);
        assert_eq!(Tool::ALL.map(Tool::key).iter().collect::<String>(), "arpthno");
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
    fn arrow_tip_ends_at_the_target_with_a_wide_head() {
        let arrow = arrow_outline(p(10.0, 10.0), p(110.0, 10.0));
        assert!(outline_contains(&arrow, p(108.0, 10.0)) && !outline_contains(&arrow, p(115.0, 10.0)));
        assert!(outline_contains(&arrow, p(90.0, 16.0)) && !outline_contains(&arrow, p(50.0, 18.0)));
    }

    #[test]
    fn text_halo_is_light_under_dark_colours() {
        assert!(Palette::INDIGO.luminance() < 0.5 && Palette::RED.luminance() < 0.5);
        assert!(Palette::YELLOW.luminance() > 0.5 && Palette::GREEN.luminance() > 0.5);
        assert_eq!(Palette::stored(9), Palette::INDIGO);
    }

    #[test]
    fn rect_is_normalised() {
        let a = Annotation::new(Tool::Rectangle, Palette::RED, vec![p(50.0, 40.0), p(10.0, 10.0)]);
        assert_eq!(a.rect(), Some(Rect::new(10.0, 10.0, 40.0, 30.0)));
    }
}
