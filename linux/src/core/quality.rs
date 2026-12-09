//! Mirrors CapioCore/Quality.swift: the choices in Settings for video, GIF and screenshot, and what they cost.
//! OWNER: record agent (C).

/// How a screenshot is written to disk. Stored in `Prefs::image_format`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    JpegHigh,
    JpegMedium,
}

impl ImageFormat {
    pub const ALL: [ImageFormat; 3] = [ImageFormat::Png, ImageFormat::JpegHigh, ImageFormat::JpegMedium];

    /// Anything unknown is PNG.
    pub fn from_stored(stored: &str) -> ImageFormat {
        Self::ALL.into_iter().find(|f| f.stored() == stored).unwrap_or(ImageFormat::Png)
    }

    pub fn stored(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::JpegHigh => "jpegHigh",
            ImageFormat::JpegMedium => "jpegMedium",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ImageFormat::Png => "PNG",
            ImageFormat::JpegHigh => "JPEG High",
            ImageFormat::JpegMedium => "JPEG Medium",
        }
    }

    pub fn file_extension(self) -> &'static str {
        if self == ImageFormat::Png { "png" } else { "jpg" }
    }

    /// None for PNG, which has no quality to choose.
    pub fn jpeg_quality(self) -> Option<f64> {
        match self {
            ImageFormat::Png => None,
            ImageFormat::JpegHigh => Some(0.9),
            ImageFormat::JpegMedium => Some(0.7),
        }
    }
}

/// HiDPI keeps every pixel of the display; Normal is one pixel a point. Stored in `Prefs::image_size`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSize {
    Retina,
    Normal,
}

impl ImageSize {
    pub const ALL: [ImageSize; 2] = [ImageSize::Retina, ImageSize::Normal];

    pub fn from_stored(stored: &str) -> ImageSize {
        if stored == "normal" { ImageSize::Normal } else { ImageSize::Retina }
    }

    pub fn stored(self) -> &'static str {
        match self {
            ImageSize::Retina => "retina",
            ImageSize::Normal => "normal",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ImageSize::Retina => "HiDPI (2x)",
            ImageSize::Normal => "Normal (1x)",
        }
    }
}

/// Stored in `Prefs::video_size`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoSize {
    Original,
    P1080,
    P720,
}

impl VideoSize {
    pub const ALL: [VideoSize; 3] = [VideoSize::Original, VideoSize::P1080, VideoSize::P720];

    pub fn from_stored(stored: &str) -> VideoSize {
        Self::ALL.into_iter().find(|s| s.stored() == stored).unwrap_or(VideoSize::Original)
    }

    pub fn stored(self) -> &'static str {
        match self {
            VideoSize::Original => "original",
            VideoSize::P1080 => "1080p",
            VideoSize::P720 => "720p",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            VideoSize::Original => "Original",
            VideoSize::P1080 => "1080p",
            VideoSize::P720 => "720p",
        }
    }

    /// The tallest a video may be, in pixels; None keeps the area as it is.
    pub fn max_height(self) -> Option<i64> {
        match self {
            VideoSize::Original => None,
            VideoSize::P1080 => Some(1080),
            VideoSize::P720 => Some(720),
        }
    }
}

pub const VIDEO_RATES: [i64; 2] = [30, 60];
pub const DEFAULT_VIDEO_RATE: i64 = 30;
/// The GIF width choice that means: as wide as the area on screen, in points.
pub const GIF_ORIGINAL: i64 = 0;
pub const GIF_WIDTHS: [i64; 5] = [GIF_ORIGINAL, 480, 640, 800, 1200];
/// Zero is also what an unset number reads as, so a fresh install gets Original.
pub const DEFAULT_GIF_WIDTH: i64 = GIF_ORIGINAL;
/// The width the hint under the choices compares with.
pub const GIF_REFERENCE_WIDTH: i64 = 800;
pub const GIF_RATES: [i64; 3] = [10, 15, 20];
pub const DEFAULT_GIF_RATE: i64 = 15;
/// The microphone alone is one mono AAC track; with the computer's sound both end up in one stereo track.
pub const MIC_BIT_RATE: i64 = 96_000;
pub const MIX_BIT_RATE: i64 = 128_000;
/// The most H.264 can carry (level 5.2), in 16 x 16 blocks a second. 4K at 60 fits, 5K at 60 does not.
const MAX_BLOCKS_PER_SECOND: i64 = 2_073_600;

