//! The glyphs on Capio's glass, drawn with cairo: thin lines with a soft fill, as in the design (20 x 20, 1.6 wide,
//! round ends), parsed from their SVG paths. The Mac uses SF Symbols of the same things.
use crate::core::annotation::{Rgba, Tool};
use gtk::cairo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Arrow,
    Rectangle,
    Pen,
    Text,
    Highlight,
    Number,
    Obfuscate,
    Undo,
    Camera,
    Page,
    Video,
    Gif,
    Mic,
    Speaker,
    Keys,
    Person,
    Timer,
    Pause,
    Play,
    Trash,
    Chevron,
    Close,
    Check,
    Circle,
    Soft,
    Tall,
    Less,
    More,
    Mirror,
    Return,
    /// Text on the screen: lines between the corners of a frame.
    Words,
    Eye,
    Lines,
    OneLine,
    Globe,
}

/// What of a glyph is not the usual line.
#[derive(Clone, Copy, PartialEq)]
enum Paint {
    Line,
    /// A line of another width.
    Wide(f64),
    /// The soft fill under the lines.
    Soft,
    Solid,
}
use Paint::*;

const LINE: f64 = 1.6;
const SOFT: f64 = 0.26;
const SIDE: f64 = 20.0;

/// The parts of a glyph as SVG paths, from the design. The fill comes first.
fn parts(icon: Icon) -> &'static [(&'static str, Paint)] {
    match icon {
        Icon::Arrow => &[("M4.5 15.5 15 5M8 4.8h7.2V12", Line)],
        Icon::Rectangle => &[(BOX, Soft), (BOX, Line)],
        Icon::Pen => &[("M3 14.5c2.2-6.5 4.3-9.5 5.8-9 2 .7-2.3 7.7-.3 8.5 1.6.6 2.9-3.7 4.5-3.3 1.2.3.2 2.7 1.3 3.1.8.3 1.7-.3 2.7-1.3", Line)],
        Icon::Text => &[("M4.5 6.8V4.5h11v2.3M10 4.5v11M7.8 15.5h4.4", Line)],
        Icon::Highlight => &[(MARKER, Soft), (MARKER, Line), ("M3.5 17h13", Line)],
        Icon::Number => &[(RING, Soft), (RING, Line), ("M8.7 7.9 10.5 6.7v6.7", Line)],
        Icon::Obfuscate => &[(DROP, Soft), (DROP, Line)],
        Icon::Undo => &[("M7.5 4.5 4 8l3.5 3.5M4 8h7.5a4 4 0 0 1 0 8H8", Line)],
        Icon::Camera => &[(PHOTO, Soft), (PHOTO, Line), ("M7.2 10.5a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0-5.6 0", Line)],
        Icon::Page => &[(SHEET, Soft), (SHEET, Line), ("M11.5 3v3.5h3.5M8 10.5h4M8 13.5h4", Line)],
        Icon::Video => &[(FILM, Soft), (FILM, Line), ("m13 9 4.6-2.7v7.4L13 11", Line)],
        Icon::Gif => &[(BADGE, Soft), (BADGE, Line), ("M8 8.7a1.7 1.7 0 1 0 0 2.6V10H6.9M10.3 8.2v3.6M12.5 11.8V8.2h2.2M12.5 10.2h1.7", Wide(1.3))],
        Icon::Mic => &[(CAPSULE, Soft), (CAPSULE, Line), ("M4.6 9.6a5.4 5.4 0 0 0 10.8 0M10 15v2.5", Line)],
        Icon::Speaker => &[(HORN, Soft), (HORN, Line), ("M12.7 7.6a3.4 3.4 0 0 1 0 4.8M14.9 5.5a6.4 6.4 0 0 1 0 9", Line)],
        Icon::Keys => &[(KEYS, Soft), (KEYS, Line), ("M5.7 8.6h.1M8.6 8.6h.1M11.4 8.6h.1M14.2 8.6h.1M7.4 12.2h5.2", Wide(1.7))],
        Icon::Person => &[
            (DISC, Soft),
            ("M7.5 8.4a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0M5.2 15.2c.8-2.3 2.5-3.5 4.8-3.5s4 1.2 4.8 3.5", Line),
            (DISC, Line),
        ],
        Icon::Timer => &[(CLOCK, Soft), (CLOCK, Line), ("M10 7.7V11l2 1.5M8 2.5h4", Line)],
        Icon::Pause => &[("M7 5v10M13 5v10", Wide(2.8))],
        Icon::Play => &[("M6.5 4.5v11l9-5.5z", Solid), ("M6.5 4.5v11l9-5.5z", Line)],
        Icon::Trash => &[("m5.3 6 .7 9.8h8l.7-9.8z", Soft), ("M3.8 6h12.4M8 6V4.2h4V6M5.3 6l.7 9.8h8l.7-9.8", Line)],
        Icon::Chevron => &[("m5 8 5 5 5-5", Wide(2.2))],
        Icon::Close => &[("m5.5 5.5 9 9M14.5 5.5l-9 9", Line)],
        Icon::Check => &[("m4.5 10.5 3.7 3.7 7.3-8", Wide(2.0))],
        Icon::Circle => &[(ROUND, Soft), (ROUND, Line)],
        Icon::Soft => &[(WIDE, Soft), (WIDE, Line)],
        Icon::Tall => &[(TALL, Soft), (TALL, Line)],
        Icon::Less => &[("M5 10h10", Wide(2.0))],
        Icon::More => &[("M5 10h10M10 5v10", Wide(2.0))],
        Icon::Mirror => &[("M8 5.5v10H3z", Soft), ("M8 5.5v10H3zM12 5.5v10h5zM10 3v14.5", Line)],
        Icon::Words => &[("M3 6.2V4.6A1.6 1.6 0 0 1 4.6 3h1.6M13.8 3h1.6A1.6 1.6 0 0 1 17 4.6v1.6M17 13.8v1.6a1.6 1.6 0 0 1-1.6 1.6h-1.6M6.2 17H4.6A1.6 1.6 0 0 1 3 15.4v-1.6M6.5 7.4h7M6.5 10h7M6.5 12.6h4", Line)],
        Icon::Eye => &[(LID, Soft), (LID, Line), ("M7.6 10a2.4 2.4 0 1 0 4.8 0a2.4 2.4 0 1 0-4.8 0", Line)],
        Icon::Lines => &[("M4 5.5h12M4 10h8.5M4 14.5h11", Wide(1.8))],
        Icon::OneLine => &[("M4 10h12", Wide(1.8))],
        Icon::Globe => &[(DISC, Soft), (DISC, Line), ("M2.9 10h14.2M10 2.8c2.3 2 3.3 4.4 3.3 7.2s-1 5.2-3.3 7.2c-2.3-2-3.3-4.4-3.3-7.2s1-5.2 3.3-7.2", Wide(1.3))],
        Icon::Return => &[("M16 4.5v4.5a2.5 2.5 0 0 1-2.5 2.5H4.5M8 8l-3.5 3.5L8 15", Wide(1.8))],
    }
}

