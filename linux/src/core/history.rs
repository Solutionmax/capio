//! Mirrors CapioCore/History.swift. OWNER: data agent (A). The two types below are shared; keep their fields.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureKind {
    Screenshot,
    Screencast,
    Gif,
}

impl CaptureKind {
    pub fn extension(self) -> &'static str {
        match self {
            CaptureKind::Screenshot => "png",
            CaptureKind::Screencast => "mp4",
            CaptureKind::Gif => "gif",
        }
    }
    /// "Screenshot", "Screencast", "GIF": in notices and window titles.
    pub fn title(self) -> &'static str {
        match self {
            CaptureKind::Screenshot => "Screenshot",
            CaptureKind::Screencast => "Screencast",
            CaptureKind::Gif => "GIF",
        }
    }
}

/// One capture on disk, plus where it went in Amfora.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRecord {
    pub id: Uuid,
    pub file_name: String,
    pub kind: CaptureKind,
    pub created_at: DateTime<Utc>,
    pub bytes: i64,
    pub pixel_width: u32,
    pub pixel_height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amfora_file_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amfora_share_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_text: Option<String>,
    /// When the link was made; None for links from before 0.5, which count from `created_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploaded_at: Option<DateTime<Utc>>,
}

/// A link lives a week; then the share and the file leave Amfora and the capture stays on this computer only.
pub const LINK_LIFETIME_SECS: i64 = 7 * 86_400;

impl CaptureRecord {
    pub fn new(
        file_name: String,
        kind: CaptureKind,
        created_at: DateTime<Utc>,
        bytes: i64,
        pixel_width: u32,
        pixel_height: u32,
        duration: Option<f64>,
    ) -> Self {
        CaptureRecord {
            id: Uuid::new_v4(),
            file_name,
            kind,
            created_at,
            bytes,
            pixel_width,
            pixel_height,
            duration,
            link: None,
            amfora_file_id: None,
            amfora_share_id: None,
            ocr_text: None,
            uploaded_at: None,
        }
    }

    pub fn uploaded(&self, link: &str, file_id: &str, share_id: &str, at: DateTime<Utc>) -> Self {
        CaptureRecord {
            link: Some(link.to_string()),
            amfora_file_id: Some(file_id.to_string()),
            amfora_share_id: Some(share_id.to_string()),
            uploaded_at: Some(at),
            ..self.clone()
        }
    }

    /// A link from before 0.5 has no upload time; it gets its own week from `now` instead of vanishing at once.
    pub fn stamping_legacy_link(&self, now: DateTime<Utc>) -> Self {
        if self.link.is_none() || self.uploaded_at.is_some() {
            return self.clone();
        }
        CaptureRecord { uploaded_at: Some(now), ..self.clone() }
    }

    /// Whether the link belongs to the Amfora at `base` (the address in Settings may have changed since).
    pub fn link_is_on(&self, base: &str) -> bool {
        let Some(link) = &self.link else { return false };
        match (crate::core::amfora::url_host(link), crate::core::amfora::url_host(base)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }

    fn link_age_secs(&self, now: DateTime<Utc>) -> f64 {
        let since = self.uploaded_at.unwrap_or(self.created_at);
        (now - since).num_milliseconds() as f64 / 1000.0
    }

    /// Whether the link is a week old and should be taken off Amfora.
    pub fn link_expired(&self, now: DateTime<Utc>) -> bool {
        self.link.is_some() && self.link_age_secs(now) >= LINK_LIFETIME_SECS as f64
    }

    /// "6 days left", "3 hours left" for a capture with a link; None without one. Rounded up, so a fresh link has 7 days.
    pub fn link_time_left(&self, now: DateTime<Utc>) -> Option<String> {
        self.link.as_ref()?;
        let left = LINK_LIFETIME_SECS as f64 - self.link_age_secs(now);
        if left <= 0.0 {
            return Some("Ends soon".into()); // due; the hourly sweep takes it down
        }
        let hours = (left / 3_600.0).ceil() as i64;
        if hours < 24 {
            return Some(if hours == 1 { "1 hour left".into() } else { format!("{hours} hours left") });
        }
        let days = (left / 86_400.0).ceil() as i64;
        Some(if days == 1 { "1 day left".into() } else { format!("{days} days left") })
    }

    pub fn without_upload(&self) -> Self {
        CaptureRecord { link: None, amfora_file_id: None, amfora_share_id: None, uploaded_at: None, ..self.clone() }
    }

    /// The same capture after Trim Video: new size and length, the link (to the old video) left as it was.
    pub fn trimmed(&self, bytes: i64, duration: f64) -> Self {
        CaptureRecord { bytes, duration: Some(duration), ..self.clone() }
    }

    pub fn with_ocr_text(&self, text: &str) -> Self {
        CaptureRecord { ocr_text: Some(text.to_string()), ..self.clone() }
    }
}

/// What runs on captures right now. Some work must not overlap on one capture: a link made while the file is being
/// trimmed would upload the old video and then sit on the trimmed one; a trim during an upload swaps the file under it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureWork {
    uploading: HashSet<Uuid>,
    trimming: HashSet<Uuid>,
}

