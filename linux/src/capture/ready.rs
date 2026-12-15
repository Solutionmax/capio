//! Mirrors Capio/ReadyStep.swift: the step between choosing video or GIF and the recording. The overlay stays (now
//! over the live screen) and the area can still move and change size; the ready bar shows the levels, the webcam,
//! the megabytes a minute and the countdown. Record counts down, then the controller hands over to the recording.
use super::canvas::{Stage, StageKey};
use crate::core::recording_choices::countdown;
use super::overlay::Overlay;
use super::ready_bar::{Actions, ReadyBar};
use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::recording_choices::{MicChoice, RecordingOptions, SystemAudio};
use crate::record::audio::{self, Meter};
use crate::record::webcam::Bubble;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// What the ready bar shows (`ReadyModel` in ReadyBar.swift).
pub struct Model {
    pub kind: CaptureKind,
    /// Off in Settings means no computer audio icon at all.
    pub computer_mode: SystemAudio,
    pub mic: MicChoice,
    pub mic_name: String,
    pub mic_muted: bool,
    pub computer_on: bool,
    /// Why there is no computer level; None when all is well.
    pub computer_note: Option<String>,
    pub cam_on: bool,
    pub cam_note: Option<String>,
    pub countdown: u32,
    pub megabytes_per_minute: i64,
}

/// "off", "" for the system default, or a device id: the stored form of a microphone choice.
pub fn mic_from_prefs(stored: &str) -> MicChoice {
    match stored {
        "off" => MicChoice::Off,
        "" => MicChoice::SystemDefault,
        id => MicChoice::Device(id.to_string()),
    }
}

pub fn mic_value(choice: &MicChoice) -> String {
    match choice {
        MicChoice::Off => "off".into(),
        MicChoice::SystemDefault => String::new(),
        MicChoice::Device(id) => id.clone(),
    }
}

/// The name in the bar (Microphones.name in AudioSources.swift).
pub fn mic_name(choice: &MicChoice, mics: &[audio::Mic]) -> String {
    match choice {
        MicChoice::Off => "Off".into(),
        MicChoice::SystemDefault => mics.first().map_or_else(|| "System default".into(), |m| m.name.clone()),
        MicChoice::Device(id) => mics.iter().find(|m| &m.id == id).map_or_else(|| "Not connected".into(), |m| m.name.clone()),
    }
}

pub fn system_audio(stored: &str) -> SystemAudio {
    match stored {
        "all" => SystemAudio::All,
        "app" => SystemAudio::App,
        _ => SystemAudio::Off,
    }
}

pub struct ReadyStep {
    pub kind: CaptureKind,
    pub overlay: Rc<Overlay>,
    model: RefCell<Model>,
    bar: RefCell<Option<ReadyBar>>,
    mic_meter: RefCell<Option<Meter>>,
    computer_meter: RefCell<Option<Meter>>,
    camera: RefCell<Option<Bubble>>,
    meters: RefCell<Option<glib::SourceId>>,
    countdown: RefCell<Option<(Instant, glib::SourceId)>>,
    last_mic: RefCell<MicChoice>,
    done: Cell<bool>,
}

impl ReadyStep {
    pub fn new(kind: CaptureKind, overlay: Rc<Overlay>) -> Rc<ReadyStep> {
        let p = crate::prefs::get();
        let mic = mic_from_prefs(&p.mic_device);
        let last_mic = if mic == MicChoice::Off { MicChoice::SystemDefault } else { mic.clone() };
        let model = Model {
            kind,
            computer_mode: if kind == CaptureKind::Gif { SystemAudio::Off } else { system_audio(&p.system_audio) },
            mic_name: mic_name(&mic, &audio::mics()),
            mic,
            mic_muted: false,
            computer_on: true,
            computer_note: None,
            cam_on: false,
            cam_note: None,
            countdown: countdown::value(Some(p.countdown)),
            megabytes_per_minute: 0,
        };
        Rc::new(ReadyStep {
            kind,
            overlay,
            model: RefCell::new(model),
            bar: RefCell::new(None),
            mic_meter: RefCell::new(None),
            computer_meter: RefCell::new(None),
            camera: RefCell::new(None),
            meters: RefCell::new(None),
            countdown: RefCell::new(None),
            last_mic: RefCell::new(last_mic),
            done: Cell::new(false),
        })
    }

