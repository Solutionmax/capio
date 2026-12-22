//! Mirrors CapioCore/UpdateNotes.swift: one line of the update feed as the update window shows it: a short name with
//! the rest under it, and what it is about. And the numbers of a version and a download in words.

/// What a note is about, for the picture next to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    Camera,
    Clipboard,
    Page,
    Sound,
    Drawing,
    Look,
    Recording,
    Sharing,
    Keys,
    Updates,
    Other,
}

/// Words that start like this belong to the topic; the first topic that fits wins.
const STEMS: [(Topic, &[&str]); 10] = [
    (Topic::Camera, &["camera", "webcam"]),
    (Topic::Clipboard, &["clipboard", "copied", "copy", "copies", "paste"]),
    (Topic::Page, &["page", "scroll"]),
    (Topic::Sound, &["sound", "microphone", "audio", "volume"]),
    (Topic::Drawing, &["draw", "arrow", "highlight", "colour", "color"]),
    (Topic::Look, &["dark", "light", "appearance", "animation"]),
    (Topic::Recording, &["record", "video", "gif", "trim", "screencast"]),
    (Topic::Sharing, &["link", "share", "sharing", "upload", "amfora", "server"]),
    (Topic::Keys, &["shortcut", "key"]),
    (Topic::Updates, &["update"]),
];

/// Longer than this is not a name but a story.
const LONGEST_TITLE: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateNote {
    /// None when the note does not start with something short enough.
    pub title: Option<String>,
    pub text: String,
    pub topic: Topic,
}

impl UpdateNote {
    fn new(note: &str, taken: &[Topic]) -> UpdateNote {
        let note = note.trim();
        let rest = match note.get(..5) {
            Some(start) if start.eq_ignore_ascii_case("new: ") => &note[5..],
            _ => note,
        };
        let rest = capital(rest);
        let topic = topic(&rest, taken);
        let first = rest.split_once(". ").map_or_else(|| undotted(&rest), |(first, _)| first.to_string());
        if first.chars().count() > LONGEST_TITLE {
            return UpdateNote { title: None, text: undotted(&rest), topic };
        }
        // What is left after the name and its full stop.
        let story = rest.get(first.len() + 1..).unwrap_or("").trim();
        UpdateNote { text: undotted(story), title: Some(first), topic }
    }

    /// All notes of a release. Neighbours get a different picture when their words allow it.
    pub fn all(notes: &[String]) -> Vec<UpdateNote> {
        notes.iter().fold(Vec::new(), |list, note| {
            let taken: Vec<Topic> = list.iter().map(|n: &UpdateNote| n.topic).collect();
            [list, vec![UpdateNote::new(note, &taken)]].concat()
        })
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The first word that says what it is about, passing over the topics that are taken.
fn topic(text: &str, taken: &[Topic]) -> Topic {
    let lower = text.to_lowercase();
    let found: Vec<Topic> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter_map(|w| STEMS.iter().find(|(_, stems)| stems.iter().any(|s| w.starts_with(s))).map(|(t, _)| *t))
        .collect();
    found.iter().find(|t| !taken.contains(t)).or(found.first()).copied().unwrap_or(Topic::Other)
}

/// One sentence goes without its full stop; two or more keep them.
fn undotted(s: &str) -> String {
    s.strip_suffix('.').filter(|_| !s.contains(". ")).unwrap_or(s).to_string()
}

/// "1.0" for 1.0.0; anything else stays as it is.
pub fn short(version: &str) -> String {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() == 3 && parts[2] == "0" { parts[..2].join(".") } else { version.to_string() }
}

/// "24 MB", and "2.1 MB" under ten.
pub fn megabytes(bytes: u64) -> String {
    format!("{} MB", megabytes_like(bytes, bytes))
}

/// Without the unit, with as many digits as `total` has: "11" of "24", "1.3" of "2.1".
pub fn megabytes_like(bytes: u64, total: u64) -> String {
    let n = bytes as f64 / 1_000_000.0;
    if total < 9_950_000 { format!("{n:.1}") } else { format!("{n:.0}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(notes: &[&str]) -> Vec<UpdateNote> {
        UpdateNote::all(&notes.iter().map(|n| n.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn a_note_has_a_name_and_a_story() {
        let long = "long ".repeat(40);
        let n = all(&[
            "New: clipboard history. Capio remembers the text and pictures you copy.",
            "Ubuntu: a screenshot now always reaches the clipboard, ready to paste.",
            "GIFs longer than a minute no longer stutter at the end.",
            &long,
            "Fixed. Again.",
            "",
        ]);
        assert_eq!(n[0].title.as_deref(), Some("Clipboard history"));
        assert_eq!(n[0].text, "Capio remembers the text and pictures you copy");
        assert_eq!(n[1].title, None, "one long sentence has no name");
        assert_eq!(n[1].text, "Ubuntu: a screenshot now always reaches the clipboard, ready to paste");
        assert_eq!((n[2].title.as_deref(), n[2].text.as_str()), (Some("GIFs longer than a minute no longer stutter at the end"), ""));
        assert_eq!(n[3].title, None);
        assert_eq!((n[4].title.as_deref(), n[4].text.as_str()), (Some("Fixed"), "Again"));
        assert_eq!(n[5].text, "");
        let topics: Vec<Topic> = n.iter().map(|n| n.topic).collect();
        assert_eq!(topics, [Topic::Clipboard, Topic::Clipboard, Topic::Recording, Topic::Other, Topic::Other, Topic::Other]);
    }

    #[test]
    fn neighbours_get_another_picture_when_the_words_allow_it() {
        let topics: Vec<Topic> = all(&["Copy a link", "Paste a link", "Paste"]).iter().map(|n| n.topic).collect();
        assert_eq!(topics, [Topic::Clipboard, Topic::Sharing, Topic::Clipboard]);
    }

    #[test]
    fn odd_notes_do_not_break() {
        for odd in ["é", "New: ", "nëw: ünïcode. Ça va.", ".", ". ", "…. x"] {
            let _ = all(&[odd]);
        }
        assert_eq!(all(&["ünïcode. Ça va."])[0].title.as_deref(), Some("Ünïcode"));
    }

    #[test]
    fn versions_and_sizes_in_words() {
        assert_eq!([short("1.0.0"), short("0.9.6"), short("1.0.0-beta.1"), short("1.0")], ["1.0", "0.9.6", "1.0.0-beta.1", "1.0"]);
        assert_eq!([megabytes(24_300_000), megabytes(2_100_000)], ["24 MB", "2.1 MB"]);
        assert_eq!([megabytes_like(1_260_000, 2_100_000), megabytes_like(11_000_000, 24_000_000)], ["1.3", "11"]);
    }
}
