//! The round webcam bubble, on screen during the ready step and the recording (so it is in the video, like on the
//! Mac). Live camera through GStreamer into a round picture; drag it anywhere. OWNER: record agent (C).
use super::windows;
use crate::core::geometry::Rect;
use gst::prelude::*;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::Cell;
use std::str::FromStr;

/// The bubble is at most this big, in logical pixels.
const MAX_SIZE: f64 = 150.0;
/// Room between the bubble and the area's right and bottom edge.
const INSET: f64 = 14.0;

const CSS: &str = r#"
window.capio-webcam { background: transparent; }
.capio-webcam-circle {
  border-radius: 9999px;
  border: 3px solid white;
  background: black;
  box-shadow: 0 4px 14px rgba(0,0,0,0.35);
}
.capio-webcam-note { color: white; font-size: 11px; font-weight: 600; }
"#;

/// A camera that sends nothing for this long says so in the bubble (an infrared or virtual camera stays black).
const NO_PICTURE_AFTER: std::time::Duration = std::time::Duration::from_secs(2);

/// Where the bubble goes in an area: the bottom right corner, at most 150 pixels; x, y, size.
pub fn frame_in(area: Rect) -> (f64, f64, f64) {
    let size = MAX_SIZE.min(area.w / 3.0).min(area.h / 2.0).max(1.0);
    (area.x + area.w - size - INSET, area.y + area.h - size - INSET, size)
}

pub struct Bubble {
    /// The camera's name, as in the menus.
    pub name: String,
    window: gtk::Window,
    picture: gtk::Picture,
    pipeline: gst::Pipeline,
    closed: Cell<bool>,
}

impl Bubble {
    /// Opens the camera from Settings (or the first one) and shows the bubble; None without a camera.
    pub fn open() -> Option<Bubble> {
        let all = cameras();
        let Some(camera) = chosen(&names(&all), &crate::prefs::get().cam_device).and_then(|i| all.get(i)) else {
            eprintln!("capio: webcam: Ubuntu lists no camera");
            return None;
        };
        let name = gst::prelude::DeviceExt::display_name(camera).to_string();
        let (pipeline, frames) = camera_pipeline(camera)?;
        windows::load_css(CSS);
        let window = windows::overlay_window("webcam");
        window.add_css_class("capio-webcam");
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Cover);
        picture.set_can_shrink(true);
        picture.add_css_class("capio-webcam-circle");
        picture.set_overflow(gtk::Overflow::Hidden);
        let note = gtk::Label::new(Some("No picture from this camera"));
        note.add_css_class("capio-webcam-note");
        note.set_wrap(true);
        note.set_justify(gtk::Justification::Center);
        note.set_margin_start(14);
        note.set_margin_end(14);
        note.set_visible(false);
        let stack = gtk::Overlay::new();
        stack.set_child(Some(&picture));
        stack.add_overlay(&note);
        window.set_child(Some(&stack));
        windows::movable(&window);
        // A flag, not a cancelled timer: removing a timer that already ran aborts the program.
        let seen = std::rc::Rc::new(Cell::new(false));
        let (late, waiting) = (note.downgrade(), seen.clone());
        glib::timeout_add_local_once(NO_PICTURE_AFTER, move || {
            if let Some(note) = late.upgrade().filter(|_| !waiting.get()) {
                note.set_visible(true);
            }
        });
        let target = picture.downgrade();
        glib::spawn_future_local(async move {
            while let Ok((w, h, stride, bytes)) = frames.recv().await {
                let Some(picture) = target.upgrade() else { break };
                if !seen.replace(true) {
                    note.set_visible(false);
                }
                let texture = gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(bytes), stride);
                picture.set_paintable(Some(&texture));
            }
        });
        if pipeline.set_state(gst::State::Playing).is_err() {
            eprintln!("capio: webcam: {name} does not start");
            let _ = pipeline.set_state(gst::State::Null);
            window.destroy();
            return None;
        }
        Some(Bubble { name, window, picture, pipeline, closed: Cell::new(false) })
    }

    /// Puts the bubble at the bottom right inside `rect` (logical, relative to `monitor`).
    pub fn place(&self, monitor: &gdk::Monitor, rect: Rect) {
        let g = monitor.geometry();
        let (x, y, size) = frame_in(rect);
        let side = size.round() as i32;
        self.picture.set_size_request(side, side);
        self.window.set_default_size(side, side);
        self.window.present();
        crate::helper::place(&self.window, g.x() + x.round() as i32, g.y() + y.round() as i32);
    }

    /// Keeps the bubble above every other window (during the recording).
    pub fn keep_above(&self) {
        crate::helper::keep_above(&self.window, true);
    }

    pub fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        let _ = self.pipeline.set_state(gst::State::Null);
        self.window.destroy();
    }
}

impl Drop for Bubble {
    fn drop(&mut self) {
        self.close();
    }
}

/// The cameras Ubuntu knows (V4L2 or PipeWire), in its order.
fn cameras() -> Vec<gst::Device> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Video/Source"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    let found = monitor.devices().into_iter().collect();
    monitor.stop();
    found
}

fn names(cameras: &[gst::Device]) -> Vec<String> {
    cameras.iter().map(|c| gst::prelude::DeviceExt::display_name(c).to_string()).collect()
}

/// The camera names for the menus, each once.
// ponytail: a camera is known by its name; of two cameras of the same model the first is used. Store PipeWire's
// node.name when someone needs both.
pub fn camera_names() -> Vec<String> {
    let mut seen = Vec::new();
    for name in names(&cameras()) {
        if !seen.contains(&name) {
            seen.push(name);
        }
    }
    seen
}

