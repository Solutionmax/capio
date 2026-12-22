//! Mirrors CapioCore/Look.swift: the accent, light or dark, how dark the screen gets around a selection, colours as text
//! and as hue, saturation, brightness, and the colour every drawing tool has.
use crate::core::annotation::{Palette, Rgba, Tool};
use std::collections::BTreeMap;

/// The one accent of the app: what means "press me" or "picked". Red is not in the list, red only records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Indigo,
    Coral,
    Green,
    Blue,
}

/// The accent itself, the lighter top and the darker bottom of a button, thin lines and small text on dark glass, and what
/// is behind a filling progress bar with white text on it.
#[derive(Clone, Copy, Debug)]
pub struct Shades {
    pub base: Rgba,
    pub high: Rgba,
    pub low: Rgba,
    pub lit: Rgba,
    pub track: Rgba,
}

impl Accent {
    pub const ALL: [Accent; 4] = [Accent::Indigo, Accent::Coral, Accent::Green, Accent::Blue];

    pub fn stored(name: &str) -> Accent {
        Self::ALL.into_iter().find(|a| a.name() == name).unwrap_or(Accent::Indigo)
    }

    pub fn name(self) -> &'static str {
        match self {
            Accent::Indigo => "indigo",
            Accent::Coral => "coral",
            Accent::Green => "green",
            Accent::Blue => "blue",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Accent::Indigo => "Indigo",
            Accent::Coral => "Coral",
            Accent::Green => "Green",
            Accent::Blue => "Blue",
        }
    }

    pub fn shades(self) -> Shades {
        let of = |base, high, low, lit, track| Shades {
            base: Rgba::hex(base),
            high: Rgba::hex(high),
            low: Rgba::hex(low),
            lit: Rgba::hex(lit),
            track: Rgba::hex(track),
        };
        match self {
            Accent::Indigo => of(0x5B5CF0, 0x7374F5, 0x4B4CDC, 0xA3A4FF, 0x3233A6),
            Accent::Coral => of(0xC8432B, 0xDB5C44, 0xB03620, 0xFFAC98, 0x842614),
            Accent::Green => of(0x15803D, 0x239551, 0x0F6B31, 0x7BE39D, 0x0B4F24),
            Accent::Blue => of(0x1D6FE0, 0x3D87EE, 0x155BC0, 0x9CC6FF, 0x0E438F),
        }
    }
}

/// How dark the screen gets around a selection: "light", "normal" (also for anything unknown) or "dark".
pub fn dim_alpha(stored: &str) -> f64 {
    match stored {
        "light" => 0.28,
        "dark" => 0.64,
        _ => 0.45,
    }
}

/// "#5B5CF0", "5b5cf0" or the short "#fff"; None for anything else.
pub fn parse_hex(text: &str) -> Option<Rgba> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    let long: String = if t.chars().count() == 3 { t.chars().flat_map(|c| [c, c]).collect() } else { t.to_string() };
    if long.len() != 6 || !long.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(&long, 16).ok().map(Rgba::hex)
}

pub fn hex_text(c: Rgba) -> String {
    let part = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", part(c.r), part(c.g), part(c.b))
}

/// Hue, saturation and brightness, each 0 to 1. A grey has hue 0.
pub fn to_hsb(c: Rgba) -> (f64, f64, f64) {
    let high = c.r.max(c.g).max(c.b);
    let span = high - c.r.min(c.g).min(c.b);
    if span <= 0.0 {
        return (0.0, 0.0, high);
    }
    let sector = if high == c.r {
        (c.g - c.b) / span
    } else if high == c.g {
        2.0 + (c.b - c.r) / span
    } else {
        4.0 + (c.r - c.g) / span
    };
    ((sector / 6.0 + 1.0) % 1.0, span / high, high)
}

pub fn from_hsb(h: f64, s: f64, b: f64) -> Rgba {
    let part = |n: f64| {
        let k = (n + h * 6.0) % 6.0;
        b - b * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    Rgba::new(part(5.0), part(3.0), part(1.0), 1.0)
}

/// The colour of every drawing tool: each tool keeps its own, plus the last colours the user mixed.
/// `Prefs.inks` and `Prefs.own_inks` store it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolInks {
    map: BTreeMap<&'static str, Rgba>,
    /// Colours the user mixed, newest first, never one of Capio's own five.
    own: Vec<Rgba>,
}

impl ToolInks {
    /// The tools that have a colour. Blur has none.
    pub const TOOLS: [Tool; 6] = [Tool::Arrow, Tool::Rectangle, Tool::Pen, Tool::Text, Tool::Highlight, Tool::Number];
    pub const MAX_OWN: usize = 3;

    /// `legacy`: the one colour every tool had before 1.0; what a tool without a choice of its own uses.
    pub fn new(stored: &BTreeMap<String, String>, own: &[String], legacy: Rgba) -> ToolInks {
        let map = Self::TOOLS
            .into_iter()
            .map(|t| {
                // The marker was yellow by itself while the drawing colour was indigo; that stays its start.
                let start = if t == Tool::Highlight && legacy == Palette::INDIGO { Palette::YELLOW } else { legacy };
                (t.name(), stored.get(t.name()).and_then(|s| parse_hex(s)).unwrap_or(start))
            })
            .collect();
        Self::of(map, own.iter().filter_map(|s| parse_hex(s)).collect())
    }

    fn of(map: BTreeMap<&'static str, Rgba>, own: Vec<Rgba>) -> ToolInks {
        ToolInks { map, own: own.into_iter().filter(|c| !Self::is_built_in(*c)).take(Self::MAX_OWN).collect() }
    }

