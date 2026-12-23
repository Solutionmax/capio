//! Mirrors Capio/RecordingSession.swift: one video or GIF. What is on the screen meanwhile (`stage`), the click rings, the
//! recording itself, then save (and the GIF made).
use super::audio::{self, AppCapture};
use super::bar::{Actions, BarState, RecordingRows};
use super::bubble::Bubble;
use super::pipeline::{self, Event, Recorder};
use super::portal::{self, Cast};
use super::stage::Stage;
use super::trim_strip::{self, Kept};
use super::webcam::Camera;
use super::zoom::{Clicks, VideoZoom};
use super::{gif, trimmer, Request};
use crate::capture::Mode;
use crate::capture::bar::{Press, Stage as BarStage};
use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::quality::{self, VideoSize};
use crate::core::recording_choices::{KeysChoice, RecordingOptions, SystemAudio};
use crate::core::history::naming::duration as duration_text;
use crate::core::trim::TrimRange;
use crate::helper::watch;
use crate::{helper, library, prefs, ui};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, Once};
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
const LEVELS_EVERY: Duration = Duration::from_millis(33);
/// With a remembered answer Ubuntu starts the screen cast within this time. If not, it is asking after all.
const ASKS_AFTER: Duration = Duration::from_millis(1500);

thread_local! {
    static CURRENT: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
}

pub fn start(request: Request) {
    if is_recording() {
        (request.cover)();
        return;
    }
    static AT_QUIT: Once = Once::new();
    AT_QUIT.call_once(|| {
        if let Some(app) = gio::Application::default() {
            app.connect_shutdown(|_| {
                if let Some(s) = CURRENT.with(|c| c.borrow().clone()) {
                    s.quit();
                }
            });
        }
    });
    let (session, cover) = Session::new(request);
    CURRENT.with(|c| *c.borrow_mut() = Some(session.clone()));
    glib::spawn_future_local(async move { session.begin(cover).await });
}

pub fn stop() {
    if let Some(s) = CURRENT.with(|c| c.borrow().clone()) {
        s.stop();
    }
}

pub fn finish_for_quit() -> bool {
    let Some(s) = CURRENT.with(|c| c.borrow().clone()).filter(|s| s.shown.get()) else { return false };
    QUITTING.set(true);
    // In the strip, or still recording; else it is being saved already.
    if !trim_strip::keep_all() {
        s.stop();
    }
    true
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
    timer: Option<glib::SourceId>,
    levels: Option<glib::SourceId>,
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
    stage: Rc<Stage>,
    rows: RecordingRows,
    parts: RefCell<Parts>,
    pixel_size: Cell<(u32, u32)>,
    fps: Cell<i64>,
    /// Where you click, for the zoom.
    clicks: RefCell<Option<Clicks>>,
    started_at: Cell<Instant>,
    paused_total: Cell<f64>,
    paused_since: Cell<Option<Instant>>,
    ticks: Cell<u32>,
    /// The bin: what was recorded goes to the Trash.
    discards: Cell<bool>,
    opens_camera: Cell<bool>,
    early: RefCell<Option<String>>,
    stop_asked: Cell<bool>,
    /// The sound sources, kept to start the recorder again.
    sound: RefCell<(Option<Option<String>>, Option<String>)>,
    /// The first picture came in: the clock runs.
    shown: Cell<bool>,
    retries: Cell<u32>,
    retrying: Cell<bool>,
    /// GNOME asks before it logs out while this is there.
    inhibits: Cell<Option<u32>>,
}

