//! Thumbnails for the overview and the notice (Capio/Thumbnails.swift). Kept on disk under `data_dir()/thumbs`, keyed
//! by capture and size, so a trimmed video gets a new one.
use crate::core::history::{CaptureKind, CaptureRecord};
use crate::core::shelf_plan;
use gtk::gdk;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Pixels for every point of a card: sharp on a screen at 200% too.
const SHARP: f64 = 2.0;
/// The most a graphics card surely takes; only a very long page gets there.
const MOST: f64 = 8_000.0;
/// In memory: a few screens full of cards. About 1 MB each.
const MEMORY_LIMIT: usize = 60;
const WORKERS: usize = 2;

struct Job {
    source: PathBuf,
    kind: CaptureKind,
    dest: PathBuf,
    size: (u32, u32),
    done: async_channel::Sender<Option<gdk::Texture>>,
}

thread_local! {
    static MEMORY: RefCell<HashMap<PathBuf, gdk::Texture>> = RefCell::new(HashMap::new());
}

fn folder() -> PathBuf {
    crate::prefs::data_dir().join("thumbs")
}

fn thumb_path(r: &CaptureRecord) -> PathBuf {
    folder().join(format!("{}-{}-card.png", r.id, r.bytes))
}

/// As large as its card needs it: at least the card, the rest hangs out below or on both sides. Never enlarged.
fn size(r: &CaptureRecord) -> (u32, u32) {
    let (w, h) = (f64::from(r.pixel_width), f64::from(r.pixel_height));
    if w <= 1.0 || h <= 1.0 {
        return ((262.0 * SHARP) as u32, (shelf_plan::FACE * SHARP) as u32);
    }
    let k = (shelf_plan::width(r) * SHARP / w).max(shelf_plan::FACE * SHARP / h).min(MOST / w.max(h)).min(1.0);
    (((w * k).round() as u32).max(1), ((h * k).round() as u32).max(1))
}

/// The thumbnail if it was made before in this run.
pub fn cached(r: &CaptureRecord) -> Option<gdk::Texture> {
    MEMORY.with(|m| m.borrow().get(&thumb_path(r)).cloned())
}

/// Loads (or makes) the thumbnail and hands it to `done` on the GTK thread; None when the file is unreadable.
pub fn load(r: &CaptureRecord, done: impl FnOnce(Option<gdk::Texture>) + 'static) {
    if let Some(hit) = cached(r) {
        done(Some(hit));
        return;
    }
    let dest = thumb_path(r);
    let source = crate::library::path(r);
    let (send, recv) = async_channel::bounded(1);
    let job = Job { source, kind: r.kind, dest: dest.clone(), size: size(r), done: send };
    if queue().send_blocking(job).is_err() {
        done(None);
        return;
    }
    glib::spawn_future_local(async move {
        let texture = recv.recv().await.ok().flatten();
        if let Some(t) = &texture {
            remember(dest, t.clone());
        }
        done(texture);
    });
}

fn remember(path: PathBuf, texture: gdk::Texture) {
    MEMORY.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= MEMORY_LIMIT {
            m.clear();
        }
        m.insert(path, texture);
    });
}

/// The capture left: its thumbnails go too.
pub fn forget(r: &CaptureRecord) {
    let prefix = r.id.to_string();
    MEMORY.with(|m| m.borrow_mut().retain(|p, _| !file_name_starts(p, &prefix)));
    let Ok(entries) = std::fs::read_dir(folder()) else { return };
    for entry in entries.flatten() {
        if file_name_starts(&entry.path(), &prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn file_name_starts(p: &Path, prefix: &str) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(prefix))
}

/// A couple of worker threads, so a long history does not start hundreds at once.
fn queue() -> &'static async_channel::Sender<Job> {
    static QUEUE: OnceLock<async_channel::Sender<Job>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let (send, recv) = async_channel::unbounded::<Job>();
        for i in 0..WORKERS {
            let recv = recv.clone();
            let started = std::thread::Builder::new().name(format!("capio-thumbs-{i}")).spawn(move || {
                while let Ok(job) = recv.recv_blocking() {
                    // Read here too: a row of pictures would hold up the opening of the overview.
                    let ok = job.dest.exists() || make(&job);
                    let texture = ok.then(|| gdk::Texture::from_filename(&job.dest).ok()).flatten();
                    let _ = job.done.send_blocking(texture);
                }
            });
            if let Err(e) = started {
                eprintln!("capio: no thumbnail thread: {e}");
            }
        }
        send
    })
}

