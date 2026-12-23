//! The groups of glass under a large capture (LookPods in Capio/LookView.swift): the drawing tools or the player, what
//! can be done with it, and the big button. Or the question what to do with marks that are not saved.
use crate::capture::draw_model::DrawModel;
use crate::capture::glass::{Glyph as Sign, Look as Pose, Moved, animate};
use crate::capture::{icons, tools};
use crate::core::history::{CaptureKind, naming};
use crate::core::spring::Spring;
use crate::ui::background_panel::Background;
use crate::ui::guide::parts;
use crate::ui::paint::{Glyph, Painted};
use crate::ui::pane_parts::{round, say, tick};
use crate::ui::style;
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const CSS: &str = "
.look-ask { font-size: 14.5px; font-weight: 600; margin: 0 12px; }
.look-time { font-size: 13px; font-weight: 600; margin: 0 10px; color: @hud_mute; }
.look-track { border-radius: 8px; }
.look-track:focus-visible { outline: 2px solid @accent_lit; outline-offset: -8px; }
.capio-hud button.capio-ok { color: @hud_ok; }
";
/// The picture has left its card by then.
const AFTER: Duration = Duration::from_millis(120);
const TRACK: f64 = 300.0;
/// Between the panel of the background and the buttons.
pub const PANEL_GAP: i32 = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Background,
    Copy,
    Trim,
    Delete,
    Done,
    Discard,
    Keep,
    Toggle,
    /// To this share of the video.
    Seek(f64),
}

pub type OnDo = Rc<dyn Fn(Do)>;

pub struct Pods {
    pub root: Moved,
    /// The colour of the drawing tools; the panel opens there.
    pub dot: Option<gtk::Button>,
    buttons: gtk::Box,
    question: gtk::Box,
    ask: gtk::Label,
    background: Option<gtk::Button>,
    copy: gtk::Button,
    go: gtk::Button,
    word: gtk::Label,
    player: Option<Player>,
    come: Cell<Spring>,
}

impl Pods {
    /// `model` for a picture, that can be drawn on.
    pub fn new(kind: CaptureKind, model: Option<(&Rc<DrawModel>, &Rc<Background>)>, on: OnDo) -> Rc<Pods> {
        thread_local! { static LOADED: Cell<bool> = const { Cell::new(false) }; }
        if !LOADED.with(|l| l.replace(true)) {
            style::add(CSS);
        }
        let (all, buttons) = (gtk::Box::new(gtk::Orientation::Horizontal, 0), gtk::Box::new(gtk::Orientation::Horizontal, 8));
        all.set_halign(gtk::Align::Center);
        let tools = model.map(|(m, _)| tools::pod(m));
        tools.iter().for_each(|t| buttons.append(&t.widget));
        let player = (kind == CaptureKind::Screencast).then(|| Player::new(&on));
        player.iter().for_each(|p| buttons.append(&p.root));
        let (acts, copy) = (pod(), act(Glyph::Copy, "Copy  Ctrl C", Do::Copy, &on));
        let background = model.map(|_| {
            let b = gtk::Button::builder().child(&parts::FRAME.image(20)).focus_on_click(false).build();
            b.add_css_class("capio-btn");
            say(&b, "Background  G");
            wire(&b, Do::Background, &on);
            acts.append(&b);
            b
        });
        acts.append(&copy);
        if kind == CaptureKind::Screencast {
            acts.append(&act(Glyph::Scissors, "Trim", Do::Trim, &on));
        }
        acts.append(&act(Glyph::Trash, "Delete  Ctrl Backspace", Do::Delete, &on));
        buttons.append(&acts);
        let (go, word) = big("Done", Do::Done, &on);
        buttons.append(&go);
        let (question, ask) = question(&on);
        question.set_visible(false);
        all.append(&buttons);
        all.append(&question);
        let column = gtk::Box::new(gtk::Orientation::Vertical, PANEL_GAP);
        if let Some((_, background)) = model {
            background.panel.set_halign(gtk::Align::Center);
            column.append(&background.panel);
        }
        column.append(&all);
        let root = Moved::new(&column);
        let pods = Pods { root, dot: tools.map(|t| t.dot), buttons, question, ask, background, copy, go, word, player, come: Cell::new(Spring::new(0.0)) };
        pods.pose();
        pods.set_marks(false);
        Rc::new(pods)
    }

