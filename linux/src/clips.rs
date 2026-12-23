//! The clipboard history at work: told by the helper that something was copied, Capio asks for it, keeps it in
//! a folder only this user can open, and puts a chosen clip back (and pastes it). The rules are in `core::clips`.
use crate::core::clips::{Clip, ClipKind, Clips, CopyTurn};
use crate::{helper, prefs};
use gtk::glib;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A copied picture with more pixels than this is not kept: a small file can unpack into gigabytes.
const MAX_PIXELS: u64 = 60_000_000;

thread_local! {
    static CLIPS: RefCell<Option<Clips>> = const { RefCell::new(None) };
    static WATCHERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static COPIES: RefCell<Copies> = RefCell::default();
    /// What the helper was last told, so other settings changes do not call it again.
    static WATCHING: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Who copied what since Capio started, for `Turn`.
#[derive(Clone, Copy, Default)]
struct Copies {
    others: u64,
    /// When what Capio copied last was taken.
    own: Option<Instant>,
    /// Copies of Capio the helper still has to report, and since when.
    expected: (u32, Option<Instant>),
    /// Pictures on their way to the clipboard.
    turns: u32,
}

/// So soon after Capio copied something the helper says so.
const ECHO: Duration = Duration::from_secs(1);

/// The place in the row of a picture that is taken now and copied a moment later. As long as there is one the helper reports
/// copies, also when Settings does not keep them: only that something was copied, not what.
/// ponytail: without the helper Capio only knows its own copies.
pub struct Turn(CopyTurn);

pub fn turn() -> Turn {
    let others = COPIES.with_borrow_mut(|c| {
        c.turns += 1;
        c.others
    });
    watch();
    Turn(CopyTurn { others, time: Instant::now() })
}

impl Turn {
    pub fn may_copy(&self) -> bool {
        COPIES.with_borrow(|c| self.0.may_copy(c.others, c.own))
    }

    /// It is copied.
    pub fn copied(&self) {
        COPIES.with_borrow_mut(|c| c.own = Some(self.0.time));
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        COPIES.with_borrow_mut(|c| c.turns -= 1);
        watch();
    }
}

/// Capio copies something itself.
pub fn note_own() {
    let now = Some(Instant::now());
    COPIES.with_borrow_mut(|c| (c.own, c.expected) = (now, (c.expected.0 + 1, now)));
}

fn note_change() {
    COPIES.with_borrow_mut(|c| {
        if c.expected.0 > 0 && c.expected.1.is_some_and(|t| t.elapsed() < ECHO) {
            c.expected.0 -= 1;
        } else {
            c.expected.0 = 0;
            c.others += 1;
        }
    });
}

fn index() -> PathBuf {
    prefs::clips_dir().join("clipboard.json")
}

fn load() -> Clips {
    let read = match std::fs::read(index()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Clips::default(),
        read => read.map_err(|e| e.to_string()),
    };
    match read.and_then(|bytes| serde_json::from_slice::<Clips>(&bytes).map_err(|e| e.to_string())) {
        // A picture is a file of Capio's own naming in this folder, whatever the list says.
        Ok(mut clips) => {
            clips.items.retain(|c| c.image.is_empty() || is_picture_name(&c.image));
            clips
        }
        Err(e) => {
            // Kept aside, so a list from a newer Capio is not overwritten by an empty one.
            eprintln!("capio: clipboard history unreadable ({e}), set aside as clipboard.json.bad");
            let _ = std::fs::rename(index(), index().with_extension("json.bad"));
            Clips::default()
        }
    }
}

/// 64 hex digits and ".png": the SHA-256 name `picture` gives.
fn is_picture_name(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The clipboard folder, there and open to this user only (also when it existed with wider rights).
fn folder() -> std::io::Result<PathBuf> {
    let dir = prefs::clips_dir();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

/// Writes a file in the clipboard folder that is private from its first byte, through a temporary file.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", uuid::Uuid::new_v4().simple()));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn save(clips: &Clips) {
    let written = folder().and_then(|_| write_private(&index(), &serde_json::to_vec(clips).expect("clips serialize")));
    if let Err(e) = written {
        eprintln!("capio: could not save the clipboard history: {e}");
    }
}

/// Reads the list; `f` gets it as it is now.
pub fn with<R>(f: impl FnOnce(&Clips) -> R) -> R {
    CLIPS.with(|c| f(c.borrow_mut().get_or_insert_with(load)))
}

/// Changes the list, drops the picture files of what `f` returns, saves, and tells the panel.
fn change(f: impl FnOnce(&mut Clips) -> Vec<Clip>) {
    let gone = CLIPS.with(|c| {
        let mut c = c.borrow_mut();
        let clips = c.get_or_insert_with(load);
        let gone = f(clips);
        save(clips);
        gone
    });
    for clip in gone.iter().filter(|c| !c.image.is_empty()) {
        // A clip that only moved up shares its picture with the one in the list.
        if !with(|c| c.items.iter().any(|i| i.image == clip.image)) {
            let _ = std::fs::remove_file(prefs::clips_dir().join(&clip.image));
        }
    }
    WATCHERS.with(|w| w.borrow().iter().for_each(|f| f()));
}

pub fn connect_changed(f: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Box::new(f)));
}