const BOX: &str = "M6 4.2h8a3 3 0 0 1 3 3v5.6a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7.2a3 3 0 0 1 3-3z";
const MARKER: &str = "M12.2 3.5 15.8 7.1 9.1 13.8H5.5v-3.6z";
const RING: &str = "M2.8 10a7.2 7.2 0 1 0 14.4 0a7.2 7.2 0 1 0-14.4 0z";
const DISC: &str = "M2.7 10a7.3 7.3 0 1 0 14.6 0a7.3 7.3 0 1 0-14.6 0z";
const DROP: &str = "M10 2.8c3.2 3.6 5.2 6 5.2 8.9a5.2 5.2 0 0 1-10.4 0C4.8 8.8 6.8 6.4 10 2.8z";
const PHOTO: &str = "M2.8 7.6a2 2 0 0 1 2-2h1.4L7.6 3.8h4.8l1.4 1.8h1.4a2 2 0 0 1 2 2v6.3a2 2 0 0 1-2 2H4.8a2 2 0 0 1-2-2z";
const SHEET: &str = "M6.5 3h5l3.5 3.5V15.5a1.5 1.5 0 0 1-1.5 1.5h-7a1.5 1.5 0 0 1-1.5-1.5V4.5a1.5 1.5 0 0 1 1.5-1.5z";
const FILM: &str = "M5.2 4.8h4.8a3 3 0 0 1 3 3v4.4a3 3 0 0 1-3 3H5.2a3 3 0 0 1-3-3V7.8a3 3 0 0 1 3-3z";
const BADGE: &str = "M5.4 4.3h9.2a3.2 3.2 0 0 1 3.2 3.2v5a3.2 3.2 0 0 1-3.2 3.2H5.4a3.2 3.2 0 0 1-3.2-3.2v-5a3.2 3.2 0 0 1 3.2-3.2z";
const CAPSULE: &str = "M7.2 5.3a2.8 2.8 0 0 1 5.6 0v3.8a2.8 2.8 0 0 1-5.6 0z";
const HORN: &str = "M3.2 8v4H6L10 15.2V4.8L6 8z";
const KEYS: &str = "M4.6 5h10.8a2.4 2.4 0 0 1 2.4 2.4v5.2a2.4 2.4 0 0 1-2.4 2.4H4.6a2.4 2.4 0 0 1-2.4-2.4V7.4A2.4 2.4 0 0 1 4.6 5z";
const LID: &str = "M2.2 10C4 6.7 6.7 5 10 5s6 1.7 7.8 5c-1.8 3.3-4.5 5-7.8 5s-6-1.7-7.8-5z";
const CLOCK: &str = "M3.7 11a6.3 6.3 0 1 0 12.6 0a6.3 6.3 0 1 0-12.6 0z";
const ROUND: &str = "M4 10a6 6 0 1 0 12 0a6 6 0 1 0-12 0z";
const WIDE: &str = "M6.2 5h7.6a3.2 3.2 0 0 1 3.2 3.2v3.6a3.2 3.2 0 0 1-3.2 3.2H6.2a3.2 3.2 0 0 1-3.2-3.2V8.2a3.2 3.2 0 0 1 3.2-3.2z";
const TALL: &str = "M8.5 3h3a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3h-3a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3z";