impl CaptureWork {
    pub fn is_uploading(&self, id: Uuid) -> bool {
        self.uploading.contains(&id)
    }
    pub fn is_trimming(&self, id: Uuid) -> bool {
        self.trimming.contains(&id)
    }
    /// Uploading and trimming both need the file to themselves; deleting waits for either.
    pub fn is_busy(&self, id: Uuid) -> bool {
        self.is_uploading(id) || self.is_trimming(id)
    }
    /// Starts an upload; false (nothing changes) while that capture is uploading or being trimmed.
    pub fn begin_upload(&mut self, id: Uuid) -> bool {
        !self.is_busy(id) && self.uploading.insert(id)
    }
    /// Starts a trim; false (nothing changes) while that capture is uploading or being trimmed.
    pub fn begin_trim(&mut self, id: Uuid) -> bool {
        !self.is_busy(id) && self.trimming.insert(id)
    }
    pub fn end_upload(&mut self, id: Uuid) {
        self.uploading.remove(&id);
    }
    pub fn end_trim(&mut self, id: Uuid) {
        self.trimming.remove(&id);
    }
}

#[derive(Serialize, Deserialize)]
struct HistoryFile {
    version: u32,
    records: Vec<CaptureRecord>,
}

/// The capture index. Newest first. Writes are atomic; a file it cannot read is set aside, never overwritten.
pub struct HistoryStore {
    path: PathBuf,
    records: Vec<CaptureRecord>,
    set_aside: Option<PathBuf>,
    /// Why the index must not be written: it could not be read (not just missing), or a newer Capio wrote it.
    /// Writing would replace it with what this run knows, and the link ids in it would be lost.
    locked: Option<String>,
}

/// The index format this Capio writes.
const HISTORY_VERSION: u32 = 1;

impl HistoryStore {
    pub fn open(path: &Path) -> Self {
        let mut store = HistoryStore { path: path.to_path_buf(), records: Vec::new(), set_aside: None, locked: None };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return store,
            Err(e) => {
                store.locked = Some(format!("The history could not be read ({e}), so Capio leaves it as it is."));
                return store;
            }
        };
        let version = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|v| v.get("version")?.as_u64())
            .unwrap_or(0);
        if version > u64::from(HISTORY_VERSION) {
            store.locked = Some("A newer Capio wrote the history, so this one leaves it as it is.".into());
            return store;
        }
        match serde_json::from_slice::<HistoryFile>(&bytes) {
            Ok(file) => {
                let mut records = file.records;
                records.sort_by(|a, b| b.created_at.cmp(&a.created_at));
                store.records = records;
            }
            Err(_) => {
                let aside = path.with_extension(format!("unreadable-{}.json", Utc::now().timestamp()));
                if std::fs::rename(path, &aside).is_ok() {
                    store.set_aside = Some(aside);
                }
            }
        }
        store
    }

    pub fn records(&self) -> &[CaptureRecord] {
        &self.records
    }

    /// Set when the index could not be read and was moved to this path.
    pub fn set_aside(&self) -> Option<&Path> {
        self.set_aside.as_deref()
    }

    pub fn record(&self, id: Uuid) -> Option<&CaptureRecord> {
        self.records.iter().find(|r| r.id == id)
    }

    pub fn add(&mut self, r: CaptureRecord) -> std::io::Result<()> {
        let next = std::iter::once(r.clone()).chain(self.records.iter().filter(|x| x.id != r.id).cloned()).collect();
        self.commit(next)
    }

    pub fn replace(&mut self, r: CaptureRecord) -> std::io::Result<()> {
        if self.record(r.id).is_none() {
            return Ok(());
        }
        let next = self.records.iter().map(|x| if x.id == r.id { r.clone() } else { x.clone() }).collect();
        self.commit(next)
    }

    pub fn remove(&mut self, id: Uuid) -> std::io::Result<()> {
        let next = self.records.iter().filter(|x| x.id != id).cloned().collect();
        self.commit(next)
    }

    fn commit(&mut self, next: Vec<CaptureRecord>) -> std::io::Result<()> {
        if let Some(why) = &self.locked {
            return Err(std::io::Error::other(why.clone()));
        }
        let file = HistoryFile { version: HISTORY_VERSION, records: next };
        let bytes = serde_json::to_vec_pretty(&file).map_err(std::io::Error::other)?;
        crate::prefs::write_atomic(&self.path, &bytes)?;
        self.records = file.records;
        Ok(())
    }
}

