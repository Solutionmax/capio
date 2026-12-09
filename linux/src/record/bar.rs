//! Mirrors Capio/RecordingBar.swift: the dark pill while recording. Time and size so far, the sound and webcam
//! toggles, pause, trim and Stop.
use super::windows;
use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::recording_choices::recording_size_text;
use crate::core::history::naming::duration as duration_text;
use gtk::glib;
use gtk::prelude::*;
use std::rc::Rc;

/// Room around the pill for its shadow; part of the window.
const PAD: i32 = 14;
/// Between the area and the bar.
const GAP: f64 = 16.0;
const MIC_GREEN: (f64, f64, f64) = (0.204, 0.780, 0.349);
const COMPUTER_BLUE: (f64, f64, f64) = (0x7D as f64 / 255.0, 0xA8 as f64 / 255.0, 1.0);

const CSS: &str = r#"
.capio-recbar-pill {
  background: rgba(26,26,26,0.82);
  border: 0.5px solid rgba(255,255,255,0.12);
  border-radius: 23px;
  min-height: 46px;
  padding-right: 5px;
  color: white;
  box-shadow: 0 6px 14px rgba(0,0,0,0.4);
}
.capio-recbar-dot { background: #FF3B30; border-radius: 5px; min-width: 9px; min-height: 9px; opacity: 1; transition: opacity 700ms ease-in-out; }
.capio-recbar-dot.dim { opacity: 0.35; }
.capio-recbar-time { font-family: monospace; font-size: 14px; font-weight: 600; font-feature-settings: "tnum"; }
.capio-recbar-size { font-family: monospace; font-size: 12px; font-weight: 600; color: rgba(255,255,255,0.7); }
.capio-recbar-sep { background: rgba(255,255,255,0.22); min-width: 1px; min-height: 22px; }
.capio-recbar button { color: white; background: transparent; border: none; box-shadow: none; outline: none; }
.capio-recbar-tool { border-radius: 18px; min-height: 36px; min-width: 36px; padding: 0 10px; }
.capio-recbar-tool:hover { background: rgba(255,255,255,0.14); }
.capio-recbar-tool.on image.cam { color: #34C759; }
.capio-recbar button.capio-recbar-scissors { border-radius: 17px; min-width: 34px; min-height: 34px; padding: 0; background: rgba(255,255,255,0.14); }
.capio-recbar button.capio-recbar-scissors:hover { background: rgba(255,255,255,0.24); }
.capio-recbar button.capio-recbar-stop { background: #FF3B30; border-radius: 18px; min-height: 36px; padding: 0 13px; font-size: 13px; font-weight: 600; }
.capio-recbar button.capio-recbar-stop:hover { background: #FF5147; }
.capio-recbar button:disabled { opacity: 0.5; }
.capio-recbar-square { background: white; border-radius: 2.5px; min-width: 10px; min-height: 10px; }
"#;

/// What the bar shows; the session keeps it and hands it over after every change.
#[derive(Clone, Debug, PartialEq)]
pub struct BarState {
    pub elapsed: f64,
    pub bytes: i64,
    pub level: f32,
    pub computer_level: f32,
    /// Which sources are recorded at all; `mic_on` and `computer_on` say whether they are muted.
    pub has_mic: bool,
    pub has_computer: bool,
    pub mic_on: bool,
    pub computer_on: bool,
    pub cam_on: bool,
    pub paused: bool,
    pub saving: bool,
}

impl Default for BarState {
    fn default() -> Self {
        BarState {
            elapsed: 0.0,
            bytes: 0,
            level: 0.0,
            computer_level: 0.0,
            has_mic: false,
            has_computer: false,
            mic_on: true,
            computer_on: true,
            cam_on: false,
            paused: false,
            saving: false,
        }
    }
}

/// What the buttons do.
pub struct Actions {
    pub mic: Rc<dyn Fn()>,
    pub computer: Rc<dyn Fn()>,
    pub camera: Rc<dyn Fn()>,
    pub pause: Rc<dyn Fn()>,
    pub trim: Rc<dyn Fn()>,
    pub stop: Rc<dyn Fn()>,
}

/// Where the bar goes for an area (both in monitor coordinates): centred under it, above it when there is no room
/// under it. None when there is room on neither side: the bar would be in the video.
pub fn bar_origin(area: Rect, bar: (f64, f64), monitor: (f64, f64)) -> Option<(f64, f64)> {
    let x = (area.x + area.w / 2.0 - bar.0 / 2.0).max(8.0).min(monitor.0 - bar.0 - 8.0);
    if area.y + area.h + GAP + bar.1 <= monitor.1 - 8.0 {
        return Some((x, area.y + area.h + GAP));
    }
    let above = area.y - GAP - bar.1;
    (above >= 8.0).then_some((x, above))
}

/// "Alt Super 4" for "<Alt><Super>4".
pub fn shortcut_text(accel: &str) -> String {
    [("<Control>", "Ctrl "), ("<Primary>", "Ctrl "), ("<Alt>", "Alt "), ("<Super>", "Super "), ("<Shift>", "Shift ")]
        .iter()
        .fold(accel.to_string(), |s, (from, to)| s.replace(from, to))
}

pub struct Bar {
    pub window: gtk::Window,
    pill: gtk::Box,
    dot: gtk::Box,
    time: gtk::Label,
    size: gtk::Label,
    mic: (gtk::Button, gtk::Image, gtk::DrawingArea),
    computer: (gtk::Button, gtk::Image, gtk::DrawingArea),
    camera: (gtk::Button, gtk::Image),
    pause: (gtk::Button, gtk::Image),
    scissors: gtk::Button,
    stop: gtk::Button,
    levels: Rc<std::cell::Cell<(f32, f32)>>,
    _blink: glib::SourceId,
}

fn tool(icon: &str) -> (gtk::Button, gtk::Image, gtk::Box) {
    let image = gtk::Image::from_icon_name(icon);
    image.set_pixel_size(16);
    let inner = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    inner.append(&image);
    let button = gtk::Button::new();
    button.set_child(Some(&inner));
    button.add_css_class("capio-recbar-tool");
    button.set_valign(gtk::Align::Center);
    (button, image, inner)
}

/// Four bars that light up with the level (LevelMeter).
fn meter(levels: &Rc<std::cell::Cell<(f32, f32)>>, computer: bool) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(18);
    area.set_content_height(14);
    area.set_valign(gtk::Align::Center);
    let levels = levels.clone();
    area.set_draw_func(move |_, cr, _, h| {
        let (mic, comp) = levels.get();
        let level = if computer { comp } else { mic };
        let (r, g, b) = if computer { COMPUTER_BLUE } else { MIC_GREEN };
        for i in 0..4 {
            let bar_h = f64::from(5 + i * 3);
            if (i as f32) / 4.0 < level { cr.set_source_rgb(r, g, b) } else { cr.set_source_rgba(1.0, 1.0, 1.0, 0.25) }
            rounded(cr, f64::from(i) * 5.0, f64::from(h) - bar_h, 3.0, bar_h, 1.5);
            let _ = cr.fill();
        }
    });
    area
}

fn rounded(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn on_click(button: &gtk::Button, action: &Rc<dyn Fn()>) {
    let action = action.clone();
    button.connect_clicked(move |_| action());
}

impl Bar {
    pub fn new(kind: CaptureKind, actions: &Actions) -> Bar {
        windows::load_css(CSS);
        let window = windows::overlay_window("recbar");
        window.add_css_class("capio-recbar");
        let pill = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        pill.add_css_class("capio-recbar-pill");
        pill.set_margin_start(PAD);
        pill.set_margin_end(PAD);
        pill.set_margin_top(PAD);
        pill.set_margin_bottom(PAD);
        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.add_css_class("capio-recbar-dot");
        dot.set_valign(gtk::Align::Center);
        dot.set_margin_start(14);
        let time = gtk::Label::new(Some("0:00"));
        time.add_css_class("capio-recbar-time");
        time.set_margin_start(8);
        let size = gtk::Label::new(Some(&recording_size_text(0)));
        size.add_css_class("capio-recbar-size");
        size.set_margin_start(6);
        size.set_xalign(0.0);
        size.set_width_chars(7);
        size.set_tooltip_text(Some("Size so far"));
        let sep = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sep.add_css_class("capio-recbar-sep");
        sep.set_valign(gtk::Align::Center);
        sep.set_margin_start(6);
        sep.set_margin_end(6);
        for w in [dot.upcast_ref::<gtk::Widget>(), time.upcast_ref(), size.upcast_ref(), sep.upcast_ref()] {
            pill.append(w);
        }
        let levels = Rc::new(std::cell::Cell::new((0.0f32, 0.0f32)));
        let (mic_b, mic_i, mic_box) = tool("audio-input-microphone-symbolic");
        let mic_m = meter(&levels, false);
        mic_box.append(&mic_m);
        let (comp_b, comp_i, comp_box) = tool("audio-volume-high-symbolic");
        let comp_m = meter(&levels, true);
        comp_box.append(&comp_m);
        let (cam_b, cam_i, _) = tool("camera-web-symbolic");
        cam_i.add_css_class("cam");
        let (pause_b, pause_i, _) = tool("media-playback-pause-symbolic");
        let scissors = gtk::Button::from_icon_name("edit-cut-symbolic");
        scissors.add_css_class("capio-recbar-scissors");
        scissors.set_valign(gtk::Align::Center);
        scissors.set_margin_start(2);
        scissors.set_tooltip_text(Some("Stop and trim"));
        let stop = stop_button();
        if kind == CaptureKind::Screencast {
            for b in [&mic_b, &comp_b, &cam_b] {
                pill.append(b);
            }
        }
        pill.append(&pause_b);
        if kind == CaptureKind::Screencast {
            pill.append(&scissors);
        }
        pill.append(&stop);
        on_click(&mic_b, &actions.mic);
        on_click(&comp_b, &actions.computer);
        on_click(&cam_b, &actions.camera);
        on_click(&pause_b, &actions.pause);
        on_click(&scissors, &actions.trim);
        on_click(&stop, &actions.stop);
        window.set_child(Some(&pill));
        windows::movable(&window);
        let blinking = dot.downgrade();
        let blink = glib::timeout_add_local(std::time::Duration::from_millis(700), move || {
            let Some(dot) = blinking.upgrade() else { return glib::ControlFlow::Break };
            if dot.has_css_class("dim") && !dot.has_css_class("paused") { dot.remove_css_class("dim") } else { dot.add_css_class("dim") }
            glib::ControlFlow::Continue
        });
        Bar {
            window,
            pill,
            dot,
            time,
            size,
            mic: (mic_b, mic_i, mic_m),
            computer: (comp_b, comp_i, comp_m),
            camera: (cam_b, cam_i),
            pause: (pause_b, pause_i),
            scissors,
            stop,
            levels,
            _blink: blink,
        }
    }

    pub fn update(&self, s: &BarState) {
        self.time.set_text(&if s.saving { "Saving…".to_string() } else { duration_text(s.elapsed) });
        self.size.set_visible(!s.saving);
        self.size.set_text(&recording_size_text(s.bytes));
        if s.paused { self.dot.add_css_class("paused") } else { self.dot.remove_css_class("paused") }
        let (b, i, m) = &self.mic;
        b.set_visible(s.has_mic);
        i.set_icon_name(Some(if s.mic_on { "audio-input-microphone-symbolic" } else { "microphone-disabled-symbolic" }));
        m.set_visible(s.mic_on);
        b.set_tooltip_text(Some(if s.mic_on { "Microphone on, click to mute" } else { "Microphone muted, click to turn on" }));
        let (b, i, m) = &self.computer;
        b.set_visible(s.has_computer);
        i.set_icon_name(Some(if s.computer_on { "audio-volume-high-symbolic" } else { "audio-volume-muted-symbolic" }));
        m.set_visible(s.computer_on);
        b.set_tooltip_text(Some(if s.computer_on {
            "Computer audio on, click to mute"
        } else {
            "Computer audio muted, click to turn on"
        }));
        let (b, i) = &self.camera;
        i.set_icon_name(Some(if s.cam_on { "camera-web-symbolic" } else { "camera-disabled-symbolic" }));
        if s.cam_on { b.add_css_class("on") } else { b.remove_css_class("on") }
        b.set_tooltip_text(Some(if s.cam_on { "Hide webcam" } else { "Show webcam" }));
        let (b, i) = &self.pause;
        i.set_icon_name(Some(if s.paused { "media-playback-start-symbolic" } else { "media-playback-pause-symbolic" }));
        b.set_tooltip_text(Some(if s.paused { "Resume" } else { "Pause" }));
        self.scissors.set_sensitive(!s.saving);
        self.stop.set_sensitive(!s.saving);
        self.stop.set_tooltip_text(Some(&format!("Stop and save ({})", shortcut_text(&crate::prefs::shortcut("screencast")))));
        let levels = (if s.mic_on { s.level } else { 0.0 }, if s.computer_on { s.computer_level } else { 0.0 });
        if self.levels.replace(levels) != levels {
            self.mic.2.queue_draw();
            self.computer.2.queue_draw();
        }
    }

    /// The window's size with its shadow room, in logical pixels.
    pub fn size(&self) -> (f64, f64) {
        let (_, w, _, _) = self.pill.measure(gtk::Orientation::Horizontal, -1);
        let (_, h, _, _) = self.pill.measure(gtk::Orientation::Vertical, w);
        (f64::from(w + 2 * PAD), f64::from(h + 2 * PAD))
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}

fn stop_button() -> gtk::Button {
    let square = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    square.add_css_class("capio-recbar-square");
    square.set_valign(gtk::Align::Center);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&square);
    row.append(&gtk::Label::new(Some("Stop")));
    let stop = gtk::Button::new();
    stop.set_child(Some(&row));
    stop.add_css_class("capio-recbar-stop");
    stop.set_valign(gtk::Align::Center);
    stop.set_margin_start(4);
    stop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_goes_under_then_above_then_away() {
        let screen = (1920.0, 1080.0);
        let bar = (400.0, 74.0);
        let a = Rect { x: 200.0, y: 100.0, w: 600.0, h: 400.0 };
        assert_eq!(bar_origin(a, bar, screen), Some((300.0, 516.0)));
        let low = Rect { x: 200.0, y: 600.0, w: 600.0, h: 450.0 };
        assert_eq!(bar_origin(low, bar, screen), Some((300.0, 600.0 - 16.0 - 74.0)));
        let all = Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };
        assert_eq!(bar_origin(all, bar, screen), None);
        let left = Rect { x: 0.0, y: 100.0, w: 100.0, h: 100.0 };
        assert_eq!(bar_origin(left, bar, screen).map(|p| p.0), Some(8.0), "kept on screen");
    }

    #[test]
    fn shortcuts_read_like_the_settings() {
        assert_eq!(shortcut_text("<Alt><Super>4"), "Alt Super 4");
        assert_eq!(shortcut_text("<Control><Super>5"), "Ctrl Super 5");
    }
}
