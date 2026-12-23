//! Mirrors CapioCore/PrivateDetails.swift: finds what is nobody's business in the text of a picture.
use super::geometry::Rect;
use super::read_text::{self, TextLine};
use gtk::glib;
use std::ops::Range;

/// What Capio does with private details in a screenshot, stored in `Prefs::private_details`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateChoice {
    Off,
    Offer,
    Hide,
}

impl PrivateChoice {
    pub const ALL: [PrivateChoice; 3] = [PrivateChoice::Off, PrivateChoice::Offer, PrivateChoice::Hide];

    pub fn from_stored(stored: &str) -> PrivateChoice {
        Self::ALL.into_iter().find(|c| c.stored() == stored).unwrap_or(PrivateChoice::Offer)
    }

    pub fn stored(self) -> &'static str {
        match self {
            PrivateChoice::Off => "off",
            PrivateChoice::Offer => "offer",
            PrivateChoice::Hide => "hide",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            PrivateChoice::Off => "Off",
            PrivateChoice::Offer => "Offer",
            PrivateChoice::Hide => "Hide at once",
        }
    }
}

/// What is on the covers: what was there ("Email"), or nothing. Stored in `Prefs::covers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverChoice {
    Label,
    Plain,
}

impl CoverChoice {
    pub const ALL: [CoverChoice; 2] = [CoverChoice::Label, CoverChoice::Plain];

    pub fn from_stored(stored: &str) -> CoverChoice {
        if stored == "plain" { CoverChoice::Plain } else { CoverChoice::Label }
    }

    pub fn stored(self) -> &'static str {
        if self == CoverChoice::Plain { "plain" } else { "label" }
    }

    pub fn title(self) -> &'static str {
        if self == CoverChoice::Plain { "Plain" } else { "Label" }
    }
}

/// Something in a picture that is nobody's business.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivateKind {
    Key,
    Email,
    Bank,
    Card,
    Ip,
    Phone,
}

impl PrivateKind {
    /// In this order: what is found first keeps its place, so an IBAN is not a phone number too.
    pub const ALL: [PrivateKind; 6] =
        [PrivateKind::Key, PrivateKind::Email, PrivateKind::Bank, PrivateKind::Card, PrivateKind::Ip, PrivateKind::Phone];

