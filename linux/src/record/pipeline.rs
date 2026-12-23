//! Mirrors Capio/Recorder.swift: one area of one monitor into an MP4, with the microphone and the computer's sound
//! mixed into one AAC track while recording. Pausing drops buffers and moves later ones back (see `PauseTimeline`),
//! so the file has no gap and picture and sound stay together.
//!
//! pipewiresrc → videocrop → videoconvert → videoscale → videorate → x264enc → h264parse ┐
//! pulsesrc (mic) → audioconvert → audioresample → volume → level ┐                       ├ mp4mux → filesink
//! pulsesrc (computer) → audioconvert → audioresample → volume → level ┴ audiomixer → aac ┘
use super::timeline::PauseTimeline;
use crate::core::geometry::Rect;
use crate::core::quality;
use gst::prelude::*;
use gtk::glib;
use std::os::fd::RawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Posted on the bus by the first picture.
const FIRST_PICTURE: &str = "capio-first-picture";

/// What one recording needs to know.
pub struct Config {
    /// The PipeWire remote and node from the screen cast portal.
    pub fd: RawFd,
    pub node: u32,
    /// The monitor's size in logical pixels: the stream shows all of it.
    pub stream_size: (f64, f64),
    /// The area, in logical pixels from the monitor's top left.
    pub rect: Rect,
    /// Pixel size of the video and its frame rate.
    pub out: (i64, i64),
    pub fps: i64,
    /// A GIF is made from this file later: picture only, encoded for quality instead of size.
    pub gif: bool,
    /// None: no microphone. Some(None): the default one. Some(Some(id)): that source.
    pub mic: Option<Option<String>>,
    /// The source of the computer's sound (a monitor), or None.
    pub computer: Option<String>,
    pub mic_muted: bool,
    pub computer_muted: bool,
    pub output: PathBuf,
}

/// What the recording tells the session, on the main thread.
pub enum Event {
    /// The first picture is in: the recording really runs.
    Started,
    MicLevel(f32),
    ComputerLevel(f32),
    /// The pipeline failed or the stream ended by itself; the text says what happened.
    Failed(String),
    /// The file is finished after `stop`.
    Done,
}

/// The pixels of the stream that are cut out: what lies outside the area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

/// The crop for an area on a stream of `buffer` pixels showing `logical` points. When the output is within two pixels
/// of the cut, the cut takes the output's size: no resampling, so text stays sharp.
pub fn crop_for(rect: Rect, logical: (f64, f64), buffer: (i32, i32), out: (i64, i64)) -> Crop {
    let (bw, bh) = (buffer.0.max(2), buffer.1.max(2));
    let sx = if logical.0 > 0.0 { f64::from(bw) / logical.0 } else { 1.0 };
    let sy = if logical.1 > 0.0 { f64::from(bh) / logical.1 } else { 1.0 };
    let left = ((rect.x * sx).round() as i32).clamp(0, bw - 2);
    let top = ((rect.y * sy).round() as i32).clamp(0, bh - 2);
    let near = |cut: i32, want: i64| if (i64::from(cut) - want).abs() <= 2 { want as i32 } else { cut };
    let w = near((rect.w * sx).round() as i32, out.0).clamp(2, bw - left);
    let h = near((rect.h * sy).round() as i32, out.1).clamp(2, bh - top);
    Crop { left, right: bw - left - w, top, bottom: bh - top - h }
}

/// x264's speed: fast enough for the size and rate on an ordinary laptop.
pub fn x264_preset(width: i64, height: i64, fps: i64) -> &'static str {
    let load = width * height * fps;
    if load <= 1920 * 1080 * 30 {
        "veryfast"
    } else if load <= 2560 * 1440 * 60 {
        "superfast"
    } else {
        "ultrafast"
    }
}

/// A level message (rms in dB per channel) as the 0 to 1 of the meters: rough RMS, scaled like the Mac.
pub fn meter_level(rms_db: &[f64]) -> f32 {
    if rms_db.is_empty() {
        return 0.0;
    }
    let mean = rms_db.iter().map(|db| 10f64.powf(db / 20.0)).sum::<f64>() / rms_db.len() as f64;
    (mean * 6.0).clamp(0.0, 1.0) as f32
}