/// Which camera to open: the stored one, else the first (nothing stored, or that camera is gone).
fn chosen(names: &[String], stored: &str) -> Option<usize> {
    names.iter().position(|n| n == stored).or(if names.is_empty() { None } else { Some(0) })
}

type Frame = (i32, i32, usize, Vec<u8>);

/// camera → decode (raw passes straight through, MJPEG only webcams are decoded) → mirror → RGBA at twice the
/// bubble's size → frames over a channel to the main thread.
fn camera_pipeline(camera: &gst::Device) -> Option<(gst::Pipeline, async_channel::Receiver<Frame>)> {
    let src = gst::prelude::DeviceExt::create_element(camera, None).ok()?;
    // WirePlumber 0.4 (Ubuntu 24.04) links no PipeWire stream without media.type: "target not found", no camera.
    if src.find_property("stream-properties").is_some() {
        let props = gst::Structure::builder("props")
            .field("media.type", "Video")
            .field("media.category", "Capture")
            .field("media.role", "Camera")
            .build();
        src.set_property("stream-properties", &props);
    }
    pipeline_from(src).map_err(|e| eprintln!("capio: webcam: {e}")).ok()
}

fn pipeline_from(src: gst::Element) -> Result<(gst::Pipeline, async_channel::Receiver<Frame>), String> {
    let pipeline = gst::Pipeline::new();
    let make = |f: &str| gst::ElementFactory::make(f).build().map_err(|_| format!("GStreamer has no {f}"));
    let (decode, convert, flip, scale) = (make("decodebin")?, make("videoconvert")?, make("videoflip")?, make("videoscale")?);
    flip.set_property_from_str("method", "horizontal-flip");
    let caps = gst::Caps::builder("video/x-raw").field("format", "RGBA").field("height", (MAX_SIZE * 2.0) as i32).build();
    let sink = gst_app::AppSink::builder().caps(&caps).max_buffers(1).drop(true).sync(false).build();
    let sink_el: &gst::Element = sink.upcast_ref();
    pipeline.add_many([&src, &decode, &convert, &flip, &scale, sink_el]).map_err(|e| e.to_string())?;
    // Plain memory only: PipeWire offers DMA-BUF first (Ubuntu 26.04), which videoconvert cannot read.
    let plain = gst::Caps::from_str("video/x-raw; image/jpeg").map_err(|e| e.to_string())?;
    src.link_filtered(&decode, &plain).map_err(|e| e.to_string())?;
    gst::Element::link_many([&convert, &flip, &scale, sink_el]).map_err(|e| e.to_string())?;
    // decodebin makes its video pad once it knows what the camera sends.
    let convert_in = convert.static_pad("sink").ok_or("videoconvert without sink pad")?;
    decode.connect_pad_added(move |_, pad| {
        if !convert_in.is_linked() {
            let _ = pad.link(&convert_in);
        }
    });
    let (send, recv) = async_channel::bounded::<Frame>(2);
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                if let Some(frame) = frame_of(&sample) {
                    let _ = send.try_send(frame);
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    Ok((pipeline, recv))
}

fn frame_of(sample: &gst::Sample) -> Option<Frame> {
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let map = sample.buffer()?.map_readable().ok()?;
    let stride = info.stride()[0] as usize;
    Some((info.width() as i32, info.height() as i32, stride, map.as_slice().to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs GStreamer's base and good plugins (on Ubuntu, not in the build image): skipped without them.
    #[test]
    fn raw_and_mjpeg_only_cameras_give_frames() {
        gst::init().expect("gst");
        for camera in ["videotestsrc num-buffers=30 ! video/x-raw,width=640,height=480 ! identity", "videotestsrc num-buffers=30 ! video/x-raw,width=640,height=480 ! jpegenc"] {
            let Ok(camera) = gst::parse::bin_from_description(camera, true) else {
                eprintln!("skipped: no videotestsrc or jpegenc");
                return;
            };
            let (pipeline, frames) = pipeline_from(camera.upcast()).expect("pipeline");
            pipeline.set_state(gst::State::Playing).expect("playing");
            let frame = frames.recv_blocking().expect("a frame");
            let _ = pipeline.set_state(gst::State::Null);
            assert_eq!(frame.1, (MAX_SIZE * 2.0) as i32, "scaled to twice the bubble");
            assert!(frame.0 > 0 && frame.3.len() >= frame.2 * frame.1 as usize, "RGBA rows");
        }
    }

    #[test]
    fn the_stored_camera_wins_and_a_missing_one_falls_back_to_the_first() {
        let names = ["Integrated Camera".to_string(), "C922 Pro Stream Webcam".to_string()];
        assert_eq!(chosen(&names, "C922 Pro Stream Webcam"), Some(1));
        assert_eq!(chosen(&names, ""), Some(0));
        assert_eq!(chosen(&names, "Unplugged"), Some(0));
        assert_eq!(chosen(&[], "C922 Pro Stream Webcam"), None);
    }

    #[test]
    fn the_bubble_sits_bottom_right_at_most_150() {
        let big = Rect { x: 100.0, y: 50.0, w: 1200.0, h: 800.0 };
        assert_eq!(frame_in(big), (100.0 + 1200.0 - 150.0 - 14.0, 50.0 + 800.0 - 150.0 - 14.0, 150.0));
        let small = Rect { x: 0.0, y: 0.0, w: 300.0, h: 160.0 };
        assert_eq!(frame_in(small).2, 80.0, "a third of the width or half the height");
    }
}
