//! Mirrors `Exporter.render` in Capio/Library.swift, `WindowShadow` and `Flatten` in CapioCore/Flatten.swift, and
//! the pixelated patch of Overlay.swift. Pictures are `image::RgbaImage` (straight alpha); cairo surfaces are
//! premultiplied BGRA, so every crossing goes through `to_surface` and `from_surface`.
use super::{covers, render};
use crate::core::annotation::{Annotation, Tool};
use crate::core::geometry::{Point, Rect, SelectionMath};
use crate::core::private_details::{CoverChoice, PrivateDetail};
use gtk::cairo;
use image::RgbaImage;
use std::sync::Arc;

/// A cairo surface holding `img`.
pub fn to_surface(img: &RgbaImage) -> Result<cairo::ImageSurface, cairo::Error> {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w.max(1), h.max(1))?;
    let stride = surface.stride() as usize;
    {
        let mut data = surface.data().map_err(|_| cairo::Error::SurfaceFinished)?;
        for (y, row) in img.rows().enumerate() {
            let line = &mut data[y * stride..y * stride + img.width() as usize * 4];
            for (px, out) in row.zip(line.chunks_exact_mut(4)) {
                let [r, g, b, a] = px.0;
                let pm = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
                let v = u32::from(a) << 24 | u32::from(pm(r)) << 16 | u32::from(pm(g)) << 8 | u32::from(pm(b));
                out.copy_from_slice(&v.to_ne_bytes());
            }
        }
    }
    Ok(surface)
}

