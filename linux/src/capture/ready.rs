//! Mirrors Capio/ReadyStep.swift: setting up a video or GIF. The sources in the bar with their levels, the webcam bubble,
//! and the countdown. The overlay lies over the live screen and the area can still move and change size. Then `choosing`
//! hands over to the recording.
use super::bar::Stage;
use super::choosing;
use super::countdown::{Count, RED};
use super::overlay::Overlay;
use super::ready_bar::{Actions, Choose, Line, Model, Run, Sources, open_menu};
use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::recording_choices::{KeysChoice, MicChoice, RecordingOptions, SystemAudio, countdown};
use crate::helper::watch::{self, KeysReach};
use crate::prefs;
use crate::record::audio::{self, Meter};
use crate::record::bubble::Bubble;
use crate::record::webcam::{self, Camera};
use crate::ui::background;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const LEVELS_EVERY: Duration = Duration::from_millis(33);
const NO_APP: &str = "No app is chosen. Press the arrow to choose one.";

/// The stored form of a microphone choice: "off", "" for the system default, or the id of a device.
fn mic_value(choice: &MicChoice) -> String {
    match choice {
        MicChoice::Off => "off".into(),
        MicChoice::SystemDefault => String::new(),
        MicChoice::Device(id) => id.clone(),
    }
}

pub struct ReadyStep {
    pub kind: CaptureKind,
    pub overlay: Rc<Overlay>,
    model: RefCell<Model>,
    sources: Sources,
    mic_meter: RefCell<Option<Meter>>,
    levels: RefCell<Option<glib::SourceId>>,
    bubble: RefCell<Option<Bubble>>,
    /// The camera was asked for; it takes a moment to start.
    wants_camera: Cell<bool>,
    /// Bumped with every look at the computer's sound, so an old answer is not used.
    computer_run: Cell<u32>,
    count_start: Cell<Option<Instant>>,
    /// What a press on a source that is off turns on.
    last_mic: RefCell<MicChoice>,
    last_computer: Cell<SystemAudio>,
    is_aside: Cell<bool>,
    done: Cell<bool>,
}

impl ReadyStep {
    pub fn new(kind: CaptureKind, overlay: Rc<Overlay>) -> Rc<ReadyStep> {
        let p = prefs::get();
        let keys = KeysChoice::from_stored(&p.show_keys);
        let keys_note = if keys == KeysChoice::Off { None } else { watch::keys_problem().map(String::from) };
        let (mic, computer) = (MicChoice::from_stored(&p.mic_device), SystemAudio::from_stored(Some(&p.system_audio)));
        Rc::new_cyclic(|me| ReadyStep {
            kind,
            overlay,
            last_mic: RefCell::new(if mic.is_on() { mic.clone() } else { MicChoice::SystemDefault }),
            last_computer: Cell::new(if computer == SystemAudio::Off { SystemAudio::All } else { computer }),
            model: RefCell::new(Model {
                kind,
                mic,
                mic_muted: false,
                mic_note: None,
                computer,
                computer_muted: false,
                computer_note: None,
                cam_note: None,
                countdown: countdown::value(Some(p.countdown)),
                keys: if keys_note.is_some() { KeysChoice::Off } else { keys },
                keys_reach: if keys == KeysChoice::Off { KeysReach::All } else { watch::keys_reach() },
                keys_note,
            }),
            sources: Sources::new(kind, &actions(me)),
            mic_meter: RefCell::new(None),
            levels: RefCell::new(None),
            bubble: RefCell::new(None),
            wants_camera: Cell::new(false),
            computer_run: Cell::new(0),
            count_start: Cell::new(None),
            is_aside: Cell::new(false),
            done: Cell::new(false),
        })
    }

    pub fn begin(self: &Rc<Self>) {
        self.refresh();
        let key = if self.kind == CaptureKind::Gif { "gif" } else { "video" };
        self.overlay.bar.set_sources(key, Some(self.sources.widget.clone().upcast()));
        if self.kind == CaptureKind::Gif {
            return;
        }
        self.start_mic_meter();
        self.check_computer();
        self.follow_levels();
        if prefs::get().cam_on {
            self.set_camera(true);
        }
    }

    pub fn selection(&self) -> Option<Rect> {
        self.overlay.canvas.borrow().selection
    }

    pub fn is_counting(&self) -> bool {
        self.count_start.get().is_some()
    }

