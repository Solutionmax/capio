//! Mirrors GrabbedText in Capio/TextCard.swift: what came out of Text, the words, the code, or both.
use super::geometry::Rect;
use super::read_code::ReadCode;
use super::read_text::{self, TextLine};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GrabbedText {
    pub lines: Vec<TextLine>,
    pub code: Option<ReadCode>,
}

impl GrabbedText {
    /// A small code next to words goes along with them; a code that fills most of `area` is what you wanted.
    pub fn new(lines: Vec<TextLine>, codes: Vec<ReadCode>, area: &Rect) -> GrabbedText {
        let size = |c: &ReadCode| c.frame.w * c.frame.h;
        let code = codes.into_iter().max_by(|a, b| size(a).total_cmp(&size(b)));
        let has_link = code.as_ref().is_some_and(|c| c.link().is_some());
        if lines.is_empty() || code.as_ref().is_some_and(|c| size(c) > area.w * area.h / 2.0) {
            return GrabbedText { lines: Vec::new(), code };
        }
        GrabbedText { lines, code: code.filter(|_| has_link) }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.code.is_none()
    }

    pub fn link(&self) -> Option<&str> {
        self.code.as_ref()?.link()
    }

    /// Nothing but an address: the card shows that instead of words to edit.
    pub fn is_link(&self) -> bool {
        self.lines.is_empty() && self.link().is_some()
    }

    /// With its lines.
    pub fn text(&self) -> String {
        match &self.code {
            Some(c) if self.lines.is_empty() => c.text.clone(),
            _ => read_text::joined(&self.lines, true),
        }
    }

    /// What the card counts: "22 words", or that it was a code.
    pub fn count(&self, text: &str) -> String {
        if self.lines.is_empty() && self.code.is_some() { "QR code".into() } else { read_text::count(text) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::read_text::tests::line;

    #[test]
    fn a_code_goes_along_with_words_or_takes_all_of_it() {
        let area = Rect::new(0.0, 0.0, 400.0, 300.0);
        let code = |text: &str, side: f64| ReadCode { text: text.into(), frame: Rect::new(0.0, 0.0, side, side) };
        let words = || vec![line("Scan me", 10.0, 10.0), line("today", 10.0, 30.0)];
        assert!(GrabbedText::new(Vec::new(), Vec::new(), &area).is_empty());
        let both = GrabbedText::new(words(), vec![code("https://a.test", 40.0), code("https://b.test", 60.0)], &area);
        assert_eq!((both.link(), both.is_link(), both.text().as_str()), (Some("https://b.test"), false, "Scan me\ntoday"));
        assert_eq!(both.count("Scan me today"), "3 words");
        let large = GrabbedText::new(words(), vec![code("https://a.test", 290.0)], &area);
        assert_eq!((large.is_link(), large.text().as_str(), large.count("x").as_str()), (true, "https://a.test", "QR code"));
        assert!(GrabbedText::new(words(), vec![code("no address", 60.0)], &area).code.is_none(), "words next to it are what you wanted");
        let plain = GrabbedText::new(Vec::new(), vec![code("Table 12", 60.0)], &area);
        assert_eq!((plain.is_link(), plain.text().as_str()), (false, "Table 12"));
    }
}