/// The pixels of an ARGB32 surface as a straight alpha picture.
pub fn from_surface(surface: &mut cairo::ImageSurface) -> Option<RgbaImage> {
    surface.flush();
    let (w, h, stride) = (surface.width() as u32, surface.height() as u32, surface.stride() as usize);
    let data = surface.data().ok()?;
    let mut out = RgbaImage::new(w, h);
    for (y, row) in out.rows_mut().enumerate() {
        let line = &data[y * stride..y * stride + w as usize * 4];
        for (px, raw) in row.zip(line.chunks_exact(4)) {
            let v = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let a = (v >> 24) as u8;
            let un = |c: u32| -> u8 {
                if a == 0 {
                    return 0;
                }
                (((c & 0xFF) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
            };
            px.0 = [un(v >> 16), un(v >> 8), un(v), a];
        }
    }
    Some(out)
}

/// The part of `img` under the pixel rect `px`, cut to the picture like CGImage.cropping(to:).
pub fn crop(img: &RgbaImage, px: &Rect) -> Option<RgbaImage> {
    let r = px.intersection(&Rect::new(0.0, 0.0, f64::from(img.width()), f64::from(img.height())));
    if r.w < 1.0 || r.h < 1.0 {
        return None;
    }
    Some(image::imageops::crop_imm(img, r.x as u32, r.y as u32, r.w as u32, r.h as u32).to_image())
}

/// So many rows of a picture are drawn on at once.
const BAND: u32 = 8_000;

/// Crops the frozen picture to the selection and burns the drawings and covers in, at full pixel size.
pub fn render(image: &RgbaImage, s: &Rect, scale: f64, annotations: &[Annotation], covers: &[PrivateDetail], style: CoverChoice) -> Option<RgbaImage> {
    let mut base = crop(image, &SelectionMath::pixel_rect(s, scale))?;
    if annotations.is_empty() && covers.is_empty() {
        return Some(base);
    }
    let (w, h) = base.dimensions();
    let (kx, ky) = (f64::from(w) / s.w, f64::from(h) / s.h);
    // In bands: a full page can be taller than cairo takes.
    for top in (0..h).step_by(BAND as usize) {
        let part = image::imageops::crop_imm(&base, 0, top, w, BAND.min(h - top));
        let mut surface = if h <= BAND { to_surface(&base) } else { to_surface(&part.to_image()) }.ok()?;
        {
            let cr = cairo::Context::new(&surface).ok()?;
            cr.scale(kx, ky);
            cr.translate(-s.x, -s.y - f64::from(top) / ky);
            cr.rectangle(s.x, s.y, s.w, s.h);
            cr.clip();
            render::draw_over(&cr, annotations, |cr| covers::draw_all(cr, covers, style, 1.0));
        }
        let done = from_surface(&mut surface)?;
        if h <= BAND {
            return Some(done);
        }
        image::imageops::replace(&mut base, &done, 0, i64::from(top));
    }
    Some(base)
}

/// The whole picture with everything private in it covered. None when that did not work.
pub fn covered(image: RgbaImage, scale: f64, details: &[PrivateDetail], style: CoverChoice) -> Option<RgbaImage> {
    if details.is_empty() {
        return Some(image);
    }
    let whole = Rect::new(0.0, 0.0, f64::from(image.width()) / scale, f64::from(image.height()) / scale);
    render(&image, &whole, scale, &[], details, style)
}

/// The patch under an obfuscate mark, pixelated from `picture` so the saved file cannot be undone.
/// Blocks are at least 9 points, or a sixth of the patch's short side (CIPixellate's grid from the bottom left).
pub fn pixelated(a: &Annotation, picture: &RgbaImage, scale: f64, within: &Rect) -> Annotation {
    let Some(rect) = a.rect() else { return a.clone() };
    let r = rect.intersection(within);
    let px = SelectionMath::pixel_rect(&r, scale);
    let Some(crop) = (!r.is_empty()).then(|| crop(picture, &px)).flatten() else { return a.clone() };
    let block = (9.0 * scale).max(px.w.min(px.h) / 6.0);
    Annotation {
        tool: Tool::Obfuscate,
        points: vec![r.origin(), Point::new(r.max_x(), r.max_y())],
        image: Some(Arc::new(pixelate(&crop, block))),
        ..a.clone()
    }
}

/// Every block of `block` pixels filled with its average colour.
pub fn pixelate(img: &RgbaImage, block: f64) -> RgbaImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let block = block.max(1.0);
    let col: Vec<usize> = (0..w).map(|x| ((x as f64 + 0.5) / block) as usize).collect();
    // Rows count from the bottom, like Core Image.
    let row: Vec<usize> = (0..h).map(|y| ((h - 1 - y) as f64 / block) as usize).collect();
    let cols = col.last().map_or(0, |c| c + 1);
    let rows = row.first().map_or(0, |r| r + 1);
    let mut sums = vec![[0u64; 5]; cols * rows];
    for (y, line) in img.rows().enumerate() {
        for (x, px) in line.enumerate() {
            let s = &mut sums[row[y] * cols + col[x]];
            px.0.iter().enumerate().for_each(|(i, v)| s[i] += u64::from(*v));
            s[4] += 1;
        }
    }
    RgbaImage::from_fn(img.width(), img.height(), |x, y| {
        let s = sums[row[y as usize] * cols + col[x as usize]];
        let n = s[4].max(1);
        image::Rgba([0, 1, 2, 3].map(|i| ((s[i] + n / 2) / n) as u8))
    })
}

/// Blurs an alpha plane in place: three box passes each way, close to a gaussian of `sigma` pixels.
/// Outside the plane counts as transparent.
pub fn blur_alpha(data: &mut [u8], w: usize, h: usize, stride: usize, sigma: f64) {
    if sigma < 0.5 || w == 0 || h == 0 {
        return;
    }
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let radius = (((ideal - 1.0) / 2.0).round() as usize).max(1);
    let mut line = vec![0u32; w.max(h)];
    let mut prefix = vec![0u32; w.max(h) + 1];
    for _ in 0..3 {
        for y in 0..h {
            (0..w).for_each(|x| line[x] = u32::from(data[y * stride + x]));
            box_pass(&line[..w], &mut prefix, radius, |x, v| data[y * stride + x] = v);
        }
        for x in 0..w {
            (0..h).for_each(|y| line[y] = u32::from(data[y * stride + x]));
            box_pass(&line[..h], &mut prefix, radius, |y, v| data[y * stride + x] = v);
        }
    }
}

fn box_pass(line: &[u32], prefix: &mut [u32], radius: usize, mut out: impl FnMut(usize, u8)) {
    let n = line.len();
    prefix[0] = 0;
    for i in 0..n {
        prefix[i + 1] = prefix[i] + line[i];
    }
    let width = (2 * radius + 1) as u32;
    for i in 0..n {
        let sum = prefix[(i + radius + 1).min(n)] - prefix[i.saturating_sub(radius)];
        out(i, ((sum + width / 2) / width) as u8);
    }
}

/// A window picture with a shadow drawn around it, like macOS gives its windows; every pixel of the window stays.
pub struct WindowShadow;

impl WindowShadow {
    /// Room around the window in points, as much as the macOS shadow takes (measured on a Finder window).
    pub const LEFT: f64 = 56.0;
    pub const TOP: f64 = 36.0;
    pub const RIGHT: f64 = 56.0;
    pub const BOTTOM: f64 = 72.0;

    /// Shadow 18 points down, blur 50, black at half strength (the Mac's CGContext.setShadow, in pixels).
    pub fn add(window: &RgbaImage, scale: f64) -> Option<RgbaImage> {
        let px = |v: f64| (v * scale).round() as u32;
        let (l, t, r, b) = (px(Self::LEFT), px(Self::TOP), px(Self::RIGHT), px(Self::BOTTOM));
        let (w, h) = (window.width() + l + r, window.height() + t + b);
        if window.width() == 0 || window.height() == 0 || u64::from(w) * u64::from(h) > 200_000_000 {
            return None;
        }
        let drop = px(18.0);
        let mut alpha = vec![0u8; (w * h) as usize];
        for (x, y, p) in window.enumerate_pixels() {
            let (ax, ay) = (x + l, y + t + drop);
            if ay < h {
                alpha[(ay * w + ax) as usize] = p.0[3];
            }
        }
        blur_alpha(&mut alpha, w as usize, h as usize, w as usize, 50.0 * scale / 2.0);
        let mut out = RgbaImage::from_fn(w, h, |x, y| {
            let a = (u32::from(alpha[(y * w + x) as usize]) / 2) as u8;
            image::Rgba([0, 0, 0, a])
        });
        for (x, y, p) in window.enumerate_pixels() {
            let under = out.get_pixel(x + l, y + t).0;
            out.put_pixel(x + l, y + t, image::Rgba(over(p.0, under)));
        }
        Some(out)
    }
}

/// How round each corner of a window cut from the screen is (top left, top right, bottom left, bottom right),
/// read from the picture itself: the radius differs per Ubuntu (12 on 24.04, 15 on 26.04) and per app, and a
/// maximised window has none. A round corner shows the desktop along its edge, a square one does not; how far
/// the desktop reaches along the diagonal gives the radius. `max` in pixels.
pub fn corner_radii(img: &RgbaImage, max: f64) -> [f64; 4] {
    // The arc crosses the diagonal at r(1 - 1/sqrt 2) from the corner.
    let reach = 1.0 - std::f64::consts::FRAC_1_SQRT_2;
    let along = max.ceil() as i64;
    let k = (max * reach).ceil() as i64 + 1;
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    if w <= 2 * along || h <= 2 * along {
        return [0.0; 4];
    }
    let corners = [(0, 0, 1, 1), (w - 1, 0, -1, 1), (0, h - 1, 1, -1), (w - 1, h - 1, -1, -1)];
    corners.map(|(x0, y0, sx, sy)| {
        let at = |dx: i64, dy: i64| img.get_pixel((x0 + sx * dx) as u32, (y0 + sy * dy) as u32).0;
        let desktop = at(0, 0);
        let window = at(k, k);
        let full = colour_distance(window, desktop);
        if full < SAME_COLOUR || colour_distance(at(along, 0), desktop) < SAME_COLOUR {
            return 0.0;
        }
        let shown: f64 = (0..k).map(|i| 1.0 - (colour_distance(at(i, i), desktop) / full).min(1.0)).sum();
        // One pixel more: a sliver of window edge less is invisible, a ring of desktop is not.
        shown / reach + 1.0
    })
}

/// Below this (0 to 255, the largest channel difference) two pixels count as the same colour.
const SAME_COLOUR: f64 = 24.0;

fn colour_distance(a: [u8; 4], b: [u8; 4]) -> f64 {
    (0..3).map(|i| (f64::from(a[i]) - f64::from(b[i])).abs()).fold(0.0, f64::max)
}

/// Clears the round corners of a window cut from the screen (anti aliased), like the Mac's window capture.
/// Radii in pixels, in the order of `corner_radii`.
pub fn round_corners(mut img: RgbaImage, radii: [f64; 4]) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    for (corner, r) in radii.into_iter().enumerate() {
        let n = (r.ceil() as u32).min(w / 2).min(h / 2);
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = ((r - (f64::from(x) + 0.5)).max(0.0), (r - (f64::from(y) + 0.5)).max(0.0));
                let cover = (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                if cover >= 1.0 {
                    continue;
                }
                let px = if corner % 2 == 0 { x } else { w - 1 - x };
                let py = if corner < 2 { y } else { h - 1 - y };
                let p = img.get_pixel_mut(px, py);
                p.0[3] = (f64::from(p.0[3]) * cover).round() as u8;
            }
        }
    }
    img
}

