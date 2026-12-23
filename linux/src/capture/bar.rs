//! Mirrors Capio/Bar.swift and BarView.swift: one bar from choosing, through the countdown, to recording. What is in it
//! follows from the stage and the kind; `Groups` moves it.
use super::Mode;
use super::draw_model::DrawModel;
use super::glass::{self, Glyph, PickRow, melt};
use super::groups::{BESIDE, Content, Groups, LEFT, MIDDLE, RIGHT};
use super::icons::Icon;
use super::ready_bar::{Line, open_menu};
use super::tools::{self, ToolsRow, show_picked};
use crate::core::geometry::Rect;
use crate::core::recording_choices::countdown::CHOICES;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CSS: &str = r#"
.capio-bar { font-family: Inter, "Adwaita Sans", Cantarell, Ubuntu, sans-serif; color: @hud_ink; }
.capio-bar button.capio-btn.kind { padding: 0 11px; }
.capio-bar .capio-pod button.capio-btn.picked, .capio-bar .capio-pod button.capio-btn.picked:hover { background: none; }
.capio-bar button.capio-btn .key { opacity: 0.6; font-size: 12px; font-weight: 500; }
.capio-bar .saving { font-size: 14px; font-weight: 600; padding: 0 10px; }
"#;

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Capture, Mode::FullPage, Mode::Text, Mode::Screencast, Mode::Gif];

    pub fn title(self) -> &'static str {
        match self {
            Mode::Capture => "Screenshot",
            Mode::FullPage => "Full page",
            Mode::Text => "Text",
            Mode::Screencast => "Video",
            Mode::Gif => "GIF",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Mode::Capture => "A picture of this area",
            Mode::FullPage => "Scrolls the page and takes all of it as one picture",
            Mode::Text => "Copies the words in this area, or what a QR code says",
            Mode::Screencast => "Record this area with sound and webcam",
            Mode::Gif => "Record this area as a short GIF without sound",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Mode::Capture => Icon::Camera,
            Mode::FullPage => Icon::Page,
            Mode::Text => Icon::Words,
            Mode::Screencast => Icon::Video,
            Mode::Gif => Icon::Gif,
        }
    }

    /// Made over time, from the live screen.
    pub fn is_recorded(self) -> bool {
        matches!(self, Mode::Screencast | Mode::Gif)
    }

    /// The one next to it, round and round.
    pub fn next(self, step: isize) -> Mode {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0) as isize;
        Self::ALL[(i + step).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Choosing,
    Counting,
    Recording,
    Saving,
}

/// A group of buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Tools,
    Sources,
    Kinds,
    Timer,
    Take,
    Record,
    Counting,
    Time,
    Controls,
    Stop,
    Saving,
}

/// On a screen that is not as wide as this only the picked kind says its name.
const NARROW: f64 = 1200.0;

/// What is left, in the middle, beside the big button and right. `mini`: recording with the pointer far away, only the time
/// stays.
fn parts(stage: Stage, mode: Mode, mini: bool) -> [Option<Part>; 4] {
    match (stage, mode) {
        (Stage::Choosing, Mode::Capture) => [Some(Part::Tools), Some(Part::Kinds), Some(Part::Timer), Some(Part::Take)],
        (Stage::Choosing, Mode::FullPage | Mode::Text) => [None, Some(Part::Kinds), None, Some(Part::Take)],
        (Stage::Choosing, _) => [Some(Part::Sources), Some(Part::Kinds), None, Some(Part::Record)],
        (Stage::Counting, _) => [Some(Part::Counting), None, None, None],
        (Stage::Recording, _) if mini => [Some(Part::Time), None, None, None],
        (Stage::Recording, _) => [Some(Part::Time), Some(Part::Controls), None, Some(Part::Stop)],
        (Stage::Saving, _) => [Some(Part::Saving), None, None, None],
    }
}

/// The time after this one, for W: 3, 5, 10 and none again.
fn next_timer(now: u32) -> u32 {
    let i = CHOICES.iter().position(|c| *c == now).unwrap_or(0);
    CHOICES[(i + 1) % CHOICES.len()]
}

