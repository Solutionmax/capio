//! Mirrors CapioCore/SameArea.swift: the last area of every screen, for the same picture once more, and where two pictures of
//! it go when they become one.
use super::geometry::{Rect, Size};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Kept in the preferences.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LastAreas {
    /// Of a screen by its name: x, y, width and height in logical pixels from its top left corner.
    areas: BTreeMap<String, [f64; 4]>,
    last: Option<String>,
}

impl LastAreas {
    pub fn keeping(&self, area: &Rect, screen: &str) -> LastAreas {
        let mut areas = self.areas.clone();
        areas.insert(screen.into(), [area.x, area.y, area.w, area.h]);
        LastAreas { areas, last: Some(screen.into()) }
    }

    /// The one on the screen with the pointer, else the very last one. None when that screen is gone or the area no longer fits on
    /// it. `screens`: the ones there are now, with their size.
    pub fn pick(&self, pointer: Option<&str>, screens: &[(String, Size)]) -> Option<(String, Rect)> {
        let name = pointer.into_iter().chain(self.last.as_deref()).find(|s| self.areas.contains_key(*s))?;
        let [x, y, w, h] = *self.areas.get(name)?;
        let size = screens.iter().find(|(s, _)| s == name).map(|(_, size)| *size)?;
        let fits = w >= 1.0 && h >= 1.0 && x >= -0.5 && y >= -0.5 && x + w <= size.w + 0.5 && y + h <= size.h + 0.5;
        fits.then(|| (name.to_string(), Rect::new(x, y, w, h)))
    }
}

/// Between two pictures of one area.
pub const PAIR_GAP: f64 = 14.0;

/// Wide pictures go under each other, tall ones side by side: the size of the two together, and where each goes.
pub fn pair(size: Size) -> (Size, Rect, Rect) {
    let first = Rect::new(0.0, 0.0, size.w, size.h);
    if size.w > size.h {
        return (Size::new(size.w, 2.0 * size.h + PAIR_GAP), first, first.offset(0.0, size.h + PAIR_GAP));
    }
    (Size::new(2.0 * size.w + PAIR_GAP, size.h), first, first.offset(size.w + PAIR_GAP, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_area_again() {
        let area = Rect::new(84.0, 239.0, 426.0, 366.0);
        let screens = [("A".to_string(), Size::new(1440.0, 900.0)), ("B".to_string(), Size::new(400.0, 300.0))];
        let small = Rect::new(1.0, 2.0, 30.0, 40.0);
        let areas = LastAreas::default().keeping(&small, "B").keeping(&area, "A");
        let at = |r: Option<(String, Rect)>| r.map(|(_, a)| a);
        assert!(LastAreas::default().pick(Some("A"), &screens).is_none());
        assert_eq!(at(areas.pick(Some("B"), &screens)), Some(small));
        assert_eq!(areas.pick(Some("C"), &screens).map(|(s, _)| s).as_deref(), Some("A"));
        assert_eq!(at(areas.pick(None, &screens)), Some(area));
        assert!(areas.pick(Some("A"), &screens[1..]).is_none(), "a screen that is gone");
        assert!(areas.keeping(&area, "B").pick(Some("B"), &screens).is_none(), "a screen that is too small");
        let kept = serde_json::to_string(&areas).expect("json");
        assert_eq!(serde_json::from_str::<LastAreas>(&kept).expect("areas"), areas);
    }

    #[test]
    fn wide_ones_go_under_each_other_and_tall_ones_side_by_side() {
        assert_eq!(pair(Size::new(400.0, 300.0)), (Size::new(400.0, 614.0), Rect::new(0.0, 0.0, 400.0, 300.0), Rect::new(0.0, 314.0, 400.0, 300.0)));
        assert_eq!(pair(Size::new(300.0, 400.0)).2, Rect::new(314.0, 0.0, 300.0, 400.0));
    }
}
