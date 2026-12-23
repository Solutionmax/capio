//! Plays a video or a sound, as a GTK media stream that any picture can show. GTK has one of its own, but on Ubuntu 26.04
//! (GTK 4.22 with GStreamer 1.28) that one leaves four threads and four open files behind for every video, until Capio is
//! out of them, and it can crash when it goes away.
use crate::core::geometry::Rect;
use crate::ui::background;
use gst::prelude::*;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib, graphene};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Where the pictures go: as they are, in the colours GTK draws without a copy.
const PICTURES: &str = "videoconvert n-threads=2 ! video/x-raw,format=BGRx ! appsink name=pictures max-buffers=1 drop=true";

/// Nothing to see at the very end of a video: a look there shows its last picture.
const LAST_PICTURE: i64 = 50_000;

/// The newest picture that is not on the screen yet, and where in the video it belongs.
type Newest = Arc<Mutex<Option<gst::Sample>>>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Player {
        pub playing: RefCell<Option<Playing>>,
        pub picture: RefCell<Option<gdk::Texture>>,
        /// The place of that picture in the video, in microseconds.
        pub at: Cell<i64>,
        /// A seek is on its way; where to go after it.
        pub seeks: Cell<bool>,
        pub next: Cell<Option<i64>>,
        /// The part of the picture that is in view, 0 to 1. None: all of it.
        pub view: Cell<Option<Rect>>,
    }

    pub struct Playing {
        pub pipeline: gst::Element,
        pub volume: gst::Element,
        pub newest: Newest,
        pub _news: gst::bus::BusWatchGuard,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Player {
        const NAME: &'static str = "CapioPlayer";
        type Type = super::Player;
        type ParentType = gtk::MediaStream;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for Player {
        fn dispose(&self) {
            self.let_go();
        }
    }

    impl MediaStreamImpl for Player {
        fn play(&self) -> bool {
            // At its end a video starts again, unless it is on its way to another place.
            if self.obj().is_ended() && !self.seeks.get() {
                self.go_to(0);
            }
            self.set(gst::State::Playing)
        }

        fn pause(&self) {
            self.set(gst::State::Paused);
        }

        fn seek(&self, timestamp: i64) {
            self.go_to(timestamp);
        }

        // Not on the sound of Ubuntu itself: that remembers "muted" for the next thing Capio plays.
        fn update_audio(&self, muted: bool, volume: f64) {
            if let Some(p) = self.playing.borrow().as_ref() {
                p.volume.set_property("mute", muted);
                p.volume.set_property("volume", volume);
            }
        }
    }

    impl PaintableImpl for Player {
        fn intrinsic_width(&self) -> i32 {
            self.picture.borrow().as_ref().map_or(0, |t| t.width())
        }

        fn intrinsic_height(&self) -> i32 {
            self.picture.borrow().as_ref().map_or(0, |t| t.height())
        }

        fn intrinsic_aspect_ratio(&self) -> f64 {
            self.picture.borrow().as_ref().map_or(0.0, |t| f64::from(t.width()) / f64::from(t.height().max(1)))
        }

        fn current_image(&self) -> gdk::Paintable {
            self.picture.borrow().clone().map_or_else(|| gdk::Paintable::new_empty(0, 0), |t| t.upcast())
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            let picture = self.picture.borrow();
            let Some(t) = picture.as_ref() else { return };
            let Some(view) = self.view.get() else {
                t.snapshot(snapshot, width, height);
                return;
            };
            let Some(snapshot) = snapshot.downcast_ref::<gtk::Snapshot>() else { return };
            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, width as f32, height as f32));
            snapshot.save();
            let (w, h) = (width / view.w, height / view.h);
            snapshot.translate(&graphene::Point::new((-view.x * w) as f32, (-view.y * h) as f32));
            t.snapshot(snapshot, w, h);
            snapshot.restore();
            snapshot.pop();
        }
    }

    impl Player {
        fn set(&self, state: gst::State) -> bool {
            self.playing.borrow().as_ref().is_some_and(|p| p.pipeline.set_state(state).is_ok())
        }

        /// One at a time: dragging along a video asks for more places than a player can find.
        pub fn go_to(&self, timestamp: i64) {
            if self.seeks.get() {
                self.next.set(Some(timestamp));
                return;
            }
            let me = self.obj();
            let last = if me.duration() > 0 { me.duration() - LAST_PICTURE } else { i64::MAX };
            let at = gst::ClockTime::from_useconds(timestamp.min(last).max(0) as u64);
            let how = gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE;
            let goes = self.playing.borrow().as_ref().is_some_and(|p| p.pipeline.seek_simple(how, at).is_ok());
            self.seeks.set(goes);
            if !goes && me.is_seeking() {
                me.seek_failed();
            }
        }

        /// Not on the GTK thread: the sound can take a moment to close.
        pub fn let_go(&self) {
            self.seeks.set(false);
            self.next.set(None);
            if let Some(p) = self.playing.take() {
                background::spawn(move || p.pipeline.set_state(gst::State::Null).is_ok());
            }
        }
    }
}