/// A stored number that is no longer one of the choices falls back to the default.
pub fn choice(stored: i64, options: &[i64], fallback: i64) -> i64 {
    if options.contains(&stored) { stored } else { fallback }
}

/// The frame rate from Settings (`Prefs::video_rate`, 0 when never chosen).
pub fn stored_video_rate(stored: u32) -> i64 {
    choice(stored.into(), &VIDEO_RATES, DEFAULT_VIDEO_RATE)
}

/// The GIF width from Settings (`Prefs::gif_width`), `GIF_ORIGINAL` when never chosen.
pub fn stored_gif_width(stored: u32) -> i64 {
    choice(stored.into(), &GIF_WIDTHS, DEFAULT_GIF_WIDTH)
}

/// The GIF frame rate from Settings (`Prefs::gif_rate`).
pub fn stored_gif_rate(stored: u32) -> i64 {
    choice(stored.into(), &GIF_RATES, DEFAULT_GIF_RATE)
}

/// Pixel size of the video for an area of `width` x `height` pixels: at most `size.max_height()` high,
/// never enlarged, both sides even (H.264 wants that).
pub fn video_pixels(width: i64, height: i64, size: VideoSize) -> (i64, i64) {
    match size.max_height() {
        // A tall narrow area keeps a width the encoder accepts.
        Some(limit) if height > limit => ((16).max((width as f64 * limit as f64 / height as f64) as i64 & !1), limit),
        _ => (width & !1, height & !1),
    }
}

/// The frame rate a video of this size is recorded at: `wanted`, or 30 when the area is too large for more.
pub fn video_rate(width: i64, height: i64, wanted: i64) -> i64 {
    let blocks = ((width + 15) / 16) * ((height + 15) / 16);
    if blocks * wanted > MAX_BLOCKS_PER_SECOND { wanted.min(DEFAULT_VIDEO_RATE) } else { wanted }
}

/// Three bits a pixel a second with a floor of 2 Mbps; 60 frames a second get half as much again.
pub fn video_bit_rate(width: i64, height: i64, fps: i64) -> i64 {
    let base = (2_000_000).max(width * height * 3);
    if fps > 30 { base * 3 / 2 } else { base }
}

pub fn megabytes_per_minute(bit_rate: i64) -> i64 {
    (bit_rate as f64 * 60.0 / 8.0 / 1_000_000.0).round() as i64
}

pub fn audio_bit_rate(microphone: bool, computer: bool) -> i64 {
    if computer {
        MIX_BIT_RATE
    } else if microphone {
        MIC_BIT_RATE
    } else {
        0
    }
}

/// "≈ N MB/min" in the ready bar: an area of `width` x `height` pixels at the video size and frame rate
/// from Settings, plus the sound that will be in the file.
pub fn recording_megabytes_per_minute(
    width: i64,
    height: i64,
    size: VideoSize,
    fps: i64,
    microphone: bool,
    computer: bool,
) -> i64 {
    let (w, h) = video_pixels(width, height, size);
    let rate = video_rate(w, h, fps);
    megabytes_per_minute(video_bit_rate(w, h, rate) + audio_bit_rate(microphone, computer))
}

/// Size of a GIF next to the reference (800 wide, 15 frames a second): pixels times frames.
pub fn gif_factor(width: i64, rate: i64) -> f64 {
    let w = width as f64 / GIF_REFERENCE_WIDTH as f64;
    w * w * rate as f64 / DEFAULT_GIF_RATE as f64
}

fn widest_gif() -> i64 {
    GIF_WIDTHS.iter().copied().max().unwrap_or(GIF_REFERENCE_WIDTH)
}

/// The most pixels a GIF gets across: the chosen width, or for Original the width of the recorded area in
/// logical pixels (what it measures on screen, not the pixels behind it). A narrower recording is never enlarged.
/// Original stops at the widest choice: every frame of a GIF is held in memory until the file is written.
pub fn gif_max_width(choice: i64, area_points: f64) -> i64 {
    if choice != GIF_ORIGINAL {
        return choice;
    }
    (area_points.round() as i64).max(1).min(widest_gif())
}