    /// Return and the red button: the countdown, straight away when it is off, or now when it is running.
    pub fn go(self: &Rc<Self>) {
        if self.done.get() || self.selection().is_none() {
            return;
        }
        let total = self.model.borrow().countdown;
        if total == 0 || self.is_counting() {
            self.start();
            return;
        }
        self.count_start.set(Some(Instant::now()));
        self.overlay.set_countdown(Some(Count { number: total, second: 0.0, all: 0.0, line: RED }));
        self.overlay.bar.set_stage(Stage::Counting);
        choosing::let_clicks_through(true);
        let me = Rc::downgrade(self);
        self.overlay.window.add_tick_callback(move |_, _| {
            let is_running = me.upgrade().is_some_and(|step| step.count(total));
            if is_running { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    fn count(self: &Rc<Self>, total: u32) -> bool {
        let Some(start) = self.count_start.get() else { return false };
        let gone = start.elapsed().as_secs_f64();
        let now = countdown::state(total, gone);
        if now.done {
            self.start();
            return false;
        }
        self.overlay.set_countdown(Some(Count { number: now.number, second: now.progress, all: gone / f64::from(total), line: RED }));
        true
    }

    /// Esc or Cancel while counting down: back to setting up.
    pub fn stop_countdown(&self) {
        if self.count_start.take().is_none() {
            return;
        }
        choosing::let_clicks_through(false);
        self.overlay.set_countdown(None);
        self.overlay.bar.set_stage(Stage::Choosing);
        self.overlay.focus();
    }

    fn start(self: &Rc<Self>) {
        if self.done.replace(true) {
            return;
        }
        self.count_start.set(None);
        self.stop_levels();
        choosing::recording_starts(self);
    }

    /// What the recording starts with.
    pub fn options(&self) -> RecordingOptions {
        let m = self.model.borrow();
        RecordingOptions {
            mic: m.mic.clone(),
            mic_muted: m.mic_muted,
            computer: if self.kind == CaptureKind::Gif { SystemAudio::Off } else { m.computer },
            computer_app: prefs::get().system_audio_app,
            computer_muted: m.computer_muted,
            keys: m.keys,
        }
    }

    /// The webcam goes on into the recording without a restart: this one stays until the overlay goes.
    pub fn bubble(&self) -> Option<Bubble> {
        self.bubble.borrow().clone()
    }

    /// Everything off, the camera too.
    pub fn shut_down(&self) {
        self.done.set(true);
        self.count_start.set(None);
        self.stop_levels();
        self.wants_camera.set(false);
        self.overlay.set_countdown(None);
        self.show_camera(None);
        self.overlay.bar.set_sources("", None);
    }

    fn refresh(&self) {
        let camera = self.bubble.borrow().as_ref().map(Bubble::camera);
        self.sources.show(&self.model.borrow(), camera);
    }

    fn change(&self, f: impl FnOnce(&mut Model)) {
        f(&mut self.model.borrow_mut());
        self.refresh();
    }

    // MARK: microphone

    fn toggle_mic(self: &Rc<Self>) {
        if self.model.borrow().mic.is_on() {
            self.change(|m| m.mic_muted = !m.mic_muted);
        } else {
            let last = self.last_mic.borrow().clone();
            self.set_mic(last);
        }
    }

    fn set_mic(self: &Rc<Self>, choice: MicChoice) {
        if choice.is_on() {
            self.last_mic.replace(choice.clone());
        }
        prefs::set(|p| p.mic_device = mic_value(&choice));
        self.change(|m| {
            m.mic = choice;
            m.mic_muted = false;
        });
        self.start_mic_meter();
    }

    fn choose_mic(self: &Rc<Self>, at: &gtk::Button) {
        let at = at.clone();
        self.look_up(audio::mics, move |step, mics| {
            let now = step.model.borrow().mic.clone();
            let devices = mics.into_iter().map(|m| (m.name, MicChoice::Device(m.id)));
            let all = std::iter::once(("System default".to_string(), MicChoice::SystemDefault)).chain(devices);
            let lines = all.chain([("Off".to_string(), MicChoice::Off)]).map(|(name, choice)| {
                let me = step.clone();
                Line::new(name, choice == now, move || me.set_mic(choice.clone()))
            });
            open_menu(&at, lines.collect());
        });
    }

    fn start_mic_meter(self: &Rc<Self>) {
        self.mic_meter.take();
        self.change(|m| m.mic_note = None);
        let choice = self.model.borrow().mic.clone();
        if !choice.is_on() {
            return;
        }
        let asked = choice.clone();
        self.look_up(move || audio::mic_source(&asked), move |step, source| {
            if step.model.borrow().mic != choice {
                return; // another one was chosen meanwhile
            }
            let meter = source.and_then(|s| Meter::of(s.as_deref()));
            let is_missing = meter.is_none();
            step.mic_meter.replace(meter);
            step.change(|m| m.mic_note = is_missing.then(|| "There is no microphone.".to_string()));
        });
    }

    // MARK: computer sound

    fn toggle_computer(self: &Rc<Self>) {
        if self.model.borrow().computer == SystemAudio::Off {
            self.set_computer(self.last_computer.get(), None);
        } else {
            self.change(|m| m.computer_muted = !m.computer_muted);
        }
    }

    fn set_computer(self: &Rc<Self>, choice: SystemAudio, app: Option<String>) {
        if choice != SystemAudio::Off {
            self.last_computer.set(choice);
        }
        prefs::set(|p| {
            p.system_audio = choice.stored().to_string();
            if let Some(app) = app {
                p.system_audio_app = app;
            }
        });
        self.change(|m| {
            m.computer = choice;
            m.computer_muted = false;
        });
        self.check_computer();
    }

    fn choose_computer(self: &Rc<Self>, at: &gtk::Button) {
        let at = at.clone();
        self.look_up(audio::sound_apps, move |step, playing| {
            let (now, app) = (step.model.borrow().computer, prefs::get().system_audio_app);
            let line = |name: &str, choice: SystemAudio, id: Option<String>| {
                let (me, is_on) = (step.clone(), choice == now && id.as_ref().is_none_or(|id| *id == app));
                Line::new(name, is_on, move || me.set_computer(choice, id.clone()))
            };
            let apps = audio::app_choices(&playing, &app).into_iter().filter(|(id, _)| !id.is_empty());
            let mut lines = vec![line("All apps", SystemAudio::All, None)];
            lines.extend(apps.map(|(id, name)| line(&name, SystemAudio::App, Some(id))));
            lines.push(line("Off", SystemAudio::Off, None));
            open_menu(&at, lines);
        });
    }

    /// Says before the recording that there will be no sound: no app is chosen, or it does not run.
    fn check_computer(self: &Rc<Self>) {
        let run = self.computer_run.get() + 1;
        self.computer_run.set(run);
        let app = prefs::get().system_audio_app;
        let one_app = self.model.borrow().computer == SystemAudio::App;
        self.change(|m| m.computer_note = (one_app && app.is_empty()).then(|| NO_APP.to_string()));
        if !one_app || app.is_empty() {
            return;
        }
        let missing = move || (!audio::app_is_there(&app)).then(|| audio::sound_app_name(&app));
        self.look_up(missing, move |step, missing| {
            if let Some(name) = missing.filter(|_| step.computer_run.get() == run) {
                step.change(|m| m.computer_note = Some(format!("{name} is not running, so there is no sound to record.")));
            }
        });
    }

    /// Asks the sound server or the cameras next to the GTK thread: one that hangs must not freeze a full screen window.
    fn look_up<T: Send + 'static>(
        self: &Rc<Self>,
        look: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&Rc<ReadyStep>, T) + 'static,
    ) {
        let found = background::spawn(look);
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            if let (Ok(found), Some(step)) = (found.recv().await, me.upgrade().filter(|s| !s.done.get())) {
                then(&step, found);
            }
        });
    }