#[derive(Default)]
struct Clocked {
    timeline: PauseTimeline,
    /// Running time of the first and the last picture, after the pauses.
    first_video: Option<u64>,
    last_video: u64,
}

pub struct Recorder {
    pipeline: gst::Pipeline,
    clocked: Arc<Mutex<Clocked>>,
    /// Encoded bytes on their way into the file: mp4mux writes them once a second.
    bytes: Arc<AtomicU64>,
    /// Where each source's data enters the pipeline; Stop ends every branch here.
    entries: Vec<gst::Pad>,
    mic_volume: Option<gst::Element>,
    computer_volume: Option<gst::Element>,
    _watch: gst::bus::BusWatchGuard,
}

fn lock(c: &Mutex<Clocked>) -> MutexGuard<'_, Clocked> {
    c.lock().unwrap_or_else(|e| e.into_inner())
}

/// An element by name; the error names the Ubuntu package it comes from.
fn make(factory: &str) -> Result<gst::Element, String> {
    gst::ElementFactory::make(factory).build().map_err(|_| format!("GStreamer element {factory} is missing ({}).", package_of(factory)))
}

fn package_of(factory: &str) -> &'static str {
    match factory {
        "pipewiresrc" => "gstreamer1.0-pipewire",
        "pulsesrc" | "mp4mux" | "videocrop" | "level" | "h264parse" | "aacparse" | "v4l2src" | "videoflip" => {
            "gstreamer1.0-plugins-good"
        }
        "x264enc" => "gstreamer1.0-plugins-ugly",
        "avenc_aac" => "gstreamer1.0-libav",
        _ => "gstreamer1.0-plugins-base",
    }
}

fn caps_filter(caps: gst::Caps) -> Result<gst::Element, String> {
    let f = make("capsfilter")?;
    f.set_property("caps", caps);
    Ok(f)
}

fn link(elements: &[&gst::Element]) -> Result<(), String> {
    gst::Element::link_many(elements.iter().copied()).map_err(|e| format!("The recording could not be set up: {e}"))
}

/// The time on the pipeline's own clock, as its buffers carry it.
fn running_now(pipeline: &gst::Pipeline) -> u64 {
    let now = pipeline.clock().map(|c| c.time());
    match (now, pipeline.base_time()) {
        (Some(now), Some(base)) => now.saturating_sub(base).nseconds(),
        _ => 0,
    }
}

/// Running time of a buffer on `pad`, from the pad's segment.
fn running_time(pad: &gst::Pad, pts: gst::ClockTime) -> Option<u64> {
    let seg = pad.sticky_event::<gst::event::Segment>(0)?;
    let seg = seg.segment().downcast_ref::<gst::ClockTime>()?.clone();
    seg.to_running_time(pts).map(|t| t.nseconds())
}

/// Moves a buffer back by `offset` nanoseconds.
fn shift(info: &mut gst::PadProbeInfo, offset: u64) {
    if offset == 0 {
        return;
    }
    let Some(buffer) = info.buffer_mut() else { return };
    let b = buffer.make_mut();
    let back = gst::ClockTime::from_nseconds(offset);
    if let Some(pts) = b.pts() {
        b.set_pts(pts.checked_sub(back));
    }
    if let Some(dts) = b.dts() {
        b.set_dts(dts.checked_sub(back));
    }
}

impl Recorder {
    /// Builds the pipeline and starts it. `on_event` runs on the main thread.
    pub fn start(cfg: Config, on_event: impl Fn(Event) + 'static) -> Result<Recorder, String> {
        let pipeline = gst::Pipeline::with_name("capio-recording");
        // One clock for every source: the system's, so pauses are measured on what the buffers carry.
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        let clocked = Arc::new(Mutex::new(Clocked::default()));
        let bytes = Arc::new(AtomicU64::new(0));
        let mux = make("mp4mux")?;
        // Written in parts of a second, each with its own index: a recording that is cut off (a crash, no more power) still
        // opens. At the end it becomes a normal video, and `trimmer::tidy` puts the index at the front.
        mux.set_property("fragment-duration", 1000u32);
        mux.set_property_from_str("fragment-mode", "first-moov-then-finalise");
        let sink = make("filesink")?;
        sink.set_property("location", cfg.output.to_string_lossy().to_string());
        pipeline.add_many([&mux, &sink]).map_err(|e| e.to_string())?;
        link(&[&mux, &sink])?;
        let video = add_video(&pipeline, &cfg, &mux, &clocked, &bytes)?;
        let (mic_volume, computer_volume) = add_sound(&pipeline, &cfg, &mux, &clocked, &bytes)?;
        let entries = std::iter::once(video).chain(sound_entries(&pipeline)).collect();
        let watch = watch_bus(&pipeline, on_event)?;
        if let Err(e) = pipeline.set_state(gst::State::Playing) {
            let _ = pipeline.set_state(gst::State::Null);
            return Err(format!("The recording did not start: {e}"));
        }
        Ok(Recorder { pipeline, clocked, bytes, entries, mic_volume, computer_volume, _watch: watch })
    }

