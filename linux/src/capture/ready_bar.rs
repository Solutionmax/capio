//! Mirrors Capio/ReadyBar.swift: the sources of a video or GIF in the bar. What is on, how loud it is, and an arrow for
//! which one. The recording uses the same buttons.
use super::canvas_drawing::Scene;
use super::glass::{self, Glyph, color_of, melt};
use super::icons::{self, Icon};
use crate::core::annotation::Rgba;
use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::recording_choices::{KeysChoice, MicChoice, SystemAudio};
use crate::helper::watch::KeysReach;
use crate::record::webcam::Camera;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CSS: &str = r#"
.capio-hud .chip { border-radius: 20px; transition: background-color 240ms ease-out; }
.capio-hud .chip.on { background-color: rgba(255,255,255,0.12); }
.chip button.capio-btn { padding: 0 11px; min-width: 18px; }
.chip button.capio-btn.has-face { padding: 0 6px; min-width: 28px; }
.chip button.capio-btn.arrow { padding: 0; min-width: 28px; }
.chip button.capio-btn.wait { padding: 0 14px 0 11px; }
.chip button.arrow .glyph { opacity: 0.75; }
.chip .off { opacity: 0.55; }
.capio-hud .levels { color: @accent_lit; }
.chip .mark { color: @record; transform: translate(8px, 4px); }
.chip .has-face .mark { transform: translate(3px, 4px); }
popover.capio-menu { background: none; }
popover.capio-menu > contents {
  background: linear-gradient(@hud_top, @hud_low); color: @hud_ink; border: none; border-radius: 16px; padding: 6px;
  box-shadow: inset 0 0 0 1px rgba(255,255,255,0.13), 0 0 0 1px rgba(0,0,0,0.42), 0 8px 22px rgba(0,0,0,0.36);
}
popover.capio-menu button {
  all: unset; min-height: 32px; min-width: 190px; padding: 0 12px 0 8px; border-radius: 10px; font-size: 14px; font-weight: 500;
}
popover.capio-menu button:hover, popover.capio-menu button:focus-visible { background: @accent; color: white; }
"#;

pub type Run = Rc<dyn Fn()>;
/// Opens a menu above this button.
pub type Choose = Rc<dyn Fn(&gtk::Button)>;

pub fn load() {
    thread_local! {
        static LOADED: Cell<bool> = const { Cell::new(false) };
    }
    glass::load();
    if !LOADED.with(|l| l.replace(true)) {
        crate::ui::style::add(CSS);
    }
}

/// What a video or GIF is set up with (`ReadyModel` on the Mac).
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub kind: CaptureKind,
    pub mic: MicChoice,
    /// Off for this recording only; the choice stays.
    pub mic_muted: bool,
    /// What is wrong; None when all is well.
    pub mic_note: Option<String>,
    pub computer: SystemAudio,
    pub computer_muted: bool,
    pub computer_note: Option<String>,
    pub cam_note: Option<String>,
    pub countdown: u32,
    /// Whether the video shows the shortcuts you press.
    pub keys: KeysChoice,
    pub keys_reach: KeysReach,
    pub keys_note: Option<String>,
}

impl Model {
    pub fn mic_on(&self) -> bool {
        self.mic.is_on() && !self.mic_muted
    }

    pub fn computer_on(&self) -> bool {
        self.computer != SystemAudio::Off && !self.computer_muted
    }

    fn keys_tip(&self) -> &'static str {
        match (self.keys, self.keys_reach) {
            (KeysChoice::Off, _) => "Your keys are not in the video",
            (_, KeysReach::TextFields) => "The shortcuts you press in a text field are in the video",
            _ => "The shortcuts you press are in the video",
        }
    }
}

pub struct Actions {
    pub toggle_mic: Run,
    pub toggle_computer: Run,
    pub toggle_camera: Run,
    pub toggle_keys: Run,
    pub choose_mic: Choose,
    pub choose_computer: Choose,
    pub choose_camera: Choose,
    pub choose_countdown: Choose,
}

/// Microphone, computer sound, camera, keys and countdown. A GIF only has the last two.
pub struct Sources {
    pub widget: gtk::Box,
    pub mic: SoundChip,
    computer: SoundChip,
    camera: CameraChip,
    keys: SoundChip,
    wait: gtk::Button,
    title: gtk::Label,
}

