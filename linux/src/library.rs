//! Mirrors Capio/Library.swift: saving, links, deleting, the weekly sweep, text recognition.
//! OWNER: data agent (A). The functions below are what the other parts call; keep their signatures.
use crate::core::amfora::{self, Client};
use crate::core::history::{self, naming, CaptureKind, CaptureRecord, CaptureWork, HistoryStore};
use crate::core::shortcuts::Shortcut;
use crate::{clips, prefs};
use crate::ui::player::Player;
use crate::ui::{background, card, clipboard, thumbnails, toast};
use chrono::Utc;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use uuid::Uuid;

const SHUTTER: &str = "/usr/share/sounds/freedesktop/stereo/camera-shutter.oga";
/// Hourly is plenty for a week long link; Amfora ends the share itself even when this computer sleeps.
const SWEEP_SECS: u32 = 3_600;

#[derive(Default)]
struct Lib {
    store: Option<HistoryStore>,
    work: CaptureWork,
    expiring: bool,
}

thread_local! {
    static LIB: RefCell<Lib> = RefCell::new(Lib::default());
    static WATCHERS: RefCell<Vec<Rc<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    /// How many captures are on their way into the folder, and how many links are being taken down for a delete.
    static SAVES: Cell<u32> = const { Cell::new(0) };
    static DELETES: Cell<u32> = const { Cell::new(0) };
    /// The shutter sound, kept until the next one so it is not dropped while playing.
    static SOUND: RefCell<Option<Player>> = const { RefCell::new(None) };
}

fn with_store<T>(f: impl FnOnce(&mut HistoryStore) -> T) -> T {
    LIB.with(|l| {
        let mut l = l.borrow_mut();
        let store = l.store.get_or_insert_with(|| HistoryStore::open(&prefs::history_path()));
        f(store)
    })
}

fn with_work<T>(f: impl FnOnce(&mut CaptureWork) -> T) -> T {
    LIB.with(|l| f(&mut l.borrow_mut().work))
}

fn notify() {
    let watchers: Vec<Rc<dyn Fn()>> = WATCHERS.with(|w| w.borrow().clone());
    watchers.iter().for_each(|f| f());
}

/// One change to the history; a failed write is told, and the overview refreshes either way.
fn commit(change: impl FnOnce(&mut HistoryStore) -> std::io::Result<()>) {
    if let Err(e) = with_store(change) {
        eprintln!("capio: history write failed: {e}");
        toast::show_error("Could not update the history", &e.to_string());
    }
    notify();
}

/// Work that quitting waits for; over when this is dropped.
pub struct Work(&'static std::thread::LocalKey<Cell<u32>>);

impl Work {
    fn begin(count: &'static std::thread::LocalKey<Cell<u32>>) -> Work {
        count.set(count.get() + 1);
        Work(count)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.0.set(self.0.get().saturating_sub(1));
    }
}

/// A capture that is on its way to `save_screenshot`.
pub fn saving() -> Work {
    Work::begin(&SAVES)
}

pub fn is_saving() -> bool {
    SAVES.get() > 0
}

/// A link or a cut is being made.
pub fn is_working() -> bool {
    !with_work(|w| w.is_idle())
}

pub fn is_deleting() -> bool {
    DELETES.get() > 0
}

/// Whether a restart now would cut something off: a save, a delete, an upload or a trim.
pub fn is_busy() -> bool {
    is_saving() || is_deleting() || is_working()
}

/// "Amfora answered 500: busy." with exactly one full stop, for notices that add a sentence after it. Without the number
/// Rust adds to what Ubuntu says ("Permission denied (os error 13)").
fn sentence(e: impl std::fmt::Display) -> String {
    let s = e.to_string();
    let s = s.split(" (os error").next().unwrap_or(&s).trim_end_matches('.');
    format!("{s}.")
}

/// The Amfora from Settings, or None when the address or the key is missing.
pub fn amfora_config() -> Option<amfora::Config> {
    let server = prefs::get().server;
    if server.trim().is_empty() {
        return None;
    }
    amfora::Config::new(&server, &prefs::api_key()?)
}

// ---- Saving ----

/// The picture as it goes into the file: scaled to one pixel a point for Normal, then PNG or JPEG.
/// JPEG has no transparency, so it is laid on white first. Returns the bytes and the picture they hold.
pub fn encode(image: image::RgbaImage, scale: f64, format: &str, size: &str) -> Result<(Vec<u8>, image::RgbaImage), String> {
    let format = crate::core::quality::ImageFormat::from_stored(format);
    let normal = crate::core::quality::ImageSize::from_stored(size) == crate::core::quality::ImageSize::Normal;
    let image = if normal && scale > 1.0 {
        let w = ((image.width() as f64 / scale).round() as u32).max(1);
        let h = ((image.height() as f64 / scale).round() as u32).max(1);
        image::imageops::resize(&image, w, h, image::imageops::FilterType::Lanczos3)
    } else {
        image
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let quality = format.jpeg_quality().map(|q| (q * 100.0).round() as u8);
    // Kept at full HiDPI size, the PNG says so (144 dpi at 2x), as the Mac writes it: apps then show it at its real size.
    let dpi = if normal { 72.0 } else { 72.0 * scale.max(1.0) };
    let written = match quality {
        None => return png_with_dpi(&image, dpi).map(|bytes| (bytes, image)),
        Some(q) => {
            let flat = image::RgbImage::from_fn(image.width(), image.height(), |x, y| {
                let p = image.get_pixel(x, y).0;
                let a = p[3] as u32;
                let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                image::Rgb([mix(p[0]), mix(p[1]), mix(p[2])])
            });
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q).encode_image(&flat)
        }
    };
    written.map_err(|e| e.to_string())?;
    Ok((out.into_inner(), image))
}

fn png_with_dpi(image: &image::RgbaImage, dpi: f64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let per_metre = (dpi / 0.0254).round() as u32;
    encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: per_metre, yppu: per_metre, unit: png::Unit::Meter }));
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(image.as_raw()).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

