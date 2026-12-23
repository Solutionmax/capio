//! What is on the screen while it records: the rest of the screen a little darker with a red edge just outside the area
//! (Capio/RecordingEdge.swift), the webcam in the area, and the bar. One window over the whole monitor; everything but the
//! bar and the webcam lets clicks through. Ubuntu records the monitor and Capio cuts the area out of it, so only what lies
//! in the area is in the video: the webcam has to be there, the bar must not.
use super::bubble::Bubble;
use super::windows;
use crate::capture::bar::{Bar, OnPress, Stage as BarStage};
use crate::capture::canvas_drawing::{Scene, around, graphene, strips};
use crate::capture::{Mode, glass};
use crate::core::geometry::{Point, Rect};
use crate::core::place::bar;
use crate::helper;
use crate::ui::desk;
use crate::ui::style::moves;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, gsk};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const DIM: gdk::RGBA = gdk::RGBA::new(4.0 / 255.0, 12.0 / 255.0, 18.0 / 255.0, 0.24);
const RED: gdk::RGBA = gdk::RGBA::new(240.0 / 255.0, 55.0 / 255.0, 47.0 / 255.0, 1.0);
const LINE: f64 = 4.0;
/// How far the red light round the edge reaches.
const GLOW: f64 = 8.0;
/// The helper puts a new window in its place within this time; until then nothing of it shows. On a busy computer it takes a few.
const SETTLE: Duration = Duration::from_millis(170);
const PLACE_TRIES: u32 = 20;
/// So long after the pointer left the bar only the time stays, and this near it all comes back.
const MINI_AFTER: Duration = Duration::from_millis(2600);
const NEAR: f64 = 70.0;
/// The window of the bar where Ubuntu places it.
const LOOSE_BAR: (i32, i32) = (720, 96);
/// Above the area the long shadow of the bar would fall into the video.
const CSS: &str = r#"
.over-video .capio-hud {
  box-shadow: inset 0 1px 0 rgba(255,255,255,0.34), inset 0 0 0 1px rgba(255,255,255,0.13), 0 0 0 1px rgba(0,0,0,0.42),
    0 2px 10px rgba(0,0,0,0.3);
}
"#;

pub struct Stage {
    window: gtk::Window,
    root: gtk::Overlay,
    edge: Scene,
    pub bar: Bar,
    bubble: RefCell<Option<Bubble>>,
    monitor: gdk::Monitor,
    area: Rect,
    bounds: Rect,
    /// There is room for the bar outside the area. Without it the bar would be in the video: Stop is then the shortcut
    /// or the top bar.
    has_room: bool,
    /// The helper puts the window in its place. Without it (a first install, before the next login) Ubuntu puts it
    /// anywhere: no edge then, and the bar and the webcam each in a small window you can drag.
    is_placed: bool,
    loose_camera: RefCell<Option<gtk::Window>>,
    near_at: Cell<Instant>,
    is_shown: Cell<bool>,
    /// For how many more frames the reach is told to Wayland: GTK takes it back when it shows the window.
    tell: Cell<u32>,
}

/// Where the bar is not in the video.
fn has_room(area: &Rect, bounds: &Rect) -> bool {
    bar::spot(area, bounds, bar::TOP) != bar::Spot::Inside
}