    /// The moment is read now: buffers taken before it stay, later ones wait for the resume.
    pub fn set_paused(&self, paused: bool) {
        let now = running_now(&self.pipeline);
        let mut c = lock(&self.clocked);
        if paused { c.timeline.pause(now) } else { c.timeline.resume(now) }
    }

    pub fn set_mic_muted(&self, muted: bool) {
        if let Some(v) = &self.mic_volume {
            v.set_property("mute", muted);
        }
    }

    pub fn set_computer_muted(&self, muted: bool) {
        if let Some(v) = &self.computer_volume {
            v.set_property("mute", muted);
        }
    }

    /// The size so far: the encoded picture and sound (the file itself grows once a second).
    pub fn bytes_written(&self) -> i64 {
        self.bytes.load(Ordering::Relaxed) as i64
    }

    /// Ends every branch where its data comes in, so the file is finished even when a source has stopped by
    /// itself (a source that ended with an error never passes on an end of stream). `Event::Done` follows.
    pub fn stop(&self) {
        for pad in &self.entries {
            pad.send_event(gst::event::Eos::new());
        }
    }

    /// The length in seconds, from the first picture to now (or where a pause began); None when not a single
    /// picture came in.
    pub fn length(&self) -> Option<f64> {
        let now = running_now(&self.pipeline);
        let c = lock(&self.clocked);
        let first = c.first_video?;
        let end = c.timeline.position(now).max(c.last_video);
        Some(end.saturating_sub(first) as f64 / 1e9)
    }

    /// Where a moment (in milliseconds on the clock of `glib::monotonic_time`, which is the clock of the pipeline) is in the
    /// recording, in seconds. None during a pause.
    pub fn clock(&self) -> impl Fn(f64) -> Option<f64> + use<> {
        let base = self.pipeline.base_time().map_or(0, |t| t.nseconds());
        let (timeline, first) = {
            let c = lock(&self.clocked);
            (c.timeline.clone(), c.first_video)
        };
        move |ms| {
            let t = ((ms * 1e6) as u64).checked_sub(base)?;
            Some((t - timeline.offset(t)?) as f64 / 1e9 - first? as f64 / 1e9)
        }
    }