/// Captures whose link is a week old, in the order given.
pub fn expired_links(records: &[CaptureRecord], now: DateTime<Utc>) -> Vec<CaptureRecord> {
    records.iter().filter(|r| r.link_expired(now)).cloned().collect()
}

/// Filter by kind, by having a public link, and a free text query over the name, the link and the recognised text.
pub fn filter(records: &[CaptureRecord], kind: Option<CaptureKind>, query: &str, public_only: bool) -> Vec<CaptureRecord> {
    let q = fold(query.trim());
    records
        .iter()
        .filter(|r| kind.is_none_or(|k| r.kind == k))
        .filter(|r| !public_only || r.link.is_some())
        .filter(|r| {
            if q.is_empty() {
                return true;
            }
            let hay = [r.file_name.as_str(), r.link.as_deref().unwrap_or(""), r.ocr_text.as_deref().unwrap_or("")].join("\n");
            fold(&hay).contains(&q)
        })
        .cloned()
        .collect()
}

/// What the given captures take on disk together, for the footer of the overview.
pub fn total_bytes(records: &[CaptureRecord]) -> i64 {
    records.iter().map(|r| r.bytes.max(0)).sum()
}

/// Lower case without accents, so "nordhAVEN" finds "Nordhaven" and "cafe" finds "café".
fn fold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).map(strip_accent).collect()
}

fn strip_accent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'š' | 'ş' => 's',
        'ť' | 'ţ' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// File names and the short texts around captures (CaptureNaming on the Mac).
pub mod naming {
    use super::{CaptureKind, CaptureRecord};
    use chrono::{DateTime, Datelike, Local, TimeZone, Utc};

    /// "Capio 2026-11-21 at 10.42.31.png", with " (2)" and up when the name is taken.
    /// `ext` is for a screenshot saved as something other than PNG.
    pub fn file_name(kind: CaptureKind, ext: Option<&str>, date: DateTime<Utc>, is_taken: impl Fn(&str) -> bool) -> String {
        let stem = format!("Capio {}", date.with_timezone(&Local).format("%Y-%m-%d at %H.%M.%S"));
        let ext = ext.unwrap_or(kind.extension());
        let first = format!("{stem}.{ext}");
        if !is_taken(&first) {
            return first;
        }
        let n = (2u32..).find(|n| !is_taken(&format!("{stem} ({n}).{ext}"))).unwrap_or(2);
        format!("{stem} ({n}).{ext}")
    }

    /// "214 KB", "1.2 MB", "1.4 GB": decimal units, like the Files app.
    pub fn size(bytes: i64) -> String {
        if bytes == 0 {
            return "Zero KB".into();
        }
        if bytes.abs() < 1_000 {
            return if bytes == 1 { "1 byte".into() } else { format!("{bytes} bytes") };
        }
        const UNITS: [(f64, &str, usize); 4] = [(1e3, "KB", 0), (1e6, "MB", 1), (1e9, "GB", 2), (1e12, "TB", 2)];
        let b = bytes as f64;
        let mut i = UNITS.iter().rposition(|(scale, _, _)| b.abs() >= *scale).unwrap_or(0);
        loop {
            let (scale, unit, digits) = UNITS[i];
            let text = trim_zeros(&format!("{:.*}", digits, b / scale));
            if text == "1000" && i + 1 < UNITS.len() {
                i += 1;
                continue;
            }
            return format!("{text} {unit}");
        }
    }

    fn trim_zeros(s: &str) -> String {
        if !s.contains('.') {
            return s.to_string();
        }
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }

    /// "Today 10:42", "Yesterday 16:20", "Thu 19 Nov"; with the year once it is another year.
    pub fn when(date: DateTime<Utc>) -> String {
        when_in(date, Utc::now(), &Local)
    }

