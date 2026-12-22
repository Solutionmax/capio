//! Mirrors Capio/RecordingBar.swift: what the bar shows of a recording. The time with what the microphone hears, and the
//! controls. Stop is the big button next to them; the bar itself is `capture::bar`.
use super::webcam::Camera;
use crate::capture::glass::{self, Glyph, melt};
use crate::capture::icons::Icon;
use crate::capture::ready_bar::{self, CameraChip, Run, SoundChip};
use crate::core::history::CaptureKind;
use crate::core::history::naming::duration as duration_text;
use crate::core::recording_choices::recording_size_text;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

const CSS: &str = r#"
@keyframes capio-beat { from { transform: scale(0.85); } to { transform: scale(1.18); } }
.rec-time { padding: 0 12px; }
.rec-time label { font-size: 17px; font-weight: 600; }
.rec-time .beat {
  min-width: 12px; min-height: 12px; border-radius: 6px; background: @record;
  animation: capio-beat 800ms ease-in-out infinite alternate;
}
.rec-time .beat.paused { animation: none; transform: scale(0.8); opacity: 0.35; }
"#;
const WAVE_BARS: usize = 15;
const WAVE_EVERY: Duration = Duration::from_millis(55);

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
            paused: false,
            saving: false,
        }
    }
}

/// What the buttons do.
pub struct Actions {
    pub mic: Run,
    pub computer: Run,
    pub camera: Run,
    pub pause: Run,
    pub discard: Run,
}

/// The time and the controls, as groups for the bar.
pub struct RecordingRows {
    pub time: gtk::Box,
    pub controls: gtk::Box,
    beat: gtk::Box,
    clock: gtk::Label,
    wave: gtk::DrawingArea,
    heard: Rc<RefCell<VecDeque<f64>>>,
    heard_at: Cell<Instant>,
    pause: (gtk::Button, Glyph),
    mic: SoundChip,
    computer: SoundChip,
    camera: CameraChip,
    shows_wave: bool,
}

impl RecordingRows {
    pub fn new(kind: CaptureKind, a: &Actions) -> RecordingRows {
        super::windows::load_css(CSS);
        ready_bar::load();
        let time = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        time.add_css_class("rec-time");
        time.set_size_request(-1, 40);
        let beat = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        beat.add_css_class("beat");
        beat.set_valign(gtk::Align::Center);
        let clock = gtk::Label::new(Some(&duration_text(0.0)));
        clock.add_css_class("num");
        let heard = Rc::new(RefCell::new(VecDeque::from([0.0; WAVE_BARS])));
        let h = heard.clone();
        let wave = ready_bar::bars(WAVE_BARS, 24.0, move |i| 0.125 + 0.875 * h.borrow()[i]);
        [beat.upcast_ref::<gtk::Widget>(), clock.upcast_ref(), wave.upcast_ref()].iter().for_each(|w| time.append(*w));

        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let button = |icon: Icon, tip: &str, run: &Run| {
            let glyph = Glyph::new(icon, 20.0);
            let b = glass::button(&glyph.area, tip);
            let run = run.clone();
            b.connect_clicked(move |_| run());
            (b, glyph)
        };
        let pause = button(Icon::Pause, "Pause", &a.pause);
        let mic = SoundChip::new("Microphone", Icon::Mic, true, &a.mic, None);
        let computer = SoundChip::new("Computer sound", Icon::Speaker, true, &a.computer, None);
        let camera = CameraChip::new(&a.camera, None);
        let trash = button(Icon::Trash, "Throw away", &a.discard).0;
        let parts: [&gtk::Widget; 5] =
            [pause.0.upcast_ref(), mic.chip.widget.upcast_ref(), computer.chip.widget.upcast_ref(), camera.chip.widget.upcast_ref(), trash.upcast_ref()];
        for (i, w) in parts.into_iter().enumerate() {
            melt(w, i);
            controls.append(w);
        }
        camera.chip.widget.set_visible(kind == CaptureKind::Screencast);
        let shows_wave = kind == CaptureKind::Screencast;
        RecordingRows {
            time, controls, beat, clock, wave, heard, heard_at: Cell::new(Instant::now()), pause, mic, computer, camera, shows_wave,
        }
    }

    /// With the pointer away the wave goes too.
    pub fn update(&self, s: &BarState, is_mini: bool) {
        self.clock.set_text(&duration_text(s.elapsed));
        self.time.set_tooltip_text((s.bytes > 0).then(|| format!("{} so far", recording_size_text(s.bytes))).as_deref());
        let label = format!("{}, {}", if s.paused { "Paused" } else { "Recording" }, duration_text(s.elapsed));
        self.time.update_property(&[gtk::accessible::Property::Label(&label)]);
        if s.paused {
            self.beat.add_css_class("paused");
        } else {
            self.beat.remove_css_class("paused");
        }
        self.wave.set_visible(self.shows_wave && s.has_mic && !is_mini);
        self.mic.chip.widget.set_visible(s.has_mic);
        self.mic.show(s.mic_on, None);
        self.computer.chip.widget.set_visible(s.has_computer);
        self.computer.show(s.computer_on, None);
        let (button, glyph) = &self.pause;
        glyph.set(if s.paused { Icon::Play } else { Icon::Pause }, false);
        glass::tip(button, if s.paused { "Continue" } else { "Pause" });
    }

    pub fn show_camera(&self, camera: Option<Rc<Camera>>) {
        self.camera.show(camera, None);
    }

    /// The levels, about 30 times a second.
    pub fn hear(&self, s: &BarState) {
        let mic = if s.paused || !s.mic_on { 0.0 } else { s.level };
        self.mic.hear(mic);
        self.computer.hear(if s.paused || !s.computer_on { 0.0 } else { s.computer_level });
        if self.heard_at.get().elapsed() < WAVE_EVERY {
            return;
        }
        self.heard_at.set(Instant::now());
        let mut heard = self.heard.borrow_mut();
        heard.pop_front();
        heard.push_back(f64::from(mic.clamp(0.0, 1.0)));
        drop(heard);
        self.wave.queue_draw();
    }
}
