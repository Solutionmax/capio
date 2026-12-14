//! Mirrors `ReadyBar` in Capio/ReadyBar.swift: the dark bar under the selection before a screencast or GIF: what
//! will be recorded, the countdown, Cancel and Record. GTK widgets styled by `style::CSS`; glyphs drawn by `icons`.
use crate::core::recording_choices::countdown;
use super::icons::{self, Icon};
use super::ready::Model;
use crate::core::annotation::Rgba;
use crate::core::history::CaptureKind;
use crate::core::recording_choices::{MicChoice, SystemAudio};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::Cell;
use std::rc::Rc;

const BACKGROUND: Rgba = Rgba::hex(0x1F2024);
const ORANGE: Rgba = Rgba::hex(0xFF9F0A);
pub const MIC_GREEN: Rgba = Rgba::hex(0x30D158);
const COMPUTER_BLUE: Rgba = Rgba::new(0x7D as f64 / 255.0, 0xA8 as f64 / 255.0, 1.0, 1.0);
const WHITE: Rgba = Rgba::gray(1.0, 1.0);

/// What the buttons do; set by the ready step.
pub struct Actions {
    pub set_mic: Rc<dyn Fn(MicChoice)>,
    pub toggle_mic: Rc<dyn Fn()>,
    pub toggle_computer: Rc<dyn Fn()>,
    pub toggle_camera: Rc<dyn Fn()>,
    /// A camera by name (and on), or None for no camera.
    pub choose_camera: Rc<dyn Fn(Option<String>)>,
    /// The name of the camera that is on now.
    pub camera_now: Rc<dyn Fn() -> Option<String>>,
    pub cycle_countdown: Rc<dyn Fn()>,
    pub cancel: Rc<dyn Fn()>,
    pub start: Rc<dyn Fn()>,
}

/// A glyph in a drawing area, optionally slashed like the Mac's "slash" symbols.
#[derive(Clone)]
struct Glyph {
    area: gtk::DrawingArea,
    state: Rc<Cell<(Icon, Rgba, bool)>>,
}

impl Glyph {
    fn new(icon: Icon, size: f64, color: Rgba) -> Glyph {
        let area = gtk::DrawingArea::new();
        area.set_content_width(size.ceil() as i32);
        area.set_content_height(size.ceil() as i32);
        area.set_valign(gtk::Align::Center);
        area.set_can_target(false);
        let state = Rc::new(Cell::new((icon, color, false)));
        let s = state.clone();
        area.set_draw_func(move |_, cr, _, _| {
            let (icon, color, slash) = s.get();
            icons::draw(cr, icon, 0.0, 0.0, size, color, color);
            if slash {
                icons::draw_slash(cr, 0.0, 0.0, size, color, BACKGROUND);
            }
        });
        Glyph { area, state }
    }

    fn set(&self, icon: Icon, color: Rgba, slash: bool) {
        if self.state.get() != (icon, color, slash) {
            self.state.set((icon, color, slash));
            self.area.queue_draw();
        }
    }
}

/// Four bars that light up with the sound (`LevelMeter` in RecordingBar.swift).
#[derive(Clone)]
struct Meter {
    area: gtk::DrawingArea,
    level: Rc<Cell<f32>>,
}

impl Meter {
    fn new(color: Rgba) -> Meter {
        let area = gtk::DrawingArea::new();
        area.set_content_width(4 * 3 + 3 * 2);
        area.set_content_height(14);
        area.set_valign(gtk::Align::Center);
        let level = Rc::new(Cell::new(0.0f32));
        let l = level.clone();
        area.set_draw_func(move |_, cr, _, h| {
            for i in 0..4 {
                let bar_h = f64::from(5 + i * 3);
                let lit = (i as f32) / 4.0 < l.get();
                let c = if lit { color } else { Rgba::gray(1.0, 0.25) };
                icons::rounded(cr, f64::from(i * 5), f64::from(h) - bar_h, 3.0, bar_h, 1.5);
                cr.set_source_rgba(c.r, c.g, c.b, c.a);
                let _ = cr.fill();
            }
        });
        Meter { area, level }
    }

