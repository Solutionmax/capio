//! Mirrors CapioCore/Shortcuts.swift. OWNER: data agent (A).
//! Shortcuts are GTK accelerators like "<Alt><Super>2" (the helper grabs them). Shown as "Alt Super 2".
use std::collections::BTreeMap;

pub const CONTROL: u32 = 1;
pub const ALT: u32 = 2;
pub const SHIFT: u32 = 4;
pub const SUPER: u32 = 8;

/// One system wide key combination: modifiers and the key's GTK name ("2", "a", "F5", "Page_Up").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: u32,
    pub key: String,
}

impl Shortcut {
    pub fn new(mods: u32, key: &str) -> Self {
        Shortcut { mods: mods & (CONTROL | ALT | SHIFT | SUPER), key: normal_key(key) }
    }

    /// Reads "<Control><Super>2", "<Primary><Alt>t", "<Shift><Super>Left". None for text that is no accelerator.
    pub fn parse(accel: &str) -> Option<Shortcut> {
        let mut rest = accel.trim();
        let mut mods = 0;
        while let Some(stripped) = rest.strip_prefix('<') {
            let end = stripped.find('>')?;
            mods |= modifier(&stripped[..end])?;
            rest = &stripped[end + 1..];
        }
        if rest.is_empty() || rest.contains(['<', '>', ' ']) {
            return None;
        }
        Some(Shortcut::new(mods, rest))
    }

    /// The accelerator in one fixed order, as stored in Settings and handed to the helper.
    pub fn accelerator(&self) -> String {
        let marks = [(CONTROL, "<Control>"), (ALT, "<Alt>"), (SHIFT, "<Shift>"), (SUPER, "<Super>")];
        let prefix: String = marks.iter().filter(|(m, _)| self.mods & m != 0).map(|(_, s)| *s).collect();
        format!("{prefix}{}", self.key)
    }

    /// A bare key or Shift plus a key would swallow normal typing in every app.
    pub fn is_valid(&self) -> bool {
        self.mods & (CONTROL | ALT | SUPER) != 0 && !self.key.is_empty()
    }

    /// "Ctrl Super 2", in the order Ubuntu writes them: Ctrl, Alt, Shift, Super, then the key.
    pub fn display(&self) -> String {
        self.parts().join(" ")
    }

    /// The same keys one by one, for a picture of each: "Super", "Page Up".
    pub fn parts(&self) -> Vec<String> {
        let marks = [(CONTROL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (SUPER, "Super")];
        let held = marks.iter().filter(|(m, _)| self.mods & m != 0).map(|(_, s)| s.to_string());
        held.chain([key_label(&self.key)]).collect()
    }

    /// Same keys, whatever the case of a letter.
    pub fn same_keys(&self, other: &Shortcut) -> bool {
        self.mods == other.mods && self.key.eq_ignore_ascii_case(&other.key)
    }
}

fn modifier(name: &str) -> Option<u32> {
    match name.to_ascii_lowercase().as_str() {
        "control" | "ctrl" | "ctl" | "primary" => Some(CONTROL),
        "alt" | "mod1" => Some(ALT),
        "shift" => Some(SHIFT),
        "super" | "mod4" | "meta" | "hyper" => Some(SUPER),
        _ => None,
    }
}

/// Letters in lower case, like GTK writes them; other key names as they are.
fn normal_key(key: &str) -> String {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => c.to_lowercase().collect(),
        _ => key.to_string(),
    }
}

/// " Super is the Windows key." after a sentence that names Super: on Ubuntu few people know that name.
pub fn super_hint(keys: &str) -> &'static str {
    if keys.contains("Super") { " Super is the Windows key." } else { "" }
}

/// What a key is called on screen: "2", "A", "Space", "F5", "Page Up", "←".
pub fn key_label(name: &str) -> String {
    let named = match name {
        "space" => "Space",
        "Return" => "Return",
        "KP_Enter" => "Enter",
        "Tab" => "Tab",
        "BackSpace" => "Backspace",
        "Delete" => "Delete",
        "Escape" => "Esc",
        "Left" => "←",
        "Right" => "→",
        "Up" => "↑",
        "Down" => "↓",
        "Page_Up" => "Page Up",
        "Page_Down" => "Page Down",
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "apostrophe" => "'",
        "grave" => "`",
        "minus" => "-",
        "equal" => "=",
        "bracketleft" => "[",
        "bracketright" => "]",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => c.to_uppercase().collect(),
        _ => name.replace('_', " "),
    }
}

/// What a system wide shortcut can start, in the order of the settings pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ShortcutAction {
    Area,
    Quick,
    Window,
    Screencast,
    Gif,
    /// The clipboard list; only grabbed while "Remember the clipboard" is on.
    Clipboard,
    /// 1.0: a page longer than the screen, scrolled and put together.
    FullPage,
    /// 1.1: only the text of an area; the last area once more; a picture at every click.
    Text,
    Again,
    Guide,
}