    pub fn is_built_in(c: Rgba) -> bool {
        Palette::ALL.iter().any(|(_, p)| hex_text(*p) == hex_text(c))
    }

    pub fn get(&self, tool: Tool) -> Rgba {
        self.map.get(tool.name()).copied().unwrap_or(Palette::INDIGO)
    }

    pub fn own(&self) -> &[Rgba] {
        &self.own
    }

    pub fn stored(&self) -> BTreeMap<String, String> {
        self.map.iter().map(|(t, c)| (t.to_string(), hex_text(*c))).collect()
    }

    pub fn stored_own(&self) -> Vec<String> {
        self.own.iter().map(|c| hex_text(*c)).collect()
    }

    pub fn setting(&self, color: Rgba, tool: Tool) -> ToolInks {
        if !Self::TOOLS.contains(&tool) {
            return self.clone();
        }
        let map = self.map.iter().map(|(t, c)| (*t, if *t == tool.name() { color } else { *c })).collect();
        Self::of(map, self.own.clone())
    }

    pub fn setting_all(&self, color: Rgba) -> ToolInks {
        Self::of(self.map.keys().map(|t| (*t, color)).collect(), self.own.clone())
    }

    /// Remembers a mixed colour once it is chosen (not while the user drags through the field).
    /// `mixed` is the one it was a moment ago, while the user is still looking: that one makes room.
    pub fn remembering(&self, color: Rgba, mixed: Option<Rgba>) -> ToolInks {
        let same = |a: Rgba, b: Rgba| hex_text(a) == hex_text(b);
        if Self::is_built_in(color) || self.own.iter().any(|c| same(*c, color)) {
            return self.clone();
        }
        let rest = self.own.iter().copied().filter(|c| !mixed.is_some_and(|m| same(m, *c)));
        Self::of(self.map.clone(), std::iter::once(color).chain(rest).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> ToolInks {
        ToolInks::new(&BTreeMap::new(), &[], Palette::INDIGO)
    }

    #[test]
    fn hex_and_hue_go_there_and_back() {
        assert_eq!(parse_hex("#5b5cf0"), Some(Palette::INDIGO));
        assert_eq!(parse_hex("fff").map(hex_text).as_deref(), Some("#FFFFFF"));
        assert!(parse_hex("#12345").is_none() && parse_hex("zzzzzz").is_none() && parse_hex("é1").is_none());
        for (name, c) in Palette::ALL {
            let (h, s, b) = to_hsb(c);
            assert_eq!(hex_text(from_hsb(h, s, b)), hex_text(c), "{name}");
        }
        assert_eq!(to_hsb(Rgba::hex(0x808080)).1, 0.0, "a grey has no saturation");
    }

    #[test]
    fn white_reads_on_every_accent() {
        let linear = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let lum = |c: Rgba| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
        let contrast = |a: Rgba, b: Rgba| (lum(a).max(lum(b)) + 0.05) / (lum(a).min(lum(b)) + 0.05);
        let white = Rgba::hex(0xFFFFFF);
        for a in Accent::ALL {
            let s = a.shades();
            assert!(contrast(s.base, white) >= 4.5 && contrast(s.track, white) >= 4.5, "{}", a.title());
            assert!(contrast(s.lit, Rgba::hex(0x1B232B)) >= 4.5, "{} on dark glass", a.title());
            assert_eq!(Accent::stored(a.name()), a);
        }
        assert_eq!(Accent::stored("yellow"), Accent::Indigo);
        assert_eq!(dim_alpha("x"), 0.45);
    }

    #[test]
    fn every_tool_keeps_its_own_colour() {
        let mixed = Rgba::hex(0x0EA5B7);
        for t in ToolInks::TOOLS {
            assert_eq!(fresh().get(t), if t == Tool::Highlight { Palette::YELLOW } else { Palette::INDIGO });
        }
        let red = ToolInks::new(&BTreeMap::new(), &[], Palette::RED);
        assert!(red.get(Tool::Text) == Palette::RED && red.get(Tool::Highlight) == Palette::RED, "the colour from before 1.0 stays");
        let inks = fresh().setting(mixed, Tool::Text).remembering(mixed, None);
        assert!(inks.get(Tool::Text) == mixed && inks.get(Tool::Arrow) == Palette::INDIGO && inks.own() == [mixed]);
        assert_eq!(ToolInks::new(&inks.stored(), &inks.stored_own(), Palette::INDIGO), inks, "colours survive a restart");
        assert!(ToolInks::TOOLS.iter().all(|t| inks.setting_all(Palette::GREEN).get(*t) == Palette::GREEN));
        assert_eq!(fresh().setting(mixed, Tool::Obfuscate), fresh(), "blur has no colour");
    }

    #[test]
    fn own_colours_are_the_last_three_without_doubles() {
        let mixed = Rgba::hex(0x0EA5B7);
        let one = fresh().remembering(mixed, None);
        assert_eq!(one.remembering(mixed, None).own().len(), 1);
        assert_eq!(one.remembering(Palette::RED, None).own(), [mixed]);
        let four = [1, 2, 3, 4].into_iter().fold(fresh(), |i, n| i.remembering(Rgba::hex(n), None));
        assert_eq!(four.stored_own(), ["#000004", "#000003", "#000002"]);
        assert_eq!(one.remembering(Rgba::hex(0x112233), Some(mixed)).stored_own(), ["#112233"], "still being mixed is one colour");
    }
}
