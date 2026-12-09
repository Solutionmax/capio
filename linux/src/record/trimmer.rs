//! Mirrors Capio/VideoTrim.swift: cuts a screencast without encoding it again (ffmpeg, stream copy), so an hour of
//! video is done in seconds and loses nothing. Plus the facts and thumbnails the Trim Video window needs.
//! Everything here blocks: call it off the main thread.
use crate::core::trim::TrimRange;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Trimmed {
    pub bytes: i64,
    pub duration: f64,
}

/// What ffprobe says about a video: its length and picture size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
}

/// ffmpeg's arguments for the cut: seek to the start, copy `length` seconds of every stream, index at the front.
pub fn cut_args(input: &Path, output: &Path, range: TrimRange) -> Vec<String> {
    let s = |p: &Path| p.to_string_lossy().into_owned();
    [
        "-nostdin", "-v", "error", "-y", "-ss",
    ]
    .iter()
    .map(|a| a.to_string())
    .chain([format!("{:.3}", range.start), "-i".into(), s(input), "-t".into(), format!("{:.3}", range.length())])
    .chain(["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"].iter().map(|a| a.to_string()))
    .chain([s(output)])
    .collect()
}

/// ffprobe's `key=value` lines: duration, width and height of the first video stream.
pub fn parse_probe(text: &str) -> Option<Probe> {
    let value = |key: &str| {
        text.lines().find_map(|l| l.strip_prefix(key).and_then(|v| v.strip_prefix('='))).map(str::trim)
    };
    let duration = value("duration")?.parse::<f64>().ok().filter(|d| d.is_finite() && *d > 0.0)?;
    let width = value("width")?.parse().ok()?;
    let height = value("height")?.parse().ok()?;
    Some(Probe { duration, width, height })
}

pub fn probe(path: &Path) -> Option<Probe> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height:format=duration", "-of", "default=nw=1"])
        .arg(path)
        .output()
        .ok()?;
    out.status.success().then(|| parse_probe(&String::from_utf8_lossy(&out.stdout))).flatten()
}

/// Cuts `path` to `range` and puts the result in its place. The cut goes next to the file first and is checked
/// (opens, has a picture and a length); only then does it replace the file. On any error the original stays.
pub fn trim(path: &Path, range: TrimRange) -> Result<Trimmed, String> {
    let scratch = scratch_for(path);
    let result = cut(path, &scratch, range);
    if result.is_err() {
        let _ = std::fs::remove_file(&scratch);
    }
    result
}

fn scratch_for(path: &Path) -> PathBuf {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    dir.join(format!(".capio-trim-{}.mp4", uuid::Uuid::new_v4()))
}

fn cut(path: &Path, scratch: &Path, range: TrimRange) -> Result<Trimmed, String> {
    let out = Command::new("ffmpeg").args(cut_args(path, scratch, range)).output().map_err(|e| {
        eprintln!("capio: ffmpeg: {e}");
        "This video cannot be trimmed (ffmpeg is missing).".to_string()
    })?;
    if !out.status.success() {
        eprintln!("capio: ffmpeg: {}", String::from_utf8_lossy(&out.stderr).trim());
        return Err("This video cannot be trimmed.".into());
    }
    let bytes = std::fs::metadata(scratch).map(|m| m.len() as i64).unwrap_or(0);
    let checked = probe(scratch).filter(|_| bytes > 0).ok_or("The trimmed video did not come out right.")?;
    // A copy without re-encoding starts at a keyframe, so it can come out a little longer than asked; shorter means
    // part of what was kept is missing, and then the original stays.
    if checked.duration < range.length() - 0.5 {
        eprintln!("capio: trim asked {} s, got {} s", range.length(), checked.duration);
        let _ = std::fs::remove_file(scratch);
        return Err("The trimmed video came out too short, so the original is kept.".into());
    }
    std::fs::rename(scratch, path).map_err(|e| format!("The trimmed video could not replace the old one: {e}."))?;
    Ok(Trimmed { bytes, duration: checked.duration })
}

/// One frame at `t` seconds, `w` x `h` pixels, as BGRA bytes (Cairo's RGB24 in memory).
pub fn frame_at(path: &Path, t: f64, w: u32, h: u32) -> Option<Vec<u8>> {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "bgra", "-"])
        .output()
        .ok()?;
    let want = (w * h * 4) as usize;
    (out.status.success() && out.stdout.len() >= want).then(|| out.stdout[..want].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cut_copies_from_start_for_the_length() {
        let args = cut_args(Path::new("/v/a.mp4"), Path::new("/v/.cut.mp4"), TrimRange::new(4.0, 751.0));
        let line = args.join(" ");
        assert!(line.contains("-ss 4.000 -i /v/a.mp4 -t 747.000"), "{line}");
        assert!(line.contains("-c copy") && line.ends_with("/v/.cut.mp4"));
    }

    #[test]
    fn ffprobe_lines_give_length_and_size() {
        let p = parse_probe("width=1662\nheight=1080\nduration=12.480000\n");
        assert_eq!(p, Some(Probe { duration: 12.48, width: 1662, height: 1080 }));
        assert_eq!(parse_probe("width=1\nheight=1\nduration=N/A\n"), None);
        assert_eq!(parse_probe(""), None);
    }
}
