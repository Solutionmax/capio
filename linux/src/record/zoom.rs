//! Mirrors Capio/VideoZoom.swift, ZoomExport.swift and ClickWatch.swift: a recording that goes closer to where you clicked.
//! The strip shows it with the same path the file is made with, so what you see is what you get. The webcam, the rings and
//! the keys are in the picture of the recording, and come along.
use super::trimmer::{self, Trimmed};
use crate::capture::glass;
use crate::core::geometry::{Point, Rect};
use crate::core::quality;
use crate::core::trim::TrimRange;
use crate::core::zoom_path::{ClickLog, REST, SPEED, WHOLE, ZoomClick, ZoomPath};
use crate::helper::watch::{self, Watch};
use crate::prefs;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const CSS: &str = "
button.capio-btn.zoom { padding: 0 6px 0 12px; }
.zoom label { font-size: 14px; font-weight: 600; }
.zoom switch {
  min-width: 34px; min-height: 19px; padding: 2.5px 3px; border-radius: 12px; border: none; color: transparent;
  background: rgba(255,255,255,0.2); box-shadow: none; outline: none; transition: background-color 200ms;
}
.zoom switch:checked { background: @accent; }
.zoom switch > slider { min-width: 19px; min-height: 19px; margin: 0 -1px; border-radius: 10px; border: none; background: white; box-shadow: 0 1px 2px rgba(0,0,0,0.3); outline: none; }
.zoom switch > image { min-width: 0; min-height: 0; -gtk-icon-size: 1px; opacity: 0; margin: 0; padding: 0; }
";

/// Where you click in the area, for as long as it is there. In memory only.
pub struct Clicks {
    log: Rc<RefCell<ClickLog>>,
    _watch: Watch,
}

impl Clicks {
    /// `area` in global logical pixels. None without a helper that can.
    pub fn follow(area: Rect) -> Option<Clicks> {
        let log = Rc::new(RefCell::new(ClickLog::new(area)));
        let kept = log.clone();
        let watch = watch::presses(move |(x, y), ms| kept.borrow_mut().add(ms, Point::new(x.into(), y.into())))?;
        Some(Clicks { log, _watch: watch })
    }

    /// `on`: where a moment is in the recording.
    pub fn on(&self, clock: impl Fn(f64) -> Option<f64>) -> Vec<ZoomClick> {
        self.log.borrow().clicks(clock)
    }
}

/// The way to the clicks of one recording.
pub struct VideoZoom {
    pub path: ZoomPath,
    fps: i64,
    /// A GIF is made from the zoomed video: that is written for quality instead of size.
    is_gif: bool,
    is_on: Cell<bool>,
}

impl VideoZoom {
    /// None when there is nothing to go to.
    pub fn new(clicks: &[ZoomClick], duration: f64, fps: i64, is_gif: bool) -> Option<Rc<VideoZoom>> {
        let path = ZoomPath::new(clicks, duration);
        (!path.is_empty()).then(|| Rc::new(VideoZoom { path, fps, is_gif, is_on: Cell::new(prefs::get().auto_zoom) }))
    }

    pub fn is_on(&self) -> bool {
        self.is_on.get()
    }

    /// The switch in the strip; remembered for the next recording.
    pub fn set_on(&self, on: bool) {
        self.is_on.set(on);
        prefs::set(|p| p.auto_zoom = on);
    }

    /// The part of the picture that is in view at `t`.
    pub fn view(&self, t: f64) -> Rect {
        if self.is_on() { self.path.view(t) } else { WHOLE }
    }

    /// Whether the file has to be made again. Without a movement in what stays, everything goes as if there is no zoom.
    pub fn moves_in(&self, range: TrimRange) -> bool {
        self.is_on() && !self.path.is_still(range.start, range.end)
    }