    pub fn begin(self: &Rc<Self>) {
        self.overlay.set_stage(Stage::Ready);
        let bar = ReadyBar::new(&self.model.borrow(), self.actions());
        self.overlay.set_ready_bar(Some(bar.widget.clone()));
        *self.bar.borrow_mut() = Some(bar);
        let me = Rc::downgrade(self);
        self.overlay.set_on_place(Some(Rc::new(move |s| {
            if let Some(step) = me.upgrade() {
                step.selection_moved(s);
            }
        })));
        if self.kind == CaptureKind::Screencast {
            self.start_mic_meter();
            self.start_computer_meter();
            self.start_ticker();
            if crate::prefs::get().cam_on {
                self.show_camera(true);
            }
        }
        self.update_estimate();
        self.refresh();
    }

    pub fn selection(&self) -> Option<Rect> {
        self.overlay.canvas.borrow().selection
    }

    fn is_counting_down(&self) -> bool {
        self.countdown.borrow().is_some()
    }

    /// Return and Esc from the overlay.
    pub fn handle(self: &Rc<Self>, key: StageKey) {
        match (key, self.is_counting_down()) {
            (StageKey::Start, false) => self.record(),
            (StageKey::Start, true) => self.go(),
            (StageKey::Back, false) => self.back(),
            (StageKey::Back, true) => self.stop_countdown(),
        }
    }

    /// What the recording starts with.
    pub fn options(&self) -> RecordingOptions {
        let m = self.model.borrow();
        RecordingOptions {
            mic: m.mic.clone(),
            mic_muted: m.mic_muted,
            computer: m.computer_mode,
            computer_app: crate::prefs::get().system_audio_app,
            computer_muted: !m.computer_on,
        }
    }

    /// The webcam bubble goes on into the recording, without a restart.
    pub fn take_camera(&self) -> Option<Bubble> {
        self.camera.borrow_mut().take()
    }

    /// Everything off and out of the overlay; the bubble too, unless it was taken.
    pub fn shut_down(&self) {
        self.done.set(true);
        self.end_countdown();
        self.stop_meters();
        if let Some(c) = self.camera.borrow_mut().take() {
            c.close();
        }
        self.overlay.set_on_place(None);
        self.overlay.set_ready_bar(None);
        self.bar.borrow_mut().take();
    }

    // MARK: actions

    fn actions(self: &Rc<Self>) -> Actions {
        let me = Rc::downgrade(self);
        let run = |f: fn(&Rc<ReadyStep>)| -> Rc<dyn Fn()> {
            let me: Weak<ReadyStep> = me.clone();
            Rc::new(move || {
                if let Some(step) = me.upgrade() {
                    f(&step);
                }
            })
        };
        let me_mic = me.clone();
        Actions {
            set_mic: Rc::new(move |choice| {
                if let Some(step) = me_mic.upgrade() {
                    step.set_mic(choice);
                }
            }),
            toggle_mic: run(|s| s.toggle_mic()),
            toggle_computer: run(|s| s.toggle_computer()),
            toggle_camera: run(|s| {
                let on = !s.model.borrow().cam_on;
                s.set_camera(on);
            }),
            choose_camera: {
                let me = me.clone();
                Rc::new(move |name| {
                    if let Some(step) = me.upgrade() {
                        step.choose_camera(name);
                    }
                })
            },
            camera_now: {
                let me = me.clone();
                Rc::new(move || me.upgrade().and_then(|s| s.camera.borrow().as_ref().map(|c| c.name.clone())))
            },
            cycle_countdown: run(|s| s.cycle_countdown()),
            cancel: run(|s| s.back()),
            start: run(|s| s.record()),
        }
    }

    fn refresh(&self) {
        if let Some(bar) = self.bar.borrow().as_ref() {
            bar.show(&self.model.borrow());
        }
        // The bar changes width: place it again once GTK has measured it.
        let overlay = Rc::downgrade(&self.overlay);
        glib::idle_add_local_once(move || {
            if let Some(o) = overlay.upgrade() {
                o.place_bar();
            }
        });
    }

    fn back(self: &Rc<Self>) {
        if self.done.get() {
            return;
        }
        self.shut_down();
        self.overlay.set_stage(Stage::Selecting);
        super::end_ready();
    }

