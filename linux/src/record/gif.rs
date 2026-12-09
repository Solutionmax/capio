//! Mirrors the GIFMaker in Capio/Recorder.swift: the recorded video, frame by frame, into a looping GIF (gifski).
//! Runs off the main thread.
use gst::prelude::*;
use std::path::Path;

/// gifski's quality: its own default, the balance between colours and file size.
const QUALITY: u8 = 90;
/// Every frame waits at most this long to be decoded before the GIF gives up.
const FRAME_TIMEOUT_S: u64 = 10;

/// Pixel size for a GIF of a recording `px` pixels big, at most `max_width` wide, never enlarged, both sides even.
pub fn gif_pixels(px: (i64, i64), max_width: i64) -> (i64, i64) {
    let (w, h) = (px.0.max(2), px.1.max(2));
    if w <= max_width {
        return (w & !1, h & !1);
    }
    let height = (h as f64 * max_width as f64 / w as f64).round() as i64;
    ((max_width & !1).max(2), (height & !1).max(2))
}

/// Turns `video` into `gif`; the pixel size of the GIF. Blocking: call from a worker thread.
pub fn make(video: &Path, gif: &Path) -> Result<(u32, u32), String> {
    let pipeline = gst::parse::launch(&format!(
        "filesrc location=\"{}\" ! decodebin ! videoconvert ! video/x-raw,format=RGBA ! appsink name=frames sync=false",
        video.to_string_lossy().replace('"', "\\\"")
    ))
    .map_err(|e| format!("The recording could not be read: {e}"))?;
    let pipeline = pipeline.downcast::<gst::Pipeline>().map_err(|_| "The recording could not be read.")?;
    let result = encode(&pipeline, gif);
    let _ = pipeline.set_state(gst::State::Null);
    result
}

fn encode(pipeline: &gst::Pipeline, gif: &Path) -> Result<(u32, u32), String> {
    let sink = pipeline
        .by_name("frames")
        .and_then(|e| e.downcast::<gst_app::AppSink>().ok())
        .ok_or("The recording could not be read.")?;
    pipeline.set_state(gst::State::Playing).map_err(|e| format!("The recording could not be read: {e}"))?;
    let settings = gifski::Settings { width: None, height: None, quality: QUALITY, fast: false, repeat: gifski::Repeat::Infinite };
    let (collector, writer) = gifski::new(settings).map_err(|e| e.to_string())?;
    let file = std::fs::File::create(gif).map_err(|e| format!("Could not create the GIF file: {e}"))?;
    let writing = std::thread::spawn(move || writer.write(std::io::BufWriter::new(file), &mut gifski::progress::NoProgress {}));
    let mut size = (0u32, 0u32);
    let mut index = 0usize;
    let mut first_pts: Option<gst::ClockTime> = None;
    let timeout = gst::ClockTime::from_seconds(FRAME_TIMEOUT_S);
    while let Some(sample) = sink.try_pull_sample(timeout) {
        let Some((frame, pts)) = rgba_frame(&sample) else { continue };
        let first = *first_pts.get_or_insert(pts);
        let seconds = pts.saturating_sub(first).nseconds() as f64 / 1e9;
        // gifski wants every frame after the first strictly later.
        let seconds = if index == 0 { 0.0 } else { seconds.max(index as f64 * 1e-3) };
        size = (frame.width() as u32, frame.height() as u32);
        if collector.add_frame_rgba(index, frame, seconds).is_err() {
            break;
        }
        index += 1;
    }
    // No more frames: the end of the video, or a read error or a stall, which would give a GIF cut short.
    let reached_end = sink.is_eos();
    drop(collector);
    let written = writing.join().map_err(|_| "Could not write the GIF.".to_string())?;
    if index == 0 {
        return Err("Nothing was recorded. Try again.".into());
    }
    written.map_err(|e| format!("Could not write the GIF: {e}"))?;
    if !reached_end {
        return Err("The recording could not be read to the end.".into());
    }
    Ok(size)
}

/// One decoded frame as gifski takes it, with its time.
fn rgba_frame(sample: &gst::Sample) -> Option<(imgref::ImgVec<rgb::RGBA8>, gst::ClockTime)> {
    let buffer = sample.buffer()?;
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info).ok()?;
    let (w, h) = (info.width() as usize, info.height() as usize);
    let stride = info.stride()[0] as usize;
    let data = frame.plane_data(0).ok()?;
    let mut pixels = Vec::with_capacity(w * h);
    for row in 0..h {
        let line = data.get(row * stride..row * stride + w * 4)?;
        pixels.extend(line.chunks_exact(4).map(|p| rgb::RGBA8::new(p[0], p[1], p[2], p[3])));
    }
    Some((imgref::Img::new(pixels, w, h), buffer.pts().unwrap_or(gst::ClockTime::ZERO)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_size_scales_down_only() {
        assert_eq!(gif_pixels((1192, 800), 596), (596, 400));
        assert_eq!(gif_pixels((480, 301), 800), (480, 300), "never enlarged, even sides");
        assert_eq!(gif_pixels((2400, 1350), 1200), (1200, 674));
        assert_eq!(gif_pixels((0, 0), 800), (2, 2));
    }
}