    /// Stops everything at once (after Done, or when giving up).
    pub fn shut_down(&self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// Adds the picture branch; returns where its data enters (after pipewiresrc).
fn add_video(
    pipeline: &gst::Pipeline,
    cfg: &Config,
    mux: &gst::Element,
    clocked: &Arc<Mutex<Clocked>>,
    bytes: &Arc<AtomicU64>,
) -> Result<gst::Pad, String> {
    let src = make("pipewiresrc")?;
    src.set_property("fd", cfg.fd);
    src.set_property("path", cfg.node.to_string());
    src.set_property("do-timestamp", true);
    src.set_property_from_str("keepalive-time", "1000");
    let crop = make("videocrop")?;
    let convert = make("videoconvert")?;
    let scale = make("videoscale")?;
    let (w, h) = (cfg.out.0 as i32, cfg.out.1 as i32);
    let sized = caps_filter(
        gst::Caps::builder("video/x-raw").field("width", w).field("height", h).field("pixel-aspect-ratio", gst::Fraction::new(1, 1)).build(),
    )?;
    let rate = make("videorate")?;
    let convert2 = make("videoconvert")?;
    let raw = caps_filter(
        gst::Caps::builder("video/x-raw").field("format", "I420").field("framerate", gst::Fraction::new(cfg.fps as i32, 1)).build(),
    )?;
    let queue = make("queue")?;
    for p in ["max-size-buffers", "max-size-bytes"] {
        queue.set_property_from_str(p, "0");
    }
    queue.set_property_from_str("max-size-time", "3000000000");
    let enc = make("x264enc")?;
    enc.set_property_from_str("speed-preset", x264_preset(cfg.out.0, cfg.out.1, cfg.fps));
    enc.set_property_from_str("key-int-max", &cfg.fps.to_string());
    if cfg.gif {
        enc.set_property_from_str("pass", "qual");
        enc.set_property_from_str("quantizer", "18");
    } else {
        let kbps = quality::video_bit_rate(cfg.out.0, cfg.out.1, cfg.fps) / 1000;
        enc.set_property_from_str("bitrate", &kbps.to_string());
    }
    let profile = caps_filter(gst::Caps::builder("video/x-h264").field("profile", "high").build())?;
    let parse = make("h264parse")?;
    let all = [&src, &crop, &convert, &scale, &sized, &rate, &convert2, &raw, &queue, &enc, &profile, &parse];
    pipeline.add_many(all).map_err(|e| e.to_string())?;
    link(&all)?;
    parse.link(mux).map_err(|e| format!("The video could not be set up: {e}"))?;
    let pad = src.static_pad("src").ok_or("pipewiresrc has no output")?;
    watch_caps(&pad, &crop, cfg);
    watch_pictures(&pad, clocked);
    count_bytes(&parse, bytes);
    crop.static_pad("sink").ok_or_else(|| "videocrop has no input".to_string())
}

/// Adds up the bytes leaving `element` (into the muxer).
fn count_bytes(element: &gst::Element, bytes: &Arc<AtomicU64>) {
    let Some(pad) = element.static_pad("src") else { return };
    let bytes = bytes.clone();
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if let Some(b) = info.buffer() {
            bytes.fetch_add(b.size() as u64, Ordering::Relaxed);
        }
        gst::PadProbeReturn::Ok
    });
}

/// Where the sound sources' data enters: the element after each pulsesrc.
fn sound_entries(pipeline: &gst::Pipeline) -> Vec<gst::Pad> {
    ["mic", "computer"]
        .iter()
        .filter_map(|name| pipeline.by_name(&format!("{name}-source")))
        .filter_map(|src| src.static_pad("src")?.peer())
        .collect()
}

/// Sets the crop from the stream's real size as soon as it is known (and again when the monitor changes mode).
fn watch_caps(pad: &gst::Pad, crop: &gst::Element, cfg: &Config) {
    let crop = crop.clone();
    let (rect, logical, out) = (cfg.rect, cfg.stream_size, cfg.out);
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
        let Some(gst::PadProbeData::Event(ev)) = &info.data else { return gst::PadProbeReturn::Ok };
        let gst::EventView::Caps(c) = ev.view() else { return gst::PadProbeReturn::Ok };
        let Some(s) = c.caps().structure(0) else { return gst::PadProbeReturn::Ok };
        let (Ok(bw), Ok(bh)) = (s.get::<i32>("width"), s.get::<i32>("height")) else { return gst::PadProbeReturn::Ok };
        let cut = crop_for(rect, logical, (bw, bh), out);
        crop.set_property("left", cut.left);
        crop.set_property("right", cut.right);
        crop.set_property("top", cut.top);
        crop.set_property("bottom", cut.bottom);
        gst::PadProbeReturn::Ok
    });
}

/// Pictures taken during a pause are dropped, later ones move back; the first and last are noted.
fn watch_pictures(pad: &gst::Pad, clocked: &Arc<Mutex<Clocked>>) {
    let clocked = clocked.clone();
    pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
        let Some(pts) = info.buffer().and_then(|b| b.pts()) else { return gst::PadProbeReturn::Ok };
        let Some(rt) = running_time(pad, pts) else { return gst::PadProbeReturn::Ok };
        let offset = {
            let mut c = lock(&clocked);
            let Some(offset) = c.timeline.offset(rt) else { return gst::PadProbeReturn::Drop };
            let at = rt - offset;
            if c.first_video.is_none() {
                c.first_video = Some(at);
                if let Some(element) = pad.parent_element() {
                    let _ = element.post_message(gst::message::Application::new(gst::Structure::new_empty(FIRST_PICTURE)));
                }
            }
            c.last_video = c.last_video.max(at);
            offset
        };
        shift(info, offset);
        gst::PadProbeReturn::Ok
    });
}