/// What the bar asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Kind(Mode),
    /// The big button, and "Start now".
    Go,
    /// Cancel of the countdown.
    Back,
    /// The timer button: its menu.
    Timer,
    /// Seconds before a screenshot is taken.
    Wait(u32),
}

pub type OnPress = Rc<dyn Fn(Press)>;

pub struct Bar {
    pub widget: Groups,
    stage: Cell<Stage>,
    mode: Cell<Mode>,
    mini: Cell<bool>,
    shown: Cell<bool>,
    tools: Option<ToolsRow>,
    kinds: Kinds,
    clock: gtk::Button,
    /// Seconds before a screenshot is taken. Not remembered: the next one is taken at once again.
    timer: Cell<u32>,
    /// The sources of a video or GIF that is being set up.
    sources: RefCell<Option<(&'static str, gtk::Widget)>>,
    /// The time and the controls of a recording.
    recording: RefCell<Option<(gtk::Widget, gtk::Widget)>>,
    on_press: OnPress,
}

impl Bar {
    pub fn new(mode: Mode, model: Option<&Rc<DrawModel>>, on_press: OnPress) -> Bar {
        load();
        let bar = Bar {
            widget: Groups::new(),
            stage: Cell::new(Stage::Choosing),
            mode: Cell::new(mode),
            mini: Cell::new(false),
            shown: Cell::new(false),
            tools: model.map(tools::row),
            kinds: Kinds::new(&on_press),
            clock: clock(&on_press),
            timer: Cell::new(0),
            sources: RefCell::new(None),
            recording: RefCell::new(None),
            on_press,
        };
        bar.kinds.show(mode);
        bar
    }

    /// The colour in the tools, where the colour panel belongs.
    pub fn dot(&self) -> Option<&gtk::Button> {
        self.tools.as_ref().map(|t| &t.dot)
    }

    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    /// With this selection on a screen of `bounds`, or along with it.
    pub fn show(&self, selection: Rect, bounds: Rect) {
        self.kinds.set_narrow(bounds.w < NARROW);
        self.widget.go_with(selection, bounds);
        self.appear();
    }

    /// In the middle of its window.
    pub fn appear(&self) {
        if !self.shown.replace(true) {
            self.refresh();
        }
    }

    pub fn hide(&self) {
        if self.shown.replace(false) {
            self.widget.show(Vec::new());
        }
    }

    pub fn set_mode(&self, mode: Mode) {
        if self.mode.replace(mode) != mode {
            self.kinds.show(mode);
            self.refresh();
        }
    }

    pub fn timer(&self) -> u32 {
        self.timer.get()
    }

    pub fn next_timer(&self) -> u32 {
        next_timer(self.timer.get())
    }

    pub fn set_timer(&self, seconds: u32) {
        if self.timer.replace(seconds) == seconds {
            return;
        }
        let says = if seconds == 0 { "Timer, off".to_string() } else { format!("Timer, {seconds} seconds") };
        self.clock.update_property(&[gtk::accessible::Property::Label(&says)]);
        if seconds > 0 { self.clock.add_css_class("soft-on") } else { self.clock.remove_css_class("soft-on") }
        self.refresh();
    }

    pub fn open_timer(&self) {
        let line = |s: u32| {
            let press = self.on_press.clone();
            let title = if s == 0 { "No timer".to_string() } else { format!("{s} seconds") };
            Line::new(title, s == self.timer.get(), move || press(Press::Wait(s)))
        };
        open_menu(&self.clock, CHOICES.into_iter().map(line).collect());
    }

    pub fn set_stage(&self, stage: Stage) {
        self.mini.set(false);
        if self.stage.replace(stage) != stage {
            self.refresh();
        }
    }

    pub fn set_mini(&self, on: bool) {
        if self.mini.replace(on) != on {
            self.refresh();
        }
    }

    pub fn is_mini(&self) -> bool {
        self.mini.get()
    }