    /// Writes the zoomed video in the place of `video`, only `range` of it. On any error the video stays as it is.
    pub async fn write(&self, video: PathBuf, range: TrimRange) -> Result<Trimmed, String> {
        let (path, fps, is_gif) = (self.path.clone(), self.fps, self.is_gif);
        let done = gtk::gio::spawn_blocking(move || write(&video, range, &path, fps, is_gif)).await;
        done.unwrap_or_else(|_| Err("The zoom could not be made.".into()))
    }
}

fn write(video: &Path, range: TrimRange, path: &ZoomPath, fps: i64, is_gif: bool) -> Result<Trimmed, String> {
    let size = trimmer::probe(video).ok_or("The recording could not be read.")?;
    // On a frame: else the first one is there for a shorter time than the others.
    let start = (range.start * fps as f64).round() / fps as f64;
    let rate = if is_gif {
        ["-crf".to_string(), "18".to_string()]
    } else {
        ["-b:v".to_string(), quality::video_bit_rate(size.width.into(), size.height.into(), fps).to_string()]
    };
    trimmer::replace(video, range.end - start, |scratch| {
        // In a file: with a click every second it gets longer than an argument may be.
        let script = scratch.with_extension("txt");
        std::fs::write(&script, filter(path, start, fps)).map_err(|e| e.to_string())?;
        let args = |option: &str| {
            let s = |p: &Path| p.to_string_lossy().into_owned();
            let head = ["-nostdin".into(), "-v".into(), "error".into(), "-y".into(), "-ss".into(), format!("{start:.6}"), "-i".into(), s(video)];
            let what = ["-t".into(), format!("{:.6}", range.end - start), "-map".into(), "0:v:0".into(), "-map".into(), "0:a?".into(), option.into(), s(&script)];
            // A key frame every second, as in the recording: cutting it again later stays exact.
            let how = ["-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high", "-pix_fmt", "yuv420p"].map(String::from);
            let end = ["-g".into(), fps.to_string(), "-c:a".into(), "copy".into(), "-movflags".into(), "+faststart".into(), s(scratch)];
            [&head[..], &what, &how, &rate, &end].concat()
        };
        // The first is how ffmpeg 7 and newer want it, the second how Ubuntu 24.04 knows it.
        let made = trimmer::run(&args("-/filter:v")).or_else(|_| trimmer::run(&args("-filter_script:v")));
        let _ = std::fs::remove_file(&script);
        made
    })
}

/// ffmpeg reads the words of a filter again for every frame, so they are spread over some filters that each work a part of the
/// time. Not more of them: each keeps 8 bytes for every pixel.
const FILTERS: usize = 8;

/// From one move to the next: the frames (from 0) in which the view is not the whole picture, and where it is then.
struct Piece {
    from: f64,
    to: f64,
    /// The left, the top and the side of the view, in the words of ffmpeg.
    words: [String; 3],
}

/// The filter of ffmpeg for `path`; its first frame is at `start` seconds. It pulls the corners of the view to the corners of the
/// picture, for every frame anew and between the pixels, so the movement is smooth. Outside a movement the picture stays as it is.
fn filter(path: &ZoomPath, start: f64, fps: i64) -> String {
    let frame = |t: f64| (t - start) * fps as f64;
    let pieces = path.moves.iter().enumerate().map(|(i, now)| {
        let next = path.moves.get(i + 1).map_or(f64::INFINITY, |m| m.start);
        let to = if now.to == WHOLE { next.min(now.start + REST) } else { next.min(1e6) };
        Piece { from: frame(now.start), to: frame(to), words: [|r: &Rect| r.x, |r: &Rect| r.y, |r: &Rect| r.w].map(|of| along(path, i, start, fps, of)) }
    });
    let pieces: Vec<Piece> = pieces.filter(|p| p.to > 0.0 && p.to > p.from).collect();
    let filters = pieces.chunks(pieces.len().div_ceil(FILTERS).max(1)).map(perspective);
    std::iter::once(format!("fps={fps}")).chain(filters).collect::<Vec<_>>().join(",")
}