    /// In the list of what is hidden.
    pub fn title(self) -> &'static str {
        match self {
            PrivateKind::Key => "Keys and passwords",
            PrivateKind::Email => "Email addresses",
            PrivateKind::Bank => "Bank accounts",
            PrivateKind::Card => "Card numbers",
            PrivateKind::Ip => "IP addresses",
            PrivateKind::Phone => "Phone numbers",
        }
    }

    /// On the cover.
    pub fn label(self) -> &'static str {
        match self {
            PrivateKind::Key => "Key",
            PrivateKind::Email => "Email",
            PrivateKind::Bank => "IBAN",
            PrivateKind::Card => "Card",
            PrivateKind::Ip => "IP",
            PrivateKind::Phone => "Phone",
        }
    }

    /// The part that is private is the first group, or all of it without one. The same patterns as on the Mac.
    fn patterns(self) -> &'static [&'static str] {
        match self {
            PrivateKind::Key => &[
                // Known makers of keys, and everybody who writes "live" or "test" in one. A space that was read into it does not end it.
                r"\b(?:sk|pk|rk|whsec|ghp|gho|ghs|glpat|xox[abprs]|github_pat|re|key)[-_][A-Za-z0-9_\-]{12,}(?: (?=[A-Za-z_\-]*\d)(?=[\d_\-]*[A-Za-z])[A-Za-z0-9_\-]{4,})?",
                r"\b[A-Za-z]{2,10}[-_ ]{1,2}(?:live|test|prod)[-_ ]{1,2}(?=\S*\d)(?=\S*[A-Za-z])[A-Za-z0-9_\-]{8,}(?: (?=[A-Za-z_\-]*\d)(?=[\d_\-]*[A-Za-z])[A-Za-z0-9_\-]{4,})?",
                r"\b(?:AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_\-]{30,}|eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-.]+)",
                r"(?i)\b(?:password|passwd|passcode|pwd|secret|token|api[ _-]?key|wachtwoord|contraseña)\s*[:=]\s*(\S{4,})",
                // Long and made of both: nobody writes that.
                r"\b(?=[A-Za-z0-9]*[0-9])(?=[A-Za-z0-9]*[A-Za-z])[A-Za-z0-9]{32,}\b",
                // A line of a key file.
                r"(?<![\w/+])(?=\S*[a-z])(?=\S*[A-Z])(?=\S*\d)[A-Za-z0-9+/]{40,}={0,2}",
            ],
            PrivateKind::Email => &[
                r"[\p{L}\d._%+\-]+@ ?(?:[\p{L}\d\-]+\.)+\p{L}{2,}",
                // Read with a space before the @: only when the word there looks like the start of an address.
                r"[\p{L}\d._%+\-]*[\d._%+\-][\p{L}\d._%+\-]* ?[@©] ?(?:[\p{L}\d\-]+\.)+\p{L}{2,}",
            ],
            PrivateKind::Bank => &[
                // Spaces can be read anywhere in it.
                r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]){11,30}\b",
            ],
            PrivateKind::Card => &[
                r"\b\d(?:[ \-]?\d){12,18}\b",
            ],
            PrivateKind::Ip => &[
                r"(?<!\d)(?<!\d\.)(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\. ?){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?!\.?\d)",
                r"(?i)(?<![\w:])(?:[0-9a-f]{1,4}:){3,7}(?::?[0-9a-f]{1,4})(?![\w:])",
                // Zeros left out: 2001:db8::1.
                r"(?i)(?<![\w:])(?:[0-9a-f]{1,4}:){1,6}(?::[0-9a-f]{1,4}){1,6}(?![\w:])",
            ],
            PrivateKind::Phone => &[
                r"(?<![\w+])\+ ?\d{1,3}(?:[ .\-]?\(?\d{1,5}\)?){2,6}\b",
                r"(?<![\w.,\-])\(?0\d{1,4}\)?(?:[ \-]?\d{2,8}){1,4}(?!\w|,\d)",
                r"(?<![\w.,\-])[679]\d{2}(?: \d{3} \d{3}|(?: \d{2}){3})(?!\w|,\d)",
                r"(?<![\w.,\-])(?:\(\d{3}\) ?|\d{3}[\-.])\d{3}[\-.]\d{4}(?![\w\-])",
                r"(?i)\b(?:tel|phone|mobile|mobiel|telefoon|teléfono|whatsapp)\b[.:]{0,2} ?([+\d(][\d ().\-]{6,}\d)",
            ],
        }
    }

    /// What looks like it but is not. `before`: what stands in front of it on the line.
    fn is_real(self, s: &str, before: &str) -> bool {
        let digits: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).collect();
        match self {
            // 0031 612345678 is a number to call, 0012345678 one of an order, and so is what is called one.
            PrivateKind::Phone => {
                let least = if s.starts_with("00") { 11 } else { 9 };
                (least..=15).contains(&digits.len()) && !fits(DATE, s) && (fits(PHONE_NO, before) || !fits(NUMBER_OF, before))
            }
            PrivateKind::Card => passes_luhn(&digits),
            // A word in capitals after it (EUR, SEPA) is not taken for more of the number: an IBAN has far more digits than letters.
            PrivateKind::Bank => {
                let is_country = s.get(..2).is_some_and(|c| BANKS.split(' ').any(|b| b == c));
                is_country && s.chars().filter(|c| *c != ' ').count() >= 15 && digits.len() >= 8
            }
            PrivateKind::Ip if s.contains("::") => digits.len() >= 3, // "a::b" is code
            PrivateKind::Ip => !s.contains(' ') || digits.len() >= 6, // "1. 2. 3. 4." is a list
            PrivateKind::Key | PrivateKind::Email => true,
        }
    }

    /// The part of a match that is one, in bytes. Next to a card or phone number stands an expiry date, a code or a day, and
    /// that is taken for more of the number.
    fn real_part(self, s: &str, before: &str) -> Option<Range<usize>> {
        if self.is_real(s, before) {
            return Some(0..s.len());
        }
        let count = |s: &str| s.chars().filter(char::is_ascii_digit).count();
        if !(self == PrivateKind::Card || self == PrivateKind::Phone && count(s) > 15) {
            return None;
        }
        let gaps: Vec<usize> = s.match_indices([' ', '-']).map(|(i, _)| i).collect();
        let starts: Vec<usize> = if self == PrivateKind::Card { gaps.iter().map(|i| i + 1).collect() } else { Vec::new() };
        let ends: Vec<usize> = gaps.into_iter().chain([s.len()]).rev().collect();
        let mut parts: Vec<Range<usize>> = [0].into_iter().chain(starts).flat_map(|a| ends.iter().filter(move |b| a < **b).map(move |b| a..*b)).collect();
        // Most cards have sixteen; one in ten other parts passes the check by chance.
        parts.sort_by_key(|r| self == PrivateKind::Card && count(&s[r.clone()]) != 16);
        parts.into_iter().find(|r| self.is_real(&s[r.clone()], before))
    }

    /// Made of digits, so a letter that looks like one was read wrong.
    fn is_number(self) -> bool {
        !matches!(self, PrivateKind::Key | PrivateKind::Email)
    }
}

