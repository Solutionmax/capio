//! The choices and the lines under them in Settings, from `core::quality` (the same formulas the recording uses),
//! taking the numbers and names Settings stores.
use crate::core::quality::{self, ImageFormat, ImageSize, VideoSize};

const fn unsigned<const N: usize>(values: [i64; N]) -> [u32; N] {
    let mut out = [0u32; N];
    let mut i = 0;
    while i < N {
        out[i] = values[i] as u32;
        i += 1;
    }
    out
}

pub const VIDEO_RATES: [u32; 2] = unsigned(quality::VIDEO_RATES);
pub const DEFAULT_VIDEO_RATE: u32 = quality::DEFAULT_VIDEO_RATE as u32;
pub const GIF_ORIGINAL: u32 = quality::GIF_ORIGINAL as u32;
pub const GIF_WIDTHS: [u32; 5] = unsigned(quality::GIF_WIDTHS);
pub const GIF_RATES: [u32; 3] = unsigned(quality::GIF_RATES);
pub const DEFAULT_GIF_RATE: u32 = quality::DEFAULT_GIF_RATE as u32;

/// A stored number that is no longer one of the choices falls back to the default.
pub fn choice(stored: u32, options: &[u32], fallback: u32) -> u32 {
    if options.contains(&stored) { stored } else { fallback }
}

/// The line under the video choices. `screen` is the full display in pixels.
pub fn video_hint(size: &str, fps: u32, screen: (u32, u32)) -> String {
    quality::video_hint(VideoSize::from_stored(size), fps.into(), (screen.0.into(), screen.1.into()))
}

pub fn gif_hint(width: u32, rate: u32) -> String {
    quality::gif_hint(width.into(), rate.into())
}

pub fn image_hint(format: &str, size: &str) -> String {
    quality::image_hint(ImageFormat::from_stored(format), ImageSize::from_stored(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_follow_the_mac_formulas() {
        assert_eq!(video_hint("1080p", 30, (2880, 1800)), "Good for sharing. A full screen is about 42 MB a minute.");
        assert_eq!(video_hint("720p", 30, (1920, 1080)), "Smallest. About 21 MB a minute, small text gets soft.");
        assert!(video_hint("original", 60, (5120, 2880)).ends_with("records at 30."), "5K at 60 is too much for H.264");
        assert_eq!(gif_hint(800, 15), "Fine for most captures. GIFs have no sound.");
        assert_eq!(gif_hint(480, 15), "Smaller file: about 36% of the size of 800 at 15.");
        assert_eq!(gif_hint(1200, 20), "Larger file: about 3 times the size of 800 at 15.");
        assert!(gif_hint(GIF_ORIGINAL, 15).starts_with("As large as the area you record, up to 1200 wide."));
        assert!(image_hint("png", "normal").ends_with("of a HiDPI display and looks soft when zoomed in."));
        assert_eq!(choice(25, &VIDEO_RATES, DEFAULT_VIDEO_RATE), 30);
        assert_eq!(choice(60, &VIDEO_RATES, DEFAULT_VIDEO_RATE), 60);
    }
}