    fn set(&self, level: f32) {
        if (self.level.get() - level).abs() > 0.01 {
            self.level.set(level);
            self.area.queue_draw();
        }
    }
}

pub struct ReadyBar {
    /// The bar with the Mac's outer padding (top 6, sides 14, bottom 22), as placed in the overlay.
    pub widget: gtk::Widget,
    kind: CaptureKind,
    mic_button: gtk::Button,
    mic_glyph: Glyph,
    mic_name: gtk::Label,
    mic_meter: Meter,
    computer: Vec<gtk::Widget>,
    computer_button: gtk::Button,
    computer_glyph: Glyph,
    computer_meter: Meter,
    cam_button: gtk::Button,
    cam_glyph: Glyph,
    estimate: gtk::Label,
    chip: gtk::Label,
}

fn button(class: &str, child: &impl IsA<gtk::Widget>, tip: &str, run: Rc<dyn Fn()>) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class(class);
    b.set_child(Some(child));
    b.set_tooltip_text(Some(tip));
    // The keys stay with the overlay (Return, Esc, arrows), also after a click here.
    b.set_focusable(false);
    b.set_focus_on_click(false);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| run());
    b
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l
}

fn separator() -> gtk::Widget {
    let s = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    s.add_css_class("sep");
    s.set_valign(gtk::Align::Center);
    s.upcast()
}

impl ReadyBar {
    pub fn new(model: &Model, actions: Actions) -> ReadyBar {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.add_css_class("capio-ready");
        let mic_glyph = Glyph::new(Icon::Mic, 16.0, WHITE);
        let mic_button = button("icon-button", &mic_glyph.area, "", actions.toggle_mic.clone());
        let mic_name = label(&model.mic_name, "mic-name");
        mic_name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        mic_name.set_max_width_chars(22);
        mic_name.set_xalign(0.0);
        let chooser_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        chooser_row.append(&mic_name);
        chooser_row.append(&Glyph::new(Icon::UpDown, 9.0, Rgba::gray(1.0, 0.85 * 0.7)).area);
        let chooser = gtk::Button::new();
        chooser.add_css_class("mic-chooser");
        chooser.set_child(Some(&chooser_row));
        chooser.set_tooltip_text(Some("Choose the microphone"));
        chooser.set_focusable(false);
        let set_mic = actions.set_mic.clone();
        chooser.connect_clicked(move |b| mic_menu(b, set_mic.clone()));
        let mic_meter = Meter::new(MIC_GREEN);
        let computer_glyph = Glyph::new(Icon::Speaker, 16.0, WHITE);
        let computer_button = button("icon-button", &computer_glyph.area, "", actions.toggle_computer.clone());
        let computer_meter = Meter::new(COMPUTER_BLUE);
        let cam_glyph = Glyph::new(Icon::Video, 16.0, WHITE);
        let cam_button = button("icon-button", &cam_glyph.area, "", actions.toggle_camera.clone());
        let cam_chooser = gtk::Button::new();
        cam_chooser.add_css_class("mic-chooser");
        cam_chooser.set_child(Some(&Glyph::new(Icon::UpDown, 9.0, Rgba::gray(1.0, 0.85 * 0.7)).area));
        cam_chooser.set_tooltip_text(Some("Choose the camera"));
        cam_chooser.set_focusable(false);
        cam_chooser.set_valign(gtk::Align::Center);
        let (choose_camera, camera_now) = (actions.choose_camera.clone(), actions.camera_now.clone());
        cam_chooser.connect_clicked(move |b| camera_menu(b, camera_now(), choose_camera.clone()));
        let estimate = label("", "estimate");
        estimate.set_tooltip_text(Some("About this much a minute, for this area and your settings"));
        let computer_sep = separator();
        let mut computer: Vec<gtk::Widget> = Vec::new();
        if model.kind == CaptureKind::Gif {
            let tag = label("GIF", "gif-tag");
            tag.set_valign(gtk::Align::Center);
            row.append(&tag);
            row.append(&label("No sound in a GIF", "no-sound"));
        } else {
            // The chooser hugs the mic icon (the Mac pulls it 8 closer than the row spacing).
            let mic = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            mic.append(&mic_button);
            mic.append(&chooser);
            row.append(&mic);
            row.append(&mic_meter.area);
            row.append(&separator());
            let pair = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            pair.append(&computer_button);
            pair.append(&computer_meter.area);
            row.append(&pair);
            row.append(&computer_sep);
            computer = vec![pair.upcast(), computer_sep];
            let cam = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            cam.append(&cam_button);
            cam.append(&cam_chooser);
            row.append(&cam);
            row.append(&estimate);
        }
        let chip = label("", "chip-title");
        let chip_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        chip_row.append(&Glyph::new(Icon::Timer, 14.0, WHITE).area);
        chip_row.append(&chip);
        row.append(&button(
            "chip",
            &chip_row,
            "Countdown before the start: click for Off, 3, 5 or 10 seconds",
            actions.cycle_countdown.clone(),
        ));
        let cancel = button("cancel", &gtk::Label::new(Some("Cancel")), "Back to the selection (Esc)", actions.cancel.clone());
        cancel.set_margin_start(14);
        row.append(&cancel);
        row.append(&go_button(model.kind, actions.start.clone()));
        row.set_margin_top(6);
        row.set_margin_start(14);
        row.set_margin_end(14);
        row.set_margin_bottom(22);
        let bar = ReadyBar {
            widget: row.upcast(),
            kind: model.kind,
            mic_button,
            mic_glyph,
            mic_name,
            mic_meter,
            computer,
            computer_button,
            computer_glyph,
            computer_meter,
            cam_button,
            cam_glyph,
            estimate,
            chip,
        };
        bar.show(model);
        bar
    }