    pub fn when_in<Tz: TimeZone>(date: DateTime<Utc>, now: DateTime<Utc>, tz: &Tz) -> String
    where
        Tz::Offset: std::fmt::Display,
    {
        let d = date.with_timezone(tz);
        let n = now.with_timezone(tz);
        let days = (n.date_naive() - d.date_naive()).num_days();
        if days == 0 || days == 1 {
            let word = if days == 0 { "Today" } else { "Yesterday" };
            return format!("{word} {}", d.format("%H:%M"));
        }
        if d.year() == n.year() { d.format("%a %-d %b").to_string() } else { d.format("%-d %b %Y").to_string() }
    }

    /// "Screencast 30 Nov 10:42": a capture in a window title.
    pub fn title(r: &CaptureRecord) -> String {
        title_in(r, &Local)
    }

    pub fn title_in<Tz: TimeZone>(r: &CaptureRecord, tz: &Tz) -> String
    where
        Tz::Offset: std::fmt::Display,
    {
        format!("{} {}", r.kind.title(), r.created_at.with_timezone(tz).format("%-d %b %H:%M"))
    }

    /// The second line of the saved notice: "On this computer · 1.2 MB · copied to the clipboard" for a screenshot,
    /// "On this computer · 196 MB · 12:27" for a screencast or GIF.
    pub fn saved_detail(r: &CaptureRecord) -> String {
        let mut parts = vec!["On this computer".to_string(), size(r.bytes)];
        if r.kind == CaptureKind::Screenshot {
            parts.push("copied to the clipboard".into());
        } else if let Some(d) = r.duration {
            parts.push(duration(d));
        }
        parts.join(" · ")
    }

    /// "64% of 196 MB" while a link is being made.
    pub fn upload_progress(p: f64, bytes: i64) -> String {
        format!("{}% of {}", (p.clamp(0.0, 1.0) * 100.0).round() as i64, size(bytes))
    }

    /// "0:48", "2:10", "1:02:03".
    pub fn duration(seconds: f64) -> String {
        let s = seconds.round().max(0.0) as i64;
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
    }
}

#[cfg(test)]
mod tests {
    use super::naming::*;
    use super::*;
    use chrono::TimeZone;

    fn t0() -> DateTime<Utc> {
        Utc.timestamp_opt(1_795_000_000, 0).single().expect("time")
    }
    fn secs(s: i64) -> chrono::Duration {
        chrono::Duration::seconds(s)
    }
    fn rec(name: &str, kind: CaptureKind, at: DateTime<Utc>, bytes: i64) -> CaptureRecord {
        CaptureRecord::new(name.into(), kind, at, bytes, 10, 10, None)
    }
    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("capio-test-{tag}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&d).expect("temp dir");
        d
    }