fn extension(format: &str) -> &'static str {
    crate::core::quality::ImageFormat::from_stored(format).file_extension()
}

fn texture(image: &image::RgbaImage) -> gdk::Texture {
    let bytes = glib::Bytes::from(image.as_raw().as_slice());
    gdk::MemoryTexture::new(
        image.width() as i32,
        image.height() as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        image.width() as usize * 4,
    )
    .upcast()
}

/// Saves a finished screenshot (already cropped and drawn on, full pixels; `scale` = pixels per logical point):
/// format and size from Settings, into the folder and onto the clipboard, sound, history, toast,
/// text recognition, and a link when "Always create an external link" is on.
/// The app a picture was taken of: its name, and the name of its desktop file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceApp {
    pub name: String,
    pub id: String,
}

pub fn save_screenshot(image: image::RgbaImage, scale: f64, app: Option<SourceApp>) {
    save_and(image, scale, app, Save::default(), |_, _| {});
}

/// What happens to a new screenshot, besides that it is saved.
pub struct Save {
    /// It shows itself at the top right.
    pub card: bool,
    /// False: what is private in it had to be covered and could not be found. It goes into the folder and nowhere else.
    pub is_read: bool,
    /// From when it was taken.
    pub turn: clips::Turn,
}

impl Default for Save {
    fn default() -> Save {
        Save { card: true, is_read: true, turn: clips::turn() }
    }
}

/// `then` gets the record with the small picture for the card, before the card comes.
pub fn save_and(image: image::RgbaImage, scale: f64, app: Option<SourceApp>, save: Save, then: impl FnOnce(&CaptureRecord, &gdk::Texture) + 'static) {
    let p = prefs::get();
    let folder = prefs::folder();
    let now = Utc::now();
    let work = saving();
    // Encoding a 5K picture takes a moment: off the GTK thread, so the screen does not stall.
    let done = background::spawn(move || {
        let (data, out) = encode(image, scale, &p.image_format, &p.image_size).map_err(|e| (e, None))?;
        match write_new(&folder, extension(&p.image_format), now, &data) {
            Ok(name) => {
                let small = card::small(&out);
                Ok((name, data.len() as i64, out, small))
            }
            Err(e) => Err((e.to_string(), Some(out))),
        }
    });
    glib::spawn_future_local(async move {
        let _work = work;
        match done.recv().await {
            Ok(Ok((name, bytes, out, small))) => {
                let record = CaptureRecord {
                    app: app.as_ref().map(|a| a.name.clone()),
                    app_id: app.map(|a| a.id).filter(|id| !id.is_empty()),
                    ..CaptureRecord::new(name, CaptureKind::Screenshot, now, bytes, out.width(), out.height(), None)
                };
                commit(|s| s.add(record.clone()));
                let picture = texture(&out);
                let saved = path(&record);
                if save.is_read && save.turn.may_copy() {
                    clipboard::copy_texture(&picture, saved.extension().is_some_and(|e| e == "png").then_some(saved.as_path()));
                    save.turn.copied();
                }
                if prefs::get().screenshot_sound {
                    shutter();
                }
                let small = texture(&small);
                then(&record, &small);
                if !save.is_read {
                    // Its words stay out of the history too.
                    toast::show_error("Private details are not covered", NOT_COVERED);
                    return;
                }
                if save.card {
                    after_save(&record, Some(small));
                }
                recognize_text(&record);
            }
            Ok(Err((e, out))) => {
                // The picture itself is not lost: it can still be pasted.
                let kept = out.filter(|_| save.is_read).map(|out| clipboard::copy_texture(&texture(&out), None)).map_or("", |()| " It is on the clipboard.");
                toast::show_error("Could not save the screenshot", &format!("{}{kept} Check the folder in Settings.", sentence(e)));
            }
            Err(_) => toast::show_error("Could not save the screenshot", "Check the folder in Settings."),
        }
    });
}