impl Stage {
    pub fn new(monitor: &gdk::Monitor, area: Rect, mode: Mode, on_press: OnPress) -> Rc<Stage> {
        let g = monitor.geometry();
        let bounds = Rect::new(0.0, 0.0, g.width().into(), g.height().into());
        // The tag of an overlay: the helper then keeps the desktop under it drawn.
        let window = windows::overlay_window("overlay-recording");
        let is_placed = helper::available();
        let stage = Rc::new(Stage {
            window,
            root: gtk::Overlay::new(),
            edge: Scene::new(),
            bar: Bar::new(mode, None, on_press),
            bubble: RefCell::new(None),
            monitor: monitor.clone(),
            area,
            bounds,
            has_room: has_room(&area, &bounds),
            is_placed,
            loose_camera: RefCell::new(None),
            near_at: Cell::new(Instant::now()),
            is_shown: Cell::new(false),
            tell: Cell::new(0),
        });
        stage.edge.set_can_target(false);
        stage.edge.set_draw(move |s| draw_edge(s, &area, &bounds));
        // A fixed size: a window that can change size GNOME keeps beside its dock and under its top bar.
        let size = if is_placed { (g.width(), g.height()) } else { LOOSE_BAR };
        stage.root.set_size_request(size.0, size.1);
        stage.root.set_child(Some(&stage.edge));
        stage.root.add_overlay(&stage.bar.widget);
        if is_placed {
            stage.window.set_child(Some(&stage.root));
        } else {
            stage.edge.set_visible(false);
            stage.window.set_child(Some(&dragged_by(&stage.root)));
        }
        let me = Rc::downgrade(&stage);
        stage.bar.widget.on_frames(move || {
            if let Some(s) = me.upgrade() {
                s.tell_reach();
            }
        });
        if stage.is_over_video() {
            windows::load_css(CSS);
            stage.bar.widget.add_css_class("over-video");
        }
        stage.root.set_opacity(0.0);
        stage
    }

    fn is_over_video(&self) -> bool {
        bar::spot(&self.area, &self.bounds, bar::TOP) == bar::Spot::Above
    }

    /// The words of a button come under it: with the bar above the area they would be in the video.
    pub fn hush(&self) {
        if self.is_placed && self.is_over_video() {
            silence(self.bar.widget.upcast_ref());
        }
    }

    /// On the screen, with the bar as the overlay had it. Returns when it is really there.
    pub async fn show(self: &Rc<Self>, was: BarStage) {
        if self.is_shown.replace(true) {
            return;
        }
        if !self.is_placed {
            self.bar.appear();
            self.window.present();
            self.root.set_opacity(1.0);
            self.bar.set_stage(BarStage::Recording);
            return;
        }
        self.bar.set_stage(was);
        if self.has_room {
            self.bar.widget.jump();
            self.bar.show(self.area, self.bounds);
        }
        gtk::prelude::WidgetExt::realize(&self.window);
        self.tell_reach();
        self.window.present();
        self.tell.set(6);
        let me = Rc::downgrade(self);
        self.window.add_tick_callback(move |_, _| {
            let Some(s) = me.upgrade().filter(|s| s.tell.get() > 0) else { return glib::ControlFlow::Break };
            s.tell.set(s.tell.get() - 1);
            s.tell_reach();
            glib::ControlFlow::Continue
        });
        let g = desk::frame(&self.monitor);
        let is_there = Rc::new(Cell::new(false));
        let there = is_there.clone();
        helper::place_then(&self.window, g.x(), g.y(), move || there.set(true));
        for _ in 0..PLACE_TRIES {
            glib::timeout_future(SETTLE).await;
            if is_there.get() {
                break;
            }
        }
        self.root.set_opacity(1.0);
        self.near_at.set(Instant::now());
        self.fade_edge();
        self.bar.set_stage(BarStage::Recording);
    }

    /// Ubuntu asks something after all: out of the way until it records.
    pub fn step_aside(&self) {
        self.window.set_visible(false);
        self.is_shown.set(false);
    }

    fn fade_edge(&self) {
        if !moves() {
            return;
        }
        let (edge, gone) = (self.edge.clone(), Cell::new(0.0));
        edge.set_opacity(0.0);
        glass::animate(&self.edge, move |dt| {
            gone.set(gone.get() + dt / 0.25);
            edge.set_opacity(gone.get().min(1.0));
            gone.get() >= 1.0
        });
    }

    pub fn bubble(&self) -> Option<Bubble> {
        self.bubble.borrow().clone()
    }

    pub fn set_bubble(self: &Rc<Self>, bubble: Option<Bubble>) {
        if let Some(old) = self.bubble.take().filter(|_| self.is_placed) {
            self.root.remove_overlay(&old);
        }
        if let Some(old) = self.loose_camera.take() {
            old.destroy();
        }
        if let Some(b) = bubble.as_ref().filter(|_| !self.is_placed) {
            self.loose_camera.replace(Some(loose_camera(b)));
        } else if let Some(b) = &bubble {
            self.root.add_overlay(b);
            b.insert_before(&self.root, Some(&self.bar.widget));
            let me = Rc::downgrade(self);
            b.on_frames(move || {
                if let Some(s) = me.upgrade() {
                    s.tell_reach();
                }
            });
        }
        self.bubble.replace(bubble);
        self.tell_reach();
    }