fn perspective(pieces: &[Piece]) -> String {
    let [x, y, side] = [0, 1, 2].map(|k| choose(pieces, k));
    let (right, low) = (format!("{x}+{side}"), format!("{y}+{side}"));
    let corners = [("x0", 'W', &x), ("y0", 'H', &y), ("x1", 'W', &right), ("y1", 'H', &y), ("x2", 'W', &x), ("y2", 'H', &low), ("x3", 'W', &right), ("y3", 'H', &low)];
    let corners = corners.map(|(name, unit, at)| format!("{name}='{unit}*({at})'")).join(":");
    let when: Vec<String> = pieces.iter().map(|p| format!("gte(n,{:.4})*lt(n,{:.4})", p.from, p.to)).collect();
    format!("perspective={corners}:interpolation=cubic:sense=source:eval=frame:enable='{}'", when.join("+"))
}

/// `ZoomPath::view` from move `i` to the next, for one side of it. Moves that are over by then are one number.
fn along(path: &ZoomPath, i: usize, start: f64, fps: i64, of: fn(&Rect) -> f64) -> String {
    let from = |k: usize| if k == 0 { of(&WHOLE) } else { of(&path.moves[k - 1].to) };
    let first = path.moves[..i].iter().rposition(|m| m.start + REST <= path.moves[i].start).map_or(0, |k| k + 1);
    let steps = path.moves[..=i].iter().enumerate().skip(first).map(|(k, m)| {
        // `eased`, and `on` is 1 for the first frame.
        let x = format!("st(0,{SPEED}*((on-1)/{fps}+{:.5}))", start - m.start);
        format!("+{:.6}*(1-exp(-{x})*(1+ld(0)*(1+ld(0)/2*(1+ld(0)/3))))", of(&m.to) - from(k))
    });
    format!("{:.6}{}", from(first), steps.collect::<String>())
}

/// The piece for the frame, found by halving.
fn choose(pieces: &[Piece], k: usize) -> String {
    match pieces {
        [] => String::new(),
        [one] => format!("({})", one.words[k]),
        _ => {
            let (left, right) = pieces.split_at(pieces.len() / 2);
            format!("if(lt(on-1,{:.4}),{},{})", right[0].from, choose(left, k), choose(right, k))
        }
    }
}

/// "Zoom to clicks" with its switch, for the strip. The words are part of it.
pub fn switch(is_on: bool, pressed: impl Fn() + 'static) -> (gtk::Button, gtk::Switch) {
    super::windows::load_css(CSS);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 11);
    let knob = gtk::Switch::builder().active(is_on).can_target(false).focusable(false).valign(gtk::Align::Center).build();
    knob.set_accessible_role(gtk::AccessibleRole::Presentation);
    row.append(&gtk::Label::new(Some("Zoom to clicks")));
    row.append(&knob);
    let button = glass::button(&row, "Zoom to clicks");
    button.add_css_class("zoom");
    button.connect_clicked(move |_| pressed());
    show_switch(&button, &knob, is_on);
    (button, knob)
}

