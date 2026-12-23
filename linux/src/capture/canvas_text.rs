//! Mirrors Capio/CanvasText.swift: for Text every word that was read lights up, and the edge goes to the block of words or
//! the code under the pointer.
use super::Mode;
use super::canvas::{Canvas, Hover};
use super::render::rounded;
use crate::core::annotation::Rgba;
use crate::core::geometry::{Point, Rect};
use crate::core::read_code::ReadCode;
use crate::core::read_text::{self, TextLine};
use gtk::cairo;

/// Round a block, and how close the pointer has to come.
const ROOM: f64 = 10.0;
const NEAR: f64 = 24.0;

impl Canvas {
    /// The reading is done, or something else is made.
    pub fn words_came(&mut self) {
        let Some(read) = self.reading.clone().filter(|_| self.mode == Mode::Text && self.blocks.is_empty()) else { return };
        let block = |r: Rect, name: &str| Hover {
            rect: r.inset(-ROOM, -ROOM).intersection(&self.bounds),
            name: name.into(),
            is_window: false,
            is_text: true,
        };
        let codes = read.codes.iter().map(|c| block(c.frame, "QR code"));
        self.blocks = codes.chain(read_text::blocks(&read.lines).iter().map(|b| block(read_text::frame_of_block(b), "Text"))).collect();
    }

    /// The smallest one here, else the nearest one close by: words are thin, you do not have to be exactly on them.
    pub fn block_at(&self, p: Point) -> Option<Hover> {
        if self.mode != Mode::Text {
            return None;
        }
        let area = |h: &&Hover| h.rect.w * h.rect.h;
        let away = |h: &&Hover| {
            let r = h.rect;
            (r.min_x() - p.x).max(p.x - r.max_x()).max(0.0).hypot((r.min_y() - p.y).max(p.y - r.max_y()).max(0.0))
        };
        let here = self.blocks.iter().filter(|h| h.rect.contains(p)).min_by(|a, b| area(a).total_cmp(&area(b)));
        here.or_else(|| self.blocks.iter().filter(|h| away(h) <= NEAR).min_by(|a, b| away(a).total_cmp(&away(b)))).cloned()
    }

    /// The pointer is on a block: the edge goes there. None when there is no block, true when it is another one.
    pub fn hover_block(&mut self, p: Point) -> Option<bool> {
        let block = self.block_at(p).filter(|_| self.wants_hover())?;
        Some(self.point_at(block))
    }

    /// Every word in the accent, `alpha` strong.
    pub fn draw_words(&self, cr: &cairo::Context, accent: Rgba, alpha: f64) {
        let Some(read) = self.reading.as_ref().filter(|_| self.mode == Mode::Text) else { return };
        for w in read.lines.iter().flat_map(|l| &l.words) {
            rounded(cr, &w.frame.inset(-2.0, -1.0), 5.0);
        }
        for c in &read.codes {
            rounded(cr, &c.frame.inset(-4.0, -4.0), 8.0);
        }
        cr.set_source_rgba(accent.r, accent.g, accent.b, alpha);
        let _ = cr.fill();
    }

    pub(super) fn text_hint(&self, target: &str) -> [String; 3] {
        if self.reading.is_none() {
            return ["Reading the text".into(), "Drag over what you want".into(), "Esc to cancel".into()];
        }
        let what = match self.hover.as_ref().filter(|h| h.is_text) {
            Some(h) if h.name == "Text" => "this text".to_string(),
            Some(_) => "what is in this code".to_string(),
            None => format!("all text in {target}"),
        };
        ["Drag over the text you want".into(), format!("Click to copy {what}"), "Esc to cancel".into()]
    }

    /// What was read in the selection.
    pub fn grabbed(&self) -> Option<(Vec<TextLine>, Vec<ReadCode>)> {
        let (area, read) = (self.selection?, self.reading.as_ref()?);
        let codes = read.codes.iter().filter(|c| area.contains(Point::new(c.frame.mid_x(), c.frame.mid_y())));
        Some((read_text::lines_in(&read.lines, &area), codes.cloned().collect()))
    }
}