    /// Record or Start GIF: the countdown, or straight away when it is off.
    fn record(self: &Rc<Self>) {
        if self.done.get() || self.is_counting_down() || self.selection().is_none() {
            return;
        }
        let total = self.model.borrow().countdown;
        if total == 0 {
            self.go();
            return;
        }
        self.overlay.set_stage(Stage::Countdown);
        self.overlay.set_countdown(Some((total, 0.0)));
        super::countdown_running(true);
        let me = Rc::downgrade(self);
        let id = glib::timeout_add_local(Duration::from_millis(33), move || {
            let Some(step) = me.upgrade() else { return glib::ControlFlow::Break };
            step.tick()
        });
        *self.countdown.borrow_mut() = Some((Instant::now(), id));
    }

    fn tick(self: &Rc<Self>) -> glib::ControlFlow {
        let Some(start) = self.countdown.borrow().as_ref().map(|(s, _)| *s) else { return glib::ControlFlow::Break };
        let now = countdown::state(self.model.borrow().countdown, start.elapsed().as_secs_f64());
        if !now.done {
            self.overlay.set_countdown(Some((now.number, now.progress)));
            return glib::ControlFlow::Continue;
        }
        // The source ends by returning Break, so its id is only dropped, not removed.
        self.countdown.borrow_mut().take();
        self.go();
        glib::ControlFlow::Break
    }

    /// Esc while counting down: back to the ready bar.
    fn stop_countdown(&self) {
        self.end_countdown();
        super::countdown_running(false);
        self.overlay.set_stage(Stage::Ready);
    }

    fn end_countdown(&self) {
        if let Some((_, id)) = self.countdown.borrow_mut().take() {
            id.remove();
        }
        self.overlay.set_countdown(None);
    }

    fn go(self: &Rc<Self>) {
        if self.done.get() || self.selection().is_none() {
            return;
        }
        self.done.set(true);
        self.end_countdown();
        self.stop_meters();
        super::go();
    }

    fn toggle_mic(self: &Rc<Self>) {
        let (on, last) = (self.model.borrow().mic != MicChoice::Off, self.last_mic.borrow().clone());
        if !on {
            self.set_mic(last);
            return;
        }
        let muted = !self.model.borrow().mic_muted;
        self.model.borrow_mut().mic_muted = muted;
        self.refresh();
    }

    fn set_mic(self: &Rc<Self>, choice: MicChoice) {
        if choice != MicChoice::Off {
            *self.last_mic.borrow_mut() = choice.clone();
        }
        let value = mic_value(&choice);
        crate::prefs::set(|p| p.mic_device = value);
        {
            let mut m = self.model.borrow_mut();
            m.mic_name = mic_name(&choice, &audio::mics());
            m.mic = choice;
            m.mic_muted = false;
        }
        self.start_mic_meter();
        self.update_estimate();
        self.refresh();
    }

    fn toggle_computer(&self) {
        let on = !self.model.borrow().computer_on;
        self.model.borrow_mut().computer_on = on;
        self.refresh();
    }

    fn cycle_countdown(&self) {
        let next = countdown::next(self.model.borrow().countdown);
        self.model.borrow_mut().countdown = next;
        crate::prefs::set(|p| p.countdown = next);
        self.refresh();
    }

    // MARK: selection, estimate, webcam

    fn selection_moved(&self, s: Option<Rect>) {
        self.update_estimate();
        if let (Some(cam), Some(s)) = (self.camera.borrow().as_ref(), s) {
            cam.place(&self.overlay.frozen.monitor, s);
        }
        if let Some(bar) = self.bar.borrow().as_ref() {
            bar.show(&self.model.borrow());
        }
    }

    fn update_estimate(&self) {
        let Some(s) = self.selection().filter(|_| self.kind == CaptureKind::Screencast) else { return };
        let p = crate::prefs::get();
        let scale = self.overlay.frozen.scale;
        let fps = if p.video_rate == 60 { 60 } else { 30 };
        let mut m = self.model.borrow_mut();
        m.megabytes_per_minute = crate::core::quality::recording_megabytes_per_minute(
            (s.w * scale) as i64,
            (s.h * scale) as i64,
            crate::core::quality::VideoSize::from_stored(&p.video_size),
            fps,
            m.mic != MicChoice::Off,
            m.computer_mode != SystemAudio::Off,
        );
    }