const NOT_COVERED: &str =
    "Capio could not read this picture. It is in your folder, not on the clipboard and without a link. Look before you share it.";

fn shutter() {
    if !Path::new(SHUTTER).exists() {
        return;
    }
    let media = Player::open(Path::new(SHUTTER));
    media.connect_ended_notify(|m| m.close());
    media.play();
    SOUND.with(|s| *s.borrow_mut() = Some(media));
}

/// Moves a finished recording (mp4 or gif in a temporary place) into the folder and records it, then the toast.
pub fn save_recording(temp: &Path, kind: CaptureKind, duration: f64, pixel_size: (u32, u32)) -> Option<CaptureRecord> {
    let record = keep_recording(temp, kind, duration, pixel_size)?;
    finish(&record);
    Some(record)
}

/// A free file name in `folder`, taken at once as an empty file: two captures in the same second (the name has
/// seconds) never get the same name, even when both are written on other threads. The caller writes over it.
fn reserve(folder: &Path, kind: CaptureKind, ext: Option<&str>, now: chrono::DateTime<Utc>) -> std::io::Result<String> {
    loop {
        let name = naming::file_name(kind, ext, now, |n| folder.join(n).exists());
        match std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(&name)) {
            Ok(_) => return Ok(name),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// A new screenshot file with `data`; when that fails, nothing of it stays behind.
fn write_new(folder: &Path, ext: &str, now: chrono::DateTime<Utc>, data: &[u8]) -> std::io::Result<String> {
    std::fs::create_dir_all(folder)?;
    let name = reserve(folder, CaptureKind::Screenshot, Some(ext), now)?;
    prefs::write_atomic(&folder.join(&name), data).inspect_err(|_| drop(std::fs::remove_file(folder.join(&name))))?;
    Ok(name)
}

/// Where a recording is until it is saved. Not in /tmp: Ubuntu keeps that in memory from 25.10 on, and empties it.
fn unfinished_dir() -> PathBuf {
    prefs::data_dir().join("unfinished")
}

/// A place for a new recording. What stays there (Capio was stopped, the captures folder was gone) is saved at the next start.
pub fn unfinished_file() -> PathBuf {
    let dir = unfinished_dir();
    let made = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir);
    let dir = if made.is_ok() { dir } else { std::env::temp_dir() };
    dir.join(format!("capio-{}.mp4", Uuid::new_v4()))
}

/// What to do with what an earlier run left: the videos to save, and the rest to delete. A GIF or a cut there is always
/// half done, the whole video is next to it; an empty video was never finished.
fn leftovers(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_file());
    files.partition(|p| {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        name.starts_with("capio-") && name.ends_with(".mp4") && std::fs::metadata(p).is_ok_and(|m| m.len() > 0)
    })
}

