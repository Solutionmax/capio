//! Mirrors Capio/RecordingSession.swift: one screencast or GIF. Red frame, recording bar, optional webcam bubble,
//! click rings, the recording itself, then save (and the GIF made, or Trim Video opened).
use super::audio::{self, AppCapture};
use super::bar::{self, Actions, Bar, BarState};
use super::frame::Frame;
use super::pipeline::{self, Event, Recorder};
use super::portal::{self, Cast};
use super::webcam::Bubble;
use super::{gif, windows, Request};
use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::quality::{self, VideoSize};
use crate::core::recording_choices::{RecordingOptions, SystemAudio};
use crate::core::history::naming::duration as duration_text;
use crate::{helper, library, prefs, ui};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the file may stay the same size after Stop before Capio gives up on it. Finishing a long recording
/// (the encoder's last frames, then the index moved to the front) can take longer; it keeps growing meanwhile.
const FINISH_TIMEOUT: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_millis(250);
/// One app's new sound streams are looked for every this many ticks.
const FOLLOW_TICKS: u32 = 12;
/// Right after Share, Ubuntu 24.04 can name a screen stream that is not there yet: it is tried again this often.
const START_RETRIES: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(300);

thread_local! {
    static CURRENT: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
}

pub fn start(request: Request) {
    if is_recording() {
        if let Some(camera) = request.camera {
            camera.close();
        }
        return;
    }
    let session = Session::new(request);
    CURRENT.with(|c| *c.borrow_mut() = Some(session.clone()));
    glib::spawn_future_local(async move { session.begin().await });
}

pub fn stop() {
    if let Some(s) = CURRENT.with(|c| c.borrow().clone()) {
        s.stop();
    }
}

pub fn is_recording() -> bool {
    CURRENT.with(|c| c.borrow().is_some())
}

/// The sound sources a recording uses, found off the main thread.
struct Sources {
    mic: Option<Option<String>>,
    computer: Option<String>,
    app: Option<AppCapture>,
    /// Why the computer's sound is missing, for a notice.
    computer_missing: Option<String>,
}

fn find_sources(kind: CaptureKind, options: &RecordingOptions) -> Sources {
    let mut s = Sources { mic: None, computer: None, app: None, computer_missing: None };
    if kind != CaptureKind::Screencast {
        return s;
    }
    s.mic = audio::mic_source(&options.mic);
    match options.computer {
        SystemAudio::Off => {}
        SystemAudio::All => s.computer = Some(audio::computer_source()),
        SystemAudio::App => match AppCapture::start(&options.computer_app) {
            Some(app) => {
                s.computer = Some(app.source.clone());
                s.app = Some(app);
            }
            None if options.computer_app.is_empty() => s.computer_missing = Some("No app is chosen".into()),
            None => s.computer_missing = Some(format!("{} is not running", audio::sound_app_name(&options.computer_app))),
        },
    }
    s
}

#[derive(Default)]
struct Parts {
    recorder: Option<Recorder>,
    cast: Option<Rc<Cast>>,
    app: Option<Arc<Mutex<AppCapture>>>,
    frame: Option<Frame>,
    bar: Option<Bar>,
    bar_width: f64,
    camera: Option<Bubble>,
    timer: Option<glib::SourceId>,
}

pub struct Session {
    kind: CaptureKind,
    monitor: gdk::Monitor,
    /// Logical pixels from the monitor's top left.
    rect: Rect,
    options: RecordingOptions,
    temp: PathBuf,
    /// Read once, so a GIF is made at the rate it was recorded at.
    gif_rate: i64,
    state: RefCell<BarState>,
    parts: RefCell<Parts>,
    pixel_size: Cell<(u32, u32)>,
    started_at: Cell<Instant>,
    paused_total: Cell<f64>,
    paused_since: Cell<Option<Instant>>,
    ticks: Cell<u32>,
    trim_after: Cell<bool>,
    early: RefCell<Option<String>>,
    stop_asked: Cell<bool>,
    /// The sound sources, kept to start the recorder again.
    sound: RefCell<(Option<Option<String>>, Option<String>)>,
    /// The first picture came in: the frame, the bar and the clock are on.
    shown: Cell<bool>,
    retries: Cell<u32>,
    retrying: Cell<bool>,
}