fn make(job: &Job) -> bool {
    if let Some(dir) = job.dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = job.dest.with_extension(format!("tmp{}", std::process::id()));
    let (w, h) = job.size;
    let ok = match job.kind {
        CaptureKind::Screencast => video_frame(&job.source).is_some_and(|img| save_small(&img, job.size, &tmp)),
        CaptureKind::Screenshot => picture(&job.source, w, h, &tmp),
        CaptureKind::Gif => first_frame(&job.source, w, h, &tmp),
    };
    // The smaller one of before 1.0.
    let old = job.dest.to_string_lossy().replace("-card.png", ".png");
    let _ = std::fs::remove_file(old);
    ok && std::fs::rename(&tmp, &job.dest).is_ok()
}

/// PNG or JPEG, scaled down by gdk-pixbuf while it reads.
fn picture(source: &Path, w: u32, h: u32, dest: &Path) -> bool {
    match Pixbuf::from_file_at_scale(source, w as i32, h as i32, true) {
        Ok(p) => p.savev(dest, "png", &[]).is_ok(),
        Err(_) => false,
    }
}

/// The first frame of a GIF. Read whole and then scaled: gdk-pixbuf refuses to scale a moving one while it reads.
fn first_frame(source: &Path, w: u32, h: u32, dest: &Path) -> bool {
    let small = Pixbuf::from_file(source).ok().and_then(|p| p.scale_simple(w as i32, h as i32, InterpType::Bilinear));
    small.is_some_and(|p| p.savev(dest, "png", &[]).is_ok())
}

fn save_small(img: &image::RgbaImage, (w, h): (u32, u32), dest: &Path) -> bool {
    let k = (f64::from(w) / f64::from(img.width())).max(f64::from(h) / f64::from(img.height())).min(1.0);
    let part = |v: u32| ((f64::from(v) * k).round() as u32).max(1);
    let small = image::imageops::thumbnail(img, part(img.width()), part(img.height()));
    small.save_with_format(dest, image::ImageFormat::Png).is_ok()
}

/// The first frame of a video, through GStreamer (initialised in main).
pub fn video_frame(path: &Path) -> Option<image::RgbaImage> {
    use gst::prelude::{ElementExt, GstBinExt};
    let uri = glib::filename_to_uri(path, None).ok()?;
    let launch = "uridecodebin name=src ! videoconvert ! videoscale ! \
                  video/x-raw,format=RGBA,pixel-aspect-ratio=1/1 ! appsink name=sink sync=false";
    let pipeline = gst::parse::launch(launch).ok()?;
    let bin = pipeline.clone().downcast::<gst::Bin>().ok()?;
    bin.by_name("src")?.set_property("uri", uri.as_str());
    let sink = bin.by_name("sink")?.downcast::<gst_app::AppSink>().ok()?;
    if pipeline.set_state(gst::State::Paused).is_err() {
        let _ = pipeline.set_state(gst::State::Null);
        return None;
    }
    let sample = sink.try_pull_preroll(gst::ClockTime::from_seconds(5));
    let _ = pipeline.set_state(gst::State::Null);
    rgba(&sample?)
}

fn rgba(sample: &gst::Sample) -> Option<image::RgbaImage> {
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let map = sample.buffer()?.map_readable().ok()?;
    let (w, h) = (info.width() as usize, info.height() as usize);
    let stride = usize::try_from(*info.stride().first()?).ok()?;
    let rows: Option<Vec<&[u8]>> = (0..h).map(|y| map.get(y * stride..y * stride + w * 4)).collect();
    image::RgbaImage::from_raw(w as u32, h as u32, rows?.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumbnail_covers_its_card_and_never_grows() {
        let of = |w, h| size(&CaptureRecord::new("a.png".into(), CaptureKind::Screenshot, chrono::Utc::now(), 1, w, h, None));
        assert_eq!(of(3024, 1964), (604, 392));
        assert_eq!(of(300, 200), (300, 200));
        assert_eq!(of(800, 6000), (280, 2100));
        assert_eq!(of(800, 30_000), (213, 8000));
        assert_eq!(of(3000, 300), (3000, 300));
        assert_eq!(of(0, 0), (524, 392));
    }

    #[test]
    fn a_moving_gif_has_a_thumbnail() {
        let frame = b"\x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00";
        let start = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff";
        let gif = [&start[..], frame, frame, b"\x3b"].concat();
        let at = std::env::temp_dir().join(format!("capio-thumb-{}", std::process::id()));
        let (source, dest) = (at.with_extension("gif"), at.with_extension("png"));
        std::fs::write(&source, gif).unwrap();
        let (done, _) = async_channel::bounded(1);
        assert!(make(&Job { source: source.clone(), kind: CaptureKind::Gif, dest: dest.clone(), size: (1, 1), done }));
        let _ = (std::fs::remove_file(source), std::fs::remove_file(dest));
    }
}