    /// `key` is another one for every kind of recording that is set up.
    pub fn set_sources(&self, key: &'static str, widget: Option<gtk::Widget>) {
        *self.sources.borrow_mut() = widget.map(|w| (key, w));
        self.refresh();
    }

    pub fn set_recording(&self, time: &gtk::Box, controls: &gtk::Box) {
        *self.recording.borrow_mut() = Some((time.clone().upcast(), controls.clone().upcast()));
        self.refresh();
    }

    fn refresh(&self) {
        if !self.shown.get() {
            return;
        }
        let all = parts(self.stage.get(), self.mode.get(), self.mini.get());
        let contents = all.into_iter().zip([LEFT, MIDDLE, BESIDE, RIGHT]).filter_map(|(part, place)| Some((place, self.content(part?)?)));
        self.widget.show(contents.collect());
    }

    fn content(&self, part: Part) -> Option<Content> {
        let glass = |key, widget| Some(Content { key, widget, is_glass: true });
        let button = |key, widget: gtk::Button| Some(Content { key, widget: widget.upcast(), is_glass: false });
        match part {
            Part::Tools => glass("tools", self.tools.as_ref()?.widget.clone().upcast()),
            Part::Sources => {
                let (key, widget) = self.sources.borrow().clone()?;
                glass(key, widget)
            }
            Part::Kinds => glass("kinds", self.kinds.row.widget.clone().upcast()),
            Part::Timer => glass("timer", self.clock.clone().upcast()),
            Part::Take if self.mode.get() == Mode::Text => button("copy", self.go("Copy", true, "Copy it  Return")),
            Part::Take => {
                let wait = if self.mode.get() == Mode::Capture { self.timer.get() } else { 0 };
                let key = match wait {
                    0 => "take",
                    3 => "take-3",
                    5 => "take-5",
                    _ => "take-10",
                };
                let title = if wait > 0 { format!("Take in {wait}") } else { "Take".into() };
                button(key, self.go(&title, true, "Take it  Return"))
            }
            Part::Record => button("record", red(self.go("Record", true, "Record  Return"))),
            Part::Counting => glass("counting", self.counting().upcast()),
            Part::Time => glass("time", self.recording.borrow().as_ref()?.0.clone()),
            Part::Controls => glass("controls", self.recording.borrow().as_ref()?.1.clone()),
            Part::Stop => button("stop", red(self.go("Stop", false, "Stop and save"))),
            Part::Saving => glass("saving", saving().upcast()),
        }
    }

    /// The one big button.
    fn go(&self, title: &str, has_key: bool, tip: &str) -> gtk::Button {
        let b = gtk::Button::new();
        b.add_css_class("capio-go");
        b.add_css_class("tall");
        b.set_child(Some(&words(title, has_key.then(return_key))));
        b.set_focus_on_click(false);
        glass::tip(&b, tip);
        let press = self.on_press.clone();
        b.connect_clicked(move |_| press(Press::Go));
        b
    }

    fn counting(&self) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        let esc = gtk::Label::new(Some("Esc"));
        esc.add_css_class("key");
        let (now, now_tip, back_tip) = if self.mode.get().is_recorded() {
            ("Start now", "Start without waiting  Return", "Back to setting up  Esc")
        } else {
            ("Take now", "Take it without waiting  Return", "Back to the selection  Esc")
        };
        let all = [
            (words("Cancel", Some(esc.upcast())), back_tip, Press::Back),
            (words(now, Some(return_key())), now_tip, Press::Go),
        ];
        for (i, (child, tip, what)) in all.into_iter().enumerate() {
            let b = glass::button(&child, tip);
            b.add_css_class("text");
            melt(&b, i);
            let press = self.on_press.clone();
            b.connect_clicked(move |_| press(what));
            row.append(&b);
        }
        row
    }
}

fn load() {
    thread_local! {
        static LOADED: Cell<bool> = const { Cell::new(false) };
    }
    glass::load();
    if !LOADED.with(|l| l.replace(true)) {
        crate::ui::style::add(CSS);
    }
}