impl Sources {
    pub fn new(kind: CaptureKind, a: &Actions) -> Sources {
        load();
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mic = SoundChip::new("Microphone", Icon::Mic, true, &a.toggle_mic, Some(&a.choose_mic));
        let computer = SoundChip::new("Computer sound", Icon::Speaker, false, &a.toggle_computer, Some(&a.choose_computer));
        let camera = CameraChip::new(&a.toggle_camera, Some(&a.choose_camera));
        if kind != CaptureKind::Gif {
            for (i, chip) in [&mic.chip, &computer.chip, &camera.chip].into_iter().enumerate() {
                melt(&chip.widget, i);
                widget.append(&chip.widget);
            }
        }
        let keys = SoundChip::new("Keys", Icon::Keys, false, &a.toggle_keys, None);
        melt(&keys.chip.widget, 3);
        widget.append(&keys.chip.widget);
        let (row, title) = (gtk::Box::new(gtk::Orientation::Horizontal, 7), gtk::Label::new(None));
        row.append(&Glyph::new(Icon::Timer, 20.0).area);
        row.append(&title);
        let wait = glass::button(&row, "Countdown");
        wait.add_css_class("wait");
        let choose = a.choose_countdown.clone();
        wait.connect_clicked(move |b| choose(b));
        let chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        chip.add_css_class("chip");
        chip.add_css_class("on");
        chip.append(&wait);
        melt(&chip, 4);
        widget.append(&chip);
        Sources { widget, mic, computer, camera, keys, wait, title }
    }

    pub fn show(&self, m: &Model, camera: Option<Rc<Camera>>) {
        self.mic.show(m.mic_on(), m.mic_note.as_deref());
        self.computer.show(m.computer_on(), m.computer_note.as_deref());
        self.camera.show(camera, m.cam_note.as_deref());
        self.keys.show(m.keys == KeysChoice::Shortcuts, m.keys_note.as_deref());
        if m.keys_note.is_none() {
            self.keys.chip.button.set_tooltip_text(Some(m.keys_tip()));
        }
        self.title.set_text(&crate::core::recording_choices::countdown::title(m.countdown));
        let words = if m.countdown == 0 { "Countdown, off".to_string() } else { format!("Countdown, {} seconds", m.countdown) };
        self.wait.update_property(&[gtk::accessible::Property::Label(&words)]);
    }
}

/// One source: press for on or off, the arrow next to it chooses which one. On is a light patch, off has none.
pub struct Chip {
    pub widget: gtk::Box,
    button: gtk::Button,
    mark: gtk::DrawingArea,
    name: &'static str,
}

impl Chip {
    fn new(name: &'static str, label: &impl IsA<gtk::Widget>, toggle: &Run, choose: Option<&Choose>) -> Chip {
        load();
        let (widget, child) = (gtk::Box::new(gtk::Orientation::Horizontal, 0), gtk::Overlay::new());
        widget.add_css_class("chip");
        child.set_child(Some(label));
        let mark = mark();
        child.add_overlay(&mark);
        let button = glass::button(&child, name);
        let run = toggle.clone();
        button.connect_clicked(move |_| run());
        widget.append(&button);
        if let Some(choose) = choose {
            let glyph = Glyph::new(Icon::Chevron, 14.0).area;
            glyph.add_css_class("glyph");
            let arrow = glass::button(&glyph, &format!("Choose {}", name.to_lowercase()));
            arrow.add_css_class("arrow");
            let choose = choose.clone();
            arrow.connect_clicked(move |b| choose(b));
            widget.append(&arrow);
        }
        Chip { widget, button, mark, name }
    }

    /// `note`: what is wrong with it, shown as the tip and as a small mark.
    fn show(&self, is_on: bool, note: Option<&str>) {
        let state = format!("{} is {}", self.name, if is_on { "on" } else { "off" });
        self.button.set_tooltip_text(Some(note.unwrap_or(&state)));
        self.button.update_property(&[gtk::accessible::Property::Label(self.name)]);
        let pressed = if is_on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False };
        self.button.update_state(&[gtk::accessible::State::Pressed(pressed)]);
        self.mark.set_visible(note.is_some());
        if is_on {
            self.widget.add_css_class("on");
        } else {
            self.widget.remove_css_class("on");
        }
    }
}