impl Session {
    fn new(request: Request) -> Rc<Session> {
        let p = prefs::get();
        let state = BarState {
            mic_on: !request.options.mic_muted,
            computer_on: !request.options.computer_muted,
            cam_on: request.camera.is_some(),
            ..BarState::default()
        };
        let session = Rc::new(Session {
            kind: request.kind,
            monitor: request.monitor,
            rect: request.rect,
            options: request.options,
            temp: std::env::temp_dir().join(format!("capio-{}.mp4", uuid::Uuid::new_v4())),
            gif_rate: quality::stored_gif_rate(p.gif_rate),
            state: RefCell::new(state),
            parts: RefCell::new(Parts::default()),
            pixel_size: Cell::new((0, 0)),
            started_at: Cell::new(Instant::now()),
            paused_total: Cell::new(0.0),
            paused_since: Cell::new(None),
            ticks: Cell::new(0),
            trim_after: Cell::new(false),
            early: RefCell::new(None),
            stop_asked: Cell::new(false),
            sound: RefCell::new((None, None)),
            shown: Cell::new(false),
            retries: Cell::new(0),
            retrying: Cell::new(false),
        });
        if let Some(camera) = request.camera {
            camera.keep_above();
            session.parts.borrow_mut().camera = Some(camera);
        }
        session
    }

    async fn begin(self: Rc<Self>) {
        let (kind, options) = (self.kind, self.options.clone());
        let sources = match gio::spawn_blocking(move || find_sources(kind, &options)).await {
            Ok(s) => s,
            Err(_) => Sources { mic: None, computer: None, app: None, computer_missing: None },
        };
        if let Some(why) = &sources.computer_missing {
            ui::toast::error("No computer audio", &format!("{why}, so its sound is not in this recording."));
        }
        {
            let mut s = self.state.borrow_mut();
            s.has_mic = sources.mic.is_some();
            s.has_computer = sources.computer.is_some();
        }
        self.parts.borrow_mut().app = sources.app.map(|a| Arc::new(Mutex::new(a)));
        *self.sound.borrow_mut() = (sources.mic, sources.computer);
        // Nothing shows until the first picture is in: the Share Screen dialog stays clear and the clock only runs
        // while it records.
        let cast = if self.stop_asked.get() { None } else { portal::open(windows::monitor_spot(&self.monitor)).await };
        if let Some(cast) = cast {
            self.parts.borrow_mut().cast = Some(Rc::new(cast));
        }
        if self.stop_asked.get() || self.parts.borrow().cast.is_none() {
            // Stopped while asking, or the user or Ubuntu said no: end quietly.
            self.end_sources();
            self.close();
            return;
        }
        self.launch();
    }

    /// Starts the recorder on the screen cast; `Event::Started` follows with the first picture.
    fn launch(self: &Rc<Self>) {
        let Some(cast) = self.parts.borrow().cast.clone() else { return };
        let (mic, computer) = self.sound.borrow().clone();
        match self.start_recorder(&cast, mic, computer) {
            Ok(recorder) => self.parts.borrow_mut().recorder = Some(recorder),
            Err(e) => self.fail(&e),
        }
    }

