//! Mirrors CapioCore/ClipLook.swift: what a copied thing is, for how the clipboard list shows it.
use super::annotation::Rgba;
use super::clips::{Clip, ClipKind};
use super::geometry::Rect;
use super::look::{parse_hex, to_hsb};
use super::shelf_plan::{clock, day_title};
use chrono::{DateTime, TimeZone, Utc};
use std::fmt::Display;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipLook {
    Text,
    Code,
    Color(Rgba),
    Link,
    Image,
}

impl Clip {
    pub fn look(&self) -> ClipLook {
        if self.kind == ClipKind::Image {
            return ClipLook::Image;
        }
        if self.is_link() {
            return ClipLook::Link;
        }
        match color(&self.text) {
            Some(c) => ClipLook::Color(c),
            None if is_code(&self.text) => ClipLook::Code,
            None => ClipLook::Text,
        }
    }

    /// The first line of the list: the text on one line, an address without its "https://", "Image, 1240 × 680".
    pub fn headline(&self) -> String {
        match self.kind {
            ClipKind::Image => format!("Image, {}", self.text),
            ClipKind::Text if self.is_link() => short_address(&self.text),
            // No longer than a row can show: a copied book is one line here too.
            ClipKind::Text => self.text.split_whitespace().flat_map(|w| [w, " "]).take(120).collect::<String>().trim().to_string(),
        }
    }

    /// The second line: "Messages, 9:38", and the day once it is not today any more.
    pub fn place<Tz: TimeZone>(&self, now: DateTime<Utc>, tz: &Tz) -> String
    where
        Tz::Offset: Display,
    {
        let day = day_title(self.date, now, tz);
        let when = if day == "Today" { clock(self.date, tz) } else { day };
        if self.app.is_empty() { when } else { format!("{}, {when}", self.app) }
    }
}

/// An address without "https://", "www." and the slash at the end.
fn short_address(url: &str) -> String {
    let t = url.trim();
    let t = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")).unwrap_or(t);
    t.strip_prefix("www.").unwrap_or(t).trim_matches('/').to_string()
}

/// "velonorte.test" of an address.
pub fn host(url: &str) -> String {
    short_address(url).split(['/', '?', '#']).next().unwrap_or_default().to_string()
}

/// A text that is one colour and nothing else: "#E4572E", "#fff", "rgb(228, 87, 46)".
/// Without the "#" it is not taken for one: "123456" is a number far more often.
pub fn color(text: &str) -> Option<Rgba> {
    let t = text.trim();
    if t.chars().count() > 32 {
        return None;
    }
    if t.starts_with('#') {
        return parse_hex(t);
    }
    let t = t.to_ascii_lowercase();
    let inner = t.strip_prefix("rgba").or_else(|| t.strip_prefix("rgb"))?.strip_prefix('(')?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split([',', '/', ' ']).filter(|p| !p.is_empty()).collect();
    let (rgb, alpha) = parts.split_at_checked(3)?;
    if alpha.len() > 1 || alpha.iter().any(|a| a.trim_end_matches('%').parse::<f64>().is_err()) {
        return None;
    }
    let c: Vec<u8> = rgb.iter().filter_map(|p| p.parse().ok()).collect();
    let [r, g, b] = c[..] else { return None };
    Some(Rgba::hex(u32::from_be_bytes([0, r, g, b])))
}

/// "rgb 228 87 46" and "hsl 14 77 54", next to the hex code.
pub fn codes(c: Rgba) -> (String, String) {
    let part = |v: f64| (v * 255.0).round() as i32;
    let (high, low) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let light = (high + low) / 2.0;
    let s = if high == low { 0.0 } else { (high - low) / (1.0 - (2.0 * light - 1.0).abs()) };
    let hue = (to_hsb(c).0 * 360.0).round() as i32 % 360;
    let hsl = format!("hsl {hue} {:.0} {:.0}", (s * 100.0).round(), (light * 100.0).round());
    (format!("rgb {} {} {}", part(c.r), part(c.g), part(c.b)), hsl)
}

/// Whether a text reads as code. Judged by its marks: ends of lines, brackets, words of the shell. When in doubt it is
/// text.
pub fn is_code(text: &str) -> bool {
    const MOST: usize = 40;
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(MOST).collect();
    let Some(first) = lines.first() else { return false };
    if ["$ ", "#!", "<?"].iter().any(|m| first.starts_with(m)) {
        return true;
    }
    // One line needs two signs; of many lines about a third should have one.
    lines.iter().map(|l| signs(l)).sum::<usize>() >= (lines.len() * 2 / 3).max(2)
}

