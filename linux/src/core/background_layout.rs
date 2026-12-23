//! Mirrors CapioCore/BackgroundLayout.swift: what lies behind a screenshot, and where everything is then. It is painted in
//! `ui/background_paint.rs`.
use super::annotation::Rgba;
use super::geometry::{Rect, Size};
use serde::{Deserialize, Serialize};

/// The name is what is remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundFill {
    Morning,
    Lavender,
    Sea,
    Coral,
    Sage,
    White,
    Dark,
    Own,
}

impl BackgroundFill {
    pub const ALL: [BackgroundFill; 8] = [
        BackgroundFill::Morning,
        BackgroundFill::Lavender,
        BackgroundFill::Sea,
        BackgroundFill::Coral,
        BackgroundFill::Sage,
        BackgroundFill::White,
        BackgroundFill::Dark,
        BackgroundFill::Own,
    ];

    pub fn title(self) -> &'static str {
        match self {
            BackgroundFill::Morning => "Morning",
            BackgroundFill::Lavender => "Lavender",
            BackgroundFill::Sea => "Sea",
            BackgroundFill::Coral => "Coral",
            BackgroundFill::Sage => "Sage",
            BackgroundFill::White => "White",
            BackgroundFill::Dark => "Dark",
            BackgroundFill::Own => "From the picture",
        }
    }

    /// From the top left to the bottom right.
    pub fn stops(self) -> [Rgba; 3] {
        let of = |a, b, c| [Rgba::hex(a), Rgba::hex(b), Rgba::hex(c)];
        match self {
            BackgroundFill::Morning => of(0xFFE9D6, 0xF6BFB4, 0xB9A2DC),
            BackgroundFill::Lavender => of(0xDDE0FF, 0xA5A6FA, 0x635DE8),
            BackgroundFill::Sea => of(0xD7F0EC, 0x86C3C9, 0x2C7089),
            BackgroundFill::Coral => of(0xFFE3D3, 0xFFAA8C, 0xE35B45),
            BackgroundFill::Sage => of(0xEFF2E3, 0xBDCDA9, 0x71906F),
            BackgroundFill::White => of(0xFFFFFF, 0xFCFCFD, 0xF1F3F5),
            BackgroundFill::Dark | BackgroundFill::Own => of(0x3A424C, 0x232930, 0x14181D),
        }
    }
}

/// How a screenshot lies on its background. `space` and `corners` are shares of the picture, so the same style looks the
/// same on a small and on a large one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundChoice {
    pub fill: BackgroundFill,
    pub space: f64,
    pub corners: f64,
    pub has_shadow: bool,
}

pub const SPACES: (f64, f64) = (0.03, 0.28);
pub const CORNERS: (f64, f64) = (0.0, 0.06);

impl Default for BackgroundChoice {
    fn default() -> Self {
        BackgroundChoice { fill: BackgroundFill::Lavender, space: 0.11, corners: 0.022, has_shadow: true }
    }
}

impl BackgroundChoice {
    /// With `space` and `corners` in range.
    pub fn tidy(self) -> BackgroundChoice {
        let keep = |v: f64, other: f64, (low, high): (f64, f64)| if v.is_finite() { v } else { other }.clamp(low, high);
        BackgroundChoice { space: keep(self.space, 0.11, SPACES), corners: keep(self.corners, 0.022, CORNERS), ..self }
    }

    /// What was remembered (`Prefs::background`), or None when it makes no sense any more.
    pub fn from_stored(stored: &str) -> Option<BackgroundChoice> {
        serde_json::from_str::<BackgroundChoice>(stored).ok().map(BackgroundChoice::tidy)
    }

    pub fn stored(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub down: f64,
    pub blur: f64,
    pub alpha: f64,
}

/// Where everything is, in the points of the picture. The large view and the file both follow this.
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundLayout {
    /// With the background.
    pub size: Size,
    pub picture: Rect,
    pub corner: f64,
    /// A wide soft one and a small one close to the edge. None: empty.
    pub shadows: Vec<Shadow>,
}

impl BackgroundLayout {
    /// `is_cut`: the picture has see through edges (a window with its own corners and shadow). It keeps those and gets no others.
    /// `whole`: the size of all of it, when only a part of a long picture is on the screen; that part gets the same edge.
    pub fn new(size: Size, whole: Option<Size>, style: &BackgroundChoice, is_cut: bool) -> BackgroundLayout {
        let all = whole.unwrap_or(size);
        let unit = all.w.min(all.h).clamp(240.0, 1_200.0);
        let space = (unit * style.space).round();
        // No wider than there is room for, or it is cut off at the edge.
        let blur = (unit * 0.06).min(space * 0.9);
        let shadows = [Shadow { down: blur * 0.36, blur, alpha: 0.30 }, Shadow { down: unit * 0.0015, blur: unit * 0.006, alpha: 0.18 }];
        BackgroundLayout {
            size: Size::new(size.w + 2.0 * space, size.h + 2.0 * space),
            picture: Rect::new(space, space, size.w, size.h),
            corner: if is_cut { 0.0 } else { (unit * style.corners).min(size.w.min(size.h) / 2.0) },
            shadows: if is_cut || !style.has_shadow { Vec::new() } else { shadows.to_vec() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_goes_with_the_picture() {
        let (size, style) = (Size::new(800.0, 600.0), BackgroundChoice { fill: BackgroundFill::Sea, space: 0.1, corners: 0.03, has_shadow: true });
        let plain = BackgroundLayout::new(size, None, &style, false);
        assert_eq!((plain.size, plain.picture, plain.corner), (Size::new(920.0, 720.0), Rect::new(60.0, 60.0, 800.0, 600.0), 18.0));
        assert!(plain.shadows.len() == 2 && plain.shadows.iter().all(|s| s.down + s.blur < 60.0 * 1.3), "the shadow fits in the edge");
        let cut = BackgroundLayout::new(size, None, &style, true);
        assert!(cut.shadows.is_empty() && cut.corner == 0.0, "a cut out window keeps its own corners and shadow");
        let part = BackgroundLayout::new(Size::new(800.0, 400.0), Some(Size::new(800.0, 5_000.0)), &style, false);
        assert_eq!(part.picture.x, 80.0, "a part of a long picture gets the edge of all of it");
    }

    #[test]
    fn a_style_is_remembered() {
        let style = BackgroundChoice { fill: BackgroundFill::Own, space: 0.2, corners: 0.0, has_shadow: false };
        assert_eq!(BackgroundChoice::from_stored(&style.stored()), Some(style));
        let odd = BackgroundChoice { space: 9.0, corners: f64::NEG_INFINITY, ..style }.tidy();
        assert_eq!((odd.space, odd.corners), (0.28, 0.022), "never out of range");
        assert_eq!((BackgroundChoice::from_stored("{\"fill\":\"plaid\"}"), BackgroundChoice::from_stored("")), (None, None));
    }
}