/// Saves the recordings an earlier run could not.
fn recover() {
    let done = background::spawn(|| {
        let (videos, rest) = leftovers(&unfinished_dir());
        rest.iter().for_each(|p| drop(std::fs::remove_file(p)));
        // Cut off in the middle of a recording, a video opens again after this.
        videos.iter().filter_map(|p| crate::record::tidy(p).err()).for_each(|e| eprintln!("capio: a recording was left: {e}"));
        videos.into_iter().filter_map(|p| crate::record::probe(&p).map(|(length, size)| (p, length, size))).collect::<Vec<_>>()
    });
    glib::spawn_future_local(async move {
        for (temp, length, size) in done.recv().await.unwrap_or_default() {
            match into_folder(&temp, CaptureKind::Screencast, length, size) {
                Ok(record) => {
                    commit(|s| s.add(record.clone()));
                    thumbnails::load(&record.clone(), move |thumb| {
                        toast::show_saved("Your last recording is back", &naming::saved_detail(&record), thumb, &record);
                    });
                }
                // It waits there for the next start.
                Err(e) => eprintln!("capio: could not save {}: {e}", temp.display()),
            }
        }
    });
}

/// A recording nobody wants: to the Trash and not away for ever, in case of a slip. By way of the captures folder,
/// for GNOME has no Trash for a temporary one, and that is where it comes back.
pub fn throw_away(temp: &Path) {
    let (folder, now) = (prefs::folder(), Utc::now());
    let moved = std::fs::create_dir_all(&folder).and_then(|()| reserve(&folder, CaptureKind::Screencast, None, now)).and_then(|name| {
        let dest = folder.join(name);
        move_file(temp, &dest).map(|()| dest)
    });
    let gone = moved.map_err(|e| e.to_string()).and_then(|dest| {
        let trashed = gio::File::for_path(&dest).trash(None::<&gio::Cancellable>);
        trashed.or_else(|_| std::fs::remove_file(&dest)).map_err(|e| e.to_string())
    });
    if let Err(e) = gone {
        eprintln!("capio: could not move the recording to the Trash: {e}");
        // Not a video any more for the next start: it would come back.
        let _ = std::fs::rename(temp, temp.with_extension("discarded"));
    }
}

/// As `save_recording`, without the notice.
fn keep_recording(temp: &Path, kind: CaptureKind, duration: f64, pixel_size: (u32, u32)) -> Option<CaptureRecord> {
    match into_folder(temp, kind, duration, pixel_size) {
        Ok(record) => {
            commit(|s| s.add(record.clone()));
            clipboard::copy_file(&path(&record));
            Some(record)
        }
        Err(e) => {
            eprintln!("capio: recording kept at {}: {e}", temp.display());
            let text = format!("{} Capio keeps it and tries again at its next start.", sentence(e));
            toast::show_error("Could not save the recording", &text);
            None
        }
    }
}

fn into_folder(temp: &Path, kind: CaptureKind, duration: f64, pixel_size: (u32, u32)) -> std::io::Result<CaptureRecord> {
    let (folder, now) = (prefs::folder(), Utc::now());
    std::fs::create_dir_all(&folder)?;
    let name = reserve(&folder, kind, None, now)?;
    let dest = folder.join(&name);
    move_file(temp, &dest)?;
    let bytes = std::fs::metadata(&dest).map(|m| m.len() as i64).unwrap_or(0);
    Ok(CaptureRecord::new(name, kind, now, bytes, pixel_size.0, pixel_size.1, Some(duration)))
}

/// A rename, or a copy when the temporary file sits on another drive. `to` is there already, empty (`reserve`): a copy
/// that fails takes it along.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to).inspect_err(|_| drop(std::fs::remove_file(to)))?;
    std::fs::remove_file(from)
}

/// The notice (or the upload) for a saved screencast or GIF, with its thumbnail.
pub fn finish(record: &CaptureRecord) {
    let record = record.clone();
    thumbnails::load(&record.clone(), move |thumb| after_save(&record, thumb));
}

/// A new capture stays on this computer, unless "Always create an external link" is on.
/// One that has a link already keeps it: a second upload would leave the first share online with nothing to end it.
fn after_save(record: &CaptureRecord, thumbnail: Option<gdk::Texture>) {
    if prefs::get().upload_enabled && record.link.is_none() {
        upload_with(record, thumbnail);
        return;
    }
    toast::show_saved(&format!("{} saved", record.kind.title()), &naming::saved_detail(record), thumbnail, record);
}

/// Reads the text in a screenshot with tesseract, so search finds it. Quiet when tesseract is missing.
fn recognize_text(record: &CaptureRecord) {
    let file = path(record);
    let id = record.id;
    let done = background::spawn(move || ocr(&file));
    glib::spawn_future_local(async move {
        let Ok(text) = done.recv().await else { return };
        if text.is_empty() {
            return;
        }
        let Some(latest) = self::record(id) else { return };
        commit(|s| s.replace(latest.with_ocr_text(&text)));
    });
}

