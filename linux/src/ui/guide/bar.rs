//! Mirrors Capio/StepBar.swift: the smoked bar at the bottom of the screen while you click through something. It never has
//! the keyboard: that stays with the app that is shown.
use super::parts::{self, Sign};
use crate::capture::glass;
use crate::capture::groups::{Content, Groups, LEFT, MIDDLE, RIGHT};
use crate::core::geometry::Rect;
use crate::core::shortcuts::Shortcut;
use crate::core::step_guide::count;
use crate::record::windows;
use crate::ui::sheet::Paint;
use crate::{helper, prefs};
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Starting,
    Watching,
    Asking,
    Ending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Undo,
    Pause,
    Done,
    Discard,
    Back,
}

type OnPress = Rc<dyn Fn(Press)>;

const HEIGHT: i32 = 56;
/// Round the bar, for its shadow; and from the bar to the bottom of the screen.
const ROOM: i32 = 48;
const UNDER: i32 = 14;
const WIDTH: i32 = 760;
const HEAP: (f32, f32) = (44.0, 30.0);
const NEWEST: usize = 3;
/// The reach is told again for so many frames: GTK takes it back when it shows the window.
const FRAMES: u32 = 6;

const CSS: &str = "
.capio-guide .words { font-size: 14px; font-weight: 600; }
.capio-guide .under { font-size: 12px; font-weight: 500; color: @hud_mute; }
.capio-guide .ask { font-size: 14.5px; font-weight: 600; padding: 0 12px; }
";

type Heap = Rc<RefCell<Vec<(u32, gdk::Texture)>>>;

pub struct StepBar {
    window: gtk::Window,
    groups: Groups,
    stage: Cell<Stage>,
    count: Cell<usize>,
    is_paused: Cell<bool>,
    /// The newest three pictures, small, newest last.
    pictures: Heap,
    heap: Paint,
    under: gtk::Label,
    title: gtk::Box,
    controls: gtk::Box,
    undo: gtk::Button,
    pause: gtk::Button,
    on_press: OnPress,
}

impl StepBar {
    pub fn new(on_press: impl Fn(Press) + 'static) -> Rc<StepBar> {
        glass::load();
        windows::load_css(CSS);
        let on_press: OnPress = Rc::new(on_press);
        let pictures = Heap::default();
        let p = pictures.clone();
        let heap = Paint::new(HEAP.0 as i32, HEAP.1 as i32, move |s, _, _| draw_heap(s, &p.borrow()));
        heap.set_valign(gtk::Align::Center);
        let under = label("One moment", "under");
        under.add_css_class("num");
        let title = titled(&heap, &under);
        let (undo, pause) = (button(parts::UNDO, "Take the last step out"), glass::button(&parts::PAUSE.image(20), ""));
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        controls.append(&undo);
        controls.append(&pause);
        for (b, what) in [(&undo, Press::Undo), (&pause, Press::Pause)] {
            let press = on_press.clone();
            b.connect_clicked(move |_| press(what));
        }
        let groups = Groups::new();
        groups.add_css_class("capio-guide");
        let window = window(&groups);
        let (stage, count, is_paused) = (Cell::new(Stage::Starting), Cell::new(0), Cell::new(false));
        let bar = Rc::new(StepBar { window, groups, stage, count, is_paused, pictures, heap, under, title, controls, undo, pause, on_press });
        let me = Rc::downgrade(&bar);
        bar.groups.on_frames(move || {
            if let Some(b) = me.upgrade() {
                b.tell_reach();
            }
        });
        bar
    }

    pub fn stage(&self) -> Stage {
        self.stage.get()
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused.get()
    }