/// A red dot with an exclamation mark in the top right corner.
fn mark() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.add_css_class("mark");
    area.set_size_request(12, 16); // its margins count in this
    area.set_halign(gtk::Align::End);
    area.set_valign(gtk::Align::Start);
    area.set_can_target(false);
    area.set_draw_func(|a, cr, w, h| {
        cr.translate(f64::from(w - 12), f64::from(h - 12));
        let c = color_of(a);
        cr.arc(6.0, 6.0, 5.5, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(c.r, c.g, c.b, c.a);
        let _ = cr.fill();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        icons::rounded(cr, 5.2, 2.8, 1.6, 4.0, 0.8);
        let _ = cr.fill();
        cr.arc(6.0, 8.7, 0.95, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    });
    area
}

/// A source you hear: its glyph, with the level in front of it when it is on.
pub struct SoundChip {
    pub chip: Chip,
    glyph: Glyph,
    icon: Icon,
    meter: Option<Meter>,
}

impl SoundChip {
    pub fn new(name: &'static str, icon: Icon, has_meter: bool, toggle: &Run, choose: Option<&Choose>) -> SoundChip {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let meter = has_meter.then(Meter::new);
        if let Some(m) = &meter {
            row.append(&m.area);
        }
        let glyph = Glyph::new(icon, 20.0);
        row.append(&glyph.area);
        SoundChip { chip: Chip::new(name, &row, toggle, choose), glyph, icon, meter }
    }

    pub fn show(&self, is_on: bool, note: Option<&str>) {
        self.chip.show(is_on, note);
        self.glyph.set(self.icon, !is_on);
        dim(&self.glyph.area, !is_on);
        if let Some(m) = &self.meter {
            m.area.set_visible(is_on);
        }
    }

    pub fn hear(&self, level: f32) {
        if let Some(m) = &self.meter {
            m.hear(level);
        }
    }
}

fn dim(w: &impl IsA<gtk::Widget>, on: bool) {
    if on {
        w.add_css_class("off");
    } else {
        w.remove_css_class("off");
    }
}

/// The camera, with a small live picture of it in the button when it is on.
pub struct CameraChip {
    pub chip: Chip,
    glyph: Glyph,
    face: Scene,
    camera: Rc<RefCell<Option<Rc<Camera>>>>,
}

const FACE: f64 = 28.0;

impl CameraChip {
    pub fn new(toggle: &Run, choose: Option<&Choose>) -> CameraChip {
        let (row, glyph, face) = (gtk::Box::new(gtk::Orientation::Horizontal, 0), Glyph::new(Icon::Person, 20.0), Scene::new());
        face.set_size_request(FACE as i32, FACE as i32);
        face.set_valign(gtk::Align::Center);
        face.set_can_target(false);
        let camera: Rc<RefCell<Option<Rc<Camera>>>> = Rc::default();
        let shown = camera.clone();
        face.set_draw(move |s| {
            let r = Rect::new(0.0, 0.0, FACE, FACE);
            if let Some(c) = shown.borrow().as_ref() {
                c.draw(s, &r, FACE / 2.0);
            }
            let ring = gtk::gsk::RoundedRect::from_rect(super::canvas_drawing::graphene(&r), (FACE / 2.0) as f32);
            s.append_border(&ring, &[1.5; 4], &[gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 0.9); 4]);
        });
        row.append(&glyph.area);
        row.append(&face);
        let chip = CameraChip { chip: Chip::new("Camera", &row, toggle, choose), glyph, face, camera };
        chip.show(None, None);
        chip
    }

    pub fn show(&self, camera: Option<Rc<Camera>>, note: Option<&str>) {
        let is_on = camera.is_some();
        self.chip.show(is_on, note);
        self.glyph.set(Icon::Person, !is_on);
        dim(&self.glyph.area, !is_on);
        self.glyph.area.set_visible(!is_on);
        self.face.set_visible(is_on);
        if is_on {
            self.chip.button.add_css_class("has-face");
        } else {
            self.chip.button.remove_css_class("has-face");
        }
        let is_same = match (&camera, self.camera.borrow().as_ref()) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if is_same {
            return;
        }
        if let Some(c) = &camera {
            c.watch(&self.face);
        }
        self.camera.replace(camera);
        self.face.queue_draw();
    }
}