    /// Where the buttons are on their way in or out: `come` counts to 100.
    fn pose(&self) {
        let s = self.come.get().value / 100.0;
        let origin = (f64::from(self.root.width()) / 2.0, f64::from(self.root.height()) / 2.0);
        self.root.set_look(Pose { x: 0.0, y: 14.0 * (1.0 - s), scale: 0.9 + 0.1 * s, origin, opacity: s.clamp(0.0, 1.0) });
    }

    pub fn come(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        glib::timeout_add_local_once(if style::moves() { AFTER } else { Duration::ZERO }, move || {
            if let Some(p) = me.upgrade().filter(|p| p.root.can_target()) {
                p.go_to(100.0, 0.36, 0.74);
            }
        });
    }

    /// On its way out, and nothing to press any more.
    pub fn leave(self: &Rc<Self>) {
        self.root.set_can_target(false);
        self.go_to(0.0, 0.14, 0.999);
    }

    fn go_to(self: &Rc<Self>, to: f64, response: f64, damping: f64) {
        let runs = !self.come.get().is_at_rest();
        self.come.set(self.come.get().going(to, response, damping, 0.0));
        if runs {
            return;
        }
        let me = Rc::downgrade(self);
        animate(&self.root, move |dt| {
            let Some(p) = me.upgrade() else { return true };
            p.come.set(p.come.get().stepped(dt));
            p.pose();
            p.come.get().is_at_rest()
        });
    }

    /// Whether there is something to save.
    pub fn set_marks(&self, on: bool) {
        self.word.set_text(if on { "Save" } else { "Done" });
        let tip = if on { "Save as a new screenshot, the original stays as it is" } else { "Close  Esc" };
        self.go.set_tooltip_text(Some(tip));
        self.go.update_property(&[gtk::accessible::Property::Label(if on { tip } else { "Close" })]);
    }

    /// The panel of the background is open.
    pub fn set_background(&self, on: bool) {
        self.background.iter().for_each(|b| if on { b.add_css_class("soft-on") } else { b.remove_css_class("soft-on") });
    }

    /// "Discard your drawings?" instead of the buttons.
    pub fn set_asks(&self, on: bool, what: &str) {
        self.buttons.set_visible(!on);
        self.question.set_visible(on);
        if on {
            self.ask.set_text(&format!("Discard {what}?"));
            let text = format!("Discard {what}? Press Return to keep editing, or Control D to discard.");
            self.root.announce(&text, gtk::AccessibleAnnouncementPriority::High);
        }
    }

    pub fn copied(&self) {
        tick(&self.copy, Glyph::Copy, 20);
    }

    /// Where the video is, in seconds.
    pub fn show_time(&self, is_playing: bool, time: f64, length: f64) {
        if let Some(p) = &self.player {
            p.show(is_playing, time, length);
        }
    }
}

fn pod() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    b.add_css_class("capio-hud");
    b.add_css_class("capio-pod");
    b
}

fn wire(b: &gtk::Button, what: Do, on: &OnDo) {
    let on = on.clone();
    b.connect_clicked(move |_| on(what));
}

fn act(glyph: Glyph, tip: &str, what: Do, on: &OnDo) -> gtk::Button {
    let b = round(glyph, 20, tip, "");
    wire(&b, what, on);
    b
}

/// The big button, with Return on it.
fn big(text: &str, what: Do, on: &OnDo) -> (gtk::Button, gtk::Label) {
    let (face, word) = (gtk::Box::new(gtk::Orientation::Horizontal, 9), gtk::Label::new(Some(text)));
    face.append(&word);
    let sign = Sign::new(icons::Icon::Return, 16.0).area;
    sign.add_css_class("key");
    face.append(&sign);
    let b = gtk::Button::builder().child(&face).focus_on_click(false).build();
    b.add_css_class("capio-go");
    b.add_css_class("tall");
    wire(&b, what, on);
    (b, word)
}

