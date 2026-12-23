//! The clipboard history: what was copied, newest first. Mirrors CapioCore/ClipboardHistory.swift.
//! Only the list and its rules live here; reading the clipboard and the files on disk are in `crate::clips`.
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    Text,
    Image,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Clip {
    pub id: Uuid,
    pub kind: ClipKind,
    /// The copied text; for a picture its size, like "1240 × 680".
    pub text: String,
    /// A picture's file name in the clipboard folder, and the SHA-256 of its bytes (to spot the same one again).
    pub image: String,
    pub sum: String,
    /// The app that had the keyboard when this was copied.
    pub app: String,
    pub date: DateTime<Utc>,
    pub pinned: bool,
}

impl Default for Clip {
    fn default() -> Self {
        Clip {
            id: Uuid::new_v4(),
            kind: ClipKind::Text,
            text: String::new(),
            image: String::new(),
            sum: String::new(),
            app: String::new(),
            date: Utc::now(),
            pinned: false,
        }
    }
}

impl Clip {
    /// Text that is one web address and nothing else.
    pub fn is_link(&self) -> bool {
        let t = self.text.trim();
        self.kind == ClipKind::Text
            && (t.starts_with("https://") || t.starts_with("http://"))
            && t.len() > 8
            && !t.contains(char::is_whitespace)
    }

    fn same_content(&self, other: &Clip) -> bool {
        self.kind == other.kind
            && match self.kind {
                ClipKind::Text => self.text == other.text,
                ClipKind::Image => self.sum == other.sum,
            }
    }
}

/// The tabs of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipFilter {
    All,
    Text,
    Links,
    Images,
    Pinned,
}