/// How much one line looks like code.
fn signs(line: &str) -> usize {
    const MARKS: [&str; 13] =
        [" && ", " || ", "();", "=> ", " == ", " != ", "</", "/>", "::", " := ", ") {", "\": ", " | grep "];
    const WORDS: [&str; 16] = [
        "let ", "var ", "const ", "func ", "function ", "def ", "import ", "return ", "class ", "struct ", "SELECT ",
        "git ", "npm ", "sudo ", "ssh ", "docker ",
    ];
    let ends = line.ends_with(['{', '}', ';']) || line.ends_with("});");
    let word = WORDS.iter().any(|w| line.starts_with(w)) && line.contains(|c| "=(){}./-:'\"*".contains(c));
    let mark = MARKS.iter().any(|m| line.contains(m));
    usize::from(ends) * 2 + usize::from(word) * 2 + usize::from(has_flag(line)) + usize::from(mark)
}

/// A command with a flag: "swift build -c release", "ls --all".
fn has_flag(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let is_command = words.next().is_some_and(|w| {
        w.starts_with(|c: char| c.is_ascii_lowercase()) && w.chars().all(|c| c.is_ascii_alphanumeric() || "_./-".contains(c))
    });
    is_command
        && words.any(|w| {
            let name = w.strip_prefix("--").or_else(|| w.strip_prefix('-')).unwrap_or("");
            name.starts_with(|c: char| c.is_ascii_lowercase())
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Number,
    String,
    Comment,
}

/// Comments, strings, and numbers with their unit or a hex colour, as ranges of bytes. Marks inside an earlier one do
/// not count.
pub fn spans(code: &str) -> Vec<(Range<usize>, SpanKind)> {
    let mut found = Vec::new();
    let mut at = 0;
    let mut before = None;
    while let Some(c) = code[at..].chars().next() {
        let rest = &code[at..];
        let hit = comment(rest, before)
            .map(|n| (n, SpanKind::Comment))
            .or_else(|| string(rest, c).map(|n| (n, SpanKind::String)))
            .or_else(|| number(rest, before).map(|n| (n, SpanKind::Number)));
        let length = hit.map_or(c.len_utf8(), |(n, _)| n);
        found.extend(hit.map(|(n, kind)| (at..at + n, kind)));
        before = code[at..at + length].chars().next_back();
        at += length;
    }
    found
}

/// The length of the comment `rest` starts with. "//" and "# " only start one after a space, or every address would be one.
fn comment(rest: &str, before: Option<char>) -> Option<usize> {
    if rest.starts_with("/*") {
        return rest[2..].find("*/").map(|i| i + 4);
    }
    let starts = (rest.starts_with("//") || rest.starts_with("# ")) && before.is_none_or(char::is_whitespace);
    starts.then(|| rest.find('\n').unwrap_or(rest.len()))
}

fn string(rest: &str, quote: char) -> Option<usize> {
    if !matches!(quote, '"' | '\'' | '`') {
        return None;
    }
    let end = 1 + rest[1..].find([quote, '\n'])?;
    rest[end..].starts_with(quote).then_some(end + 1)
}

fn number(rest: &str, before: Option<char>) -> Option<usize> {
    const UNITS: [&str; 10] = ["px", "em", "rem", "pt", "ms", "s", "vh", "vw", "%", ""];
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let ends = |n: usize| !rest[n..].starts_with(is_word);
    if let Some(hex) = rest.strip_prefix('#') {
        let n = hex.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(hex.len());
        return ((3..=8).contains(&n) && ends(n + 1)).then_some(n + 1);
    }
    if before.is_some_and(is_word) {
        return None;
    }
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let whole = digits(rest);
    if whole == 0 {
        return None;
    }
    let part = rest[whole..].strip_prefix('.').map_or(0, digits);
    let n = whole + if part > 0 { part + 1 } else { 0 };
    UNITS.iter().find(|u| rest[n..].starts_with(*u) && ends(n + u.len())).map(|u| n + u.len())
}

/// "42 items, kept for 30 days"; 0 days is for ever.
pub fn footer(count: usize, days: u32) -> String {
    let items = if count == 1 { "1 item".to_string() } else { format!("{count} items") };
    match days {
        0 => format!("{items}, kept for ever"),
        1 => format!("{items}, kept for 1 day"),
        n => format!("{items}, kept for {n} days"),
    }
}

/// The list in the middle of the screen, a little above it.
pub fn frame(visible: &Rect) -> Rect {
    let (w, h) = ((visible.w - 24.0).min(780.0), (visible.h - 98.0).min(548.0));
    let top = ((visible.h - h) / 2.0 - 26.0).max(10.0);
    Rect::new((visible.mid_x() - w / 2.0).round(), (visible.y + top).round(), w, h)
}

#[cfg(test)]
mod tests {
    use super::super::look::hex_text;
    use super::*;
    use chrono::Duration;

    const CSS: &str = ".buy {\n  background: #12323A;\n  border-radius: 24px;\n  color: #fff;\n}";

    fn clip(text: &str) -> Clip {
        Clip { text: text.into(), app: "Text Editor".into(), ..Clip::default() }
    }

    #[test]
    fn the_footer_says_how_many_and_how_long() {
        assert_eq!(footer(42, 30), "42 items, kept for 30 days");
        assert_eq!(footer(1, 1), "1 item, kept for 1 day");
        assert_eq!(footer(3, 0), "3 items, kept for ever");
    }

    #[test]
    fn code_is_told_from_text() {
        for t in [
            CSS,
            "swift build -c release && ./snapshot.sh",
            "let x = compute(4)",
            "git commit -m \"x\"",
            "$ ls",
            "if (a == b) {\n  go();\n}",
            "SELECT * FROM users WHERE id = 3;",
        ] {
            assert_eq!(clip(t).look(), ClipLook::Code, "{t}");
        }
        for t in [
            "Hi Mara, the invoice for November is attached.",
            "Calle de la Luna 14, 03001 Alicante",
            "INV 2043 · Casa Lumen · € 467.50",
            "Let me know (if you can); thanks",
            "Import the file, then call me.",
            "Kind regards,\nAna\nVelo Norte",
            "well known fact - and so on",
            "123456",
            "rgb(300, 0, 0)",
            "#hello",
        ] {
            assert_eq!(clip(t).look(), ClipLook::Text, "{t}");
        }
    }

    #[test]
    fn a_colour_is_shown_as_one() {
        for t in [" #e4572e ", "rgb(228, 87, 46)", "rgba(228 87 46 / 50%)", "RGB(228,87,46)"] {
            assert_eq!(color(t).map(hex_text).as_deref(), Some("#E4572E"), "{t}");
        }
        assert_eq!(color("rgb(1, 2)"), None);
        let (rgb, hsl) = codes(color("#E4572E").unwrap());
        assert_eq!((rgb.as_str(), hsl.as_str()), ("rgb 228 87 46", "hsl 14 77 54"));
        assert_eq!(codes(color("#fff").unwrap()).1, "hsl 0 0 100");
    }

    #[test]
    fn a_row_says_what_and_where() {
        assert_eq!(clip("https://www.velonorte.test/costa-3/").headline(), "velonorte.test/costa-3");
        assert_eq!(host("https://www.velonorte.test/costa-3/?a=b"), "velonorte.test");
        assert_eq!(clip("  Kind regards,\n\n Ana ").headline(), "Kind regards, Ana");
        assert!(clip(&"word ".repeat(100_000)).headline().len() < 700);
        let image = Clip { kind: ClipKind::Image, text: "1240 × 680".into(), ..Clip::default() };
        assert_eq!((image.look(), image.headline().as_str()), (ClipLook::Image, "Image, 1240 × 680"));
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 12, 0, 0).unwrap();
        let at = |ago: Duration, app: &str| Clip { date: now - ago, app: app.into(), ..clip("a") }.place(now, &Utc);
        assert_eq!(at(Duration::minutes(142), "Messages"), "Messages, 9:38");
        assert_eq!(at(Duration::days(1), "Messages"), "Messages, Yesterday");
        assert_eq!(at(Duration::days(1), ""), "Yesterday");
    }

    #[test]
    fn numbers_strings_and_comments_get_a_colour() {
        use SpanKind::{Comment, Number, String};
        let code = format!("{CSS} /* 12px */ // no\n\"4 #fff\"");
        let found = spans(&code);
        assert_eq!(found.iter().map(|(_, k)| *k).collect::<Vec<_>>(), [Number, Number, Number, Comment, Comment, String]);
        assert_eq!(&code[found[1].0.clone()], "24px");
        let words = |t: &'static str| spans(t).into_iter().map(|(r, _)| &t[r]).collect::<Vec<_>>();
        assert_eq!(words("https://a.test x1 1.5rem 3d 7."), ["1.5rem", "7"]);
        assert_eq!(words("é \"ü\" don't 50%"), ["\"ü\"", "50%"]);
        assert!(words("/* open 'x").is_empty());
    }

    #[test]
    fn the_list_is_a_little_above_the_middle() {
        let r = frame(&Rect::new(0.0, 70.0, 1440.0, 798.0));
        assert_eq!((r.w, r.h, r.mid_x()), (780.0, 548.0, 720.0));
        assert!(r.y >= 70.0 && r.max_y() <= 868.0 && r.mid_y() < 469.0);
        let small = Rect::new(0.0, 0.0, 700.0, 400.0);
        assert_eq!(frame(&small).union(&small), small);
    }
}