    fn start_recorder(self: &Rc<Self>, cast: &Cast, mic: Option<Option<String>>, computer: Option<String>) -> Result<Recorder, String> {
        let p = prefs::get();
        let g = self.monitor.geometry();
        let logical = cast.size.filter(|(w, h)| *w > 0 && *h > 0).map(|(w, h)| (f64::from(w), f64::from(h)));
        let stream_size = logical.unwrap_or((f64::from(g.width()), f64::from(g.height())));
        let scale = self.monitor.scale().max(1.0);
        let px = ((self.rect.w * scale).round() as i64, (self.rect.h * scale).round() as i64);
        let (out, fps) = if self.kind == CaptureKind::Gif {
            let width = quality::gif_max_width(quality::stored_gif_width(p.gif_width), self.rect.w);
            (gif::gif_pixels(px, width), self.gif_rate)
        } else {
            let out = quality::video_pixels(px.0, px.1, VideoSize::from_stored(&p.video_size));
            let wanted = quality::stored_video_rate(p.video_rate);
            let rate = quality::video_rate(out.0, out.1, wanted);
            if rate != wanted {
                eprintln!("capio: area {}x{} is too large for {wanted} frames a second, recording at {rate}", out.0, out.1);
            }
            (out, rate)
        };
        if out.0 < 16 || out.1 < 16 {
            return Err("The area is too small to record.".into());
        }
        self.pixel_size.set((out.0 as u32, out.1 as u32));
        let state = self.state.borrow().clone();
        let cfg = pipeline::Config {
            fd: cast.fd(),
            node: cast.node,
            stream_size,
            rect: self.rect,
            out,
            fps,
            gif: self.kind == CaptureKind::Gif,
            mic,
            computer,
            mic_muted: !state.mic_on,
            computer_muted: !state.computer_on,
            output: self.temp.clone(),
        };
        let weak = Rc::downgrade(self);
        Recorder::start(cfg, move |e| {
            if let Some(s) = weak.upgrade() {
                s.event(e);
            }
        })
    }