impl ClipFilter {
    pub const ALL: [(ClipFilter, &'static str); 5] = [
        (ClipFilter::All, "All"),
        (ClipFilter::Text, "Text"),
        (ClipFilter::Links, "Links"),
        (ClipFilter::Images, "Images"),
        (ClipFilter::Pinned, "Pinned"),
    ];

    fn takes(self, c: &Clip) -> bool {
        match self {
            ClipFilter::All => true,
            ClipFilter::Text => c.kind == ClipKind::Text && !c.is_link(),
            ClipFilter::Links => c.is_link(),
            ClipFilter::Images => c.kind == ClipKind::Image,
            ClipFilter::Pinned => c.pinned,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Clips {
    /// Newest first.
    pub items: Vec<Clip>,
}

impl Clips {
    /// Puts a fresh copy on top. Something already in the list moves up instead (it keeps its pin, its app and
    /// its picture file). Returns the clip that was not needed, so its picture file can go.
    pub fn add(&mut self, clip: Clip) -> Option<Clip> {
        match self.items.iter().position(|c| c.same_content(&clip)) {
            Some(i) => {
                let mut old = self.items.remove(i);
                old.date = clip.date;
                self.items.insert(0, old);
                Some(clip)
            }
            None => {
                self.items.insert(0, clip);
                None
            }
        }
    }

    /// Text that is not wanted any more, unless it was pinned.
    pub fn forget(&mut self, text: &str) -> Option<Clip> {
        let i = self.items.iter().position(|c| c.kind == ClipKind::Text && !c.pinned && c.text == text)?;
        Some(self.items.remove(i))
    }

    /// Drops what is older than `days` (0: never) and what is beyond `keep` items. Pinned clips always stay and
    /// do not count. Returns what went.
    pub fn trim(&mut self, keep: usize, days: u32, now: DateTime<Utc>) -> Vec<Clip> {
        let mut kept = 0;
        let (stay, gone): (Vec<Clip>, Vec<Clip>) = std::mem::take(&mut self.items).into_iter().partition(|c| {
            if c.pinned {
                return true;
            }
            let fresh = days == 0 || now - c.date <= Duration::days(i64::from(days));
            kept += usize::from(fresh);
            fresh && kept <= keep
        });
        self.items = stay;
        gone
    }

    /// What the panel lists: pinned first, then newest first, through the tab and the search words.
    pub fn shown(&self, filter: ClipFilter, query: &str) -> Vec<&Clip> {
        let q = query.trim().to_lowercase();
        let hit = |c: &&Clip| {
            filter.takes(c) && (q.is_empty() || c.text.to_lowercase().contains(&q) || c.app.to_lowercase().contains(&q))
        };
        let (pinned, rest): (Vec<&Clip>, Vec<&Clip>) = self.items.iter().filter(hit).partition(|c| c.pinned);
        pinned.into_iter().chain(rest).collect()
    }

    pub fn toggle_pin(&mut self, id: Uuid) {
        if let Some(c) = self.items.iter_mut().find(|c| c.id == id) {
            c.pinned = !c.pinned;
        }
    }

    pub fn remove(&mut self, id: Uuid) -> Option<Clip> {
        let i = self.items.iter().position(|c| c.id == id)?;
        Some(self.items.remove(i))
    }
}

/// A picture that is taken now and goes on the clipboard a moment later, because it is still read or written.
#[derive(Clone, Copy, Debug)]
pub struct CopyTurn {
    /// How often something else than Capio had copied when it was taken, and the time.
    pub others: u64,
    pub time: Instant,
}

impl CopyTurn {
    /// Not over what was copied after it was taken. An older picture that took longer has to make place. `own`: when what
    /// Capio copied last was taken.
    pub fn may_copy(&self, others: u64, own: Option<Instant>) -> bool {
        others == self.others && own.is_none_or(|t| t <= self.time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str, days_ago: i64) -> Clip {
        Clip { text: t.into(), app: "Text Editor".into(), date: Utc::now() - Duration::days(days_ago), ..Clip::default() }
    }

    fn picture(sum: &str) -> Clip {
        Clip { kind: ClipKind::Image, text: "1240 × 680".into(), image: format!("{sum}.png"), sum: sum.into(), ..Clip::default() }
    }

    #[test]
    fn a_second_copy_of_the_same_thing_moves_up() {
        let mut clips = Clips::default();
        assert!(clips.add(text("one", 3)).is_none());
        clips.add(text("two", 2));
        clips.toggle_pin(clips.items[1].id);
        let again = clips.add(text("one", 0));
        assert_eq!(again.map(|c| c.text).as_deref(), Some("one"), "the spare copy comes back");
        assert_eq!(clips.items.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        assert!(clips.items[0].pinned, "it kept its pin");
        clips.add(picture("aa"));
        assert_eq!(clips.add(picture("aa")).map(|c| c.sum).as_deref(), Some("aa"));
        clips.add(picture("bb"));
        assert_eq!(clips.items.len(), 4);
    }

    #[test]
    fn a_slow_picture_does_not_go_over_what_was_copied_after_it() {
        let time = Instant::now();
        let (turn, second) = (CopyTurn { others: 5, time }, std::time::Duration::from_secs(1));
        assert!(turn.may_copy(5, None) && turn.may_copy(5, Some(time)), "nothing came after it");
        assert!(!turn.may_copy(6, None), "what was copied in another app stays");
        assert!(!turn.may_copy(5, Some(time + second)), "a newer picture of Capio stays");
        let newer = CopyTurn { others: 5, time: time + second };
        assert!(newer.may_copy(5, Some(time)), "an older picture that took longer makes place");
    }

    #[test]
    fn what_is_not_wanted_any_more_goes_unless_it_was_pinned() {
        let mut clips = Clips::default();
        clips.add(text("one", 1));
        clips.add(text("two", 0));
        clips.toggle_pin(clips.items[0].id);
        assert_eq!(clips.forget("one").map(|c| c.text).as_deref(), Some("one"));
        assert!(clips.forget("two").is_none() && clips.forget("three").is_none() && clips.items.len() == 1);
    }

    #[test]
    fn trimming_spares_pinned_clips() {
        let mut clips = Clips::default();
        for (t, age) in [("old", 40), ("week", 6), ("c", 2), ("b", 1), ("a", 0)] {
            clips.items.insert(0, text(t, age));
        }
        clips.toggle_pin(clips.items[4].id);
        let gone = clips.trim(2, 30, Utc::now());
        assert_eq!(gone.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["c", "week"]);
        assert_eq!(clips.items.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "b", "old"]);
        clips.toggle_pin(clips.items[2].id);
        assert_eq!(clips.trim(200, 30, Utc::now()).len(), 1, "40 days is too old once it is not pinned");
        assert!(clips.trim(200, 0, Utc::now() + Duration::days(999)).is_empty(), "0 days keeps forever");
    }

    #[test]
    fn tabs_search_and_links() {
        let mut clips = Clips::default();
        clips.add(text("Calle de la Luna 14", 0));
        clips.add(text(" https://share.example.net/v/k3f9q2 ", 0));
        clips.add(text("see https://example.net for more", 0));
        clips.add(picture("aa"));
        clips.toggle_pin(clips.items[3].id);
        let shown = |f, q| clips.shown(f, q).iter().map(|c| c.text.trim().to_string()).collect::<Vec<_>>();
        assert_eq!(shown(ClipFilter::All, "")[0], "Calle de la Luna 14", "pinned first");
        assert_eq!(shown(ClipFilter::Links, ""), ["https://share.example.net/v/k3f9q2"]);
        assert_eq!(shown(ClipFilter::Text, "").len(), 2, "a sentence with a link in it is text");
        assert_eq!(shown(ClipFilter::Images, ""), ["1240 × 680"]);
        assert_eq!(shown(ClipFilter::Pinned, ""), ["Calle de la Luna 14"]);
        assert_eq!(shown(ClipFilter::All, "LUNA"), ["Calle de la Luna 14"]);
        assert_eq!(shown(ClipFilter::All, "text editor").len(), 3, "the app name is searched too");
        assert!(!text("http://", 0).is_link() && !picture("aa").is_link());
    }

    #[test]
    fn the_list_survives_the_file() {
        let mut clips = Clips::default();
        clips.add(text("one", 0));
        clips.add(picture("aa"));
        let json = serde_json::to_string(&clips).unwrap();
        assert!(json.starts_with('['), "a plain list");
        assert_eq!(serde_json::from_str::<Clips>(&json).unwrap(), clips);
    }
}