    /// In the middle at the bottom of `room`, the screen without the dock.
    pub fn show(self: &Rc<Self>, room: Rect) {
        let x = room.mid_x() as i32 - WIDTH / 2;
        let y = room.max_y() as i32 - UNDER - HEIGHT - ROOM;
        WidgetExt::realize(&self.window);
        self.tell_reach();
        self.window.present();
        let (me, frames) = (Rc::downgrade(self), Cell::new(0));
        self.window.add_tick_callback(move |_, _| {
            let Some(b) = me.upgrade() else { return glib::ControlFlow::Break };
            b.tell_reach();
            b.groups.queue_draw(); // Wayland takes the reach with the next frame
            frames.set(frames.get() + 1);
            if frames.get() < FRAMES { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
        let me = self.clone();
        helper::place_then(&self.window, x, y, move || me.refresh());
    }

    pub fn close(&self) {
        self.groups.show(Vec::new());
        self.window.set_can_target(false);
        let window = self.window.clone();
        let leaves = if crate::ui::style::moves() { 260 } else { 0 };
        glib::timeout_add_local_once(std::time::Duration::from_millis(leaves), move || window.destroy());
    }

    pub fn set_stage(&self, stage: Stage) {
        self.stage.set(stage);
        self.refresh();
    }

    pub fn set_paused(&self, on: bool) {
        self.is_paused.set(on);
        self.pause.set_child(Some(&if on { parts::PLAY } else { parts::PAUSE }.image(20)));
        self.heap.set_opacity(if on { 0.5 } else { 1.0 });
        self.refresh();
    }

    pub fn set_count(&self, n: usize) {
        self.count.set(n);
        self.refresh();
    }

    /// The picture of a step arrived on the heap.
    pub fn land(&self, id: u32, picture: gdk::Texture) {
        let mut all = self.pictures.borrow_mut();
        all.push((id, picture));
        let extra = all.len().saturating_sub(NEWEST);
        all.drain(..extra);
        self.heap.queue_draw();
    }

    pub fn remove(&self, id: u32) {
        self.pictures.borrow_mut().retain(|(i, _)| *i != id);
        self.heap.queue_draw();
    }

    /// Where a new picture lands, in global logical pixels.
    pub fn landing(&self) -> Option<Rect> {
        let window = helper::frame(&self.window)?;
        let b = self.heap.compute_bounds(&self.window)?;
        Some(Rect::new(b.x().into(), b.y().into(), b.width().into(), b.height().into()).offset(window.x, window.y))
    }

    fn refresh(&self) {
        let (n, is_paused, stage) = (self.count.get(), self.is_paused.get(), self.stage.get());
        self.under.set_text(&line(stage, n, is_paused));
        self.undo.set_sensitive(n > 0);
        glass::tip(&self.pause, if is_paused { "Continue" } else { "Pause, so you can click without making steps" });
        let glass = |key, widget: gtk::Widget| Content { key, widget, is_glass: true };
        let plain = |key, widget: gtk::Button| Content { key, widget: widget.upcast(), is_glass: false };
        if stage == Stage::Asking {
            let back = self.go("Keep going", Some("Esc".into()), "Go on with this guide  Esc", Press::Back);
            self.groups.show(vec![(LEFT, glass("ask", self.question(n))), (RIGHT, plain("back", back))]);
            return;
        }
        let mut all = vec![(LEFT, glass("title", self.title.clone().upcast()))];
        if n > 0 || is_paused {
            all.push((MIDDLE, glass("controls", self.controls.clone().upcast())));
        }
        let keys = Shortcut::parse(&prefs::shortcut("guide")).map(|s| s.display());
        let (key, go) = if n == 0 {
            ("stop", self.go("Stop", keys, "Stop without a guide  Esc", Press::Done))
        } else {
            ("done", self.go("Done", keys, "Opens the page with your steps", Press::Done))
        };
        all.push((RIGHT, plain(key, go)));
        self.groups.show(all);
    }

    fn question(&self, n: usize) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.append(&label(&format!("Discard {}?", count(n)), "ask"));
        let b = glass::button(&gtk::Label::new(Some("Discard")), "Throw the steps away");
        b.add_css_class("text");
        let press = self.on_press.clone();
        b.connect_clicked(move |_| press(Press::Discard));
        row.append(&b);
        row.upcast()
    }

    fn go(&self, title: &str, key: Option<String>, tip: &str, what: Press) -> gtk::Button {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.set_halign(gtk::Align::Center);
        row.append(&gtk::Label::new(Some(title)));
        if let Some(key) = key {
            row.append(&label(&key, "key"));
        }
        let b = gtk::Button::builder().child(&row).focus_on_click(false).build();
        b.add_css_class("capio-go");
        b.add_css_class("tall");
        glass::tip(&b, tip);
        let press = self.on_press.clone();
        b.connect_clicked(move |_| press(what));
        b
    }

    /// Only the bar itself takes clicks, not the room for its shadow.
    fn tell_reach(&self) {
        let Some(surface) = self.window.surface() else { return };
        let whole = |r: Rect| cairo::RectangleInt::new(r.x as i32, r.y as i32, r.w.ceil() as i32, r.h.ceil() as i32);
        let all: Vec<_> = self.groups.frames().into_iter().map(whole).collect();
        surface.set_input_region(Some(&cairo::Region::create_rectangles(&all)));
    }
}

/// The line under "Step guide".
fn line(stage: Stage, n: usize, is_paused: bool) -> String {
    match (stage, n) {
        (Stage::Starting, _) => "One moment".into(),
        _ if is_paused => format!("Paused at {}", count(n)),
        (_, 0) => "Click through it once".into(),
        _ => count(n),
    }
}

fn window(groups: &Groups) -> gtk::Window {
    let window = windows::overlay_window("guide-bar");
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_size_request(WIDTH, HEIGHT + 2 * ROOM);
    groups.set_hexpand(true);
    groups.set_vexpand(true);
    root.append(groups);
    // It can be dragged away when it lies on something to click.
    window.set_child(Some(&gtk::WindowHandle::builder().child(&root).build()));
    window
}

fn titled(heap: &Paint, under: &gtk::Label) -> gtk::Box {
    let lines = gtk::Box::new(gtk::Orientation::Vertical, 0);
    lines.set_valign(gtk::Align::Center);
    lines.append(&label("Step guide", "words"));
    lines.append(under);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 11);
    row.set_margin_start(5);
    row.set_margin_end(12);
    row.append(heap);
    row.append(&lines);
    row
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).build();
    l.add_css_class(class);
    l
}

