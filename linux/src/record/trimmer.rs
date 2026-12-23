//! Mirrors Capio/VideoTrim.swift: cuts a screencast without encoding it again (ffmpeg, stream copy), so an hour of
//! video is done in seconds and loses nothing. Plus the facts and thumbnails the Trim Video window needs.
//! Everything here blocks: call it off the main thread.
use crate::core::geometry::Rect;
use crate::core::trim::TrimRange;
use crate::core::zoom_path::WHOLE;
use std::io::{Read, Seek, SeekFrom};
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

/// Cuts `path` to `range` and puts the result in its place.
pub fn trim(path: &Path, range: TrimRange) -> Result<Trimmed, String> {
    replace(path, range.length(), |scratch| run(&cut_args(path, scratch, range)))
}

/// `make` writes a new version of `path`, next to it. That is checked (it opens, has a picture and is `length` seconds long);
/// only then does it replace the file. On any error the original stays.
pub fn replace(path: &Path, length: f64, make: impl FnOnce(&Path) -> Result<(), String>) -> Result<Trimmed, String> {
    let scratch = scratch_for(path);
    let result = make(&scratch).and_then(|()| check(path, &scratch, length));
    if result.is_err() {
        let _ = std::fs::remove_file(&scratch);
    }
    result
}

pub fn run(args: &[String]) -> Result<(), String> {
    let out = Command::new("ffmpeg").args(args).output().map_err(|e| {
        eprintln!("capio: ffmpeg: {e}");
        "This video cannot be changed (ffmpeg is missing).".to_string()
    })?;
    if out.status.success() {
        return Ok(());
    }
    eprintln!("capio: ffmpeg: {}", String::from_utf8_lossy(&out.stderr).trim());
    Err("This video cannot be changed.".into())
}

fn scratch_for(path: &Path) -> PathBuf {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    dir.join(format!(".capio-trim-{}.mp4", uuid::Uuid::new_v4()))
}

fn check(path: &Path, scratch: &Path, length: f64) -> Result<Trimmed, String> {
    let bytes = std::fs::metadata(scratch).map(|m| m.len() as i64).unwrap_or(0);
    let checked = probe(scratch).filter(|_| bytes > 0).ok_or("The new video did not come out right.")?;
    // A copy without re-encoding starts at a keyframe, so it can come out a little longer than asked; shorter means
    // part of what was kept is missing, and then the original stays.
    if checked.duration < length - 0.5 {
        eprintln!("capio: trim asked {length} s, got {} s", checked.duration);
        return Err("The new video came out too short, so the original is kept.".into());
    }
    std::fs::rename(scratch, path).map_err(|e| format!("The new video could not replace the old one: {e}."))?;
    Ok(Trimmed { bytes, duration: checked.duration })
}

/// Makes a normal video of a recording: the index at the front, for links. What a stopped Capio left opens again too: the
/// last part may be half there, and goes. On any error the recording stays as it is.
pub fn tidy(path: &Path) -> Result<(), String> {
    let scratch = scratch_for(path);
    let made = copy(path, &scratch).or_else(|e| {
        // In a copy: a full disk fails too, and then nothing is wrong with the recording.
        let whole = scratch_for(path);
        let cut = std::fs::copy(path, &whole).is_ok() && drop_last_part(&whole);
        let made = if cut { copy(&whole, &scratch) } else { Err(e) };
        let _ = std::fs::remove_file(&whole);
        made
    });
    let done = made.and_then(|()| std::fs::rename(&scratch, path).map_err(|e| e.to_string()));
    if done.is_err() {
        let _ = std::fs::remove_file(&scratch);
    }
    done
}

fn copy(path: &Path, scratch: &Path) -> Result<(), String> {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(path)
        .args(["-map", "0", "-c", "copy", "-movflags", "+faststart"])
        .arg(scratch)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    probe(scratch).map(drop).ok_or_else(|| "the copy does not open".into())
}

/// Cuts the file off before its last part (`moof`); false when it has none.
fn drop_last_part(path: &Path) -> bool {
    let Ok(mut file) = std::fs::OpenOptions::new().read(true).write(true).open(path) else { return false };
    last_part(&mut file).is_some_and(|at| file.set_len(at).is_ok())
}

/// Where the last `moof` of an MP4 begins. The file is a row of boxes: length (4 bytes), name (4), and for a length of 1
/// the real one (8).
fn last_part(file: &mut (impl Read + Seek)) -> Option<u64> {
    let (mut at, mut last) = (0u64, None);
    let mut head = [0u8; 16];
    while file.seek(SeekFrom::Start(at)).is_ok() && file.read_exact(&mut head[..8]).is_ok() {
        let short = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
        if &head[4..8] == b"moof" {
            last = Some(at);
        }
        let length = match short {
            1 if file.read_exact(&mut head[8..]).is_ok() => u64::from_be_bytes(head[8..].try_into().unwrap_or_default()),
            n => u64::from(n),
        };
        if length < 8 {
            break;
        }
        at = at.saturating_add(length);
    }
    last
}