// ponytail: reads the saved file, not the full capture; a Normal size screenshot gives tesseract fewer pixels.
fn ocr(file: &Path) -> String {
    let run = |langs: &str| {
        std::process::Command::new("tesseract")
            .arg(file)
            .args(["-", "-l", langs])
            .env("OMP_THREAD_LIMIT", "1") // with more, two at once take minutes instead of seconds
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    // Without the Dutch data tesseract refuses eng+nld; English alone then.
    run("eng+nld").or_else(|| run("eng")).unwrap_or_default()
}

// ---- The history ----

/// All captures, newest first.
pub fn records() -> Vec<CaptureRecord> {
    with_store(|s| s.records().to_vec())
}

pub fn record(id: Uuid) -> Option<CaptureRecord> {
    with_store(|s| s.record(id).cloned())
}

/// The file of a capture.
pub fn path(record: &CaptureRecord) -> PathBuf {
    prefs::folder().join(&record.file_name)
}

pub fn exists(record: &CaptureRecord) -> bool {
    path(record).exists()
}

/// Runs `f` whenever the list of captures changes.
pub fn connect_changed(f: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Rc::new(f)));
}

// ---- Trimming ----

/// Whether the link of this capture is being made now.
pub fn is_uploading(id: Uuid) -> bool {
    with_work(|w| w.is_uploading(id))
}

pub fn is_trimming(id: Uuid) -> bool {
    with_work(|w| w.is_trimming(id))
}

/// Trim bookkeeping, used by the trim window (record agent). False while the link for this capture is being made.
pub fn begin_trim(id: Uuid) -> bool {
    let started = with_work(|w| w.begin_trim(id));
    notify();
    started
}

pub fn end_trim(id: Uuid) {
    with_work(|w| w.end_trim(id));
    notify();
}

/// Updates size and length after a trim; the new record, or None if the capture is gone.
pub fn apply_trim(record: &CaptureRecord, bytes: i64, duration: f64) -> Option<CaptureRecord> {
    let latest = self::record(record.id)?;
    let next = latest.trimmed(bytes, duration);
    thumbnails::forget(&latest);
    commit(|s| s.replace(next.clone()));
    Some(next)
}

/// The notice after trimming an older video from the overview. Never uploads: it is not a new capture.
/// A video with a link hears that the link still shows the old video, with Delete Link right there.
pub fn show_trimmed(record: &CaptureRecord) {
    let record = record.clone();
    thumbnails::load(&record.clone(), move |thumb| {
        let title = format!("{} trimmed", record.kind.title());
        if record.link.is_some() {
            toast::show_trimmed_with_link(&title, "The link still shows the old video.", thumb, &record);
        } else {
            toast::show_saved(&title, &naming::saved_detail(&record), thumb, &record);
        }
    });
}

// ---- Links ----

/// Makes the external link: upload to Amfora, link on the clipboard. The share ends after a week.
pub fn upload(record: &CaptureRecord) {
    let record = record.clone();
    thumbnails::load(&record.clone(), move |thumb| upload_with(&record, thumb));
}

/// "Copy link" on the card. Without a key for Amfora: the place in Settings where it goes.
pub fn upload_from_card(record: &CaptureRecord) {
    if amfora_config().is_none() {
        toast::hide();
        crate::ui::settings_window::show(Some("sharing"));
        return;
    }
    match toast::picture() {
        Some(picture) => upload_with(record, Some(picture)),
        None => upload(record),
    }
}