    #[test]
    fn history_store_round_trip() {
        let dir = temp_dir("history");
        let index = dir.join("history.json");
        let older = rec("Capio a.png", CaptureKind::Screenshot, t0(), 1000).with_ocr_text("Invoice Nordhaven");
        let newer = CaptureRecord { duration: Some(48.0), ..rec("Capio b.mp4", CaptureKind::Screencast, t0() + secs(60), 5000) };
        let mut store = HistoryStore::open(&index);
        assert!(store.records().is_empty(), "fresh index is empty");
        store.add(older.clone()).expect("add");
        store.add(newer.clone()).expect("add");
        assert_eq!(store.records().iter().map(|r| r.id).collect::<Vec<_>>(), vec![newer.id, older.id], "newest first");
        store.replace(older.uploaded("https://x/e/1", "1", "s", t0())).expect("replace");
        let mut reread = HistoryStore::open(&index);
        assert_eq!(reread.records().len(), 2);
        assert_eq!(reread.record(older.id).and_then(|r| r.link.clone()).as_deref(), Some("https://x/e/1"), "survives a reload");
        assert_eq!(reread.record(older.id).and_then(|r| r.uploaded_at), Some(t0()), "the upload time survives a reload");
        let ids = |v: Vec<CaptureRecord>| v.iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids(filter(reread.records(), None, "nordhAVEN", false)), vec![older.id], "query searches recognised text");
        assert_eq!(ids(filter(reread.records(), Some(CaptureKind::Screencast), "", false)), vec![newer.id], "kind filter");
        assert!(reread.record(older.id).map(|r| r.without_upload().link.is_none()).unwrap_or(false));
        reread.remove(newer.id).expect("remove");
        assert_eq!(ids(HistoryStore::open(&index).records().to_vec()), vec![older.id], "remove persists");
        std::fs::write(&index, b"{not json").expect("write");
        let broken = HistoryStore::open(&index);
        let aside = broken.set_aside().map(Path::to_path_buf);
        assert!(broken.records().is_empty() && aside.as_ref().is_some_and(|p| p.exists()), "unreadable index is set aside");
        assert!(!index.exists(), "the unreadable file is moved, never overwritten");
        let newer = br#"{"version":2,"records":[],"tags":["from a newer Capio"]}"#;
        std::fs::write(&index, newer).expect("write");
        let mut locked = HistoryStore::open(&index);
        assert!(locked.add(older.clone()).is_err(), "a newer index is not written over");
        assert_eq!(std::fs::read(&index).expect("read"), newer, "and stays as it was");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn links_live_seven_days() {
        let week = LINK_LIFETIME_SECS;
        assert_eq!(week, 7 * 86_400);
        let older = rec("Capio a.png", CaptureKind::Screenshot, t0(), 1000);
        let newer = rec("Capio b.mp4", CaptureKind::Screencast, t0() + secs(60), 5000);
        let shared = older.uploaded("https://x/v/a", "f", "s", t0());
        assert!(!shared.link_expired(t0() + secs(week - 60)), "still works just before the seventh day ends");
        assert!(shared.link_expired(t0() + secs(week)), "after seven days the link is due");
        assert!(!older.link_expired(t0() + secs(30 * 86_400)), "without a link it never expires");
        let legacy = CaptureRecord {
            link: Some("https://x/e/2".into()),
            amfora_file_id: Some("f2".into()),
            amfora_share_id: Some("s2".into()),
            ..rec("Capio c.gif", CaptureKind::Gif, t0(), 1)
        };
        assert!(legacy.uploaded_at.is_none() && legacy.link_expired(t0() + secs(week + 1)), "a 0.4 link counts from the capture");
        let due = expired_links(&[shared.clone(), newer.clone(), legacy.clone()], t0() + secs(week + 1));
        assert_eq!(due.iter().map(|r| r.id).collect::<Vec<_>>(), vec![older.id, legacy.id], "only due links are picked");
        assert!(shared.without_upload().uploaded_at.is_none(), "removing the link clears the upload time");
        let public = filter(&[shared.clone(), newer.clone(), legacy.clone()], None, "", true);
        assert_eq!(public.iter().map(|r| r.id).collect::<Vec<_>>(), vec![shared.id, legacy.id], "public filter");
        let left = |s: i64| shared.link_time_left(t0() + secs(s));
        assert_eq!(left(60).as_deref(), Some("7 days left"));
        assert_eq!(left(86_400 + 60).as_deref(), Some("6 days left"));
        assert_eq!(left(week - 86_400).as_deref(), Some("1 day left"));
        assert_eq!(left(week - 3 * 3_600).as_deref(), Some("3 hours left"));
        assert_eq!(left(week - 60).as_deref(), Some("1 hour left"));
        assert_eq!(left(week + 1).as_deref(), Some("Ends soon"));
        assert_eq!(newer.link_time_left(t0()), None, "a local capture has no time left");
        let stamped = legacy.stamping_legacy_link(t0() + secs(30 * 86_400));
        assert_eq!(stamped.uploaded_at, Some(t0() + secs(30 * 86_400)));
        assert!(!stamped.link_expired(t0() + secs(31 * 86_400)), "a 0.4 link gets its own week once 0.5 starts");
        assert_eq!(shared.stamping_legacy_link(t0() + secs(99)).uploaded_at, Some(t0()), "new links stay");
        assert_eq!(older.stamping_legacy_link(t0()).uploaded_at, None, "local captures stay");
        assert!(shared.link_is_on("https://x") && !shared.link_is_on("https://other.example") && !older.link_is_on("https://x"));
    }