/// Countries with an IBAN.
const BANKS: &str = "AD AE AL AT AZ BA BE BG BH BR BY CH CR CY CZ DE DK DO EE EG ES FI FO FR GB GE GI GL GR GT HR HU IE IL IQ IS IT JO KW KZ LB LC LI LT LU LV LY MC MD ME MK MR MT MU NL NO PK PL PS PT QA RO RS SA SC SD SE SI SK SM ST SV TL TN TR UA VA VG XK";
const DATE: &str = r"^(?:0?[1-9]|[12]\d|3[01])[ \-.](?:0?[1-9]|1[0-2])[ \-.](?:19|20)\d{2}\b";
/// "Phone no." is not the number of an order.
const PHONE_NO: &str = r"(?i)\b(?:tel|phone|mobile|mobiel|telefoon|teléfono)[.:]? (?:no|nr)[.:]{0,2} ?$";
const NUMBER_OF: &str = r"(?i)(?:\b(?:order|invoice|ticket|pedido|factuur|bestelling|ref|no|nr)|#)[.:]? ?$";
/// The start of an IBAN: a country and two digits.
const BANK_START: &str = r"^[A-Z]{2}(?:\d[\dlIOo|]|[lIOo|]\d)";

fn fits(pattern: &str, s: &str) -> bool {
    glib::Regex::match_simple(pattern, s, glib::RegexCompileFlags::DEFAULT, glib::RegexMatchFlags::DEFAULT)
}

/// The check every card number has.
fn passes_luhn(digits: &[u32]) -> bool {
    if digits.len() < 13 || digits.iter().all(|d| *d == digits[0]) {
        return false;
    }
    let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| if i % 2 == 0 { *d } else { d * 2 / 10 + d * 2 % 10 }).sum();
    sum % 10 == 0
}

/// One of them, with its place in the picture (the unit of the words it was read from).
#[derive(Clone, Debug, PartialEq)]
pub struct PrivateDetail {
    pub kind: PrivateKind,
    pub text: String,
    pub frame: Rect,
}

type Patterns = Vec<(PrivateKind, Vec<glib::Regex>)>;

thread_local! {
    /// GLib has PCRE, which knows what stands before and after a match; no crate needed for it. Not shared between threads.
    static ALL: Patterns = PrivateKind::ALL.into_iter().map(|k| (k, k.patterns().iter().filter_map(|p| made(p)).collect())).collect();
}

fn made(pattern: &str) -> Option<glib::Regex> {
    glib::Regex::new(pattern, glib::RegexCompileFlags::OPTIMIZE, glib::RegexMatchFlags::DEFAULT).unwrap_or_else(|e| {
        eprintln!("capio: a pattern for private details is not one: {e}");
        None
    })
}

/// In a line of text, in characters from its start.
pub fn find_in_text(text: &str) -> Vec<(PrivateKind, Range<usize>)> {
    ALL.with(|all| find_with(all, text))
}

fn find_with(all: &Patterns, text: &str) -> Vec<(PrivateKind, Range<usize>)> {
    let mut out: Vec<(PrivateKind, Range<usize>)> = Vec::new();
    let digits = with_digits(text);
    for (kind, patterns) in all {
        let text = if kind.is_number() { digits.as_str() } else { text };
        let line = glib::GString::from(text);
        for p in patterns {
            let Ok(m) = p.match_(line.as_gstr(), glib::RegexMatchFlags::DEFAULT) else { continue };
            while m.matches() {
                let group = if m.match_count() > 1 { 1 } else { 0 };
                if let Some((from, to)) = m.fetch_pos(group).filter(|(a, b)| 0 <= *a && a < b) {
                    let (from, to) = (from as usize, to as usize);
                    if let Some(part) = kind.real_part(&text[from..to], &text[..from]) {
                        let start = text[..from + part.start].chars().count();
                        let range = start..start + text[from..to][part].chars().count();
                        if !out.iter().any(|(_, r)| r.start < range.end && range.start < r.end) {
                            out.push((*kind, range));
                        }
                    }
                }
                if !matches!(m.next(), Ok(true)) {
                    break;
                }
            }
        }
    }
    out.sort_by_key(|(_, r)| r.start);
    out
}

