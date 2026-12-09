//! The round webcam bubble, on screen during the ready step and the recording (so it is in the video, like on the
//! Mac). Live camera through GStreamer into a round picture; drag it anywhere. OWNER: record agent (C).
use super::windows;
use crate::core::geometry::Rect;
use gst::prelude::*;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::Cell;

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
"#;

/// Where the bubble goes in an area: the bottom right corner, at most 150 pixels; x, y, size.
pub fn frame_in(area: Rect) -> (f64, f64, f64) {
    let size = MAX_SIZE.min(area.w / 3.0).min(area.h / 2.0).max(1.0);
    (area.x + area.w - size - INSET, area.y + area.h - size - INSET, size)
}

pub struct Bubble {
    window: gtk::Window,
    picture: gtk::Picture,
    pipeline: gst::Pipeline,
    closed: Cell<bool>,
}

impl Bubble {
    /// Opens the camera and shows the bubble; None without a camera.
    pub fn open() -> Option<Bubble> {
        let camera = first_camera()?;
        let (pipeline, frames) = camera_pipeline(&camera)?;
        windows::load_css(CSS);
        let window = windows::overlay_window("webcam");
        window.add_css_class("capio-webcam");
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Cover);
        picture.set_can_shrink(true);
        picture.add_css_class("capio-webcam-circle");
        picture.set_overflow(gtk::Overflow::Hidden);
        window.set_child(Some(&picture));
        windows::movable(&window);
        let target = picture.downgrade();
        glib::spawn_future_local(async move {
            while let Ok((w, h, stride, bytes)) = frames.recv().await {
                let Some(picture) = target.upgrade() else { break };
                let texture = gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(bytes), stride);
                picture.set_paintable(Some(&texture));
            }
        });
        if pipeline.set_state(gst::State::Playing).is_err() {
            let _ = pipeline.set_state(gst::State::Null);
            window.destroy();
            return None;
        }
        Some(Bubble { window, picture, pipeline, closed: Cell::new(false) })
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

/// The first camera Ubuntu knows (V4L2 or PipeWire).
fn first_camera() -> Option<gst::Device> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Video/Source"), None);
    monitor.start().ok()?;
    let found = monitor.devices().into_iter().next();
    monitor.stop();
    found
}

type Frame = (i32, i32, usize, Vec<u8>);

/// camera → decode (raw passes straight through, MJPEG only webcams are decoded) → mirror → RGBA at twice the
/// bubble's size → frames over a channel to the main thread.
fn camera_pipeline(camera: &gst::Device) -> Option<(gst::Pipeline, async_channel::Receiver<Frame>)> {
    let src = gst::prelude::DeviceExt::create_element(camera, None).ok()?;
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
    src.link(&decode).map_err(|e| e.to_string())?;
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
        for camera in ["videotestsrc num-buffers=30 ! video/x-raw,width=640,height=480", "videotestsrc num-buffers=30 ! video/x-raw,width=640,height=480 ! jpegenc"] {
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
    fn the_bubble_sits_bottom_right_at_most_150() {
        let big = Rect { x: 100.0, y: 50.0, w: 1200.0, h: 800.0 };
        assert_eq!(frame_in(big), (100.0 + 1200.0 - 150.0 - 14.0, 50.0 + 800.0 - 150.0 - 14.0, 150.0));
        let small = Rect { x: 0.0, y: 0.0, w: 300.0, h: 160.0 };
        assert_eq!(frame_in(small).2, 80.0, "a third of the width or half the height");
    }
}