    /// The first picture is in: from here on it records, like the Mac the moment the countdown ends.
    fn started(self: &Rc<Self>) {
        if self.shown.replace(true) {
            return;
        }
        self.show_windows();
        helper::set_recording(true);
        helper::click_rings(prefs::get().click_rings);
        self.started_at.set(Instant::now());
        let weak = Rc::downgrade(self);
        let timer = glib::timeout_add_local(TICK, move || match weak.upgrade() {
            Some(s) => {
                s.tick();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        self.parts.borrow_mut().timer = Some(timer);
        self.tick();
    }

    fn event(self: &Rc<Self>, e: Event) {
        match e {
            Event::Started => self.started(),
            Event::MicLevel(l) => self.change(|s| s.level = l),
            Event::ComputerLevel(l) => self.change(|s| s.computer_level = l),
            Event::Failed(text) if !self.shown.get() => self.start_failed(text),
            Event::Failed(text) => self.stream_ended(text),
            Event::Done => self.complete(),
        }
    }

    /// The stream failed before its first picture ("target not found" on Ubuntu 24.04 right after Share): the
    /// recorder starts again a few times before Capio gives up.
    fn start_failed(self: &Rc<Self>, text: String) {
        if self.retrying.get() || self.parts.borrow().recorder.is_none() {
            return;
        }
        if self.retries.get() >= START_RETRIES {
            self.discard_recorder();
            self.fail(&text);
            return;
        }
        eprintln!("capio: the screen stream did not start ({text}), trying again");
        self.retries.set(self.retries.get() + 1);
        self.retrying.set(true);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(RETRY_DELAY, move || {
            let Some(s) = weak.upgrade() else { return };
            s.retrying.set(false);
            s.discard_recorder();
            if !s.stop_asked.get() {
                s.launch();
            }
        });
    }

    /// The recorder and its file go, nothing is saved.
    fn discard_recorder(&self) {
        let recorder = self.parts.borrow_mut().recorder.take();
        if let Some(r) = recorder {
            r.shut_down();
        }
        let _ = std::fs::remove_file(&self.temp);
    }

    fn change(&self, f: impl FnOnce(&mut BarState)) {
        f(&mut self.state.borrow_mut());
        self.refresh();
    }

    fn refresh(&self) {
        let state = self.state.borrow().clone();
        if let Some(bar) = &self.parts.borrow().bar {
            bar.update(&state);
        }
    }

    // ---- controls ----

    /// Mutes for this recording only; the choice in Settings stays.
    fn toggle_mic(&self) {
        self.change(|s| s.mic_on = !s.mic_on);
        let on = self.state.borrow().mic_on;
        if let Some(r) = &self.parts.borrow().recorder {
            r.set_mic_muted(!on);
        }
    }

    fn toggle_computer(&self) {
        self.change(|s| s.computer_on = !s.computer_on);
        let on = self.state.borrow().computer_on;
        if let Some(r) = &self.parts.borrow().recorder {
            r.set_computer_muted(!on);
        }
    }

    fn toggle_pause(&self) {
        if self.parts.borrow().recorder.is_none() || self.state.borrow().saving {
            return;
        }
        self.change(|s| s.paused = !s.paused);
        let paused = self.state.borrow().paused;
        if let Some(r) = &self.parts.borrow().recorder {
            r.set_paused(paused);
        }
        if paused {
            self.paused_since.set(Some(Instant::now()));
        } else if let Some(since) = self.paused_since.take() {
            self.paused_total.set(self.paused_total.get() + since.elapsed().as_secs_f64());
        }
        self.tick();
    }

    fn toggle_camera(&self) {
        let on = self.parts.borrow().camera.is_none();
        let opened = if on { Bubble::open() } else { None };
        let old = std::mem::replace(&mut self.parts.borrow_mut().camera, None);
        if let Some(old) = old {
            old.close();
        }
        if on && opened.is_none() {
            ui::toast::error("No camera", "Capio found no webcam to show.");
        }
        if let Some(bubble) = &opened {
            bubble.place(&self.monitor, self.rect);
            bubble.keep_above();
        }
        let cam_on = opened.is_some();
        self.parts.borrow_mut().camera = opened;
        self.change(|s| s.cam_on = cam_on);
        prefs::set(|p| p.cam_on = cam_on);
    }

    fn stop(self: &Rc<Self>) {
        if !self.shown.get() {
            // Nothing records yet: end quietly. While the Share Screen dialog is open, `begin` ends it after.
            self.stop_asked.set(true);
            if self.parts.borrow().cast.is_some() {
                self.discard_recorder();
                self.end_sources();
                self.close();
            }
            return;
        }
        self.finish(false, None);
    }

    /// The scissors: stop, save, and open Trim Video.
    fn stop_and_trim(self: &Rc<Self>) {
        self.finish(true, None);
    }

    // ---- the end ----

    /// Stop, or the stream ended by itself (`early`). Either way what was written is saved.
    fn finish(self: &Rc<Self>, trim: bool, early: Option<String>) {
        if self.parts.borrow().recorder.is_none() || self.state.borrow().saving {
            return;
        }
        self.change(|s| s.saving = true);
        self.trim_after.set(trim);
        *self.early.borrow_mut() = early;
        if let Some(timer) = self.parts.borrow_mut().timer.take() {
            timer.remove();
        }
        self.tear_down(true);
        if let Some(r) = &self.parts.borrow().recorder {
            r.stop();
        }
        let weak = Rc::downgrade(self);
        let mut last_change = (0u64, Instant::now());
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(s) = weak.upgrade() else { return glib::ControlFlow::Break };
            if s.parts.borrow().recorder.is_none() {
                return glib::ControlFlow::Break;
            }
            // mp4mux writes the file only at the end (faststart): while the encoders drain, the file stays empty and
            // only the encoded bytes move. Either one moving means the finish is still on its way.
            let encoded = s.parts.borrow().recorder.as_ref().map_or(0, |r| r.bytes_written().max(0) as u64);
            let size = std::fs::metadata(&s.temp).map(|m| m.len()).unwrap_or(0) + encoded;
            if size != last_change.0 {
                last_change = (size, Instant::now());
            } else if last_change.1.elapsed() >= FINISH_TIMEOUT {
                s.give_up("The video could not be finished.");
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    /// The stream ended by itself: save what is there, like Stop.
    fn stream_ended(self: &Rc<Self>, text: String) {
        if self.state.borrow().saving {
            eprintln!("capio: stream ended while saving: {text}");
            return;
        }
        eprintln!("capio: recording stream ended: {text}");
        self.finish(false, Some(text));
    }

    /// The file is finished: save it, or make the GIF.
    fn complete(self: &Rc<Self>) {
        let Some(recorder) = self.parts.borrow_mut().recorder.take() else { return };
        let length = recorder.length();
        recorder.shut_down();
        drop(recorder);
        self.end_sources();
        let early = self.early.borrow_mut().take();
        let Some(length) = length else {
            let _ = std::fs::remove_file(&self.temp);
            ui::toast::error(if early.is_some() { "Recording stopped" } else { "Recording failed" }, "Nothing was recorded. Try again.");
            self.close();
            return;
        };
        if self.kind == CaptureKind::Gif {
            self.save_gif(length, early);
            return;
        }
        let (temp, size) = (&self.temp, self.pixel_size.get());
        match early {
            // The scissors: Trim Video first; the saved notice comes when its window closes.
            None if self.trim_after.get() => {
                if let Some(record) = library::keep_recording(temp, CaptureKind::Screencast, length, size) {
                    super::trim_window::open_new(&record);
                }
            }
            None => {
                library::save_recording(temp, CaptureKind::Screencast, length, size);
            }
            Some(early) => {
                library::save_recording(temp, CaptureKind::Screencast, length, size);
                tell_later("The recording stopped early", &format!("{early} What was recorded until then is saved."));
            }
        }
        self.close();
    }

    /// The recording turned into a GIF. When the GIF fails, the recording is kept as a screencast instead.
    fn save_gif(self: &Rc<Self>, length: f64, early: Option<String>) {
        ui::toast::working("Making your GIF…");
        let (video, gif) = (self.temp.clone(), self.temp.with_extension("gif"));
        let session = self.clone();
        glib::spawn_future_local(async move {
            let (v, g) = (video.clone(), gif.clone());
            let made = gio::spawn_blocking(move || gif::make(&v, &g)).await.unwrap_or_else(|_| Err("Could not write the GIF.".into()));
            match made {
                Ok(size) => {
                    let _ = std::fs::remove_file(&video);
                    library::save_recording(&gif, CaptureKind::Gif, length, size);
                    if let Some(early) = early {
                        tell_later("The GIF stopped early", &format!("{early} What was recorded until then is saved."));
                    }
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&gif);
                    eprintln!("capio: GIF failed: {e}");
                    library::save_recording(&video, CaptureKind::Screencast, length, session.pixel_size.get());
                    let why = e.trim_end_matches('.');
                    tell_later("Could not make the GIF", &format!("{why}. The recording is saved as a video instead."));
                }
            }
            session.close();
        });
    }

    /// Stop did not finish the file in time.
    fn give_up(self: &Rc<Self>, why: &str) {
        if let Some(r) = self.parts.borrow_mut().recorder.take() {
            r.shut_down();
        }
        self.end_sources();
        // Not deleted, for a look afterwards (mp4mux may not have written it yet); the temp folder empties itself at restart.
        eprintln!("capio: unfinished recording left at {}", self.temp.display());
        ui::toast::error("Recording failed", why);
        self.close();
    }

    /// The recording could not start: nothing to save.
    fn fail(self: &Rc<Self>, why: &str) {
        eprintln!("capio: recording failed: {why}");
        ui::toast::error("Recording stopped", why);
        self.end_sources();
        self.close();
    }

    /// The screen cast and One app's sink go away.
    fn end_sources(&self) {
        let (cast, app) = {
            let mut parts = self.parts.borrow_mut();
            (parts.cast.take(), parts.app.take())
        };
        if let Some(cast) = cast {
            glib::spawn_future_local(async move { cast.close().await });
        }
        if let Some(app) = app {
            std::thread::spawn(move || app.lock().map(|mut a| a.stop()).unwrap_or(()));
        }
    }

    fn tick(&self) {
        let paused = self.paused_since.get().map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
        let elapsed = (self.started_at.get().elapsed().as_secs_f64() - self.paused_total.get() - paused).max(0.0);
        let n = self.ticks.get() + 1;
        self.ticks.set(n);
        // About once a second: the size from disk, the time in the top bar, room for a longer time or size.
        if n % 4 == 1 {
            let bytes = self.parts.borrow().recorder.as_ref().map(|r| r.bytes_written()).unwrap_or(0);
            self.change(|s| {
                s.elapsed = elapsed;
                s.bytes = bytes;
            });
            helper::recording_time(&duration_text(elapsed));
            self.fit_bar();
        } else {
            self.change(|s| s.elapsed = elapsed);
        }
        if n % FOLLOW_TICKS == 0 {
            if let Some(app) = self.parts.borrow().app.clone() {
                std::thread::spawn(move || app.lock().map(|mut a| a.follow()).unwrap_or(()));
            }
        }
    }

    // ---- windows ----

    fn show_windows(self: &Rc<Self>) {
        let frame = Frame::show(&self.monitor, self.rect);
        let bar = Bar::new(self.kind, &self.actions());
        bar.update(&self.state.borrow());
        let mut parts = self.parts.borrow_mut();
        parts.frame = frame;
        parts.bar = Some(bar);
        drop(parts);
        self.fit_bar();
    }

    fn actions(self: &Rc<Self>) -> Actions {
        let w = Rc::downgrade(self);
        let call = |f: fn(&Rc<Session>)| -> Rc<dyn Fn()> {
            let w: Weak<Session> = w.clone();
            Rc::new(move || {
                if let Some(s) = w.upgrade() {
                    f(&s);
                }
            })
        };
        Actions {
            mic: call(|s| s.toggle_mic()),
            computer: call(|s| s.toggle_computer()),
            camera: call(|s| s.toggle_camera()),
            pause: call(|s| s.toggle_pause()),
            trim: call(|s| s.stop_and_trim()),
            stop: call(|s| s.stop()),
        }
    }

    /// Keeps the bar as wide as its content, centred under the area. With no room outside the area there is no bar:
    /// Stop is then the shortcut or the top bar.
    fn fit_bar(&self) {
        let parts = self.parts.borrow();
        let Some(bar) = &parts.bar else { return };
        let size = bar.size();
        if (size.0 - parts.bar_width).abs() <= 0.5 {
            return;
        }
        let g = self.monitor.geometry();
        let window = bar.window.clone();
        drop(parts);
        self.parts.borrow_mut().bar_width = size.0;
        match bar::bar_origin(self.rect, size, (f64::from(g.width()), f64::from(g.height()))) {
            Some((x, y)) => {
                window.present();
                helper::place(&window, g.x() + x.round() as i32, g.y() + y.round() as i32);
            }
            None => window.set_visible(false),
        }
    }

    fn tear_down(&self, keep_bar: bool) {
        let (frame, camera, bar) = {
            let mut parts = self.parts.borrow_mut();
            (parts.frame.take(), parts.camera.take(), if keep_bar { None } else { parts.bar.take() })
        };
        helper::click_rings(false);
        if let Some(f) = frame {
            f.close();
        }
        if let Some(c) = camera {
            c.close();
        }
        if let Some(b) = bar {
            b.close();
        }
    }

    fn close(&self) {
        if let Some(timer) = self.parts.borrow_mut().timer.take() {
            timer.remove();
        }
        self.tear_down(false);
        if self.shown.get() {
            helper::set_recording(false);
        }
        CURRENT.with(|c| {
            let mine = c.borrow().as_ref().is_some_and(|s| std::ptr::eq(s.as_ref(), self));
            if mine {
                *c.borrow_mut() = None;
            }
        });
    }
}

/// A notice after the saved one, for what the user must know about the saved file.
fn tell_later(title: &str, detail: &str) {
    let (title, detail) = (title.to_string(), detail.to_string());
    glib::timeout_add_local_once(Duration::from_secs(2), move || ui::toast::error(&title, &detail));
}