/// `top` over `bottom`, straight alpha.
fn over(top: [u8; 4], bottom: [u8; 4]) -> [u8; 4] {
    let ta = f64::from(top[3]) / 255.0;
    let ba = f64::from(bottom[3]) / 255.0;
    let a = ta + ba * (1.0 - ta);
    if a <= 0.0 {
        return [0, 0, 0, 0];
    }
    let mix = |i: usize| ((f64::from(top[i]) * ta + f64::from(bottom[i]) * ba * (1.0 - ta)) / a).round() as u8;
    [mix(0), mix(1), mix(2), (a * 255.0).round() as u8]
}

/// The picture on a white background, for formats without transparency (a window shadow on white for JPEG).
pub fn on_white(img: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(img.width(), img.height(), |x, y| image::Rgba(over(img.get_pixel(x, y).0, [255, 255, 255, 255])))
}

/// The scale a saved picture was written with (its density over 72), from a PNG pHYs chunk or a JPEG JFIF header.
pub fn density_scale(bytes: &[u8]) -> Option<f64> {
    let dpi = png_dpi(bytes).or_else(|| jpeg_dpi(bytes))?;
    (dpi >= 72.0).then(|| (dpi / 72.0 * 100.0).round() / 100.0)
}

fn png_dpi(bytes: &[u8]) -> Option<f64> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut i = 8;
    while i + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[i..i + 4].try_into().ok()?) as usize;
        let kind = &bytes[i + 4..i + 8];
        let body = bytes.get(i + 8..i + 8 + len)?;
        if kind == b"pHYs" && len >= 9 {
            let ppu = u32::from_be_bytes(body[0..4].try_into().ok()?);
            return (body[8] == 1).then_some(f64::from(ppu) * 0.0254);
        }
        if kind == b"IDAT" {
            return None;
        }
        i += 12 + len;
    }
    None
}

