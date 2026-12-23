//! Mirrors Capio/PageCapture.swift: full page. Scrolls what is under the area and puts the parts together with
//! `Stitcher`. The helper turns the wheel and takes the pictures; without it Wayland lets no app do either.
use super::frozen;
use super::page_view::{PageView, Wish};
use crate::core::geometry::Rect;
use crate::core::stitcher::{self, Step, Stitcher};
use crate::library::{self, SourceApp};
use crate::{helper, ui};
use gtk::{gdk, gio, glib};
use image::RgbaImage;
use std::cell::Cell;
use std::os::unix::fs::DirBuilderExt;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// After this many steps with nothing to see the page is taken to have ended before them.
const MOST_EMPTY: u32 = 12;
const MOST_TRIES: u32 = 4;
/// The first steps find out how far this app goes for one point of the wheel (Firefox 14 points, GTK 2.5): small ones,
/// so they overlap for sure.
const FIRST_STEPS: [f64; 3] = [8.0, 24.0, 72.0];
/// The window loses the keyboard to Capio: the ring around a text field and the caret in it go away first, else a bar with
/// one looks different in the parts that follow.
const SETTLE: Duration = Duration::from_millis(300);
/// Looks again this long after the last picture, and stops waiting for a page that never stands still.
const LOOK_AGAIN: Duration = Duration::from_millis(35);
const MOST_STILL: Duration = Duration::from_millis(450);
/// A page that did not move may be late, or at its end: it gets this long before Capio takes it for the end.
const LATE: Duration = Duration::from_millis(1200);
const MOST_MOVING: Duration = Duration::from_millis(2000);

pub struct Request {
    pub monitor: gdk::Monitor,
    /// The monitor and what is captured, in global logical pixels.
    pub frame: Rect,
    pub area: Rect,
    pub app: Option<SourceApp>,
}

thread_local! {
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// Capio quits: what there is of the page is saved.
    static STOPS: Cell<bool> = const { Cell::new(false) };
}

pub fn is_running() -> bool {
    RUNNING.with(Cell::get)
}

pub fn finish_for_quit() {
    STOPS.with(|s| s.set(true));
}

/// One full page capture. The overlay is already gone. `done` always comes, once, with how it went.
pub fn start(request: Request, done: impl FnOnce(Vec<String>) + 'static) {
    if RUNNING.with(|r| r.replace(true)) {
        return done(vec!["already running".into()]);
    }
    glib::spawn_future_local(async move {
        let steps = PageRun::new(request).go().await;
        RUNNING.with(|r| r.set(false));
        done(steps);
    });
}

struct PageRun {
    /// The monitor, and the area on all of them together.
    screen: Rect,
    area: Rect,
    app: Option<SourceApp>,
    view: Rc<PageView>,
    stitcher: Arc<Mutex<Stitcher>>,
    /// Pixels per logical point, known from the first picture.
    scale: f64,
    /// How many points the page goes for one point of the wheel: every toolkit has its own idea of that. Measured.
    pace: Option<f64>,
    /// The page is this many points further down than it was at the start, as far as the pictures tell.
    offset: f64,
    /// Scrolled through an empty part since then, or against the end of the page: that looks the same.
    unsure: f64,
    /// Scrolled since the last part that is in the picture.
    pending: f64,
    first: Option<Arc<RgbaImage>>,
    steps: Vec<String>,
}

type Picture = Arc<RgbaImage>;

impl PageRun {
    fn new(r: Request) -> PageRun {
        let a = r.area.intersection(&r.frame);
        let area = Rect::new(a.x.round(), a.y.round(), a.w.round(), a.h.round());
        let margin = 0; // set once the scale is known
        PageRun {
            view: PageView::new(&r.monitor, area.offset(-r.frame.x, -r.frame.y), r.frame.size()),
            screen: r.frame,
            area,
            app: r.app,
            stitcher: Arc::new(Mutex::new(Stitcher::new(stitcher::MAX_HEIGHT, margin))),
            scale: 1.0,
            pace: None,
            offset: 0.0,
            unsure: 0.0,
            pending: 0.0,
            first: None,
            steps: Vec::new(),
        }
    }

    async fn go(mut self) -> Vec<String> {
        self.view.show();
        let problem = self.scrolling().await.err();
        if let Some(e) = &problem {
            eprintln!("capio: full page failed: {e}");
        }
        self.end(problem).await;
        self.steps
    }

