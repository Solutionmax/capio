//! Thumbnails for the overview and the notice (Thumbnails in HistoryView.swift). Kept on disk under
//! `data_dir()/thumbs`, keyed by capture and size, so a trimmed video gets a new one. OWNER: data agent (A).
use crate::core::history::{CaptureKind, CaptureRecord};
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const MAX_SIDE: u32 = 480;
const MEMORY_LIMIT: usize = 400;
const WORKERS: usize = 2;

struct Job {
    source: PathBuf,
    kind: CaptureKind,
    dest: PathBuf,
    done: async_channel::Sender<bool>,
}

thread_local! {
    static MEMORY: RefCell<HashMap<PathBuf, gdk::Texture>> = RefCell::new(HashMap::new());
}

fn folder() -> PathBuf {
    crate::prefs::data_dir().join("thumbs")
}

fn thumb_path(r: &CaptureRecord) -> PathBuf {
    folder().join(format!("{}-{}.png", r.id, r.bytes))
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
    let job = Job { source, kind: r.kind, dest: dest.clone(), done: send };
    if queue().send_blocking(job).is_err() {
        done(None);
        return;
    }
    glib::spawn_future_local(async move {
        let made = recv.recv().await.unwrap_or(false);
        let texture = made.then(|| gdk::Texture::from_filename(&dest).ok()).flatten();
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
                    let ok = job.dest.exists() || make(&job.source, job.kind, &job.dest);
                    let _ = job.done.send_blocking(ok);
                }
            });
            if let Err(e) = started {
                eprintln!("capio: no thumbnail thread: {e}");
            }
        }
        send
    })
}

fn make(source: &Path, kind: CaptureKind, dest: &Path) -> bool {
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = dest.with_extension(format!("tmp{}", std::process::id()));
    let ok = match kind {
        CaptureKind::Screencast => video_frame(source).is_some_and(|img| save_small(&img, &tmp)),
        CaptureKind::Screenshot | CaptureKind::Gif => picture(source, &tmp),
    };
    ok && std::fs::rename(&tmp, dest).is_ok()
}

/// PNG, JPEG or the first frame of a GIF, scaled down by gdk-pixbuf while it reads.
fn picture(source: &Path, dest: &Path) -> bool {
    match gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(source, MAX_SIDE as i32, MAX_SIDE as i32, true) {
        Ok(p) => p.savev(dest, "png", &[]).is_ok(),
        Err(_) => false,
    }
}

fn save_small(img: &image::RgbaImage, dest: &Path) -> bool {
    let (w, h) = fit(img.width(), img.height(), MAX_SIDE);
    image::imageops::thumbnail(img, w, h).save_with_format(dest, image::ImageFormat::Png).is_ok()
}

/// The size that fits in `max` x `max`, never enlarged, at least one pixel.
pub fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    if w <= max && h <= max {
        return (w.max(1), h.max(1));
    }
    let scale = max as f64 / w.max(h) as f64;
    (((w as f64 * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1))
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
    use super::fit;

    #[test]
    fn thumbnails_fit_and_never_grow() {
        assert_eq!(fit(3024, 1964, 480), (480, 312));
        assert_eq!(fit(200, 100, 480), (200, 100));
        assert_eq!(fit(10, 5000, 480), (1, 480));
    }
}