fn jpeg_dpi(bytes: &[u8]) -> Option<f64> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let app0 = bytes.get(2..20)?;
    if app0[0..2] != [0xFF, 0xE0] || &app0[4..9] != b"JFIF\0" {
        return None;
    }
    let density = f64::from(u16::from_be_bytes([app0[12], app0[13]]));
    match app0[11] {
        1 => Some(density),
        2 => Some(density * 2.54),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_corners_clears_only_the_corners() {
        let img = RgbaImage::from_pixel(40, 30, image::Rgba([10, 20, 30, 255]));
        let out = round_corners(img, [12.0, 12.0, 12.0, 0.0]);
        for (x, y) in [(0, 0), (39, 0), (0, 29)] {
            assert_eq!(out.get_pixel(x, y).0[3], 0);
        }
        for (x, y) in [(20, 15), (12, 0), (0, 12), (20, 0), (39, 29)] {
            assert_eq!(out.get_pixel(x, y).0[3], 255);
        }
    }

    /// A light window with corners of radius `r` (anti aliased) on a dark desktop, like a screen cut.
    fn window_on_desktop(r: f64) -> RgbaImage {
        let (w, h) = (120.0, 80.0);
        RgbaImage::from_fn(120, 80, |x, y| {
            let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let (dx, dy) = ((r - cx).max(cx - (w - r)).max(0.0), (r - cy).max(cy - (h - r)).max(0.0));
            let cover = (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            let v = (40.0 + 195.0 * cover).round() as u8;
            image::Rgba([v, v, v, 255])
        })
    }

    #[test]
    fn corner_radii_reads_the_radius_from_the_picture() {
        for r in [12.0, 15.0] {
            for got in corner_radii(&window_on_desktop(r), 24.0) {
                assert!(got >= r && got <= r + 2.0, "radius {r}: read {got}");
            }
        }
        // Square corners (a maximised window) and a window as light as the desktop are left alone.
        assert_eq!(corner_radii(&window_on_desktop(0.0), 24.0), [0.0; 4]);
        assert_eq!(corner_radii(&RgbaImage::from_pixel(120, 80, image::Rgba([90, 90, 90, 255])), 24.0), [0.0; 4]);
    }

    use super::*;
    use crate::core::annotation::Palette;

    #[test]
    fn surfaces_keep_the_pixels() {
        let img = RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8 * 80, y as u8 * 90, 30, 255]));
        let mut s = to_surface(&img).expect("surface");
        assert_eq!(from_surface(&mut s).expect("back"), img);
    }

    #[test]
    fn render_crops_at_full_pixels_and_draws() {
        let img = RgbaImage::from_fn(400, 200, |x, _| image::Rgba([if x < 200 { 255 } else { 0 }, 0, 0, 255]));
        let out = render(&img, &Rect::new(50.0, 10.0, 100.0, 50.0), 2.0, &[], &[], CoverChoice::Label).expect("crop");
        assert_eq!((out.width(), out.height()), (200, 100));
        assert_eq!(out.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(199, 0).0, [0, 0, 0, 255]);
        let marks = [Annotation::new(Tool::Highlight, Palette::GREEN, vec![Point::new(50.0, 10.0), Point::new(150.0, 60.0)])];
        let drawn = render(&img, &Rect::new(50.0, 10.0, 100.0, 50.0), 2.0, &marks, &[], CoverChoice::Label).expect("drawn");
        assert_ne!(drawn.get_pixel(199, 50).0, [0, 0, 0, 0]);
        assert!(render(&img, &Rect::new(300.0, 0.0, 10.0, 10.0), 2.0, &[], &[], CoverChoice::Label).is_none(), "outside the picture");
    }

    #[test]
    fn a_long_picture_is_covered_all_the_way_down() {
        let img = RgbaImage::from_pixel(200, 17_000, image::Rgba([10, 20, 30, 255]));
        let at = |y: f64| PrivateDetail { kind: crate::core::private_details::PrivateKind::Email, text: "a@b.test".into(), frame: Rect::new(10.0, y, 60.0, 12.0) };
        // The second one lies over the seam between two bands.
        let out = covered(img.clone(), 2.0, &[at(100.0), at(3_994.0), at(8_400.0)], CoverChoice::Plain).expect("covered");
        assert_eq!(out.dimensions(), img.dimensions());
        for y in [212, 7_992, 8_008, 16_812] {
            assert_ne!(out.get_pixel(60, y), img.get_pixel(60, y), "row {y}");
        }
        assert_eq!(out.get_pixel(60, 12_000), img.get_pixel(60, 12_000));
    }

    #[test]
    fn obfuscate_cannot_be_undone() {
        let img = RgbaImage::from_fn(100, 100, |x, y| image::Rgba([(x * 2) as u8, (y * 2) as u8, 0, 255]));
        let a = Annotation::new(Tool::Obfuscate, Palette::INDIGO, vec![Point::new(10.0, 10.0), Point::new(90.0, 90.0)]);
        let p = pixelated(&a, &img, 1.0, &Rect::new(0.0, 0.0, 50.0, 50.0));
        let patch = p.image.as_ref().expect("patch");
        assert_eq!(p.rect(), Some(Rect::new(10.0, 10.0, 40.0, 40.0)));
        assert_eq!((patch.width(), patch.height()), (40, 40));
        assert_eq!(patch.get_pixel(0, 39), patch.get_pixel(8, 31), "one block holds one colour");
        assert_ne!(patch.get_pixel(0, 39), patch.get_pixel(20, 39), "blocks differ");
    }

    #[test]
    fn window_shadow_adds_the_measured_margins() {
        let win = RgbaImage::from_pixel(200, 120, image::Rgba([255, 255, 255, 255]));
        let s = WindowShadow::add(&win, 2.0).expect("shadow");
        assert_eq!((s.width(), s.height()), (200 + 224, 120 + 216));
        let cx = s.width() / 2;
        assert_eq!(s.get_pixel(0, 0).0[3], 0, "corner stays see through");
        assert_eq!(s.get_pixel(cx, 72 + 60).0[3], 255, "the window stays solid");
        assert!(s.get_pixel(cx, 72 + 120 + 20).0[3] > s.get_pixel(cx, 72 - 20).0[3], "the shadow falls below");
        let flat = on_white(&RgbaImage::new(2, 2));
        assert_eq!(flat.get_pixel(0, 0).0, [255, 255, 255, 255], "a see through shadow becomes white for JPEG");
    }

    #[test]
    fn density_gives_the_scale() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&9u32.to_be_bytes());
        png.extend_from_slice(b"pHYs");
        png.extend_from_slice(&5669u32.to_be_bytes());
        png.extend_from_slice(&5669u32.to_be_bytes());
        png.extend_from_slice(&[1, 0, 0, 0, 0]);
        assert_eq!(density_scale(&png), Some(2.0));
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 1, 0, 72, 0, 72, 0, 0];
        assert_eq!(density_scale(&jpeg), Some(1.0));
        assert_eq!(density_scale(b"nope"), None);
    }

    #[test]
    fn blur_spreads_and_keeps_far_corners_clear() {
        let (w, h) = (40, 40);
        let mut a = vec![0u8; w * h];
        a[20 * w + 20] = 255;
        blur_alpha(&mut a, w, h, w, 2.0);
        assert!(a[20 * w + 22] > 0 && a[0] == 0);
    }
}