/// A small l read for a 1 and a capital O for a 0, put right in every word that is half digits or more. As long as before.
fn with_digits(text: &str) -> String {
    let word = |word: &str| -> String {
        let is_number = word.chars().filter(|c| c.is_numeric()).count() * 2 >= word.chars().filter(|c| c.is_alphanumeric()).count();
        let is_start = fits(BANK_START, word);
        if !is_number && !is_start {
            return word.into();
        }
        let put = |(i, c): (usize, char)| match c {
            _ if is_start && (i < 2 || (i > 3 && !is_number)) => c,
            'l' | 'I' | '|' => '1',
            'O' | 'o' => '0',
            _ => c,
        };
        word.chars().enumerate().map(put).collect()
    };
    text.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// In a picture, from top to bottom.
pub fn find(lines: &[TextLine]) -> Vec<PrivateDetail> {
    let mut out: Vec<PrivateDetail> = read_text::rows(lines, read_text::ROW_GAP)
        .iter()
        .flat_map(|line| {
            let text = line.text();
            find_in_text(&text)
                .into_iter()
                .map(|(kind, r)| PrivateDetail { kind, text: text.chars().skip(r.start).take(r.len()).collect(), frame: line.frame_of(r) })
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort_by(|a, b| (a.frame.y, a.frame.x).partial_cmp(&(b.frame.y, b.frame.x)).unwrap_or(std::cmp::Ordering::Equal));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::read_text::TextWord;

    fn hits(s: &str) -> Vec<String> {
        let name = |k: PrivateKind| k.label().to_lowercase();
        find_in_text(s).into_iter().map(|(k, r)| format!("{}:{}", name(k), s.chars().skip(r.start).take(r.len()).collect::<String>())).collect()
    }

    #[test]
    fn every_pattern_is_one() {
        ALL.with(|all| assert!(all.iter().all(|(k, p)| p.len() == k.patterns().len())));
    }

    #[test]
    fn finds_what_is_private() {
        let key = ["sk_", "live_51Hq8ZtKq2v9"].concat();
        for (text, want) in [
            ("Mail info@velonorte.test, thanks", vec!["email:info@velonorte.test"]),
            ("(ana.lopez+shop@mail.velo-norte.test)", vec!["email:ana.lopez+shop@mail.velo-norte.test"]),
            ("NL91ABNA0417164300", vec!["iban:NL91ABNA0417164300"]),
            ("Call +34 612 345 678 or 06 12345678", vec!["phone:+34 612 345 678", "phone:06 12345678"]),
            ("612 345 678", vec!["phone:612 345 678"]),
            ("020-1234567", vec!["phone:020-1234567"]),
            ("é 192.168.10.24:8080", vec!["ip:192.168.10.24"]),
            ("fe80:0:0:0:1c2:aff:fe3b:9d1", vec!["ip:fe80:0:0:0:1c2:aff:fe3b:9d1"]),
            ("Password: hunter22", vec!["key:hunter22"]),
            ("5500 0055 5555 5559", vec!["card:5500 0055 5555 5559"]),
        ] {
            assert_eq!(hits(text), want, "{text}");
        }
        assert_eq!(hits(&format!("key {key}")), [format!("key:{key}")]);
        assert!(hits("IBAN ES91 2100 0418 4502 0005 1332 EUR")[0].starts_with("iban:ES91 2100 0418 4502 0005 1332"));
    }

    #[test]
    fn leaves_the_rest_alone() {
        for text in [
            "Order 7785 of 22 December 2026", "2026-12-22 09:41:07", "Version 1.0.0, build 1234", "Total 1 234 567,00", "€ 467.50",
            "256.300.1.2", "Costa 3, size 54", "1234 5678 9012 3456", "@velonorte on social media", "Nothing here at all", "01-02-2026",
            "Password", "10:30 to 11:45", "#5B5CF0", "supercalifragilisticexpialidocious",
        ] {
            assert!(hits(text).is_empty(), "{text}: {:?}", hits(text));
        }
    }

    /// The ways text recognition writes them, and what stands around them.
    #[test]
    fn finds_them_as_they_are_read() {
        let key = ["8Qm2x", "T7pRk4Wc9"].concat();
        for (text, want) in [
            (format!("vn_live_{key}"), vec![format!("key:vn_live_{key}")]),
            (format!("vn live {key}"), vec![format!("key:vn live {key}")]),
            (format!("vn_live_{} {} expires soon", &key[..8], &key[8..]), vec![format!("key:vn_live_{} {}", &key[..8], &key[8..])]),
        ] {
            assert_eq!(hits(&text), want, "{text}");
        }
        for (text, want) in [
            ("ES91 2100 04184502 00 05 1332", vec!["iban:ES91 2100 04184502 00 05 1332"]),
            ("ES9l 21O0 0418 45O2 0005 I332", vec!["iban:ES9l 21O0 0418 45O2 0005 I332"]),
            ("GB29 NWBK 6016 1331 9268 19", vec!["iban:GB29 NWBK 6016 1331 9268 19"]),
            ("marta.vidal @example.com", vec!["email:marta.vidal @example.com"]),
            ("marta.vidal@ example.com.", vec!["email:marta.vidal@ example.com"]),
            ("marta.vidal©example.com", vec!["email:marta.vidal©example.com"]),
            ("The server is 10.0.0.12.", vec!["ip:10.0.0.12"]),
            ("203.0. 113.42", vec!["ip:203.0. 113.42"]),
            ("l92.168.1.20", vec!["ip:l92.168.1.20"]),
            ("+44 7700 900123", vec!["phone:+44 7700 900123"]),
            ("Call 06 12345678, or mail", vec!["phone:06 12345678"]),
            ("0031612345678", vec!["phone:0031612345678"]),
            ("612 34 56 78", vec!["phone:612 34 56 78"]),
            ("(555) 123-4567 or 555-123-4567", vec!["phone:(555) 123-4567", "phone:555-123-4567"]),
            ("Tel. 612345678", vec!["phone:612345678"]),
            ("Teléfono: 612345678", vec!["phone:612345678"]),
            ("Phone no. 0612345678", vec!["phone:0612345678"]),
            ("Teléfono 612 345 678", vec!["phone:612 345 678"]),
            ("4242 4242 4242 4242.", vec!["card:4242 4242 4242 4242"]),
            ("4242 4242 4242 4242 12/27", vec!["card:4242 4242 4242 4242"]),
            ("4242 4242 4242 4242 123", vec!["card:4242 4242 4242 4242"]),
            ("4242424242424242 12-27", vec!["card:4242424242424242"]),
            ("1 4242-4242-4242-4242", vec!["card:4242-4242-4242-4242"]),
            ("3782 822463 10005 12/27", vec!["card:3782 822463 10005"]),
            ("020 1234567 2026-12-22", vec!["phone:020 1234567 2026"]),
            ("2001:db8::8a2e:370:7334", vec!["ip:2001:db8::8a2e:370:7334"]),
            ("inet6 fe80::1c2:aff:fe3b:9d1/64", vec!["ip:fe80::1c2:aff:fe3b:9d1"]),
            ("(2001:db8::1)", vec!["ip:2001:db8::1"]),
        ] {
            assert_eq!(hits(text), want, "{text}");
        }
        for text in [
            "01-02-2026 10:30", "22 12 2026 1200", "Order 0412345678", "Order 0012345678", "Invoice no. 0612345678", "Order no. 0612345678", "Ref: 0612345678", "Order #0612345678", "2 @ 3.50", "1. 2. 3. 4.",
            "Frame VN3 2041 7785", "VN32 2041 7785 SIZE 1200", "€ 1 200 000,00", "Costa 3, orange, size M. Placed today at 9:12.", "Max load 130 kg",
            "We live at number 12", "a test of 12345678", "© 2026 Velo Norte. All rights", "10:30 11:45 12:15 13:00", "Total € 969",
            "IL 60601 2026 0000 0000", "follow @velonorte", "a::b and std::vec", "Add::add1", "1234 5678 9012 3456 12/27", "10:30::", "::1",
        ] {
            assert!(hits(text).is_empty(), "{text}: {:?}", hits(text));
        }
    }

    #[test]
    fn parts_on_one_row_are_read_as_one() {
        let parts = [read_text::tests::line("0005 1332", 245.0, 101.0), read_text::tests::line("ES91 2100 0418 4502", 100.0, 100.0)];
        let one = find(&parts);
        assert_eq!((one.len(), one[0].kind), (1, PrivateKind::Bank));
        assert_eq!(one[0].frame.max_x(), parts[0].frame().max_x());
    }

    #[test]
    fn knows_where_it_is() {
        let line = TextLine { words: vec![TextWord::new("Mail", Rect::new(0.0, 10.0, 40.0, 12.0)), TextWord::new("(a@b.co)", Rect::new(50.0, 10.0, 80.0, 12.0))] };
        let found = find(&[line]);
        assert_eq!(found, [PrivateDetail { kind: PrivateKind::Email, text: "a@b.co".into(), frame: Rect::new(60.0, 10.0, 60.0, 12.0) }]);
    }
}