    fn goes_on(&self) -> bool {
        self.view.wish() == Wish::None && !STOPS.with(Cell::get)
    }

    /// Half an area at a time, so every part overlaps the one before it.
    async fn scrolling(&mut self) -> Result<(), String> {
        glib::timeout_future(SETTLE).await;
        let image = self.quiet(None).await?;
        self.scale = f64::from(image.width()) / self.area.w;
        let margin = ((30.0 * self.scale) as usize).min(image.height() as usize / 8);
        self.stitcher = Arc::new(Mutex::new(Stitcher::new(stitcher::MAX_HEIGHT, margin)));
        self.add(&image).await?;
        self.first = Some(image.clone());
        let (mut before, mut still, mut empty, mut tries) = (image, 0usize, 0, 0);
        while self.goes_on() {
            if tries == 0 {
                // After a step that did nothing only a little: when the page was late, both together have to stay in sight.
                let part = if still == 0 { 2.0 } else { 8.0 };
                let first = FIRST_STEPS[still.min(FIRST_STEPS.len() - 1)];
                self.scroll(if self.pace.is_some() { (self.area.h / part).max(20.0).floor() } else { first }).await?;
            }
            let image = self.quiet(Some((&before, if still == 0 && self.pace.is_some() { MOST_STILL } else { LATE }))).await?;
            if !self.goes_on() {
                return Ok(());
            }
            let step = self.add(&image).await?;
            before = image;
            self.steps.push(format!("{step:?} after {:.0}", self.pending));
            still = if step == Step::Still { still + 1 } else { 0 };
            empty = if step == Step::Empty { empty + 1 } else { 0 };
            match step {
                Step::First => {}
                Step::Full => return Ok(()),
                Step::Added(px) => {
                    let went = px as f64 / self.scale; // with the empty part before it
                    self.learn(went);
                    self.offset += went;
                    (self.unsure, self.pending, tries) = (0.0, 0.0, 0);
                }
                Step::Empty => {
                    self.unsure += self.pending;
                    self.pending = 0.0;
                    if empty >= MOST_EMPTY {
                        return Ok(());
                    }
                }
                // The end: those did nothing.
                Step::Still if still >= if self.pace.is_some() { 2 } else { FIRST_STEPS.len() } => {
                    self.pending = 0.0;
                    return Ok(());
                }
                Step::Still => {
                    tries = 0;
                    // A page that loads more when you come to its end gets a moment for it.
                    glib::timeout_future(Duration::from_millis(350)).await;
                }
                Step::Lost => {
                    tries += 1;
                    if tries > MOST_TRIES {
                        self.view.set_note("The page changed");
                        return Ok(());
                    }
                    self.scroll(-(self.pending / 2.0).round()).await?;
                }
            }
        }
        Ok(())
    }

    /// The first step that shows in the pictures tells what one point of the wheel does here. Part of it may have got
    /// lost while the app was busy: a later step that goes further corrects it.
    fn learn(&mut self, went: f64) {
        if self.pending < 1.0 || self.unsure > 0.0 {
            return;
        }
        let ratio = went / self.pending;
        if self.pace.is_none() || ratio > 1.1 {
            let pace = (self.pace.unwrap_or(1.0) * ratio).clamp(0.05, 50.0);
            self.pace = Some(pace);
            self.steps.push(format!("pace {pace:.2}"));
        }
    }

    /// `points` of the page, up when negative.
    async fn scroll(&mut self, points: f64) -> Result<(), String> {
        let wheel = points / self.pace.unwrap_or(1.0);
        let (x, y) = (self.area.mid_x() as i32, self.area.mid_y() as i32);
        if !helper::scroll_at(x, y, wheel).await {
            return Err("The Capio helper in the top bar could not scroll the page.".into());
        }
        self.pending += points;
        Ok(())
    }

    /// Measuring takes a moment on a large screen: not on the main thread.
    async fn add(&self, image: &Picture) -> Result<Step, String> {
        let (stitcher, image) = (self.stitcher.clone(), image.clone());
        let expected = (self.pending * self.scale).round().max(0.0) as usize;
        let exact = self.pace.is_some();
        let (step, small, parts) = gio::spawn_blocking(move || {
            let mut s = stitcher.lock().map_err(|_| "The picture could not be put together.")?;
            let step = s.add(&image, (expected > 0).then_some(expected), exact);
            let grew = matches!(step, Step::First | Step::Added(_) | Step::Full);
            Ok::<_, &str>((step, grew.then(|| s.preview(PageView::PREVIEW_WIDTH)).flatten(), s.parts()))
        })
        .await
        .map_err(|_| "Measuring the page failed.")??;
        if let Some(small) = small {
            self.view.grow(&small, parts);
        }
        Ok(step)
    }