fn red(b: gtk::Button) -> gtk::Button {
    b.add_css_class("record");
    b
}

/// A word with the key that does the same.
fn words(title: &str, key: Option<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::Center);
    row.append(&gtk::Label::new(Some(title)));
    if let Some(key) = key {
        row.append(&key);
    }
    row
}

fn return_key() -> gtk::Widget {
    let glyph = Glyph::new(Icon::Return, 16.0).area;
    glyph.add_css_class("key");
    glyph.upcast()
}

fn saving() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    row.add_css_class("saving");
    row.set_size_request(-1, 40);
    let spinner = gtk::Spinner::new();
    spinner.start();
    row.append(&spinner);
    row.append(&gtk::Label::new(Some("Saving")));
    melt(&row, 0);
    row
}

/// The timer of a screenshot.
fn clock(on_press: &OnPress) -> gtk::Button {
    let b = glass::button(&Glyph::new(Icon::Timer, 20.0).area, "Timer  W");
    let press = on_press.clone();
    b.connect_clicked(move |_| press(Press::Timer));
    b
}

/// Screenshot, Full page, Text, Video, GIF.
struct Kinds {
    row: PickRow,
    buttons: Vec<(Mode, gtk::Button, gtk::Label)>,
    is_narrow: Cell<bool>,
    picked: Cell<Mode>,
}

impl Kinds {
    fn new(on_press: &OnPress) -> Kinds {
        let row = PickRow::new(3, "patch-light");
        let button = |(i, mode): (usize, Mode)| {
            let child = gtk::Box::new(gtk::Orientation::Horizontal, 7);
            child.append(&Glyph::new(mode.icon(), 20.0).area);
            let title = gtk::Label::new(Some(mode.title()));
            child.append(&title);
            let b = glass::button(&child, mode.tip());
            b.update_property(&[gtk::accessible::Property::Label(mode.title())]);
            b.add_css_class("kind");
            melt(&b, i);
            let press = on_press.clone();
            b.connect_clicked(move |_| press(Press::Kind(mode)));
            row.append(&b);
            (mode, b, title)
        };
        let buttons = Mode::ALL.into_iter().enumerate().map(button).collect();
        Kinds { row, buttons, is_narrow: Cell::new(false), picked: Cell::new(Mode::Capture) }
    }

    fn set_narrow(&self, on: bool) {
        if self.is_narrow.replace(on) != on {
            self.show(self.picked.get());
        }
    }

    fn show(&self, mode: Mode) {
        self.picked.set(mode);
        for (m, b, title) in &self.buttons {
            title.set_visible(!self.is_narrow.get() || *m == mode);
            show_picked(b, *m == mode);
            if *m == mode {
                self.row.pick(Some(b.upcast_ref()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_follow_the_kind_and_the_stage() {
        assert_eq!(parts(Stage::Choosing, Mode::Capture, false)[0], Some(Part::Tools));
        assert_eq!(parts(Stage::Choosing, Mode::Capture, false)[2], Some(Part::Timer));
        for mode in [Mode::FullPage, Mode::Text] {
            assert_eq!(parts(Stage::Choosing, mode, false), [None, Some(Part::Kinds), None, Some(Part::Take)]);
        }
        assert_eq!(parts(Stage::Choosing, Mode::Gif, false), [Some(Part::Sources), Some(Part::Kinds), None, Some(Part::Record)]);
        assert_eq!(parts(Stage::Recording, Mode::Gif, true), [Some(Part::Time), None, None, None]);
        assert_eq!(parts(Stage::Recording, Mode::Screencast, false)[3], Some(Part::Stop));
    }

    #[test]
    fn the_kinds_and_the_timer_go_round() {
        assert_eq!(Mode::Gif.next(1), Mode::Capture);
        assert_eq!(Mode::Capture.next(-1), Mode::Gif);
        assert_eq!((Mode::Capture.next(1), Mode::FullPage.next(1)), (Mode::FullPage, Mode::Text));
        assert_eq!([0, 3, 5, 10].map(next_timer), [3, 5, 10, 0]);
    }
}