/// `trim`, off the main thread.
pub async fn trim_later(path: PathBuf, range: TrimRange) -> Result<Trimmed, String> {
    let done = gtk::gio::spawn_blocking(move || trim(&path, range)).await;
    done.unwrap_or_else(|_| Err("This video cannot be trimmed.".into()))
}

/// The first frame, at most as large as it is seen.
pub fn still(path: &Path) -> Option<image::RgbaImage> {
    let p = probe(path)?;
    let k = (1600.0 / f64::from(p.width.max(p.height).max(1))).min(1.0);
    let (w, h) = ((f64::from(p.width) * k).round().max(1.0) as u32, (f64::from(p.height) * k).round().max(1.0) as u32);
    let mut bytes = frame_at(path, 0.0, w, h, &WHOLE)?;
    for px in bytes.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    image::RgbaImage::from_raw(w, h, bytes)
}

/// How loud it is over the whole length, in `count` bars of 0 to 1. Empty without sound.
pub fn wave(path: &Path, count: usize) -> Vec<f32> {
    // ponytail: all of it in memory, 58 MB for an hour; read it in pieces when recordings get much longer.
    let args = ["-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"];
    let out = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(path).args(args).output();
    out.map(|o| peaks(&o.stdout, count)).unwrap_or_default()
}

/// The loudest moment in each of `count` equal pieces of 16 bit sound.
fn peaks(sound: &[u8], count: usize) -> Vec<f32> {
    let samples = sound.len() / 2;
    if count == 0 || samples < count {
        return Vec::new();
    }
    let loudest = |i: usize| {
        let piece = &sound[2 * (samples * i / count)..2 * (samples * (i + 1) / count)];
        piece.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0)
    };
    let all: Vec<f32> = (0..count).map(|i| f32::from(loudest(i)) / 32_768.0).collect();
    // Speech sits low on a straight scale.
    if all.iter().any(|v| *v > 0.002) { all.iter().map(|v| (v.sqrt() * 1.15).min(1.0)).collect() } else { Vec::new() }
}

/// One frame at `t` seconds, `w` x `h` pixels, as BGRA bytes (Cairo's RGB24 in memory). `view`: the part of it to show, 0 to 1.
pub fn frame_at(path: &Path, t: f64, w: u32, h: u32, view: &Rect) -> Option<Vec<u8>> {
    let part = if *view == WHOLE { String::new() } else { format!("crop=iw*{:.5}:ih*{:.5}:iw*{:.5}:ih*{:.5},", view.w, view.h, view.x, view.y) };
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("{part}scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "bgra", "-"])
        .output()
        .ok()?;
    let want = (w * h * 4) as usize;
    (out.status.success() && out.stdout.len() >= want).then(|| out.stdout[..want].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_part_of_a_cut_off_recording_is_found() {
        let part = |name: &[u8; 4], n: u32| [&n.to_be_bytes()[..], name, &vec![0; n as usize - 8]].concat();
        let whole = [part(b"ftyp", 32), part(b"moov", 40), part(b"moof", 16), part(b"mdat", 99), part(b"moof", 24), part(b"mdat", 50)].concat();
        let find = |bytes: &[u8]| last_part(&mut std::io::Cursor::new(bytes));
        assert_eq!(find(&whole), Some(32 + 40 + 16 + 99));
        assert_eq!(find(&whole[..200]), Some(187), "its data is missing");
        assert_eq!(find(&whole[..190]), Some(72), "not even its name is there");
        assert_eq!(find(&whole[..72]), None, "a normal video");
        let long = [&1u32.to_be_bytes()[..], b"mdat", &24u64.to_be_bytes(), &[0; 8], &part(b"moof", 9)].concat();
        assert_eq!(find(&long), Some(24), "a box with a long length");
        assert_eq!(find(&[0; 40]), None);
    }

    #[test]
    fn the_cut_copies_from_start_for_the_length() {
        let args = cut_args(Path::new("/v/a.mp4"), Path::new("/v/.cut.mp4"), TrimRange::new(4.0, 751.0));
        let line = args.join(" ");
        assert!(line.contains("-ss 4.000 -i /v/a.mp4 -t 747.000"), "{line}");
        assert!(line.contains("-c copy") && line.ends_with("/v/.cut.mp4"));
    }

    #[test]
    fn the_wave_is_the_loudest_moment_of_each_piece() {
        let sound: Vec<u8> = [0i16, 0, 8_192, -100, 0, -32_768].iter().flat_map(|v| v.to_le_bytes()).collect();
        let w = peaks(&sound, 3);
        assert_eq!((w[0], w[2]), (0.0, 1.0));
        assert!((w[1] - 0.575).abs() < 0.001, "{w:?}");
        assert!(peaks(&[0; 600], 3).is_empty(), "silence draws nothing");
        assert!(peaks(&[], 3).is_empty());
    }

    #[test]
    fn ffprobe_lines_give_length_and_size() {
        let p = parse_probe("width=1662\nheight=1080\nduration=12.480000\n");
        assert_eq!(p, Some(Probe { duration: 12.48, width: 1662, height: 1080 }));
        assert_eq!(parse_probe("width=1\nheight=1\nduration=N/A\n"), None);
        assert_eq!(parse_probe(""), None);
    }
}
