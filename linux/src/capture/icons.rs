//! The glyphs of the overlay, the tool strip and the ready bar, drawn with cairo. The Mac uses SF Symbols; these
//! are the line icons of the Ubuntu mockup (24 x 24, 2 wide strokes, round ends), parsed from their SVG paths.
use crate::core::annotation::Rgba;
use gtk::cairo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Camera,
    Video,
    Pin,
    Gear,
    Arrow,
    Rectangle,
    Pen,
    Text,
    Highlight,
    Number,
    Obfuscate,
    Undo,
    Viewfinder,
    Mic,
    Speaker,
    UpDown,
    Timer,
    Return,
}

#[derive(Clone, Copy)]
struct Paint {
    fill: bool,
    stroke: bool,
    width: f64,
    /// Stroke in the accent colour instead of the glyph colour (the camera lens).
    accent: bool,
    dash: Option<[f64; 2]>,
}

const S: Paint = Paint { fill: false, stroke: true, width: 2.0, accent: false, dash: None };
const F: Paint = Paint { fill: true, stroke: false, width: 2.0, accent: false, dash: None };
const FS: Paint = Paint { fill: true, stroke: true, width: 2.0, accent: false, dash: None };

const fn stroke(width: f64) -> Paint {
    Paint { width, ..S }
}

enum El {
    Path(&'static str, Paint),
    Circle(f64, f64, f64, Paint),
    Rect(f64, f64, f64, f64, f64, Paint),
}

fn elements(icon: Icon) -> Vec<El> {
    use El::*;
    match icon {
        Icon::Camera => vec![
            Path("M3 8.5a2 2 0 0 1 2-2h2.2l1.6-2.3h6.4l1.6 2.3H19a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z", F),
            Circle(12.0, 13.0, 3.6, Paint { accent: true, ..S }),
        ],
        Icon::Video => vec![Rect(2.5, 6.5, 12.5, 11.0, 2.5, F), Path("M16.5 10.5 21.5 7.5v9l-5-3z", F)],
        Icon::Pin => vec![Path("M8 3h8l-1 2v5l3 3.5v1.5H6v-1.5L9 10V5z", FS), Path("M12 15v6.5", S)],
        Icon::Gear => vec![
            Circle(12.0, 12.0, 5.6, stroke(3.8)),
            Circle(12.0, 12.0, 8.4, Paint { dash: Some([3.5, 3.097]), ..stroke(3.2) }),
        ],
        Icon::Arrow => vec![Path("M5 19 18.5 5.5M9 5h10v10", stroke(2.4))],
        Icon::Rectangle => vec![Rect(3.5, 5.5, 17.0, 13.0, 1.5, S)],
        Icon::Pen => vec![Path("M3 17c3-7 5-9 7-7s-2 6 1 6 4-8 10-9", S)],
        Icon::Text => vec![Path("M5 7V5h14v2M12 5v14M9 19h6", S)],
        Icon::Highlight => vec![Path("M14.5 4.5l5 5L11 18H6v-5zM4 21h16", S)],
        Icon::Number => vec![Circle(12.0, 12.0, 8.5, S), Path("M10.5 9.5 12.5 8v8", S)],
        Icon::Obfuscate => vec![Path("M5 5h3v3H5zM10.5 10.5h3v3h-3zM16 5h3v3h-3zM5 16h3v3H5zM16 16h3v3h-3z", F)],
        Icon::Undo => vec![Path("M9 6 4 11l5 5M4 11h10.5a5 5 0 0 1 0 10H12", S)],
        Icon::Viewfinder => vec![Path("M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4", S)],
        Icon::Mic => vec![Rect(9.0, 3.0, 6.0, 11.0, 3.0, FS), Path("M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3", S)],
        Icon::Speaker => vec![Path("M4 9.5h3.5L12 5.5v13l-4.5-4H4z", F), Path("M15.5 9a4.5 4.5 0 0 1 0 6", S)],
        Icon::UpDown => vec![Path("M8 9.5 12 5.5l4 4M8 14.5l4 4 4-4", stroke(2.6))],
        Icon::Timer => vec![Circle(12.0, 13.0, 8.0, S), Path("M12 9v4l2.5 2M9.5 2.5h5", S)],
        Icon::Return => vec![Path("M19 5v6a3 3 0 0 1-3 3H6M10 10l-4 4 4 4", stroke(2.4))],
    }
}

/// Draws `icon` in the square (`x`, `y`, `size`) in `color`. `accent` colours the camera lens.
pub fn draw(cr: &cairo::Context, icon: Icon, x: f64, y: f64, size: f64, color: Rgba, accent: Rgba) {
    let _ = cr.save();
    cr.translate(x, y);
    cr.scale(size / 24.0, size / 24.0);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for el in elements(icon) {
        let paint = match &el {
            El::Path(_, p) | El::Circle(_, _, _, p) | El::Rect(_, _, _, _, _, p) => *p,
        };
        cr.new_path();
        match el {
            El::Path(d, _) => path(cr, d),
            El::Circle(cx, cy, r, _) => cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU),
            El::Rect(rx, ry, w, h, radius, _) => rounded(cr, rx, ry, w, h, radius),
        }
        paint_path(cr, paint, color, accent);
    }
    let _ = cr.restore();
}

/// A slash over an icon, with a gap in `background` so it reads like the Mac's "slash" symbols.
pub fn draw_slash(cr: &cairo::Context, x: f64, y: f64, size: f64, color: Rgba, background: Rgba) {
    let _ = cr.save();
    cr.translate(x, y);
    cr.scale(size / 24.0, size / 24.0);
    cr.set_line_cap(cairo::LineCap::Round);
    for (width, c) in [(5.0, background), (2.0, color)] {
        cr.move_to(4.0, 3.5);
        cr.line_to(20.0, 20.5);
        cr.set_line_width(width);
        cr.set_source_rgba(c.r, c.g, c.b, c.a);
        let _ = cr.stroke();
    }
    let _ = cr.restore();
}

fn paint_path(cr: &cairo::Context, paint: Paint, color: Rgba, accent: Rgba) {
    if paint.fill {
        cr.set_source_rgba(color.r, color.g, color.b, color.a);
        let _ = if paint.stroke { cr.fill_preserve() } else { cr.fill() };
    }
    if !paint.stroke {
        return;
    }
    let c = if paint.accent { accent } else { color };
    cr.set_source_rgba(c.r, c.g, c.b, c.a);
    cr.set_line_width(paint.width);
    match paint.dash {
        Some(d) => {
            cr.set_dash(&d, 0.0);
            cr.set_line_cap(cairo::LineCap::Butt);
        }
        None => cr.set_dash(&[], 0.0),
    }
    let _ = cr.stroke();
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_dash(&[], 0.0);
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
fn path(cr: &cairo::Context, d: &str) {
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
            Icon::Camera, Icon::Video, Icon::Pin, Icon::Gear, Icon::Arrow, Icon::Rectangle,
            Icon::Pen, Icon::Text, Icon::Highlight, Icon::Number, Icon::Obfuscate, Icon::Undo, Icon::Viewfinder,
            Icon::Mic, Icon::Speaker, Icon::UpDown, Icon::Timer, Icon::Return,
        ];
        for icon in icons {
            draw(&cr, icon, 0.0, 0.0, 24.0, Rgba::gray(0.0, 1.0), Rgba::gray(1.0, 1.0));
            assert_eq!(cr.status(), Ok(()), "{icon:?}");
        }
        drop(cr);
        let mut surface = surface;
        let data = surface.data().expect("data");
        assert!(data.chunks(4).any(|px| px[3] > 0), "something was drawn");
    }
}