/// Not while the file is being trimmed: the old video would go up and the link would then sit on the new one.
fn upload_with(record: &CaptureRecord, thumbnail: Option<gdk::Texture>) {
    let id = record.id;
    if with_work(|w| w.is_uploading(id)) {
        return;
    }
    if is_trimming(id) {
        toast::show_info("Still trimming", "Create the link once the trimmed video is saved.");
        return;
    }
    let Some(cfg) = amfora_config() else {
        toast::show_saved(
            &format!("{} saved", record.kind.title()),
            &format!("{}. Add your Amfora key in Settings to get a link.", naming::saved_detail(record)),
            thumbnail,
            record,
        );
        return;
    };
    if !with_work(|w| w.begin_upload(id)) {
        return;
    }
    notify();
    toast::show_uploading(record.kind, thumbnail, record);
    let (file, kind, viewer) = (path(record), record.kind, prefs::get().viewer_links);
    let (progress_in, progress_out) = async_channel::unbounded::<f64>();
    let done = background::spawn(move || {
        let client = Client::new(cfg);
        let up = client.upload(&file, kind, viewer, &|p| {
            let _ = progress_in.try_send(p);
        });
        (client, up)
    });
    glib::spawn_future_local(async move {
        while let Ok(p) = progress_out.recv().await {
            toast::progress(p, id);
        }
    });
    let record = record.clone();
    glib::spawn_future_local(async move {
        let result = done.recv().await;
        with_work(|w| w.end_upload(id));
        notify();
        let (client, up) = match result {
            Ok((client, Ok(up))) => (client, up),
            Ok((_, Err(e))) => return upload_failed(e, id),
            Err(_) => return upload_failed("The upload stopped.", id),
        };
        let Some(latest) = self::record(id) else {
            // Gone from the history while uploading: take the new link down again.
            let (file_id, share_id) = (up.file_id.clone(), up.share_id.clone());
            background::spawn(move || client.delete_upload(Some(&file_id), Some(&share_id)));
            return;
        };
        commit(|s| s.replace(latest.uploaded(&up.link, &up.file_id, &up.share_id, Utc::now())));
        // A newer capture owns the clipboard now; the link stays in the history.
        if !toast::is_showing(id) {
            return;
        }
        clipboard::copy_text(&up.link);
        toast::show_link(&up.link, &record);
    });
}

fn upload_failed(e: impl std::fmt::Display, id: Uuid) {
    eprintln!("capio: upload failed: {e}");
    toast::show_error_about("Upload failed", &format!("{} The file is saved and on your clipboard.", sentence(e)), id);
}

/// The Amfora that holds this link, or None with the reason shown.
fn server_for(record: &CaptureRecord) -> Option<amfora::Config> {
    let Some(cfg) = amfora_config() else {
        toast::show_error("No Amfora key", "Add your key in Settings first; the link would stay online.");
        return None;
    };
    if !record.link_is_on(&cfg.base) {
        toast::show_error("Link on another server", "This link was made on another Amfora address than the one in Settings.");
        return None;
    }
    Some(cfg)
}

/// Takes a link down from Amfora, off the GTK thread; `then` gets the outcome on the GTK thread.
fn take_down(cfg: amfora::Config, r: &CaptureRecord, then: impl FnOnce(Result<(), amfora::AmforaError>) + 'static) {
    let (file_id, share_id) = (r.amfora_file_id.clone(), r.amfora_share_id.clone());
    let done = background::spawn(move || Client::new(cfg).delete_upload(file_id.as_deref(), share_id.as_deref()));
    glib::spawn_future_local(async move {
        if let Ok(result) = done.recv().await {
            then(result);
        }
    });
}

/// Forgets the link of a capture, unless a new link was made for it meanwhile.
fn forget_link(r: &CaptureRecord) -> Option<CaptureRecord> {
    let latest = record(r.id)?;
    if latest.amfora_share_id != r.amfora_share_id {
        return Some(latest);
    }
    let next = latest.without_upload();
    commit(|s| s.replace(next.clone()));
    Some(next)
}

pub fn delete_upload(record: &CaptureRecord) {
    let Some(current) = self::record(record.id).filter(|r| r.link.is_some()) else { return };
    let Some(cfg) = server_for(&current) else { return };
    take_down(cfg, &current.clone(), move |result| match result {
        Ok(()) => {
            forget_link(&current);
            toast::show_info("Link deleted", "The link no longer works. The capture is still on this computer.");
        }
        Err(e) => toast::show_error("Could not delete the link", &e.to_string()),
    });
}