impl Session {
    fn new(request: Request) -> (Rc<Session>, Box<dyn FnOnce()>) {
        let p = prefs::get();
        let state = BarState {
            mic_on: !request.options.mic_muted,
            computer_on: !request.options.computer_muted,
            ..BarState::default()
        };
        let mode = if request.kind == CaptureKind::Gif { Mode::Gif } else { Mode::Screencast };
        let session = Rc::new_cyclic(|me: &Weak<Session>| {
            let stop = me.clone();
            let on_press = Rc::new(move |what| {
                if let Some(s) = stop.upgrade().filter(|_| what == Press::Go) {
                    s.stop();
                }
            });
            Session {
                kind: request.kind,
                stage: Stage::new(&request.monitor, request.rect, mode, on_press),
                rows: RecordingRows::new(request.kind, &Session::actions(me)),
                monitor: request.monitor,
                rect: request.rect,
                options: request.options,
                temp: library::unfinished_file(),
                gif_rate: quality::stored_gif_rate(p.gif_rate),
                state: RefCell::new(state),
                parts: RefCell::new(Parts::default()),
                pixel_size: Cell::new((0, 0)),
                fps: Cell::new(30),
                clicks: RefCell::new(None),
                started_at: Cell::new(Instant::now()),
                paused_total: Cell::new(0.0),
                paused_since: Cell::new(None),
                ticks: Cell::new(0),
                discards: Cell::new(false),
                opens_camera: Cell::new(false),
                early: RefCell::new(None),
                stop_asked: Cell::new(false),
                sound: RefCell::new((None, None)),
                shown: Cell::new(false),
                retries: Cell::new(0),
                retrying: Cell::new(false),
                inhibits: Cell::new(None),
            }
        });
        session.stage.bar.set_recording(&session.rows.time, &session.rows.controls);
        session.put_camera(request.camera.map(|b| b.twin()));
        session.refresh();
        (session, request.cover)
    }