/// The line under the video choices. `screen` is the full display in pixels.
pub fn video_hint(size: VideoSize, fps: i64, screen: (i64, i64)) -> String {
    let (w, h) = video_pixels(screen.0, screen.1, size);
    let rate = video_rate(w, h, fps);
    let mb = megabytes_per_minute(video_bit_rate(w, h, rate));
    let capped =
        if rate < fps { format!(" A full screen is too large for {fps} and records at {rate}.") } else { String::new() };
    match size {
        VideoSize::Original => {
            format!("Full sharpness. A full screen can reach {mb} MB a minute. Small areas are never enlarged.{capped}")
        }
        VideoSize::P1080 => format!("Good for sharing. A full screen is about {mb} MB a minute."),
        VideoSize::P720 => format!("Smallest. About {mb} MB a minute, small text gets soft."),
    }
}

pub fn gif_hint(width: i64, rate: i64) -> String {
    if width == GIF_ORIGINAL {
        return format!(
            "As large as the area you record, up to {} wide. A large area makes a large file. GIFs have no sound.",
            widest_gif()
        );
    }
    let factor = gif_factor(width, rate);
    let reference = format!("{GIF_REFERENCE_WIDTH} at {DEFAULT_GIF_RATE}");
    if (factor - 1.0).abs() < 0.01 {
        return "Fine for most captures. GIFs have no sound.".into();
    }
    if factor < 1.0 {
        return format!("Smaller file: about {}% of the size of {reference}.", (factor * 100.0).round() as i64);
    }
    let times = format!("{factor:.1}").replace(".0", "");
    format!("Larger file: about {times} times the size of {reference}.")
}