/// Sound before the first picture, or during a pause, is dropped; later sound moves back like the picture.
fn watch_sound(pad: &gst::Pad, clocked: &Arc<Mutex<Clocked>>) {
    let clocked = clocked.clone();
    pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
        let Some(pts) = info.buffer().and_then(|b| b.pts()) else { return gst::PadProbeReturn::Ok };
        let Some(rt) = running_time(pad, pts) else { return gst::PadProbeReturn::Ok };
        let offset = {
            let c = lock(&clocked);
            let Some(offset) = c.timeline.offset(rt) else { return gst::PadProbeReturn::Drop };
            match c.first_video {
                Some(first) if rt - offset >= first => offset,
                _ => return gst::PadProbeReturn::Drop,
            }
        };
        shift(info, offset);
        gst::PadProbeReturn::Ok
    });
}

/// The first AAC encoder that is installed.
fn aac_encoder() -> Result<gst::Element, String> {
    ["avenc_aac", "fdkaacenc", "voaacenc"]
        .into_iter()
        .find_map(|f| gst::ElementFactory::make(f).build().ok())
        .ok_or_else(|| "No AAC encoder is installed (gstreamer1.0-libav).".to_string())
}

type Volumes = (Option<gst::Element>, Option<gst::Element>);

fn add_sound(
    pipeline: &gst::Pipeline,
    cfg: &Config,
    mux: &gst::Element,
    clocked: &Arc<Mutex<Clocked>>,
    bytes: &Arc<AtomicU64>,
) -> Result<Volumes, String> {
    if cfg.gif || (cfg.mic.is_none() && cfg.computer.is_none()) {
        return Ok((None, None));
    }
    // The microphone alone is mono; with the computer's sound both go into one stereo track.
    let channels = if cfg.computer.is_some() { 2 } else { 1 };
    let mixer = make("audiomixer")?;
    mixer.set_property_from_str("start-time-selection", "first");
    let convert = make("audioconvert")?;
    let format = caps_filter(gst::Caps::builder("audio/x-raw").field("rate", 48_000i32).field("channels", channels).build())?;
    let enc = aac_encoder()?;
    enc.set_property_from_str("bitrate", &quality::audio_bit_rate(cfg.mic.is_some(), cfg.computer.is_some()).to_string());
    let queue = make("queue")?;
    let tail = [&mixer, &convert, &format, &enc, &queue];
    pipeline.add_many(tail).map_err(|e| e.to_string())?;
    link(&tail)?;
    queue.link(mux).map_err(|e| format!("The sound could not be set up: {e}"))?;
    count_bytes(&queue, bytes);
    let pad = mixer.static_pad("src").ok_or("audiomixer has no output")?;
    watch_sound(&pad, clocked);
    let mic = match &cfg.mic {
        Some(device) => Some(add_source(pipeline, device.as_deref(), "mic", channels, cfg.mic_muted, &mixer)?),
        None => None,
    };
    let computer = match &cfg.computer {
        Some(device) => Some(add_source(pipeline, Some(device), "computer", channels, cfg.computer_muted, &mixer)?),
        None => None,
    };
    Ok((mic, computer))
}