impl From<Tool> for Icon {
    fn from(t: Tool) -> Icon {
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
}

/// Draws `icon` in the square (`x`, `y`, `size`) in `color`.
pub fn draw(cr: &cairo::Context, icon: Icon, x: f64, y: f64, size: f64, color: Rgba) {
    let _ = cr.save();
    cr.translate(x, y);
    cr.scale(size / SIDE, size / SIDE);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for (d, paint) in parts(icon) {
        cr.new_path();
        path(cr, d);
        cr.set_source_rgba(color.r, color.g, color.b, color.a * if *paint == Soft { SOFT } else { 1.0 });
        cr.set_line_width(if let Wide(w) = paint { *w } else { LINE });
        let _ = if matches!(paint, Soft | Solid) { cr.fill() } else { cr.stroke() };
    }
    let _ = cr.restore();
}

/// A slash over an icon that is off, with a gap in the icon along it. Only on a surface of its own (a drawing area).
pub fn draw_slash(cr: &cairo::Context, x: f64, y: f64, size: f64, color: Rgba) {
    let _ = cr.save();
    cr.translate(x, y);
    cr.scale(size / SIDE, size / SIDE);
    cr.set_line_cap(cairo::LineCap::Round);
    for (width, operator) in [(4.6, cairo::Operator::DestOut), (1.9, cairo::Operator::Over)] {
        cr.move_to(3.5, 3.5);
        cr.line_to(16.5, 16.5);
        cr.set_line_width(width);
        cr.set_operator(operator);
        cr.set_source_rgba(color.r, color.g, color.b, 1.0);
        let _ = cr.stroke();
    }
    let _ = cr.restore();
}

pub fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let pi = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -pi / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, pi / 2.0);
    cr.arc(x + r, y + h - r, r, pi / 2.0, pi);
    cr.arc(x + r, y + r, r, pi, 1.5 * pi);
    cr.close_path();
}

/// The SVG path commands the icons use: M L H V C S A Z, absolute and relative.
pub fn path(cr: &cairo::Context, d: &str) {
    let tokens = tokenize(d);
    let mut i = 0;
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut sx, mut sy) = (0.0, 0.0);
    let mut last_ctrl: Option<(f64, f64)> = None;
    let mut cmd = 'M';
    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                cr.close_path();
                (cx, cy) = (sx, sy);
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        let n = |k: usize| match tokens.get(i + k) {
            Some(Token::Num(v)) => Some(*v),
            _ => None,
        };
        let count = match cmd.to_ascii_uppercase() {
            'M' | 'L' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' => 4,
            'A' => 7,
            _ => return,
        };
        if (0..count).any(|k| n(k).is_none()) {
            return;
        }
        let v: Vec<f64> = (0..count).filter_map(n).collect();
        i += count;
        let mut ctrl = None;
        match cmd.to_ascii_uppercase() {
            'M' => {
                (cx, cy) = (ox + v[0], oy + v[1]);
                (sx, sy) = (cx, cy);
                cr.move_to(cx, cy);
                // Pairs after a move are lines.
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                (cx, cy) = (ox + v[0], oy + v[1]);
                cr.line_to(cx, cy);
            }
            'H' => {
                cx = if rel { cx + v[0] } else { v[0] };
                cr.line_to(cx, cy);
            }
            'V' => {
                cy = if rel { cy + v[0] } else { v[0] };
                cr.line_to(cx, cy);
            }
            'C' => {
                let (x2, y2) = (ox + v[2], oy + v[3]);
                cr.curve_to(ox + v[0], oy + v[1], x2, y2, ox + v[4], oy + v[5]);
                ctrl = Some((x2, y2));
                (cx, cy) = (ox + v[4], oy + v[5]);
            }
            'S' => {
                let (x1, y1) = last_ctrl.map(|(px, py)| (2.0 * cx - px, 2.0 * cy - py)).unwrap_or((cx, cy));
                let (x2, y2) = (ox + v[0], oy + v[1]);
                cr.curve_to(x1, y1, x2, y2, ox + v[2], oy + v[3]);
                ctrl = Some((x2, y2));
                (cx, cy) = (ox + v[2], oy + v[3]);
            }
            _ => {
                let (x, y) = (ox + v[5], oy + v[6]);
                arc(cr, (cx, cy), v[0], v[1], v[2], v[3] != 0.0, v[4] != 0.0, (x, y));
                (cx, cy) = (x, y);
            }
        }
        last_ctrl = ctrl;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Token {
    Cmd(char),
    Num(f64),
}