    async fn begin(self: Rc<Self>, cover: Box<dyn FnOnce()>) {
        let (kind, options) = (self.kind, self.options.clone());
        let sources = gio::spawn_blocking(move || find_sources(kind, &options));
        // Ubuntu asks which screen it may be when it has no answer yet: then nothing of Capio stands in front of that,
        // and the bar comes with the first picture.
        if prefs::get().screencast_token.is_some() {
            let was = if prefs::get().countdown == 0 { BarStage::Choosing } else { BarStage::Counting };
            self.stage.show(was).await;
        }
        cover();
        let sources =
            sources.await.unwrap_or(Sources { mic: None, computer: None, app: None, computer_missing: None });
        if let Some(why) = &sources.computer_missing {
            ui::toast::error("No computer audio", &format!("{why}, so its sound is not in this recording."));
        }
        self.change(|s| {
            s.has_mic = sources.mic.is_some();
            s.has_computer = sources.computer.is_some();
        });
        self.parts.borrow_mut().app = sources.app.map(|a| Arc::new(Mutex::new(a)));
        *self.sound.borrow_mut() = (sources.mic, sources.computer);
        let me = Rc::downgrade(&self);
        glib::timeout_add_local_once(ASKS_AFTER, move || {
            if let Some(s) = me.upgrade().filter(|s| s.parts.borrow().cast.is_none()) {
                s.stage.step_aside();
            }
        });
        let cast = if self.stop_asked.get() { None } else { portal::open(&self.monitor).await };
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
        // The stream shows this whole monitor. What Ubuntu says of its size is in real pixels on some screens at 200%.
        let stream_size = (f64::from(g.width()), f64::from(g.height()));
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
        self.fps.set(fps);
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
        let stage = self.stage.clone();
        glib::spawn_future_local(async move { stage.show(BarStage::Recording).await });
        self.inhibits.set(inhibit_logout());
        helper::set_recording(true);
        helper::click_rings(prefs::get().click_rings);
        self.clicks.replace(Clicks::follow(self.area()));
        self.show_keys(true);
        self.started_at.set(Instant::now());
        let weak = Rc::downgrade(self);
        let timer = glib::timeout_add_local(TICK, move || match weak.upgrade() {
            Some(s) => {
                s.tick();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        let weak = Rc::downgrade(self);
        let levels = glib::timeout_add_local(LEVELS_EVERY, move || match weak.upgrade() {
            Some(s) => {
                s.rows.hear(&s.state.borrow());
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        {
            let mut parts = self.parts.borrow_mut();
            (parts.timer, parts.levels) = (Some(timer), Some(levels));
        }
        self.tick();
    }

    fn event(self: &Rc<Self>, e: Event) {
        match e {
            Event::Started => self.started(),
            Event::MicLevel(l) => self.state.borrow_mut().level = l,
            Event::ComputerLevel(l) => self.state.borrow_mut().computer_level = l,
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
        self.rows.update(&self.state.borrow(), self.stage.bar.is_mini());
        self.stage.hush();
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
        // The strip of the webcam would be in the video.
        if let Some(b) = self.stage.bubble() {
            b.set_has_strip(paused);
        }
        if let Some(r) = &self.parts.borrow().recorder {
            r.set_paused(paused);
        }
        self.show_keys(!paused);
        if paused {
            self.paused_since.set(Some(Instant::now()));
        } else if let Some(since) = self.paused_since.take() {
            self.paused_total.set(self.paused_total.get() + since.elapsed().as_secs_f64());
        }
        self.tick();
    }

    /// What is recorded, in global logical pixels.
    fn area(&self) -> Rect {
        let g = ui::desk::frame(&self.monitor);
        self.rect.offset(g.x().into(), g.y().into())
    }

    /// GNOME draws them on the screen, so they are in the video.
    fn show_keys(&self, on: bool) {
        if self.options.keys == KeysChoice::Off {
            return;
        }
        if !on {
            watch::hide_keys();
        } else if watch::show_keys(&self.area()) == watch::KeysReach::Nothing {
            ui::toast::error("Your keys are not in this video", watch::keys_problem().unwrap_or("The Capio helper did not answer."));
        }
    }

    fn toggle_camera(self: &Rc<Self>) {
        if self.stage.bubble().is_some() {
            self.put_camera(None);
            prefs::set(|p| p.cam_on = false);
            return;
        }
        if self.opens_camera.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let camera = Camera::open().await;
            let Some(s) = weak.upgrade() else { return };
            s.opens_camera.set(false);
            if s.state.borrow().saving {
                return;
            }
            let Some(camera) = camera else {
                ui::toast::error("No camera", "Capio found no webcam to show.");
                return;
            };
            let g = s.monitor.geometry();
            let screen = Rect::new(0.0, 0.0, g.width().into(), g.height().into());
            s.put_camera(Some(Bubble::new(camera, s.rect, screen)));
            prefs::set(|p| p.cam_on = true);
        });
    }

    /// The webcam in the area and in its button, or none.
    fn put_camera(self: &Rc<Self>, bubble: Option<Bubble>) {
        if let Some(b) = &bubble {
            b.set_has_strip(self.state.borrow().paused);
            let weak = Rc::downgrade(self);
            b.on_close(move || {
                if let Some(s) = weak.upgrade() {
                    s.toggle_camera();
                }
            });
        }
        self.rows.show_camera(bubble.as_ref().map(Bubble::camera));
        self.stage.set_bubble(bubble);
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
        self.finish(None);
    }

    /// The bin: stop, and what was recorded goes to the Trash.
    fn discard(self: &Rc<Self>) {
        if self.state.borrow().saving {
            return;
        }
        self.discards.set(true);
        self.stop();
    }

    // ---- the end ----

    /// Stop, or the stream ended by itself (`early`). Either way what was written is saved.
    fn finish(self: &Rc<Self>, early: Option<String>) {
        if self.parts.borrow().recorder.is_none() || self.state.borrow().saving {
            return;
        }
        self.change(|s| s.saving = true);
        *self.early.borrow_mut() = early;
        self.stop_clock();
        self.tear_down(!self.discards.get());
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
            // The encoders drain, then mp4mux writes the index: either one moving means the finish is still on its way.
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
        self.finish(Some(text));
    }

    /// The file is finished: save it, or make the GIF.
    fn complete(self: &Rc<Self>) {
        let Some(recorder) = self.parts.borrow_mut().recorder.take() else { return };
        let length = recorder.length();
        let clicks = self.clicks.take().map(|c| c.on(recorder.clock())).unwrap_or_default();
        let zoom = length.and_then(|length| VideoZoom::new(&clicks, length, self.fps.get(), self.kind == CaptureKind::Gif));
        recorder.shut_down();
        drop(recorder);
        self.end_sources();
        let early = self.early.borrow_mut().take();
        if self.discards.get() {
            library::throw_away(&self.temp);
            self.close();
            return;
        }
        let Some(length) = length else {
            let _ = std::fs::remove_file(&self.temp);
            ui::toast::error(if early.is_some() { "Recording stopped" } else { "Recording failed" }, "Nothing was recorded. Try again.");
            self.close();
            return;
        };
        let me = self.clone();
        glib::spawn_future_local(async move {
            let temp = me.temp.clone();
            let tidied = gio::spawn_blocking(move || {
                // Without it the video plays all the same, a link of it only starts later.
                trimmer::tidy(&temp).unwrap_or_else(|e| eprintln!("capio: the index stays at the end: {e}"));
                trimmer::probe(&temp)
            });
            // By the clock it can be longer: GNOME sends no picture while nothing moves.
            let length = tidied.await.ok().flatten().map_or(length, |p| p.duration);
            me.trim(length, zoom, early);
        });
    }

    /// The film strip where the bar was: what to keep, or nothing at all.
    fn trim(self: &Rc<Self>, length: f64, zoom: Option<Rc<VideoZoom>>, early: Option<String>) {
        let what = if self.kind == CaptureKind::Gif { "The GIF stopped early" } else { "The recording stopped early" };
        let early = early.map(|why| (what.to_string(), format!("{why} What was recorded until then is saved.")));
        self.tear_down(false);
        helper::set_recording(false);
        if QUITTING.get() {
            self.save(length, early);
            return;
        }
        let (me, way) = (self.clone(), zoom.clone());
        trim_strip::show(&self.temp, length, &self.monitor, self.rect, zoom, move |kept| {
            let part = match kept {
                Kept::All => None,
                Kept::Part(range) => Some(range),
                Kept::Nothing => {
                    library::throw_away(&me.temp);
                    me.close();
                    return;
                }
            };
            glib::spawn_future_local(async move { me.keep(length, part, way, early).await });
        });
    }

    /// Zooms and cuts what stays, then saves it. What fails is left out, and told.
    async fn keep(self: Rc<Self>, mut length: f64, mut part: Option<TrimRange>, zoom: Option<Rc<VideoZoom>>, mut more: Option<(String, String)>) {
        let range = part.unwrap_or(TrimRange::whole(length));
        if let Some(zoom) = zoom.filter(|z| z.moves_in(range)) {
            ui::toast::working("Zooming to your clicks…");
            match zoom.write(self.temp.clone(), range).await {
                Ok(done) => (length, part) = (done.duration, None),
                Err(e) => {
                    eprintln!("capio: zoom failed: {e}");
                    more = Some(("The video has no zoom".into(), format!("{e} It is saved without it.")));
                }
            }
        }
        if let Some(range) = part {
            match trimmer::trim_later(self.temp.clone(), range).await {
                Ok(cut) => length = cut.duration,
                Err(e) => {
                    eprintln!("capio: trim failed: {e}");
                    more = Some(("The video could not be cut".into(), format!("{e} All of it is saved.")));
                }
            }
        }
        self.save(length, more);
    }

    /// `more`: title and text of a notice about what is saved. Not when nothing is: the reason stays on the screen then.
    fn save(self: &Rc<Self>, length: f64, more: Option<(String, String)>) {
        if self.kind == CaptureKind::Gif {
            self.save_gif(length, more);
            return;
        }
        if library::save_recording(&self.temp, CaptureKind::Screencast, length, self.pixel_size.get()).is_some() {
            more.iter().for_each(|(title, text)| tell_later(title, text));
        }
        self.close();
    }

    /// The recording turned into a GIF. When the GIF fails, the recording is kept as a screencast instead.
    fn save_gif(self: &Rc<Self>, length: f64, more: Option<(String, String)>) {
        ui::toast::working("Making your GIF…");
        let (video, gif) = (self.temp.clone(), self.temp.with_extension("gif"));
        let session = self.clone();
        glib::spawn_future_local(async move {
            let (v, g) = (video.clone(), gif.clone());
            let made = gio::spawn_blocking(move || gif::make(&v, &g)).await.unwrap_or_else(|_| Err("Could not write the GIF.".into()));
            match made {
                Ok(size) => {
                    // The video goes once the GIF has its place.
                    if library::save_recording(&gif, CaptureKind::Gif, length, size).is_some() {
                        let _ = std::fs::remove_file(&video);
                        more.iter().for_each(|(title, text)| tell_later(title, text));
                    }
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&gif);
                    eprintln!("capio: GIF failed: {e}");
                    let why = e.trim_end_matches('.');
                    if library::save_recording(&video, CaptureKind::Screencast, length, session.pixel_size.get()).is_some() {
                        tell_later("Could not make the GIF", &format!("{why}. The recording is saved as a video instead."));
                    }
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
        // Not deleted: the next start saves it, when it can be opened.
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

    /// Capio quits in the middle: nothing is left of it, not on the disk, not in the top bar, not in the sound of an app.
    fn quit(&self) {
        if !self.state.borrow().saving {
            self.discard_recorder();
        }
        drop(self.parts.borrow_mut().app.take());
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
        self.stage.look(self.state.borrow().paused);
        // About once a second: the size from disk and the time in the top bar.
        if n % 4 == 1 {
            let bytes = self.parts.borrow().recorder.as_ref().map(|r| r.bytes_written()).unwrap_or(0);
            self.change(|s| {
                s.elapsed = elapsed;
                s.bytes = bytes;
            });
            helper::recording_time(&duration_text(elapsed));
        } else {
            self.change(|s| s.elapsed = elapsed);
        }
        if n % FOLLOW_TICKS == 0 {
            if let Some(app) = self.parts.borrow().app.clone() {
                std::thread::spawn(move || app.lock().map(|mut a| a.follow()).unwrap_or(()));
            }
        }
    }

    fn actions(me: &Weak<Session>) -> Actions {
        let call = |f: fn(&Rc<Session>)| -> Rc<dyn Fn()> {
            let me = me.clone();
            Rc::new(move || {
                if let Some(s) = me.upgrade() {
                    f(&s);
                }
            })
        };
        Actions {
            mic: call(|s| s.toggle_mic()),
            computer: call(|s| s.toggle_computer()),
            camera: call(Session::toggle_camera),
            pause: call(|s| s.toggle_pause()),
            discard: call(Session::discard),
        }
    }

    fn stop_clock(&self) {
        let (timer, levels) = {
            let mut parts = self.parts.borrow_mut();
            (parts.timer.take(), parts.levels.take())
        };
        [timer, levels].into_iter().flatten().for_each(|id| id.remove());
    }

    fn tear_down(&self, keep_bar: bool) {
        helper::click_rings(false);
        self.show_keys(false);
        self.rows.show_camera(None);
        self.stage.end_picture();
        if !keep_bar {
            self.stage.close();
        }
    }

    fn close(&self) {
        self.stop_clock();
        self.tear_down(false);
        if self.shown.get() {
            helper::set_recording(false);
        }
        if let (Some(cookie), Some(app)) = (self.inhibits.take(), application()) {
            app.uninhibit(cookie);
        }
        CURRENT.with(|c| {
            let mine = c.borrow().as_ref().is_some_and(|s| std::ptr::eq(s.as_ref(), self));
            if mine {
                *c.borrow_mut() = None;
            }
        });
    }
}

fn application() -> Option<gtk::Application> {
    gio::Application::default().and_downcast()
}

/// "Capio is recording your screen" in the question GNOME puts up before it logs out or switches off.
fn inhibit_logout() -> Option<u32> {
    let cookie = application()?.inhibit(gtk::Window::NONE, gtk::ApplicationInhibitFlags::LOGOUT, Some("Capio is recording your screen"));
    (cookie != 0).then_some(cookie)
}

/// A notice after the saved one, for what the user must know about the saved file.
pub(crate) fn tell_later(title: &str, detail: &str) {
    let (title, detail) = (title.to_string(), detail.to_string());
    glib::timeout_add_local_once(Duration::from_secs(2), move || ui::toast::error(&title, &detail));
}