    // MARK: keys

    /// When it cannot work it stays off, and says why.
    fn toggle_keys(&self) {
        let is_off = self.model.borrow().keys == KeysChoice::Off;
        let note = if is_off { watch::keys_problem().map(String::from) } else { None };
        let choice = if is_off && note.is_none() { KeysChoice::Shortcuts } else { KeysChoice::Off };
        if note.is_none() {
            prefs::set(|p| p.show_keys = choice.stored().into());
        }
        self.change(|m| (m.keys, m.keys_reach, m.keys_note) = (choice, watch::keys_reach(), note));
    }

    // MARK: webcam

    fn toggle_camera(self: &Rc<Self>) {
        let is_off = self.bubble.borrow().is_none();
        self.set_camera(is_off);
    }

    fn choose_camera(self: &Rc<Self>, at: &gtk::Button) {
        let at = at.clone();
        self.look_up(webcam::camera_names, move |step, names| {
            let is_on = step.bubble.borrow().is_some();
            let stored = prefs::get().cam_device;
            let now = names.iter().find(|n| **n == stored).or(names.first()).filter(|_| is_on).cloned();
            let camera = |name: String| {
                let (me, is_now) = (step.clone(), now.as_ref() == Some(&name));
                Line::new(name.clone(), is_now, move || {
                    prefs::set(|p| p.cam_device = name.clone());
                    // The camera that is on already: the bubble stays as it is.
                    if !is_now {
                        me.set_camera(false);
                        me.set_camera(true);
                    }
                })
            };
            let mut lines: Vec<Line> = names.iter().cloned().map(camera).collect();
            let me = step.clone();
            lines.push(Line::new("Off", !is_on, move || me.set_camera(false)));
            open_menu(&at, lines);
        });
    }