/// One sound source into the mixer; returns its volume, for mute.
fn add_source(
    pipeline: &gst::Pipeline,
    device: Option<&str>,
    name: &str,
    channels: i32,
    muted: bool,
    mixer: &gst::Element,
) -> Result<gst::Element, String> {
    let src = gst::ElementFactory::make("pulsesrc")
        .name(format!("{name}-source"))
        .build()
        .map_err(|_| format!("GStreamer element pulsesrc is missing ({}).", package_of("pulsesrc")))?;
    if let Some(device) = device {
        src.set_property("device", device);
    }
    src.set_property("client-name", "Capio");
    let convert = make("audioconvert")?;
    let resample = make("audioresample")?;
    let format = caps_filter(gst::Caps::builder("audio/x-raw").field("rate", 48_000i32).field("channels", channels).build())?;
    let volume = gst::ElementFactory::make("volume").name(format!("{name}-volume")).build().map_err(|_| "GStreamer element volume is missing.")?;
    volume.set_property("mute", muted);
    let level = gst::ElementFactory::make("level").name(format!("{name}-level")).build().map_err(|_| "GStreamer element level is missing (gstreamer1.0-plugins-good).")?;
    level.set_property("post-messages", true);
    level.set_property_from_str("interval", "100000000");
    let queue = make("queue")?;
    let all = [&src, &convert, &resample, &format, &volume, &level, &queue];
    pipeline.add_many(all).map_err(|e| e.to_string())?;
    link(&all)?;
    queue.link(mixer).map_err(|e| format!("The sound could not be set up: {e}"))?;
    Ok(volume)
}

fn watch_bus(pipeline: &gst::Pipeline, on_event: impl Fn(Event) + 'static) -> Result<gst::bus::BusWatchGuard, String> {
    let bus = pipeline.bus().ok_or("The recording has no bus.")?;
    bus.add_watch_local(move |_, msg| {
        if let Some(event) = event_of(msg) {
            on_event(event);
        }
        glib::ControlFlow::Continue
    })
    .map_err(|e| e.to_string())
}

fn event_of(msg: &gst::Message) -> Option<Event> {
    match msg.view() {
        gst::MessageView::Eos(_) => Some(Event::Done),
        gst::MessageView::Application(a) if a.structure().is_some_and(|s| s.name() == FIRST_PICTURE) => Some(Event::Started),
        gst::MessageView::Error(err) => {
            let from = msg.src().map(|s| s.name().to_string()).unwrap_or_default();
            eprintln!("capio: recording error from {from}: {} ({:?})", err.error(), err.debug());
            let text = if from.starts_with("pipewiresrc") {
                "The screen stream ended.".to_string()
            } else {
                format!("{}.", err.error().message().trim_end_matches('.'))
            };
            Some(Event::Failed(text))
        }
        gst::MessageView::Element(e) => {
            let s = e.structure()?;
            if s.name() != "level" {
                return None;
            }
            let rms: Vec<f64> = s.get::<glib::ValueArray>("rms").ok()?.iter().filter_map(|v| v.get::<f64>().ok()).collect();
            let level = meter_level(&rms);
            match msg.src()?.name().as_str() {
                "mic-level" => Some(Event::MicLevel(level)),
                "computer-level" => Some(Event::ComputerLevel(level)),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crop_follows_the_stream_scale() {
        let rect = Rect { x: 100.0, y: 50.0, w: 400.0, h: 300.0 };
        // A 2x monitor: 1440 x 900 points, 2880 x 1800 pixels.
        let c = crop_for(rect, (1440.0, 900.0), (2880, 1800), (800, 600));
        assert_eq!(c, Crop { left: 200, right: 2880 - 200 - 800, top: 100, bottom: 1800 - 100 - 600 });
        // An odd area keeps the even output size without resampling.
        let odd = Rect { x: 0.0, y: 0.0, w: 401.0, h: 301.0 };
        let c = crop_for(odd, (1440.0, 900.0), (1440, 900), (400, 300));
        assert_eq!((1440 - c.left - c.right, 900 - c.top - c.bottom), (400, 300));
        // An area past the edge stays inside the stream.
        let off = Rect { x: 1400.0, y: 880.0, w: 400.0, h: 300.0 };
        let c = crop_for(off, (1440.0, 900.0), (1440, 900), (400, 300));
        assert!(c.right >= 0 && c.bottom >= 0);
    }

    #[test]
    fn presets_and_levels() {
        assert_eq!(x264_preset(1920, 1080, 30), "veryfast");
        assert_eq!(x264_preset(2560, 1440, 60), "superfast");
        assert_eq!(x264_preset(3840, 2160, 60), "ultrafast");
        assert_eq!(meter_level(&[]), 0.0);
        assert!(meter_level(&[-100.0, -100.0]) < 0.01);
        assert_eq!(meter_level(&[0.0]), 1.0);
        assert!((meter_level(&[-20.0]) - 0.6).abs() < 0.001);
    }
}