    #[test]
    fn a_mac_history_still_loads() {
        let dir = temp_dir("legacy");
        let index = dir.join("history.json");
        let json = r#"{"version":1,"records":[{"id":"6F9619FF-8B86-D011-B42D-00C04FC964FF","fileName":"Capio d.png","kind":"screenshot","createdAt":"2026-11-20T10:00:00Z","bytes":10,"pixelWidth":2,"pixelHeight":2,"link":"https://x/e/3","amforaFileId":"f3","amforaShareId":"s3"}]}"#;
        std::fs::write(&index, json).expect("write");
        let loaded = HistoryStore::open(&index);
        assert!(loaded.records().len() == 1 && loaded.set_aside().is_none() && loaded.records()[0].uploaded_at.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn capture_work_rules() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut work = CaptureWork::default();
        assert!(work.begin_trim(a) && work.is_trimming(a), "a trim starts");
        assert!(!work.begin_upload(a) && !work.is_uploading(a), "no link while trimming");
        assert!(!work.begin_trim(a), "no second trim");
        assert!(work.begin_upload(b) && !work.begin_trim(b), "no trim while the link is being made");
        assert!(work.is_busy(a) && work.is_busy(b));
        work.end_trim(a);
        work.end_upload(b);
        assert!(!work.is_busy(a) && !work.is_busy(b) && work.begin_upload(a), "after the trim the link can be made");
    }

    #[test]
    fn file_names() {
        let name = file_name(CaptureKind::Screenshot, None, t0(), |_| false);
        assert!(name.starts_with("Capio ") && name.ends_with(".png") && name.contains(" at "), "{name}");
        let second = name.replace(".png", " (2).png");
        let taken = |n: &str| n == name || n == second;
        assert!(file_name(CaptureKind::Screenshot, None, t0(), taken).ends_with(" (3).png"));
        assert!(file_name(CaptureKind::Screenshot, Some("jpg"), t0(), |_| false).ends_with(".jpg"));
    }

    #[test]
    fn sizes_durations_and_dates() {
        assert_eq!(size(214_000), "214 KB");
        assert_eq!(size(1_234_567), "1.2 MB");
        assert_eq!(size(196_000_000), "196 MB");
        assert_eq!(size(1_400_000_000), "1.4 GB");
        assert_eq!(size(999_999), "1 MB");
        assert_eq!(size(0), "Zero KB");
        assert_eq!(duration(4.0), "0:04");
        assert_eq!(duration(768.0), "12:48");
        assert_eq!(duration(59.6), "1:00");
        assert_eq!(duration(3_723.0), "1:02:03");
        let noon = Utc.timestamp_opt(1_795_262_400, 0).single().expect("time"); // Sat 21 Nov 2026 12:00 UTC
        assert_eq!(when_in(noon - secs(4_680), noon, &Utc), "Today 10:42");
        assert_eq!(when_in(noon - secs(86_400 - 15_600), noon, &Utc), "Yesterday 16:20");
        assert_eq!(when_in(noon - secs(2 * 86_400), noon, &Utc), "Thu 19 Nov");
        assert_eq!(when_in(noon - secs(400 * 86_400), noon, &Utc), "17 Oct 2025");
    }

    #[test]
    fn notices_and_totals() {
        let t = Utc.timestamp_opt(1_796_000_000, 0).single().expect("time");
        let shot = rec("a.png", CaptureKind::Screenshot, t, 1_200_000);
        let cast = CaptureRecord { duration: Some(747.0), ..rec("b.mp4", CaptureKind::Screencast, t, 196_000_000) };
        let gif = rec("c.gif", CaptureKind::Gif, t, 3_400_000);
        let all = vec![shot.clone(), cast.clone(), gif.clone()];
        assert_eq!(total_bytes(&all), 200_600_000);
        assert_eq!(total_bytes(&filter(&all, Some(CaptureKind::Screencast), "", false)), 196_000_000);
        assert_eq!(total_bytes(&[]), 0);
        assert_eq!(saved_detail(&shot), "On this computer · 1.2 MB · copied to the clipboard");
        assert_eq!(saved_detail(&cast), "On this computer · 196 MB · 12:27");
        assert_eq!(saved_detail(&gif), "On this computer · 3.4 MB");
        assert_eq!(upload_progress(0.64, 196_000_000), "64% of 196 MB");
        assert!(upload_progress(1.7, 10).starts_with("100% of"));
        assert_eq!(title_in(&cast, &Utc), "Screencast 30 Nov 00:53");
        let linked = cast.uploaded("https://x/e/1", "f", "s", t);
        let cut = linked.trimmed(1_000, 9.5);
        assert!(cut.id == linked.id && cut.bytes == 1_000 && cut.duration == Some(9.5) && cut.file_name == linked.file_name);
        assert!(cut.link == linked.link && cut.amfora_share_id.as_deref() == Some("s") && cut.uploaded_at == Some(t));
    }

    #[test]
    fn search_ignores_accents() {
        let r = rec("Capio a.png", CaptureKind::Screenshot, t0(), 1).with_ocr_text("Café Lumen");
        assert_eq!(filter(&[r], None, "cafe lu", false).len(), 1);
    }
}