/// The file to the Trash and out of the history. A link goes first, so nothing is left behind in Amfora.
pub fn delete(record: &CaptureRecord) {
    let id = record.id;
    if with_work(|w| w.is_uploading(id)) {
        toast::show_info("Still making the link", "Delete it again once the link is ready.");
        return;
    }
    if is_trimming(id) {
        toast::show_info("Still trimming", "Delete it again once the trimmed video is saved.");
        return;
    }
    // The caller may hold an old copy (the toast does): only the history knows whether there is a link now.
    let Some(current) = self::record(id) else { return };
    if current.link.is_none() {
        delete_locally(&current);
        return;
    }
    let Some(cfg) = server_for(&current) else { return };
    let work = Work::begin(&DELETES);
    take_down(cfg, &current.clone(), move |result| {
        let _work = work;
        match result {
            Ok(()) => {
                // The link is dead now, even if the Trash refuses the file.
                if let Some(latest) = self::record(current.id) {
                    let gone = latest.without_upload();
                    commit(|s| s.replace(gone.clone()));
                    delete_locally(&gone);
                }
            }
            Err(e) => toast::show_error("Could not delete the link", &format!("{} The capture is still here.", sentence(e))),
        }
    });
}

/// Moves the file to the Trash and forgets it.
fn delete_locally(record: &CaptureRecord) {
    let file = path(record);
    if file.exists()
        && let Err(e) = gio::File::for_path(&file).trash(None::<&gio::Cancellable>)
    {
        toast::show_error("Could not move it to the Trash", &e.to_string());
        return;
    }
    thumbnails::forget(record);
    crate::capture::again::forget(record.id);
    commit(|s| s.remove(record.id));
}

/// Links live a week: then the share and the file leave Amfora; the capture stays on this computer.
/// Quiet; what fails is tried again on the next round. Links on another server are left alone.
fn remove_expired_links() {
    let due: Vec<CaptureRecord> = history::expired_links(&records(), Utc::now())
        .into_iter()
        .filter(|r| !with_work(|w| w.is_uploading(r.id)))
        .collect();
    if due.is_empty() || LIB.with(|l| l.borrow().expiring) {
        return;
    }
    let Some(cfg) = amfora_config() else { return };
    let due: Vec<CaptureRecord> = due.into_iter().filter(|r| r.link_is_on(&cfg.base)).collect();
    LIB.with(|l| l.borrow_mut().expiring = true);
    let batch = due.clone();
    let done = background::spawn(move || {
        let client = Client::new(cfg);
        batch.iter().map(|r| client.delete_upload(r.amfora_file_id.as_deref(), r.amfora_share_id.as_deref())).collect::<Vec<_>>()
    });
    glib::spawn_future_local(async move {
        if let Ok(results) = done.recv().await {
            for (r, result) in due.iter().zip(results) {
                match result {
                    // A link made again in the meantime is a new one; forget_link leaves it.
                    Ok(()) => drop(forget_link(r)),
                    Err(e) => eprintln!("capio: expired link not removed yet: {e}"),
                }
            }
        }
        LIB.with(|l| l.borrow_mut().expiring = false);
    });
}

// ---- Start ----

/// Loads the history and starts the hourly sweep of week old links. Called once at startup.
pub fn start() {
    if let Some(aside) = with_store(|s| s.set_aside().map(Path::to_path_buf)) {
        eprintln!("capio: history was unreadable, moved to {}", aside.display());
    }
    recover();
    stamp_legacy_links();
    remove_expired_links();
    glib::timeout_add_seconds_local(SWEEP_SECS, || {
        remove_expired_links();
        glib::ControlFlow::Continue
    });
    welcome();
}

/// Links made before 0.5 get their week from now, instead of all being taken down at the first start.
fn stamp_legacy_links() {
    let now = Utc::now();
    let old: Vec<CaptureRecord> = records().into_iter().filter(|r| r.link.is_some() && r.uploaded_at.is_none()).collect();
    if old.is_empty() {
        return;
    }
    commit(|s| old.iter().try_for_each(|r| s.replace(r.stamping_legacy_link(now))));
}

