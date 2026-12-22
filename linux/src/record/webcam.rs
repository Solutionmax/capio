//! The webcam: which cameras there are, and the live picture of one through GStreamer. What shows it on the screen is in
//! `bubble` (so it is in the video, like on the Mac). OWNER: record agent (C).
use crate::capture::canvas_drawing::graphene;
use crate::core::geometry::Rect;
use crate::ui::background;
use gst::prelude::*;
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::RefCell;
use std::rc::Rc;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How high the pictures are: twice the largest bubble.
const PICTURE_HEIGHT: i32 = 520;

/// A camera that sends nothing for this long says so in the bubble (an infrared or virtual camera stays black).
const NO_PICTURE_AFTER: Duration = Duration::from_secs(2);

/// A running camera. The bubble and the button in the bar draw the same last picture; the camera stops with the last one
/// that holds it.
pub struct Camera {
    pipeline: gst::Pipeline,
    picture: RefCell<Option<gdk::Texture>>,
    watchers: RefCell<Vec<glib::WeakRef<gtk::Widget>>>,
    opened: Instant,
}

impl Camera {
    /// The camera from Settings, or the first one; None without a camera. Off the GTK thread: one takes its time to start.
    pub async fn open() -> Option<Rc<Camera>> {
        let name = crate::prefs::get().cam_device;
        let (pipeline, frames) = background::spawn(move || open_chosen(&name)).recv().await.ok()?.ok()?;
        let camera =
            Rc::new(Camera { pipeline, picture: RefCell::new(None), watchers: RefCell::new(Vec::new()), opened: Instant::now() });
        let me = Rc::downgrade(&camera);
        glib::spawn_future_local(async move {
            while let Ok((w, h, stride, bytes)) = frames.recv().await {
                let Some(camera) = me.upgrade() else { break };
                let bytes = glib::Bytes::from_owned(bytes);
                let texture = gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &bytes, stride);
                camera.picture.replace(Some(texture.upcast()));
                camera.draw_again();
            }
        });
        let me = Rc::downgrade(&camera);
        glib::timeout_add_local_once(NO_PICTURE_AFTER, move || {
            if let Some(camera) = me.upgrade() {
                camera.draw_again();
            }
        });
        Some(camera)
    }

    /// `w` is drawn again with every new picture.
    pub fn watch(&self, w: &impl IsA<gtk::Widget>) {
        self.watchers.borrow_mut().push(w.upcast_ref::<gtk::Widget>().downgrade());
    }

    fn draw_again(&self) {
        self.watchers.borrow_mut().retain(|w| w.upgrade().inspect(|w| w.queue_draw()).is_some());
    }

    /// It is on, but it sends no picture.
    pub fn is_silent(&self) -> bool {
        self.picture.borrow().is_none() && self.opened.elapsed() >= NO_PICTURE_AFTER
    }

    /// The last picture, filling `r`.
    pub fn draw(&self, s: &gtk::Snapshot, r: &Rect, radius: f64) {
        s.push_rounded_clip(&gsk::RoundedRect::from_rect(graphene(r), radius as f32));
        s.append_color(&gdk::RGBA::BLACK, &graphene(r));
        if let Some(t) = self.picture.borrow().as_ref() {
            let (w, h) = (f64::from(t.width()), f64::from(t.height()));
            let scale = (r.w / w).max(r.h / h);
            let (w, h) = (w * scale, h * scale);
            s.save();
            s.translate(&graphene::Point::new(r.mid_x() as f32, r.mid_y() as f32));
            // The pictures come mirrored.
            if !crate::prefs::get().cam_mirror {
                s.scale(-1.0, 1.0);
            }
            s.append_scaled_texture(t, gsk::ScalingFilter::Trilinear, &graphene(&Rect::new(-w / 2.0, -h / 2.0, w, h)));
            s.restore();
        }
        s.pop();
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // Not on the GTK thread: on Ubuntu 24.04 the camera system can hang while a camera closes.
        let pipeline = self.pipeline.clone();
        background::spawn(move || pipeline.set_state(gst::State::Null).is_ok());
    }
}

/// The cameras Ubuntu knows (V4L2 or PipeWire), in its order.
fn cameras() -> Vec<gst::Device> {
    // The search goes on once it has found one: on Ubuntu 26.04 (PipeWire 1.6.2) Capio crashed in PipeWire's own thread
    // when a camera ran after a search that was stopped and a recording then opened its streams.
    static SEARCH: Mutex<Option<gst::DeviceMonitor>> = Mutex::new(None);
    let mut search = SEARCH.lock().unwrap_or_else(|e| e.into_inner());
    let known: Vec<_> = search.iter().flat_map(|m| m.devices()).collect();
    if !known.is_empty() {
        return known;
    }
    if let Some(old) = search.take() {
        old.stop();
    }
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Video/Source"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    monitor.bus().set_flushing(true); // nobody reads its news
    let found = monitor.devices().into_iter().collect();
    *search = Some(monitor);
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

/// The camera called `stored` (or the first one) for a look at yourself in Settings: what runs it, and its pictures,
/// mirrored. Or what to tell when there is nothing to see. Setting it to `Null` lets go of the camera. May run on any
/// thread.
pub(crate) fn open_chosen(stored: &str) -> Result<(gst::Pipeline, async_channel::Receiver<Frame>), &'static str> {
    const CLOSED: &str = "This camera does not open";
    let all = cameras();
    let camera = chosen(&names(&all), stored).and_then(|i| all.get(i)).ok_or("There is no camera")?;
    let (pipeline, frames) = camera_pipeline(camera).ok_or(CLOSED)?;
    if pipeline.set_state(gst::State::Playing).is_err() {
        let _ = pipeline.set_state(gst::State::Null);
        return Err(CLOSED);
    }
    Ok((pipeline, frames))
}

/// Which camera to open: the stored one, else the first (nothing stored, or that camera is gone).
fn chosen(names: &[String], stored: &str) -> Option<usize> {
    names.iter().position(|n| n == stored).or(if names.is_empty() { None } else { Some(0) })
}

/// Width, height, bytes in a row, RGBA.
pub(crate) type Frame = (i32, i32, usize, Vec<u8>);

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
    let caps = gst::Caps::builder("video/x-raw").field("format", "RGBA").field("height", PICTURE_HEIGHT).build();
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
            assert_eq!(frame.1, PICTURE_HEIGHT, "scaled for the largest bubble");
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
}
