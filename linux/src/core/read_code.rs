//! Mirrors ReadCode in CapioCore/TextBlocks.swift: what a QR code says.
use super::geometry::Rect;
use gtk::glib;

#[derive(Clone, Debug, PartialEq)]
pub struct ReadCode {
    pub text: String,
    pub frame: Rect,
}

impl ReadCode {
    /// The address to open, only of kinds that do no harm by being opened. The code comes from whoever made it.
    pub fn link(&self) -> Option<&str> {
        let text = self.text.as_str();
        // Anything else has to be written with % in an address; marks that turn text round or hide it have no place in one.
        if text.is_empty() || !text.chars().all(|c| c.is_ascii_graphic()) {
            return None;
        }
        let uri = glib::Uri::parse(text, glib::UriFlags::NONE).ok()?;
        let is_fine = match uri.scheme().to_lowercase().as_str() {
            // A name before the @ is there to look like another address.
            "http" | "https" => uri.host().is_some_and(|h| !h.is_empty()) && uri.userinfo().is_none(),
            "mailto" | "tel" => !uri.path().is_empty(),
            _ => false,
        };
        is_fine.then_some(text)
    }

    /// On the card: without the "https://" everybody knows. Anything else stays, so you see what you open.
    pub fn shown(&self) -> &str {
        const START: &str = "https://";
        let is_known = self.link().is_some() && self.text.get(..START.len()).is_some_and(|s| s.eq_ignore_ascii_case(START));
        if is_known { &self.text[START.len()..] } else { &self.text }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(s: &str) -> ReadCode {
        ReadCode { text: s.into(), frame: Rect::default() }
    }

    /// Codes come from strangers: only what does no harm opens.
    #[test]
    fn only_harmless_addresses_open() {
        for ok in ["https://velonorte.test/frame/7785", "http://velonorte.test", "HTTPS://VELONORTE.TEST/A", "mailto:info@velonorte.test", "tel:+34612345678"] {
            assert!(code(ok).link().is_some(), "{ok}");
        }
        for no in [
            "velonorte.test/frame", "javascript:alert(1)", "file:///etc/passwd", "capio://x", "https://", "https:///x", "mailto:", "WIFI:S:home;T:WPA;P:secret;;",
            "https://a.test/\nfile", "https://a.test/\u{202E}moc", "", "smb://server/share", "https://bank.test@other.test/", "data:text/html,x",
        ] {
            assert!(code(no).link().is_none(), "{no}");
        }
        assert_eq!(code("https://velonorte.test/frame/7785").shown(), "velonorte.test/frame/7785");
        assert_eq!(code("http://velonorte.test").shown(), "http://velonorte.test");
        assert_eq!(code("5449000000996").shown(), "5449000000996");
    }
}