glib::wrapper! {
    pub struct Player(ObjectSubclass<imp::Player>) @extends gtk::MediaStream, @implements gdk::Paintable;
}

impl Player {
    /// Paused at its first picture. A file that cannot be played says so in `error`.
    pub fn open(path: &Path) -> Player {
        let me: Player = glib::Object::new();
        match me.start(path) {
            Ok(playing) => {
                let pipeline = playing.pipeline.clone();
                me.imp().playing.replace(Some(playing));
                let _ = pipeline.set_state(gst::State::Paused);
            }
            Err(e) => me.set_error(e),
        }
        me
    }

    /// Shows this part of the picture, 0 to 1.
    pub fn look_at(&self, view: Rect) {
        let view = Some(view).filter(|v| *v != crate::core::zoom_path::WHOLE);
        if self.imp().view.replace(view) != view {
            self.invalidate_contents();
        }
    }

    /// Stops and lets go of the file. The last picture stays.
    pub fn close(&self) {
        self.pause();
        self.imp().let_go();
    }

    fn start(&self, path: &Path) -> Result<imp::Playing, glib::Error> {
        let pictures = gst::parse::bin_from_description(PICTURES, true)?;
        let missing = |what: &str| glib::Error::new(gst::CoreError::MissingPlugin, what);
        let make = |name: &str| gst::ElementFactory::make(name).build().map_err(|_| missing(name));
        let sink = pictures.by_name("pictures").and_downcast::<gst_app::AppSink>().ok_or_else(|| missing("appsink"))?;
        let (pipeline, volume) = (make("playbin")?, make("volume")?);
        pipeline.set_property("uri", gio::File::for_path(path).uri());
        pipeline.set_property("video-sink", &pictures);
        pipeline.set_property("audio-filter", &volume);
        let newest = self.show_pictures_of(&sink);
        let me = self.downgrade();
        let watch = pipeline.bus().ok_or_else(|| missing("bus"))?.add_watch_local(move |_, news| {
            if let Some(me) = me.upgrade() {
                me.heard(news);
            }
            glib::ControlFlow::Continue
        });
        let news = watch.map_err(|_| missing("bus"))?;
        Ok(imp::Playing { pipeline, volume, newest, _news: news })
    }

    /// The pictures come on a thread of GStreamer; only the newest is worth showing.
    fn show_pictures_of(&self, sink: &gst_app::AppSink) -> Newest {
        let newest = Newest::default();
        let (wake, woken) = async_channel::bounded::<()>(1);
        let put = {
            let newest = newest.clone();
            move |sample: Result<gst::Sample, glib::BoolError>| {
                let sample = sample.map_err(|_| gst::FlowError::Eos)?;
                newest.lock().unwrap_or_else(|e| e.into_inner()).replace(sample);
                let _ = wake.try_send(()); // full: it is about to look already
                Ok(gst::FlowSuccess::Ok)
            }
        };
        let first = put.clone();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_preroll(move |s| first(s.pull_preroll()))
                .new_sample(move |s| put(s.pull_sample()))
                .build(),
        );
        let me = self.downgrade();
        glib::spawn_future_local(async move {
            while woken.recv().await.is_ok() {
                let Some(me) = me.upgrade() else { break };
                me.show_newest();
            }
        });
        newest
    }

    fn show_newest(&self) {
        let sample = self.imp().playing.borrow().as_ref().and_then(|p| p.newest.lock().unwrap_or_else(|e| e.into_inner()).take());
        let Some((texture, at)) = sample.as_ref().and_then(picture_of) else { return };
        if let Some(at) = at {
            self.imp().at.set(at);
        }
        // On its way to another place the old one would push back a playhead that is being dragged.
        if self.is_prepared() && !self.is_seeking() {
            self.update(self.imp().at.get());
        }
        let size = |t: &gdk::Texture| (t.width(), t.height());
        let old = self.imp().picture.replace(Some(texture.clone()));
        if old.as_ref().map(size) != Some(size(&texture)) {
            self.invalidate_size();
        }
        self.invalidate_contents();
    }

    fn heard(&self, news: &gst::Message) {
        let imp = self.imp();
        match news.view() {
            gst::MessageView::AsyncDone(_) => {
                self.show_newest();
                if !self.is_prepared() {
                    self.know_the_file();
                }
                if !imp.seeks.replace(false) {
                    return;
                }
                if let Some(next) = imp.next.take() {
                    imp.go_to(next);
                } else if self.is_seeking() {
                    self.seek_success();
                    self.update(imp.at.get());
                    self.invalidate_contents();
                }
            }
            gst::MessageView::Eos(_) if self.is_loop() => imp.go_to(0),
            gst::MessageView::Eos(_) if self.is_prepared() && !self.is_ended() => self.stream_ended(),
            gst::MessageView::Error(e) => {
                eprintln!("capio: a video or sound does not play: {} ({})", e.error(), e.debug().unwrap_or_default());
                self.set_error(e.error());
            }
            // The device that kept the time is gone, headphones for example.
            gst::MessageView::ClockLost(_) if self.is_playing() => {
                if let Some(p) = imp.playing.borrow().as_ref() {
                    let _ = p.pipeline.set_state(gst::State::Paused);
                    let _ = p.pipeline.set_state(gst::State::Playing);
                }
            }
            _ => {}
        }
    }

    fn know_the_file(&self) {
        let Some(pipeline) = self.imp().playing.borrow().as_ref().map(|p| p.pipeline.clone()) else { return };
        let has = |what: &str| pipeline.property::<i32>(what) > 0;
        let duration = pipeline.query_duration::<gst::ClockTime>().map_or(0, |d| d.useconds() as i64);
        self.stream_prepared(has("n-audio"), has("n-video"), true, duration);
    }
}