    /// Everything but the levels, from the model.
    pub fn show(&self, m: &Model) {
        self.chip.set_text(&countdown::title(m.countdown));
        if self.kind == CaptureKind::Gif {
            return;
        }
        let mic_on = m.mic != MicChoice::Off;
        self.mic_glyph.set(Icon::Mic, WHITE, !mic_on || m.mic_muted);
        self.mic_button.set_tooltip_text(Some(mic_help(mic_on, m.mic_muted)));
        self.mic_name.set_text(&m.mic_name);
        self.mic_meter.area.set_visible(mic_on);
        let has_computer = m.computer_mode != SystemAudio::Off;
        self.computer.iter().for_each(|w| w.set_visible(has_computer));
        let computer_color = if m.computer_note.is_some() { ORANGE } else { WHITE };
        self.computer_glyph.set(Icon::Speaker, computer_color, !m.computer_on);
        self.computer_meter.area.set_visible(m.computer_on && m.computer_note.is_none());
        let computer_tip = m.computer_note.as_deref().unwrap_or(if m.computer_on {
            "Computer audio on, click to mute"
        } else {
            "Computer audio muted, click to turn it on"
        });
        self.computer_button.set_tooltip_text(Some(computer_tip));
        let cam_color = match (m.cam_on, m.cam_note.is_some()) {
            (true, _) => MIC_GREEN,
            (false, true) => ORANGE,
            (false, false) => WHITE,
        };
        self.cam_glyph.set(Icon::Video, cam_color, !m.cam_on);
        let cam_tip = m.cam_note.as_deref().unwrap_or(if m.cam_on {
            "Webcam on, click to hide it"
        } else {
            "Webcam off, click to show it"
        });
        self.cam_button.set_tooltip_text(Some(cam_tip));
        self.estimate.set_text(&format!("≈ {} MB/min", m.megabytes_per_minute));
    }

    pub fn show_levels(&self, mic: f32, computer: f32) {
        self.mic_meter.set(mic);
        self.computer_meter.set(computer);
    }
}

fn mic_help(on: bool, muted: bool) -> &'static str {
    match (on, muted) {
        (false, _) => "Microphone off, click to turn it on",
        (true, true) => "Microphone muted, click to turn it on",
        (true, false) => "Microphone on, click to mute",
    }
}