pub fn image_hint(format: ImageFormat, size: ImageSize) -> String {
    let first = match format {
        ImageFormat::Png => "PNG keeps text sharp. JPEG is smaller for photos and a little softer for text.",
        ImageFormat::JpegHigh => "Smaller than PNG for photos. Text stays almost as sharp.",
        ImageFormat::JpegMedium => "Smallest file. Fine for photos, text shows light smudges.",
    };
    match size {
        ImageSize::Retina => first.into(),
        ImageSize::Normal => {
            format!("{first} Normal keeps a quarter of the pixels of a HiDPI display and looks soft when zoomed in.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_pixels_follow_the_size_rules() {
        assert_eq!(video_pixels(3024, 1964, VideoSize::Original), (3024, 1964), "Original keeps the area");
        assert_eq!(video_pixels(3024, 1964, VideoSize::P1080), (1662, 1080), "1080p, even width");
        assert_eq!(video_pixels(3024, 1964, VideoSize::P720), (1108, 720), "720p");
        assert_eq!(video_pixels(1048, 548, VideoSize::P720), (1048, 548), "a small area is never enlarged");
        assert_eq!(video_pixels(1049, 549, VideoSize::P1080), (1048, 548), "odd sides become even");
        assert_eq!(video_pixels(20, 1000, VideoSize::P720), (16, 720), "a tall narrow area keeps a usable width");
    }

    #[test]
    fn ready_bar_estimate_matches_quality_swift() {
        let mb = |w, h, size, fps| recording_megabytes_per_minute(w, h, size, fps, false, false);
        // 1920 x 1080 at 30: 6.2 Mbps, about 47 MB a minute.
        assert_eq!(mb(1920, 1080, VideoSize::Original, 30), 47);
        assert!(mb(1920, 1080, VideoSize::Original, 60) > mb(1920, 1080, VideoSize::Original, 30));
        assert_eq!(mb(5120, 2880, VideoSize::Original, 60), mb(5120, 2880, VideoSize::Original, 30), "5K records at 30");
        assert!(mb(3840, 2160, VideoSize::P720, 30) < mb(3840, 2160, VideoSize::P1080, 30));
        assert_eq!(mb(100, 100, VideoSize::Original, 30), 15, "a floor of 2 Mbps");
        assert_eq!(recording_megabytes_per_minute(100, 100, VideoSize::Original, 30, true, true), 16, "the mix adds 128 kbps");
    }

    #[test]
    fn frame_rate_and_bit_rate() {
        assert_eq!(video_rate(3840, 2160, 60), 60, "4K records at 60");
        assert_eq!(video_rate(5120, 2880, 60), 30);
        assert_eq!(video_rate(5120, 2880, 30), 30);
        assert!(video_hint(VideoSize::Original, 60, (5120, 2880)).contains("records at 30"));
        assert!(!video_hint(VideoSize::P1080, 60, (5120, 2880)).contains("records at"));
        assert_eq!(video_bit_rate(1048, 548, 30), 2_000_000, "floor of 2 Mbps");
        assert_eq!(video_bit_rate(3024, 1964, 30), 17_817_408, "three bits a pixel a second");
        assert_eq!(video_bit_rate(3024, 1964, 60), 26_726_112, "60 frames get half as much again");
        let mbs: Vec<i64> = VideoSize::ALL
            .iter()
            .map(|&s| {
                let (w, h) = video_pixels(3024, 1964, s);
                megabytes_per_minute(video_bit_rate(w, h, 30))
            })
            .collect();
        assert_eq!(mbs, vec![134, 40, 18]);
        assert!(video_hint(VideoSize::P1080, 30, (3024, 1964)).contains("about 40 MB"));
    }

    #[test]
    fn gif_choices_and_hints() {
        assert_eq!(gif_factor(800, 15), 1.0);
        assert_eq!(gif_factor(1200, 20), 3.0);
        assert!(gif_hint(800, 15).starts_with("Fine"));
        assert_eq!(gif_hint(1200, 20), "Larger file: about 3 times the size of 800 at 15.");
        assert_eq!(gif_hint(480, 10), "Smaller file: about 24% of the size of 800 at 15.");
        assert_eq!(DEFAULT_GIF_WIDTH, GIF_ORIGINAL);
        assert_eq!(choice(0, &GIF_WIDTHS, 800), GIF_ORIGINAL);
        assert_eq!(choice(800, &GIF_WIDTHS, 0), 800);
        assert_eq!(gif_max_width(GIF_ORIGINAL, 596.4), 596);
        assert_eq!(gif_max_width(480, 596.0), 480);
        assert_eq!(gif_max_width(GIF_ORIGINAL, 0.0), 1);
        assert_eq!(gif_max_width(GIF_ORIGINAL, 1512.0), 1200);
        assert!(gif_hint(GIF_ORIGINAL, 15).starts_with("As large as the area"));
        assert_eq!(choice(12, &GIF_RATES, DEFAULT_GIF_RATE), 15, "a stale stored number falls back");
        assert_eq!(choice(20, &GIF_RATES, 15), 20);
        assert_eq!(stored_gif_rate(0), 15);
        assert_eq!(stored_gif_width(0), GIF_ORIGINAL);
        assert_eq!(stored_video_rate(0), 30);
        assert_eq!(stored_video_rate(60), 60);
    }

    #[test]
    fn images_and_types() {
        assert_eq!(ImageFormat::Png.jpeg_quality(), None);
        assert!(ImageFormat::JpegHigh.jpeg_quality() > ImageFormat::JpegMedium.jpeg_quality());
        assert_eq!(ImageFormat::JpegHigh.file_extension(), "jpg");
        assert!(image_hint(ImageFormat::Png, ImageSize::Normal).contains("quarter"));
        for f in ImageFormat::ALL {
            assert_eq!(ImageFormat::from_stored(f.stored()), f);
        }
        for s in VideoSize::ALL {
            assert_eq!(VideoSize::from_stored(s.stored()), s);
        }
        assert_eq!(VideoSize::from_stored("8k"), VideoSize::Original);
    }

    #[test]
    fn recording_estimate() {
        assert_eq!(recording_megabytes_per_minute(400, 300, VideoSize::Original, 30, false, false), 15);
        assert_eq!(recording_megabytes_per_minute(400, 300, VideoSize::Original, 30, true, true), 16);
        assert_eq!(audio_bit_rate(true, false), MIC_BIT_RATE);
        assert_eq!(audio_bit_rate(false, false), 0);
        assert_eq!(audio_bit_rate(false, true), MIX_BIT_RATE);
        let (w, h) = video_pixels(3024, 1964, VideoSize::P1080);
        assert_eq!(
            recording_megabytes_per_minute(3024, 1964, VideoSize::P1080, 30, true, false),
            megabytes_per_minute(video_bit_rate(w, h, 30) + 96_000)
        );
        assert_eq!(
            recording_megabytes_per_minute(5120, 2880, VideoSize::Original, 60, false, false),
            recording_megabytes_per_minute(5120, 2880, VideoSize::Original, 30, false, false)
        );
        assert!(
            recording_megabytes_per_minute(1920, 1080, VideoSize::Original, 60, false, false)
                > recording_megabytes_per_minute(1920, 1080, VideoSize::Original, 30, false, false)
        );
    }
}