impl ShortcutAction {
    pub const COUNT: usize = 10;
    pub const ALL: [ShortcutAction; Self::COUNT] = [
        ShortcutAction::Area,
        ShortcutAction::Quick,
        ShortcutAction::Window,
        ShortcutAction::Screencast,
        ShortcutAction::Gif,
        ShortcutAction::Clipboard,
        ShortcutAction::FullPage,
        ShortcutAction::Text,
        ShortcutAction::Again,
        ShortcutAction::Guide,
    ];

    /// The action name in Settings and for the helper.
    pub fn name(self) -> &'static str {
        match self {
            ShortcutAction::Area => "area",
            ShortcutAction::Quick => "quick",
            ShortcutAction::Window => "window",
            ShortcutAction::Screencast => "screencast",
            ShortcutAction::Gif => "gif",
            ShortcutAction::Clipboard => "clipboard",
            ShortcutAction::FullPage => "full-page",
            ShortcutAction::Text => "text",
            ShortcutAction::Again => "again",
            ShortcutAction::Guide => "guide",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ShortcutAction::Area => "Screenshot",
            ShortcutAction::Quick => "Quick screenshot",
            ShortcutAction::Window => "Window screenshot",
            ShortcutAction::Screencast => "Record video",
            ShortcutAction::Gif => "Record GIF",
            ShortcutAction::Clipboard => "Clipboard",
            ShortcutAction::FullPage => "Full page",
            ShortcutAction::Text => "Text",
            ShortcutAction::Again => "Same area again",
            ShortcutAction::Guide => "Step guide",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            ShortcutAction::Area => "Drag an area or click a window",
            ShortcutAction::Quick => "Drag, let go, done",
            ShortcutAction::Window => "The window under the mouse, at once",
            ShortcutAction::Screencast | ShortcutAction::Gif => "Again to stop",
            ShortcutAction::Clipboard => "While Remember what you copy is on",
            ShortcutAction::FullPage => "The page scrolls by itself",
            ShortcutAction::Text => "Only the words, or the link in a QR code",
            ShortcutAction::Again => "The last area, at once",
            ShortcutAction::Guide => "A picture at every click. Again when you are done",
        }
    }

    /// Alt Super 1 to 9 (8 is GNOME's own), 0 and Alt Super V, from `prefs::DEFAULT_SHORTCUTS`.
    pub fn standard(self) -> Shortcut {
        let accel = crate::prefs::DEFAULT_SHORTCUTS.iter().find(|(a, _)| *a == self.name()).map(|(_, k)| *k).unwrap_or("");
        Shortcut::parse(accel).unwrap_or_else(|| Shortcut::new(0, ""))
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }
}

/// The user's choice per action. An action without an entry has no shortcut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutSet {
    keys: [Option<Shortcut>; ShortcutAction::COUNT],
}

impl ShortcutSet {
    pub fn standard() -> Self {
        ShortcutSet { keys: ShortcutAction::ALL.map(|a| Some(a.standard())) }
    }

    /// From Settings: "" means none. A missing or unreadable entry means the standard keys, unless another action
    /// already took them.
    pub fn from_stored(stored: &BTreeMap<String, String>) -> Self {
        let mut keys: [Option<Shortcut>; ShortcutAction::COUNT] = Default::default();
        let mut fallback = Vec::new();
        for action in ShortcutAction::ALL {
            match stored.get(action.name()).map(String::as_str) {
                Some("") => {}
                Some(raw) => match Shortcut::parse(raw).filter(Shortcut::is_valid) {
                    Some(s) if !keys.iter().flatten().any(|k| k.same_keys(&s)) => keys[action.index()] = Some(s),
                    _ => fallback.push(action),
                },
                None => fallback.push(action),
            }
        }
        for action in fallback {
            let s = action.standard();
            if !keys.iter().flatten().any(|k| k.same_keys(&s)) {
                keys[action.index()] = Some(s);
            }
        }
        ShortcutSet { keys }
    }

    /// Every action, "" for none, so nothing falls back to a default later.
    pub fn stored(&self) -> BTreeMap<String, String> {
        ShortcutAction::ALL
            .iter()
            .map(|a| (a.name().to_string(), self.get(*a).map(Shortcut::accelerator).unwrap_or_default()))
            .collect()
    }

    pub fn get(&self, action: ShortcutAction) -> Option<&Shortcut> {
        self.keys[action.index()].as_ref()
    }

    /// The other action that already uses these keys.
    pub fn owner(&self, shortcut: &Shortcut, besides: ShortcutAction) -> Option<ShortcutAction> {
        ShortcutAction::ALL.into_iter().find(|a| *a != besides && self.get(*a).is_some_and(|k| k.same_keys(shortcut)))
    }

    /// A copy with one action changed; None takes the shortcut away.
    pub fn setting(&self, shortcut: Option<Shortcut>, action: ShortcutAction) -> Self {
        let mut keys = self.keys.clone();
        keys[action.index()] = shortcut;
        ShortcutSet { keys }
    }
}