/// The red Record (or Start GIF) capsule: a white dot, the word, and the Return key.
fn go_button(kind: CaptureKind, start: Rc<dyn Fn()>) -> gtk::Button {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("dot");
    dot.set_valign(gtk::Align::Center);
    row.append(&dot);
    row.append(&gtk::Label::new(Some(if kind == CaptureKind::Gif { "Start GIF" } else { "Record" })));
    let key = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    key.add_css_class("key");
    key.set_valign(gtk::Align::Center);
    let glyph = Glyph::new(Icon::Return, 13.0, WHITE);
    glyph.area.set_hexpand(true);
    glyph.area.set_halign(gtk::Align::Center);
    key.append(&glyph.area);
    row.append(&key);
    let tip = if kind == CaptureKind::Gif { "Start the GIF (Return)" } else { "Start recording (Return)" };
    button("go", &row, tip, start)
}

/// The device list as a menu under the name: Off, the system default, every microphone.
fn mic_menu(anchor: &gtk::Button, set_mic: Rc<dyn Fn(MicChoice)>) {
    let current = super::ready::mic_value(&super::ready::mic_from_prefs(&crate::prefs::get().mic_device));
    let first = gio::Menu::new();
    first.append_item(&menu_item("Off", "off"));
    first.append_item(&menu_item("System default", ""));
    let devices = gio::Menu::new();
    for mic in crate::record::audio::mics() {
        devices.append_item(&menu_item(&mic.name, &mic.id));
    }
    let menu = gio::Menu::new();
    menu.append_section(Some("Microphone"), &first);
    menu.append_section(None, &devices);
    let action = gio::SimpleAction::new_stateful("mic", Some(glib::VariantTy::STRING), &current.to_variant());
    action.connect_activate(move |a, value| {
        let Some(v) = value.and_then(|v| v.get::<String>()) else { return };
        a.set_state(&v.to_variant());
        set_mic(super::ready::mic_from_prefs(&v));
    });
    let group = gio::SimpleActionGroup::new();
    group.add_action(&action);
    anchor.insert_action_group("ready", Some(&group));
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.add_css_class("capio-micmenu");
    popover.set_parent(anchor);
    popover.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    popover.popup();
}

fn menu_item(title: &str, value: &str) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(title), None);
    item.set_action_and_target_value(Some("ready.mic"), Some(&value.to_variant()));
    item
}

/// The cameras as a menu at the camera button, then No camera. The one that is on has the mark.
fn camera_menu(anchor: &gtk::Button, now: Option<String>, choose: Rc<dyn Fn(Option<String>)>) {
    // No camera is the empty name: a camera always has one.
    let item = |title: &str, value: &str| {
        let item = gio::MenuItem::new(Some(title), None);
        item.set_action_and_target_value(Some("ready.cam"), Some(&value.to_variant()));
        item
    };
    let cameras = gio::Menu::new();
    for name in crate::record::webcam::camera_names() {
        // A menu reads "_" as "underline the next letter".
        cameras.append_item(&item(&name.replace('_', "__"), &name));
    }
    let none = gio::Menu::new();
    none.append_item(&item("No camera", ""));
    let menu = gio::Menu::new();
    menu.append_section(Some("Camera"), &cameras);
    menu.append_section(None, &none);
    let action =
        gio::SimpleAction::new_stateful("cam", Some(glib::VariantTy::STRING), &now.unwrap_or_default().to_variant());
    action.connect_activate(move |a, value| {
        let Some(v) = value.and_then(|v| v.get::<String>()) else { return };
        a.set_state(&v.to_variant());
        choose(Some(v).filter(|v| !v.is_empty()));
    });
    let group = gio::SimpleActionGroup::new();
    group.add_action(&action);
    anchor.insert_action_group("ready", Some(&group));
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.add_css_class("capio-micmenu");
    popover.set_parent(anchor);
    popover.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    popover.popup();
}
