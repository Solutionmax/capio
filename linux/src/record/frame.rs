//! The red border around the recorded area (RedFrame in RecordingSession.swift). Drawn just outside the area, so
//! it never ends up in the video; clicks go through it.
use super::windows;
use crate::core::geometry::Rect;
use gtk::gdk;
use gtk::prelude::*;

/// How far the window reaches outside the area; the line sits 1 to 3 pixels outside.
const OUTSET: f64 = 4.0;

/// The frame window in monitor coordinates: the area plus 4 on every side, cut to the monitor (a window over the
/// edge could be pushed back onto the screen, into the area). None when the area fills the monitor.
pub fn frame_rect(area: Rect, monitor: (f64, f64)) -> Option<Rect> {
    let x0 = (area.x - OUTSET).max(0.0);
    let y0 = (area.y - OUTSET).max(0.0);
    let x1 = (area.x + area.w + OUTSET).min(monitor.0);
    let y1 = (area.y + area.h + OUTSET).min(monitor.1);
    let fills = area.x <= 0.5 && area.y <= 0.5 && area.x + area.w >= monitor.0 - 0.5 && area.y + area.h >= monitor.1 - 0.5;
    (!fills && x1 > x0 && y1 > y0).then_some(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

pub struct Frame {
    window: gtk::Window,
}

impl Frame {
    /// Shows the frame around `area` (logical, relative to `monitor`); None when the area fills the monitor.
    pub fn show(monitor: &gdk::Monitor, area: Rect) -> Option<Frame> {
        let g = monitor.geometry();
        let spot = frame_rect(area, (f64::from(g.width()), f64::from(g.height())))?;
        let window = windows::overlay_window("frame");
        let canvas = gtk::DrawingArea::new();
        let (w, h) = (spot.w.round() as i32, spot.h.round() as i32);
        canvas.set_content_width(w);
        canvas.set_content_height(h);
        // The line around the area, in the window's own coordinates.
        let line = Rect { x: area.x - spot.x - 2.0, y: area.y - spot.y - 2.0, w: area.w + 4.0, h: area.h + 4.0 };
        canvas.set_draw_func(move |_, cr, _, _| draw(cr, line));
        window.set_child(Some(&canvas));
        window.set_default_size(w, h);
        windows::click_through(&window);
        window.present();
        crate::helper::place(&window, g.x() + spot.x.round() as i32, g.y() + spot.y.round() as i32);
        Some(Frame { window })
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}

fn draw(cr: &gtk::cairo::Context, line: Rect) {
    // A soft outer edge, then the red line (system red).
    cr.set_line_width(2.0);
    cr.set_source_rgba(1.0, 0.231, 0.188, 0.35);
    cr.rectangle(line.x - 1.5, line.y - 1.5, line.w + 3.0, line.h + 3.0);
    let _ = cr.stroke();
    cr.set_source_rgb(1.0, 0.231, 0.188);
    cr.rectangle(line.x, line.y, line.w, line.h);
    let _ = cr.stroke();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_stays_outside_the_area_and_on_screen() {
        let screen = (1920.0, 1080.0);
        let a = Rect { x: 100.0, y: 100.0, w: 400.0, h: 300.0 };
        assert_eq!(frame_rect(a, screen), Some(Rect { x: 96.0, y: 96.0, w: 408.0, h: 308.0 }));
        let edge = Rect { x: 0.0, y: 0.0, w: 400.0, h: 300.0 };
        assert_eq!(frame_rect(edge, screen), Some(Rect { x: 0.0, y: 0.0, w: 404.0, h: 304.0 }));
        let all = Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };
        assert_eq!(frame_rect(all, screen), None);
    }
}