    /// Only the time stays a while after the pointer left the bar; all of it comes back when the pointer is near.
    pub fn look(&self, is_paused: bool) {
        let Some((x, y)) = helper::pointer() else { return };
        let g = desk::frame(&self.monitor);
        let p = Point::new(f64::from(x - g.x()), f64::from(y - g.y()));
        if is_paused || self.bar.widget.frames().iter().any(|f| f.inset(-NEAR, -NEAR).contains(p)) {
            self.near_at.set(Instant::now());
        }
        self.bar.set_mini(self.near_at.get().elapsed() > MINI_AFTER);
    }

    /// Nothing is recorded any more: the edge and the webcam go, the bar says that it saves.
    pub fn end_picture(self: &Rc<Self>) {
        self.edge.set_visible(false);
        self.set_bubble(None);
        self.bar.set_stage(BarStage::Saving);
    }

    fn tell_reach(&self) {
        let Some(surface) = self.window.surface().filter(|_| self.is_placed) else { return };
        let mut all = if self.bar.is_shown() { self.bar.widget.frames() } else { Vec::new() };
        all.extend(self.bubble.borrow().iter().flat_map(|b| b.frames()));
        let whole = |r: &Rect| cairo::RectangleInt::new(r.x as i32, r.y as i32, r.w.ceil() as i32, r.h.ceil() as i32);
        surface.set_input_region(Some(&cairo::Region::create_rectangles(&all.iter().map(whole).collect::<Vec<_>>())));
        self.edge.queue_draw(); // Wayland takes the region with the next frame
    }

    pub fn close(&self) {
        if let Some(camera) = self.loose_camera.take() {
            camera.destroy();
        }
        self.window.destroy();
    }
}

fn silence(w: &gtk::Widget) {
    w.set_has_tooltip(false);
    let mut child = w.first_child();
    while let Some(c) = child {
        silence(&c);
        child = c.next_sibling();
    }
}

/// Around something in a window without a title bar: a drag on it moves the window.
fn dragged_by(child: &impl IsA<gtk::Widget>) -> gtk::WindowHandle {
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(child));
    handle
}

/// The webcam in a window of its own.
fn loose_camera(bubble: &Bubble) -> gtk::Window {
    let (size, radius) = bubble.size();
    let (scene, camera) = (Scene::new(), bubble.camera());
    scene.set_size_request(size.w as i32, size.h as i32);
    camera.watch(&scene);
    scene.set_draw(move |s| camera.draw(s, &Rect::at(Point::default(), size), radius));
    let window = windows::overlay_window("overlay-camera");
    window.set_child(Some(&dragged_by(&scene)));
    window.present();
    window
}

/// The dim and the line outside the area; along the side of the screen where there is no outside. Square on the inside,
/// also round a window: a round corner of the line would be in the video.
fn draw_edge(s: &gtk::Snapshot, area: &Rect, bounds: &Rect) {
    if area.inset(-0.5, -0.5).intersection(bounds) == *bounds {
        return; // the whole screen: there is no outside, a line would be in the video
    }
    let hole = strips(area, 0.0, 0.0, bounds).0;
    for part in around(bounds, &hole) {
        s.append_color(&DIM, &graphene(&part));
    }
    let line = gsk::RoundedRect::from_rect(graphene(&hole.inset(-LINE, -LINE)), LINE as f32);
    let glow = gdk::RGBA::new(RED.red(), RED.green(), RED.blue(), 0.5);
    s.append_outset_shadow(&line, &glow, 0.0, 0.0, 0.0, GLOW as f32);
    s.append_border(&line, &[LINE as f32; 4], &[RED; 4]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_never_in_the_video() {
        let screen = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        assert!(has_room(&Rect::new(200.0, 100.0, 600.0, 400.0), &screen));
        assert!(has_room(&Rect::new(200.0, 600.0, 600.0, 450.0), &screen), "above it");
        assert!(!has_room(&screen, &screen));
        assert!(!has_room(&Rect::new(0.0, 60.0, 1920.0, 1000.0), &screen));
    }
}