    /// From the menu at the camera button: this camera (stored, on, the bubble switches at once), or none.
    fn choose_camera(&self, name: Option<String>) {
        if let Some(c) = self.camera.borrow_mut().take() {
            c.close();
        }
        if let Some(name) = &name {
            crate::prefs::set(|p| p.cam_device = name.clone());
        }
        self.set_camera(name.is_some());
    }

    /// The camera button and menu: the bubble on or off, remembered for the next recording.
    fn set_camera(&self, on: bool) {
        self.show_camera(on);
        let cam_on = self.camera.borrow().is_some();
        crate::prefs::set(|p| p.cam_on = cam_on);
    }

    /// The bubble on or off for this recording. At the start (camera on in Settings) a camera that does not open
    /// leaves the setting on: it is tried again next time.
    fn show_camera(&self, on: bool) {
        if on {
            let Some(s) = self.selection() else { return };
            if self.done.get() || self.camera.borrow().is_some() {
                return;
            }
            match Bubble::open() {
                Some(bubble) => {
                    bubble.place(&self.overlay.frozen.monitor, s);
                    *self.camera.borrow_mut() = Some(bubble);
                    self.model.borrow_mut().cam_note = None;
                }
                None => {
                    self.model.borrow_mut().cam_note =
                        Some("No camera, or no access to it. Allow Capio in Settings, Privacy & Security, Camera.".into());
                }
            }
        } else if let Some(c) = self.camera.borrow_mut().take() {
            c.close();
        }
        let cam_on = self.camera.borrow().is_some();
        self.model.borrow_mut().cam_on = cam_on;
        self.refresh();
    }

    // MARK: meters

    fn start_mic_meter(&self) {
        let choice = self.model.borrow().mic.clone();
        let meter = if choice == MicChoice::Off { None } else { Meter::mic(&choice) };
        *self.mic_meter.borrow_mut() = meter;
    }

    fn start_computer_meter(&self) {
        let mode = self.model.borrow().computer_mode;
        if mode == SystemAudio::Off {
            return;
        }
        let note = if mode == SystemAudio::App && crate::prefs::get().system_audio_app.is_empty() {
            Some("No app chosen for computer audio. Choose one in Settings, Screencasts.")
        } else {
            let meter = Meter::computer();
            let missing = meter.is_none();
            *self.computer_meter.borrow_mut() = meter;
            missing.then_some("No level before recording. The sound is still recorded.")
        };
        self.model.borrow_mut().computer_note = note.map(str::to_string);
    }

    /// The bars follow the sound about 30 times a second.
    fn start_ticker(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        let id = glib::timeout_add_local(Duration::from_millis(33), move || {
            let Some(step) = me.upgrade() else { return glib::ControlFlow::Break };
            let muted = step.model.borrow().mic_muted;
            let mic = step.mic_meter.borrow().as_ref().map_or(0.0, |m| if muted { 0.0 } else { m.level() });
            let computer = step.computer_meter.borrow().as_ref().map_or(0.0, Meter::level);
            if let Some(bar) = step.bar.borrow().as_ref() {
                bar.show_levels(mic, computer);
            }
            glib::ControlFlow::Continue
        });
        *self.meters.borrow_mut() = Some(id);
    }

    fn stop_meters(&self) {
        if let Some(id) = self.meters.borrow_mut().take() {
            id.remove();
        }
        self.mic_meter.borrow_mut().take();
        self.computer_meter.borrow_mut().take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microphone_choices_round_trip_and_name_like_the_mac() {
        for stored in ["off", "", "alsa_input.usb-Blue"] {
            assert_eq!(mic_value(&mic_from_prefs(stored)), stored);
        }
        let mics = [audio::Mic { id: "a".into(), name: "Studio Mic".into() }];
        assert_eq!(mic_name(&MicChoice::Off, &mics), "Off");
        assert_eq!(mic_name(&MicChoice::SystemDefault, &mics), "Studio Mic");
        assert_eq!(mic_name(&MicChoice::SystemDefault, &[]), "System default");
        assert_eq!(mic_name(&MicChoice::Device("gone".into()), &mics), "Not connected");
        assert_eq!(system_audio("app"), SystemAudio::App);
        assert_eq!(system_audio("nonsense"), SystemAudio::Off);
    }
}