fn question(on: &OnDo) -> (gtk::Box, gtk::Label) {
    let (row, ask) = (gtk::Box::new(gtk::Orientation::Horizontal, 8), pod());
    let words = gtk::Label::new(None);
    words.add_css_class("look-ask");
    ask.append(&words);
    let discard = gtk::Button::builder().label("Discard").focus_on_click(false).build();
    discard.add_css_class("capio-btn");
    discard.add_css_class("text");
    say(&discard, "Discard  Ctrl D");
    wire(&discard, Do::Discard, on);
    ask.append(&discard);
    row.append(&ask);
    let (keep, _) = big("Keep editing", Do::Keep, on);
    say(&keep, "Keep editing  Esc");
    row.append(&keep);
    (row, words)
}

/// Play, where it is, and the time.
struct Player {
    root: gtk::Box,
    play: gtk::Button,
    track: Painted,
    time: gtk::Label,
    share: Rc<Cell<f64>>,
    is_playing: Cell<Option<bool>>,
}

impl Player {
    fn new(on: &OnDo) -> Player {
        let (root, share) = (pod(), Rc::new(Cell::new(0.0)));
        let play = act(Glyph::Play, "Play  Space", Do::Toggle, on);
        let at = share.clone();
        let track = Painted::with_role(gtk::AccessibleRole::Slider, TRACK as i32, 40, move |_, s, w, h| draw_track(s, w, h, at.get()));
        track.add_css_class("look-track");
        track.set_can_target(true);
        track.update_property(&[
            gtk::accessible::Property::Label("Position"),
            gtk::accessible::Property::ValueMin(0.0),
        ]);
        let drag = gtk::GestureDrag::new();
        let to = on.clone();
        let seek = move |x: f64| to(Do::Seek((x / TRACK).clamp(0.0, 1.0)));
        let go = seek.clone();
        drag.connect_drag_begin(move |_, x, _| go(x));
        drag.connect_drag_update(move |g, dx, _| {
            if let Some((x, _)) = g.start_point() {
                seek(x + dx);
            }
        });
        track.add_controller(drag);
        let time = gtk::Label::new(None);
        time.add_css_class("look-time");
        time.add_css_class("num");
        root.append(&play);
        root.append(&track);
        root.append(&time);
        Player { root, play, track, time, share, is_playing: Cell::new(None) }
    }

    fn show(&self, is_playing: bool, time: f64, length: f64) {
        if self.is_playing.replace(Some(is_playing)) != Some(is_playing) {
            let glyph = if is_playing { Glyph::Pause } else { Glyph::Play };
            self.play.set_child(Some(&glyph.image(20)));
            say(&self.play, if is_playing { "Pause  Space" } else { "Play  Space" });
        }
        self.share.set(if length > 0.0 { (time / length).clamp(0.0, 1.0) } else { 0.0 });
        self.track.queue_draw();
        let words = format!("{} / {}", naming::duration(time), naming::duration(length));
        if self.time.text() != words {
            self.time.set_text(&words);
            self.track.update_property(&[
                gtk::accessible::Property::ValueMax(length),
                gtk::accessible::Property::ValueNow(time),
                gtk::accessible::Property::ValueText(&naming::duration(time)),
            ]);
        }
    }
}

fn draw_track(snapshot: &gtk::Snapshot, w: f32, h: f32, share: f64) {
    const HIGH: f32 = 6.0;
    const KNOB: f32 = 7.0;
    let bar = |to: f32, color: &gdk::RGBA| {
        let r = graphene::Rect::new(0.0, (h - HIGH) / 2.0, to.max(HIGH), HIGH);
        snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(r, HIGH / 2.0));
        snapshot.append_color(color, &r);
        snapshot.pop();
    };
    let (at, lit) = (w * share as f32, style::accent().shades().lit);
    bar(w, &gdk::RGBA::new(1.0, 1.0, 1.0, 0.12));
    bar(at, &gdk::RGBA::new(lit.r as f32, lit.g as f32, lit.b as f32, 1.0));
    let knob = graphene::Rect::new(at - KNOB, h / 2.0 - KNOB, 2.0 * KNOB, 2.0 * KNOB);
    let shape = gsk::RoundedRect::from_rect(knob, KNOB);
    snapshot.append_outset_shadow(&shape, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.33), 0.0, 1.0, 0.0, 4.0);
    snapshot.push_rounded_clip(&shape);
    snapshot.append_color(&gdk::RGBA::WHITE, &knob);
    snapshot.pop();
}