/// Five bars that go up and down with a voice, the middle one most.
pub struct Meter {
    pub area: gtk::DrawingArea,
    level: Rc<Cell<f64>>,
}

/// How high a bar is, from 0 to 1.
fn bar_height(i: usize, level: f64) -> f64 {
    let v = (level * 1.5 - (i as f64 - 2.0).abs() * 0.24).clamp(0.0, 1.0);
    0.17 + 0.83 * v
}

impl Meter {
    pub fn new() -> Meter {
        let level = Rc::new(Cell::new(0.0));
        let l = level.clone();
        let area = bars(5, 18.0, move |i| bar_height(i, l.get()));
        Meter { area, level }
    }

    /// Called about 30 times a second; the levels come ten times a second, so it runs after them.
    pub fn hear(&self, level: f32) {
        let now = self.level.get();
        let next = now + (f64::from(level) - now) * 0.45;
        if (self.level.replace(next) - next).abs() > 0.004 {
            self.area.queue_draw();
        }
    }
}

/// Round bars next to each other in the light accent, `height` says how high each is now.
pub fn bars(count: usize, high: f64, height: impl Fn(usize) -> f64 + 'static) -> gtk::DrawingArea {
    const WIDTH: f64 = 3.0;
    const STEP: f64 = 5.5;
    let area = gtk::DrawingArea::new();
    area.add_css_class("levels");
    area.set_size_request((count as f64 * STEP - (STEP - WIDTH)).ceil() as i32, high as i32);
    area.set_valign(gtk::Align::Center);
    area.set_can_target(false);
    area.set_draw_func(move |a, cr, _, _| {
        let c: Rgba = color_of(a);
        cr.set_source_rgba(c.r, c.g, c.b, c.a);
        for i in 0..count {
            let h = (high * height(i)).max(WIDTH);
            icons::rounded(cr, i as f64 * STEP, (high - h) / 2.0, WIDTH, h, WIDTH / 2.0);
            let _ = cr.fill();
        }
    });
    area
}

/// One line of a menu: what it says, whether it is what is picked, and what it does.
pub struct Line {
    title: String,
    is_on: bool,
    run: Run,
}

impl Line {
    pub fn new(title: impl Into<String>, is_on: bool, run: impl Fn() + 'static) -> Line {
        Line { title: title.into(), is_on, run: Rc::new(run) }
    }
}

/// A menu of the bar: dark like the bar, above the button it belongs to, a check in front of what is picked.
pub fn open_menu(above: &gtk::Button, lines: Vec<Line>) {
    if !above.is_mapped() {
        return; // what is in it took a while to find, and the bar is gone or shows something else
    }
    let (menu, column) = (gtk::Popover::new(), gtk::Box::new(gtk::Orientation::Vertical, 0));
    menu.add_css_class("capio-menu");
    menu.set_has_arrow(false);
    menu.set_position(gtk::PositionType::Top);
    menu.set_offset(0, -10);
    let mut first = None;
    for line in lines {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let check = Glyph::new(Icon::Check, 16.0).area;
        check.set_opacity(if line.is_on { 1.0 } else { 0.0 });
        let title = gtk::Label::new(Some(&line.title));
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        title.set_max_width_chars(34);
        row.append(&check);
        row.append(&title);
        let b = gtk::Button::new();
        b.set_child(Some(&row));
        let checked = if line.is_on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False };
        b.update_state(&[gtk::accessible::State::Pressed(checked)]);
        b.update_property(&[gtk::accessible::Property::Label(&line.title)]);
        let (m, run) = (menu.downgrade(), line.run);
        b.connect_clicked(move |_| {
            if let Some(m) = m.upgrade() {
                m.popdown();
            }
            run();
        });
        column.append(&b);
        if line.is_on || first.is_none() {
            first = Some(b);
        }
    }
    menu.set_child(Some(&column));
    menu.set_parent(above);
    menu.connect_closed(|m| {
        let m = m.clone();
        gtk::glib::idle_add_local_once(move || m.unparent());
    });
    menu.popup();
    if let Some(b) = first {
        b.grab_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_bar_goes_highest() {
        assert_eq!(bar_height(2, 0.0), 0.17);
        assert!(bar_height(2, 0.4) > bar_height(1, 0.4) && bar_height(1, 0.4) == bar_height(3, 0.4));
        assert_eq!(bar_height(0, 1.0), 1.0);
    }
}