    /// Remembered for the next recording, except when there is no camera: then it is tried again next time.
    fn set_camera(self: &Rc<Self>, on: bool) {
        if !on {
            self.wants_camera.set(false);
            self.show_camera(None);
            prefs::set(|p| p.cam_on = false);
            return;
        }
        if self.wants_camera.replace(true) {
            return;
        }
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let camera = Camera::open().await;
            let Some(step) = me.upgrade().filter(|s| s.wants_camera.get() && !s.done.get()) else { return };
            if camera.is_none() {
                step.wants_camera.set(false);
                step.change(|m| m.cam_note = Some("There is no camera.".into()));
                return;
            }
            step.show_camera(camera);
            prefs::set(|p| p.cam_on = true);
        });
    }

    /// The bubble in the area and the small picture in the bar, or none.
    fn show_camera(self: &Self, camera: Option<Rc<Camera>>) {
        let bubble = camera.zip(self.selection()).map(|(camera, area)| {
            let bubble = Bubble::new(camera, area, self.overlay.canvas.borrow().bounds);
            bubble.step_aside(self.is_aside.get());
            bubble.on_close(|| choosing::with_ready(|step| step.set_camera(false)));
            bubble
        });
        self.overlay.set_bubble(bubble.as_ref());
        self.bubble.replace(bubble);
        self.change(|m| m.cam_note = None);
    }

    /// A new area is being drawn: the webcam waits until it is there.
    pub fn step_aside(&self, on: bool) {
        self.is_aside.set(on);
        if let Some(b) = self.bubble.borrow().as_ref() {
            b.step_aside(on);
        }
    }

    pub fn selection_moved(&self) {
        if let (Some(b), Some(area)) = (self.bubble.borrow().as_ref(), self.selection()) {
            b.follow(area);
        }
    }

    // MARK: levels

    fn follow_levels(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        let id = glib::timeout_add_local(LEVELS_EVERY, move || {
            let Some(step) = me.upgrade() else { return glib::ControlFlow::Break };
            let level = step.mic_meter.borrow().as_ref().filter(|_| step.model.borrow().mic_on()).map_or(0.0, Meter::level);
            step.sources.mic.hear(level);
            if let Some(b) = step.bubble.borrow().as_ref() {
                b.hear(level);
            }
            glib::ControlFlow::Continue
        });
        self.levels.replace(Some(id));
    }

    fn stop_levels(&self) {
        if let Some(id) = self.levels.take() {
            id.remove();
        }
        self.mic_meter.take();
    }
}

fn actions(me: &std::rc::Weak<ReadyStep>) -> Actions {
    let press = |f: fn(&Rc<ReadyStep>)| -> Run {
        let me = me.clone();
        Rc::new(move || {
            if let Some(step) = me.upgrade() {
                f(&step);
            }
        })
    };
    let choose = |f: fn(&Rc<ReadyStep>, &gtk::Button)| -> Choose {
        let me = me.clone();
        Rc::new(move |b| {
            if let Some(step) = me.upgrade() {
                f(&step, b);
            }
        })
    };
    Actions {
        toggle_mic: press(ReadyStep::toggle_mic),
        toggle_computer: press(ReadyStep::toggle_computer),
        toggle_camera: press(ReadyStep::toggle_camera),
        toggle_keys: press(|s| s.toggle_keys()),
        choose_mic: choose(ReadyStep::choose_mic),
        choose_computer: choose(ReadyStep::choose_computer),
        choose_camera: choose(ReadyStep::choose_camera),
        choose_countdown: choose(choose_countdown),
    }
}

fn choose_countdown(step: &Rc<ReadyStep>, at: &gtk::Button) {
    let now = step.model.borrow().countdown;
    let line = |seconds: u32| {
        let (me, title) = (step.clone(), if seconds == 0 { "No countdown".into() } else { format!("{seconds} seconds") });
        Line::new(title, seconds == now, move || {
            prefs::set(|p| p.countdown = seconds);
            me.change(|m| m.countdown = seconds);
        })
    };
    open_menu(at, countdown::CHOICES.into_iter().map(line).collect());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_is_stored_as_it_is_read() {
        for stored in ["off", "", "alsa_input.usb-Blue"] {
            assert_eq!(mic_value(&MicChoice::from_stored(stored)), stored);
        }
    }
}