fn button(sign: Sign, tip: &str) -> gtk::Button {
    glass::button(&sign.image(20), tip)
}

/// The last pictures on a little heap; before the first there is a pointer that clicks.
fn draw_heap(s: &gtk::Snapshot, all: &[(u32, gdk::Texture)]) {
    let (w, h) = HEAP;
    if all.is_empty() {
        s.save();
        s.translate(&graphene::Point::new((w - 22.0) / 2.0, (h - 22.0) / 2.0));
        parts::POINTER.draw(s, 22.0, &gdk::RGBA::WHITE);
        s.restore();
        return;
    }
    for (i, (_, picture)) in all.iter().enumerate() {
        s.save();
        s.translate(&graphene::Point::new(w / 2.0, h / 2.0));
        s.rotate((all.len() - 1 - i) as f32 * -6.0);
        let r = graphene::Rect::new(-w / 2.0, -h / 2.0, w, h);
        let round = gsk::RoundedRect::from_rect(r, 6.0);
        s.append_outset_shadow(&round, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.35), 0.0, 1.5, 0.0, 6.0);
        s.push_rounded_clip(&round);
        let k = (w / picture.width() as f32).max(h / picture.height() as f32);
        let (pw, ph) = (picture.width() as f32 * k, picture.height() as f32 * k);
        s.append_scaled_texture(picture, gsk::ScalingFilter::Trilinear, &graphene::Rect::new(-pw / 2.0, -ph / 2.0, pw, ph));
        s.pop();
        s.append_border(&round, &[1.5; 4], &[gdk::RGBA::WHITE; 4]);
        s.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_says_where_you_are() {
        assert_eq!(line(Stage::Starting, 0, false), "One moment");
        assert_eq!(line(Stage::Watching, 0, false), "Click through it once");
        assert_eq!(line(Stage::Watching, 1, false), "1 step");
        assert_eq!(line(Stage::Watching, 6, true), "Paused at 6 steps");
    }
}