/// True when `shortcut` is one of the keys Ubuntu already uses (the accelerators read from GNOME's settings).
pub fn used_by_system(shortcut: &Shortcut, system: &[String]) -> bool {
    system.iter().filter_map(|a| Shortcut::parse(a)).any(|s| s.same_keys(shortcut))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn super_is_explained_only_when_named() {
        assert_eq!(super_hint("Alt Super 2"), " Super is the Windows key.");
        assert_eq!(super_hint("Ctrl Alt 2"), "");
    }

    #[test]
    fn reads_and_writes_accelerators() {
        let two = Shortcut::parse("<Control><Super>2").expect("parse");
        assert_eq!(two.display(), "Ctrl Super 2");
        assert_eq!(two.accelerator(), "<Control><Super>2");
        assert_eq!(Shortcut::parse("<Super><Primary>2"), Some(two.clone()), "order and Primary do not matter");
        let s = Shortcut::parse("<Shift><Alt>S").expect("parse");
        assert_eq!(s.display(), "Alt Shift S");
        assert_eq!(s.accelerator(), "<Alt><Shift>s");
        assert!(two.is_valid());
        assert!(!Shortcut::new(SHIFT, "s").is_valid() && !Shortcut::new(0, "s").is_valid(), "a shortcut needs Ctrl, Super or Alt");
        assert!(Shortcut::parse("<Bogus>2").is_none() && Shortcut::parse("").is_none() && Shortcut::parse("<Control>").is_none());
        assert_eq!(Shortcut::parse("<Control>comma").map(|s| s.display()).as_deref(), Some("Ctrl ,"));
        assert_eq!(Shortcut::parse("<Super>Page_Up").map(|s| s.display()).as_deref(), Some("Super Page Up"));
        assert_eq!(Shortcut::parse("<Super>Page_Up").map(|s| s.parts()), Some(vec!["Super".into(), "Page Up".into()]));
        assert_eq!(key_label("space"), "Space");
        assert_eq!(key_label("F5"), "F5");
        assert_eq!(key_label("Left"), "←");
        assert!(!two.display().contains('+'), "no plus signs between keys");
    }

    #[test]
    fn the_standard_set() {
        let std = ShortcutSet::standard();
        let two = Shortcut::parse("<Alt><Super>2").expect("parse");
        assert_eq!(two.display(), "Alt Super 2");
        assert_eq!(ShortcutSet::from_stored(&BTreeMap::new()), std, "no preferences means the standard keys");
        assert_eq!(ShortcutSet::from_stored(&std.stored()), std);
        assert_eq!(std.get(ShortcutAction::Area), Some(&two));
        let all: Vec<String> = ShortcutAction::ALL.iter().map(|a| a.standard().accelerator()).collect();
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), ShortcutAction::COUNT, "every action has standard keys of its own");
        assert_eq!(std.owner(&two, ShortcutAction::Quick), Some(ShortcutAction::Area), "double shortcut is found");
        assert_eq!(std.owner(&two, ShortcutAction::Area), None, "not against itself");
    }

    #[test]
    fn full_page_does_not_take_a_key_someone_already_uses() {
        let six = BTreeMap::from([("area".to_string(), "<Alt><Super>6".to_string())]);
        let set = ShortcutSet::from_stored(&six);
        assert!(set.get(ShortcutAction::FullPage).is_none() && set.get(ShortcutAction::Area).is_some());
    }

    #[test]
    fn changes_survive_settings() {
        let std = ShortcutSet::standard();
        let custom = std.setting(Shortcut::parse("<Alt><Shift>s"), ShortcutAction::Area).setting(None, ShortcutAction::Gif);
        assert_eq!(ShortcutSet::from_stored(&custom.stored()), custom);
        assert!(custom.get(ShortcutAction::Gif).is_none());
        assert_eq!(custom.get(ShortcutAction::Area).map(Shortcut::display).as_deref(), Some("Alt Shift S"));
        assert!(std.get(ShortcutAction::Gif).is_some(), "the original set is untouched");
        let garbage = BTreeMap::from([("area".to_string(), "garbage".to_string())]);
        assert_eq!(ShortcutSet::from_stored(&garbage).get(ShortcutAction::Area), Some(&ShortcutAction::Area.standard()));
        let clash = BTreeMap::from([("window".to_string(), "<Alt><Super>2".to_string())]);
        let set = ShortcutSet::from_stored(&clash);
        assert_eq!(set.get(ShortcutAction::Window), Some(&ShortcutAction::Area.standard()));
        assert!(set.get(ShortcutAction::Area).is_none(), "a standard key that is taken is not given twice");
        assert_eq!(set.get(ShortcutAction::Quick), Some(&ShortcutAction::Quick.standard()));
    }

    #[test]
    fn gnome_keys_are_recognised() {
        let system = vec!["<Super>Left".to_string(), "<Primary><Alt>t".to_string(), "Print".to_string()];
        assert!(used_by_system(&Shortcut::new(CONTROL | ALT, "T"), &system));
        assert!(used_by_system(&Shortcut::new(SUPER, "Left"), &system));
        assert!(!used_by_system(&Shortcut::new(CONTROL | SUPER, "2"), &system));
    }
}