/// A picture without a copy, and its place in the video in microseconds.
fn picture_of(sample: &gst::Sample) -> Option<(gdk::Texture, Option<i64>)> {
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let buffer = sample.buffer_owned()?;
    let at = sample.segment().and_then(|s| s.downcast_ref::<gst::ClockTime>()).and_then(|s| s.to_stream_time(buffer.pts()));
    let bytes = glib::Bytes::from_owned(buffer.into_mapped_buffer_readable().ok()?);
    let (w, h, stride) = (info.width() as i32, info.height() as i32, info.stride()[0] as usize);
    let texture = gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::B8g8r8x8, &bytes, stride);
    Some((texture.upcast(), at.map(|t| t.useconds() as i64)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(what: &str, limit: Duration, done: impl Fn() -> bool) {
        let (main, start) = (glib::MainContext::default(), Instant::now());
        while !done() {
            assert!(start.elapsed() < limit, "{what}: not after {limit:?}");
            main.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn pause(ms: u64) {
        let start = Instant::now();
        wait("pause", Duration::from_secs(60), || start.elapsed() >= Duration::from_millis(ms));
    }

    fn count(of: &str) -> usize {
        std::fs::read_dir(format!("/proc/self/{of}")).map_or(0, |d| d.count())
    }

    #[test]
    #[ignore = "needs a screen, ffmpeg and GStreamer's plugins: run the test program on Ubuntu"]
    fn a_video_plays_seeks_ends_and_leaves_nothing_behind() {
        gtk::init().expect("a screen");
        gst::init().expect("GStreamer");
        let file = std::env::temp_dir().join(format!("capio-player-{}.mp4", std::process::id()));
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=2", "-f", "lavfi", "-i", "sine=d=2", "-pix_fmt", "yuv420p", "-shortest"])
            .arg(&file)
            .status();
        assert!(made.is_ok_and(|s| s.success()));
        let long = Duration::from_secs(10);
        let near = |p: &Player, t: i64| (p.timestamp() - t).abs() < 60_000;

        let p = Player::open(&file);
        wait("prepared", long, || p.is_prepared());
        assert!(p.error().is_none() && p.has_audio() && p.has_video());
        assert_eq!((p.intrinsic_width(), p.intrinsic_height()), (640, 360));
        assert!((1_900_000..2_200_000).contains(&p.duration()), "{}", p.duration());
        // Many places at once: it ends at the last one.
        for t in [100_000, 1_500_000, 300_000, 1_200_000, 700_000] {
            p.seek(t);
        }
        wait("sought", long, || !p.is_seeking());
        assert!(near(&p, 700_000), "{}", p.timestamp());
        // The very end shows the last picture.
        p.seek(p.duration());
        wait("sought the end", long, || !p.is_seeking());
        assert!(p.timestamp() > 1_800_000, "{}", p.timestamp());
        p.seek(1_500_000);
        p.set_muted(true);
        p.play();
        wait("ended", long, || p.is_ended());
        assert!(!p.is_playing());
        p.play();
        wait("plays again", long, || p.is_playing() && p.timestamp() > 0 && p.timestamp() < 900_000);
        p.set_loop(true);
        p.seek(1_800_000);
        wait("goes round", long, || !p.is_seeking() && p.timestamp() < 500_000);
        assert!(p.is_playing());
        p.close();
        assert!(!p.is_playing() && p.intrinsic_width() == 640);
        drop(p);
        pause(1500);

        let before = (count("task"), count("fd"));
        for i in 0..60 {
            let p = Player::open(&file);
            p.set_loop(i % 2 == 0);
            p.play();
            pause([0, 5, 30, 120, 250][i % 5]);
            if i % 3 == 0 {
                p.seek(1_000_000);
            }
            if i % 4 != 0 {
                p.close();
            }
        }
        pause(3000);
        let after = (count("task"), count("fd"));
        println!("threads and files: {before:?} before, {after:?} after");
        assert!(after.0 <= before.0 + 4 && after.1 <= before.1 + 6, "{before:?} {after:?}");

        let p = Player::open(Path::new("/nothing/here.mp4"));
        wait("an error", long, || p.error().is_some());
        let _ = std::fs::remove_file(file);
    }
}