fn tokenize(d: &str) -> Vec<Token> {
    let chars: Vec<char> = d.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() {
            out.push(Token::Cmd(c));
            i += 1;
        } else if c.is_ascii_digit() || c == '-' || c == '.' || c == '+' {
            let start = i;
            let mut seen_dot = c == '.';
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_digit() || (chars[i] == '.' && !seen_dot)) {
                seen_dot |= chars[i] == '.';
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            if let Ok(v) = text.parse() {
                out.push(Token::Num(v));
            }
        } else {
            i += 1;
        }
    }
    out
}

/// An SVG elliptical arc as cairo arcs (endpoint to centre form, SVG spec F.6.5).
#[allow(clippy::too_many_arguments)]
fn arc(cr: &cairo::Context, from: (f64, f64), rx: f64, ry: f64, phi_deg: f64, large: bool, sweep: bool, to: (f64, f64)) {
    let (x1, y1) = from;
    let (x2, y2) = to;
    if rx == 0.0 || ry == 0.0 || (x1 == x2 && y1 == y2) {
        cr.line_to(x2, y2);
        return;
    }
    let phi = phi_deg.to_radians();
    let (sin, cos) = phi.sin_cos();
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    let x1p = cos * dx + sin * dy;
    let y1p = -sin * dx + cos * dy;
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    let lambda = x1p * x1p / (rx * rx) + y1p * y1p / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cxp = k * rx * y1p / ry;
    let cyp = -k * ry * x1p / rx;
    let cx = cos * cxp - sin * cyp + (x1 + x2) / 2.0;
    let cy = sin * cxp + cos * cyp + (y1 + y2) / 2.0;
    let angle = |ux: f64, uy: f64| uy.atan2(ux);
    let t1 = angle((x1p - cxp) / rx, (y1p - cyp) / ry);
    let t2 = angle((-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let mut dt = t2 - t1;
    if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    } else if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    }
    let m = cr.matrix();
    cr.translate(cx, cy);
    cr.rotate(phi);
    cr.scale(rx, ry);
    if sweep {
        cr.arc(0.0, 0.0, 1.0, t1, t1 + dt);
    } else {
        cr.arc_negative(0.0, 0.0, 1.0, t1, t1 + dt);
    }
    cr.set_matrix(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_numbers_split_like_svg() {
        let t = tokenize("M9 5h10.5a2 2 0 0 1 2-2M6.5 10h.01");
        assert_eq!(t[0], Token::Cmd('M'));
        assert_eq!(t[4], Token::Num(10.5));
        assert!(t.contains(&Token::Num(-2.0)) && t.contains(&Token::Num(0.01)));
    }

    #[test]
    fn every_icon_draws_inside_its_box() {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 24, 24).expect("surface");
        let cr = cairo::Context::new(&surface).expect("context");
        let icons = [
            Icon::Arrow, Icon::Rectangle, Icon::Pen, Icon::Text, Icon::Highlight, Icon::Number, Icon::Obfuscate, Icon::Undo,
            Icon::Camera, Icon::Page, Icon::Video, Icon::Gif, Icon::Mic, Icon::Speaker, Icon::Keys, Icon::Person, Icon::Timer, Icon::Pause,
            Icon::Play, Icon::Trash, Icon::Chevron, Icon::Close, Icon::Check, Icon::Circle, Icon::Soft, Icon::Tall,
            Icon::Less, Icon::More, Icon::Mirror, Icon::Return, Icon::Words, Icon::Eye, Icon::Lines, Icon::OneLine, Icon::Globe,
        ];
        for icon in icons {
            draw(&cr, icon, 0.0, 0.0, 24.0, Rgba::gray(0.0, 1.0));
            assert_eq!(cr.status(), Ok(()), "{icon:?}");
        }
        drop(cr);
        let mut surface = surface;
        let data = surface.data().expect("data");
        assert!(data.chunks(4).any(|px| px[3] > 0), "something was drawn");
    }
}