pub fn show_switch(button: &gtk::Button, knob: &gtk::Switch, is_on: bool) {
    knob.set_active(is_on);
    button.set_tooltip_text(Some(if is_on { "The video goes closer to where you clicked (Z)" } else { "Go closer to where you clicked (Z)" }));
    let pressed = if is_on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False };
    button.update_state(&[gtk::accessible::State::Pressed(pressed)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::zoom_path::SCALE;

    fn click(time: f64, x: f64, y: f64) -> ZoomClick {
        ZoomClick { time, at: Point::new(x, y) }
    }

    #[test]
    fn a_file_is_only_made_again_for_a_movement() {
        let path = ZoomPath::new(&[click(5.0, 0.5, 0.5)], 12.0);
        let zoom = VideoZoom { path, fps: 30, is_gif: false, is_on: Cell::new(true) };
        assert!(zoom.moves_in(TrimRange::new(0.0, 12.0)) && !zoom.moves_in(TrimRange::new(0.0, 4.0)));
        assert!(zoom.view(6.0).w < 0.6);
        zoom.is_on.set(false);
        assert!(!zoom.moves_in(TrimRange::new(0.0, 12.0)) && zoom.view(6.0) == WHOLE);
    }

    /// ffmpeg goes where the path goes: a white dot at the click is in the middle and `SCALE` times as large when it is close, and
    /// where and as large as it was before that. Also when the start was cut off, and with a lot of clicks.
    #[test]
    #[ignore = "needs ffmpeg"]
    fn the_file_shows_what_the_path_says() {
        let dir = std::env::temp_dir().join(format!("capio-zoom-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let make = |name: &str| {
            let file = dir.join(name);
            let dot = "color=black:s=640x360:r=30:d=8,drawbox=x=440:y=80:w=40:h=40:color=white:t=fill";
            let args = ["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", dot, "-f", "lavfi", "-i", "sine=d=8", "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac"];
            let done = std::process::Command::new("ffmpeg").args(args).arg(&file).status().expect("ffmpeg");
            assert!(done.success());
            file
        };
        // The middle and the width of what is white in the frame at `t`.
        let dot = |file: &Path, t: f64| {
            let px = trimmer::frame_at(file, t, 640, 360, &WHOLE).expect("a frame");
            let lit: Vec<(f64, f64)> = (0..640 * 360).filter(|i| px[i * 4] > 128).map(|i| ((i % 640) as f64, (i / 640) as f64)).collect();
            let x = |f: fn(f64, f64) -> f64, from| lit.iter().map(|p| p.0).fold(from, f);
            let n = lit.len().max(1) as f64;
            (lit.iter().map(|p| p.0 + 0.5).sum::<f64>() / n, lit.iter().map(|p| p.1 + 0.5).sum::<f64>() / n, x(f64::max, 0.0) - x(f64::min, 640.0) + 1.0)
        };
        let is_near = |a: (f64, f64, f64), b: (f64, f64, f64)| (a.0 - b.0).abs() < 1.5 && (a.1 - b.1).abs() < 1.5 && (a.2 - b.2).abs() < 2.5;
        // Where the path puts the dot at `t`.
        let wanted = |path: &ZoomPath, t: f64| {
            let v = path.view(t);
            ((460.0 / 640.0 - v.x) / v.w * 640.0, (100.0 / 360.0 - v.y) / v.w * 360.0, 40.0 / v.w)
        };
        let path = ZoomPath::new(&[click(3.0, 460.0 / 640.0, 100.0 / 360.0)], 8.0);
        for (name, start) in [("whole.mp4", 0.0), ("cut.mp4", 1.5)] {
            let file = make(name);
            let done = write(&file, TrimRange::new(start, 8.0), &path, 30, false).expect("a zoomed video");
            assert!((done.duration - (8.0 - start)).abs() < 0.1, "{}", done.duration);
            for frame in [45, 78, 84, 93, 120, 141, 150, 190, 230] {
                let t = f64::from(frame) / 30.0;
                let (is, should) = (dot(&file, t - start - 0.01), wanted(&path, t));
                assert!(is_near(is, should), "{name} at {t}: {is:?}, not {should:?}");
            }
            assert!((dot(&file, 4.4 - start).2 - 40.0 * SCALE).abs() < 2.5);
        }
        let many: Vec<ZoomClick> = (0..600).map(|i| click(f64::from(i) * 4.0, 0.2 + 0.6 * f64::from(i % 2), 0.5)).collect();
        let long = ZoomPath::new(&many, 2400.0);
        assert!(long.moves.len() > 1000 && filter(&long, 0.0, 30).len() > 128 * 1024);
        let file = make("long.mp4");
        let began = std::time::Instant::now();
        write(&file, TrimRange::new(0.0, 8.0), &long, 30, true).expect("a long way");
        println!("a path of {} moves took {:?}", long.moves.len(), began.elapsed());
        assert!(is_near(dot(&file, 4.99), wanted(&long, 5.0)));
        std::fs::remove_dir_all(&dir).ok();
    }
}