pub fn image_path(clip: &Clip) -> PathBuf {
    prefs::clips_dir().join(&clip.image)
}

pub fn toggle_pin(id: uuid::Uuid) {
    change(|c| {
        c.toggle_pin(id);
        Vec::new()
    });
}

pub fn remove(id: uuid::Uuid) {
    change(|c| c.remove(id).into_iter().collect());
}

/// Text that Capio copied and that is not wanted any more. One that was pinned stays.
pub fn forget(text: &str) {
    if with(|c| c.clone().forget(text).is_some()) {
        change(|c| c.forget(text).into_iter().collect());
    }
}

/// Everything, or everything except what is pinned.
pub fn clear(pinned: bool) {
    change(|c| {
        let (gone, kept) = std::mem::take(&mut c.items).into_iter().partition(|clip| pinned || !clip.pinned);
        c.items = kept;
        gone
    });
}

/// Called once at startup.
pub fn start() {
    helper::on_clipboard_changed(|| {
        note_change();
        glib::spawn_future_local(remember());
    });
    helper::on_appear(|| {
        WATCHING.set(None);
        watch();
    });
    prefs::connect_changed(watch);
}

/// Tells the helper to report copies, or to stop; and drops at once what Settings no longer keeps.
fn watch() {
    let p = prefs::get();
    let on = p.clip_on || COPIES.with_borrow(|c| c.turns > 0);
    if WATCHING.get() != Some(on) && (helper::watch_clipboard(on) || !on) {
        WATCHING.set(Some(on));
    }
    let (keep, now) = (p.clip_keep as usize, chrono::Utc::now());
    if p.clip_on && with(|c| !c.clone().trim(keep, p.clip_days, now).is_empty()) {
        change(|c| c.trim(keep, p.clip_days, now));
    }
}

/// Something was copied: ask the helper what, and keep it.
async fn remember() {
    let p = prefs::get();
    if !p.clip_on {
        return;
    }
    let temp = glib::user_runtime_dir().join("capio").join(format!("clip-{}.png", uuid::Uuid::new_v4().simple()));
    if std::fs::create_dir_all(temp.parent().unwrap_or(Path::new("/"))).is_err() {
        return;
    }
    let clip = match helper::clipboard(&temp, p.clip_skip_secrets).await {
        Some((kind, text, app)) if kind == "text" => Some(Clip { text, app, ..Clip::default() }),
        Some((kind, _, app)) if kind == "image" => picture(&temp, app),
        _ => None,
    };
    // Also after a call that failed: the helper may have written the picture before it did.
    let _ = std::fs::remove_file(&temp);
    let Some(clip) = clip else { return };
    change(|c| {
        let mut gone: Vec<Clip> = c.add(clip).into_iter().collect();
        gone.extend(c.trim(p.clip_keep as usize, p.clip_days, chrono::Utc::now()));
        gone
    });
}

/// The PNG the helper wrote, moved into the clipboard folder under the hash of its bytes.
fn picture(temp: &Path, app: String) -> Option<Clip> {
    let bytes = std::fs::read(temp).ok()?;
    let (w, h) = image::image_dimensions(temp).ok()?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    let name = format!("{sum}.png");
    write_private(&folder().ok()?.join(&name), &bytes).ok()?;
    Some(Clip { kind: ClipKind::Image, text: format!("{w} × {h}"), image: name, sum, app, ..Clip::default() })
}

/// Puts a clip back on the clipboard, and pastes it into the app that gets the keyboard back when Settings
/// says so. Call after the panel is hidden.
pub fn paste(clip: &Clip) {
    match clip.kind {
        ClipKind::Text => crate::ui::clipboard::copy_text(&clip.text),
        ClipKind::Image => {
            note_own();
            if !helper::copy_file("image/png", &image_path(clip)) {
                return;
            }
        }
    }
    if prefs::get().clip_paste {
        helper::paste();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_capios_own_picture_names_are_trusted() {
        assert!(is_picture_name(&format!("{}.png", "a1".repeat(32))));
        assert!(!is_picture_name("../../etc/passwd.png") && !is_picture_name("/tmp/x.png") && !is_picture_name("a1.png"));
        assert!(!is_picture_name(&format!("{}.jpg", "a1".repeat(32))));
    }

    #[test]
    fn a_private_file_is_never_readable_by_others() {
        let dir = std::env::temp_dir().join(format!("capio-clips-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clipboard.json");
        write_private(&file, b"[]").unwrap();
        write_private(&file, b"[1]").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"[1]", "a second write replaces the first");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file stays behind");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