    // MARK: looking

    /// The area as it is now, without anything of Capio in it.
    async fn grab(&self) -> Result<Picture, String> {
        let folder = glib::user_runtime_dir().join("capio");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder).map_err(|e| e.to_string())?;
        let path = folder.join(format!("page-{}.png", uuid::Uuid::new_v4().simple()));
        let taken = helper::screenshot_area(&path, &self.area).await;
        let image = if taken { frozen::load(path.clone()).await } else { Err("The helper took no picture.".into()) };
        let _ = std::fs::remove_file(&path);
        image.map(Arc::new)
    }

    /// The first picture in which nothing moves any more. After scrolling, `after` is what was there before: as long as
    /// it still is, the page may have to start moving, for so long. A video in the page never stands still, so the waiting ends.
    async fn quiet(&self, after: Option<(&Picture, Duration)>) -> Result<Picture, String> {
        let start = Instant::now();
        let mut last = self.grab().await?;
        loop {
            glib::timeout_future(LOOK_AGAIN).await;
            let next = self.grab().await?;
            let (was, now, old) = (last, next.clone(), after.map(|(old, _)| old.clone()));
            let (is_quiet, is_same) = gio::spawn_blocking(move || {
                let quiet = stitcher::is_quiet(&was, &now);
                (quiet, quiet && old.is_some_and(|o| stitcher::is_quiet(&o, &now)))
            })
            .await
            .map_err(|_| "Comparing the pictures failed.")?;
            let waited = start.elapsed();
            if (is_quiet && (!is_same || after.is_none_or(|(_, late)| waited > late))) || waited > MOST_MOVING {
                return Ok(next);
            }
            last = next;
        }
    }

    // MARK: the end

    async fn end(&mut self, problem: Option<String>) {
        let cancelled = self.view.wish() == Wish::Cancel;
        self.view.hide();
        let empty = Stitcher::new(0, 0);
        let whole = self.stitcher.lock().map(|mut s| std::mem::replace(&mut *s, empty)).ok();
        let picture = if cancelled { None } else { whole.and_then(Stitcher::into_picture) };
        match picture {
            Some(p) => {
                self.steps.push(format!("picture {} x {}", p.width(), p.height()));
                let place = self.view.strip_place().offset(self.screen.x, self.screen.y);
                let turn = crate::clips::turn();
                match super::taking::covered(p, self.scale).await {
                    Ok((p, is_read)) => {
                        super::flight::launch(&p, place, 12.0, || {});
                        let save = library::Save { card: true, is_read, turn };
                        library::save_and(p, self.scale, self.app.take(), save, |_, _| {});
                        if let Some(why) = problem {
                            crate::record::tell_later("The page is not complete", &format!("{why} What was captured until then is saved."));
                        }
                    }
                    Err(e) => ui::toast::error("Could not take the full page", &e.to_string()),
                }
            }
            None if cancelled => {}
            None => ui::toast::show_error(
                "Could not take the full page",
                &problem.unwrap_or_else(|| "The picture could not be made.".into()),
            ),
        }
        if let Err(e) = self.put_back().await {
            eprintln!("capio: the page could not go back to where it was: {e}");
        }
    }

    /// The page goes back to where it was: up by what is sure, then in steps until it shows what it showed at the start.
    async fn put_back(&mut self) -> Result<(), String> {
        let Some(first) = self.first.clone().filter(|_| self.offset + self.unsure + self.pending > 0.0) else { return Ok(()) };
        let step = (self.area.h / 2.0).floor();
        let mut left = ((self.unsure + self.pending) / step) as i32 + 3;
        self.scroll(-self.offset).await?;
        while left > 0 {
            left -= 1;
            let (a, now) = (first.clone(), self.quiet(None).await?);
            let off = gio::spawn_blocking(move || stitcher::distance(&a, &now)).await.ok().flatten();
            match off {
                Some(0) => return Ok(()),
                Some(px) => self.scroll(-(px as f64) / self.scale).await?,
                None => self.scroll(-step).await?,
            }
        }
        Ok(())
    }
}