/// Once, at the very first start: where Capio is and how to begin.
fn welcome() {
    let marker = prefs::data_dir().join("welcomed");
    if marker.exists() {
        return;
    }
    // Just installed: GNOME loads the helper (top bar button, shortcuts) only at the next login, and until then the
    // shortcuts do nothing. The real welcome waits for that login.
    let helper_installed = Path::new("/usr/share/gnome-shell/extensions").join(crate::HELPER_UUID).exists();
    if helper_installed && !crate::helper::available() {
        toast::show_info(
            "One more step: log out and back in",
            "Ubuntu turns on the Capio shortcuts at your next login. Until then, use the Capio icon in the top bar.",
        );
        return;
    }
    if prefs::write_atomic(&marker, b"").is_err() {
        return;
    }
    let keys = Shortcut::parse(&prefs::shortcut("area")).map(|s| s.display());
    let start = keys.map(|k| format!("Press {k} and drag to capture an area.{}", crate::core::shortcuts::super_hint(&k))).unwrap_or_else(|| {
        "Click Capio in the top bar to capture an area.".into()
    });
    toast::show_info(
        "Capio is in your top bar",
        &format!("{start} Captures stay on this computer; right click one in the overview for a link."),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that goes away with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Scratch {
            let dir = std::env::temp_dir().join(format!("capio-test-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).expect("folder");
            Scratch(dir)
        }
        fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).expect("file");
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn of_what_an_earlier_run_left_only_whole_videos_are_saved() {
        let dir = Scratch::new();
        let video = dir.put("capio-1.mp4", b"video");
        dir.put("capio-1.gif", b"half a gif");
        dir.put("capio-2.mp4", b"");
        dir.put(".capio-trim-3.mp4", b"half a cut");
        dir.put("capio-4.discarded", b"thrown away");
        let (videos, rest) = leftovers(&dir.0);
        assert_eq!((videos, rest.len()), (vec![video], 4));
    }

    #[test]
    fn a_recording_that_cannot_be_moved_stays_where_it_is() {
        let dir = Scratch::new();
        let video = dir.put("capio-1.mp4", b"video");
        assert!(move_file(&video, &dir.0.join("gone").join("a.mp4")).is_err());
        assert_eq!(std::fs::read(&video).expect("still there"), b"video");
        move_file(&video, &dir.0.join("a.mp4")).expect("moved");
        assert!(!video.exists() && dir.0.join("a.mp4").exists());
    }

    #[test]
    fn work_counts_until_it_is_dropped() {
        let (first, second) = (saving(), saving());
        drop(first);
        assert!(is_saving() && !is_deleting());
        drop(second);
        assert!(!is_saving());
    }

    #[test]
    fn hidpi_png_says_144_dpi() {
        let dpi = |size: &str| {
            let (bytes, _) = encode(image::RgbaImage::new(40, 20), 2.0, "png", size).expect("encoded");
            let reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("png");
            let dims = reader.info().pixel_dims.expect("pHYs");
            (f64::from(dims.xppu) * 0.0254).round()
        };
        assert_eq!(dpi("retina"), 144.0);
        assert_eq!(dpi("normal"), 72.0);
    }

    #[test]
    fn two_captures_in_one_second_get_two_names() {
        let dir = std::env::temp_dir().join(format!("capio-test-names-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let now = Utc::now();
        let a = reserve(&dir, CaptureKind::Screenshot, Some("png"), now).expect("first");
        let b = reserve(&dir, CaptureKind::Screenshot, Some("png"), now).expect("second");
        assert_ne!(a, b);
        assert!(dir.join(&a).exists() && dir.join(&b).exists(), "both names are taken on disk at once");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn checker(w: u32, h: u32) -> image::RgbaImage {
        image::RgbaImage::from_fn(w, h, |x, y| if (x + y) % 2 == 0 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 0, 0]) })
    }

    #[test]
    fn screenshots_are_encoded_as_chosen() {
        let (png, out) = encode(checker(40, 20), 2.0, "png", "retina").expect("png");
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(out.dimensions(), (40, 20), "Retina keeps every pixel");
        let (jpg, out) = encode(checker(40, 20), 2.0, "jpegMedium", "normal").expect("jpeg");
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
        assert_eq!(out.dimensions(), (20, 10), "Normal is one pixel a point");
        let (_, out) = encode(checker(40, 20), 1.0, "png", "normal").expect("png");
        assert_eq!(out.dimensions(), (40, 20), "a 1x screen has nothing to scale");
        assert_eq!(extension("jpegHigh"), "jpg");
        assert_eq!(extension("png"), "png");
        let high = encode(checker(64, 64), 1.0, "jpegHigh", "retina").expect("jpeg").0.len();
        let medium = encode(checker(64, 64), 1.0, "jpegMedium", "retina").expect("jpeg").0.len();
        assert!(high > medium, "High keeps more detail than Medium");
    }

    #[test]
    fn error_sentences_end_once() {
        assert_eq!(sentence("Amfora answered 500: busy"), "Amfora answered 500: busy.");
        assert_eq!(sentence("No space left."), "No space left.");
    }
}
