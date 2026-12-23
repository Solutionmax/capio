//! Mirrors Capio/BackgroundPanel.swift: what lies behind the screenshot in the large view, and the panel to choose it. None
//! until one is chosen; the last one that was used comes first.
use super::background_paint;
use crate::capture::pin;
use crate::core::background_layout::{BackgroundChoice, BackgroundFill, CORNERS, SPACES};
use crate::core::geometry::Size;
use crate::prefs;
use crate::ui::guide::parts;
use crate::ui::pane_parts::{label, say};
use crate::ui::sheet::Paint;
use crate::ui::style;
use gtk::prelude::*;
use gtk::{gdk, gsk};
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const HEIGHT: i32 = 116;
const SWATCH: (i32, i32) = (46, 32);
const TRACK: i32 = 116;

const CSS: &str = "
.background-panel { padding: 0 18px; border-radius: 28px; font-size: 13px; font-weight: 600; }
.background-panel button.swatch { all: unset; border-radius: 10px; transition: transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1); }
.background-panel button.swatch:hover { transform: scale(1.06); }
.background-panel button.swatch.on { outline: 2px solid white; outline-offset: 2px; }
.background-panel button.swatch:focus-visible { outline: 2px solid @accent_lit; outline-offset: 2px; }
.background-panel scale { padding: 6px 9px; min-height: 18px; }
.background-panel scale trough { min-height: 6px; border-radius: 3px; background: rgba(255,255,255,0.12); border: none; outline-offset: 8px; }
.background-panel scale highlight { min-height: 6px; border-radius: 3px; background: @accent_lit; border: none; }
.background-panel scale slider { min-width: 18px; min-height: 18px; margin: -6px -9px; border-radius: 9px; background: white; border: none;
  box-shadow: 0 1px 4px rgba(0,0,0,0.35); }
.background-panel checkbutton { padding: 0; }
.background-panel check { min-width: 20px; min-height: 20px; margin-right: 8px; border-radius: 6px; border: none; box-shadow: none;
  background: rgba(255,255,255,0.12); color: white; -gtk-icon-size: 14px; }
.background-panel check:checked { background: @accent; }
.background-panel .own { font-weight: 500; color: @hud_mute; }
";

type Picture = Rc<RefCell<Option<gdk::Texture>>>;

pub struct Background {
    pub panel: gtk::Box,
    style: Cell<Option<BackgroundChoice>>,
    last: Cell<BackgroundChoice>,
    /// None is no background.
    swatches: Vec<(Option<BackgroundFill>, gtk::Button)>,
    /// The one from the picture comes when the picture is read.
    own: (Picture, Paint),
    space: gtk::Scale,
    corners: gtk::Scale,
    shadow: gtk::CheckButton,
    /// What a picture that brings its own corners and shadow has no use for, and the words that say so.
    edges: gtk::Box,
    keeps: gtk::Label,
    /// The panel is being filled, not used.
    fills: Cell<bool>,
    /// Another background, or the panel came or went.
    on_change: Box<dyn Fn()>,
}

impl Background {
    pub fn new(on_change: impl Fn() + 'static) -> Rc<Background> {
        thread_local! { static LOADED: Cell<bool> = const { Cell::new(false) }; }
        if !LOADED.replace(true) {
            style::add(CSS);
        }
        let on_change = Box::new(on_change);
        Rc::new_cyclic(|me: &Weak<Background>| {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let own: Picture = Rc::default();
            let mut swatches = vec![(None, none())];
            let mut own_paint = None;
            for fill in BackgroundFill::ALL {
                let picture = if fill == BackgroundFill::Own { own.clone() } else { Rc::new(RefCell::new(small(fill, None))) };
                let paint = Paint::new(SWATCH.0, SWATCH.1, move |s, w, h| draw_swatch(s, w, h, picture.borrow().as_ref()));
                if fill == BackgroundFill::Own {
                    own_paint = Some(paint.clone());
                }
                swatches.push((Some(fill), swatch(&paint, fill.title())));
            }
            for (fill, b) in &swatches {
                let (me, fill) = (me.clone(), *fill);
                b.connect_clicked(move |_| me.upgrade().into_iter().for_each(|m| m.pick(fill)));
                row.append(b);
            }
            let (space, corners) = (slide("Space", SPACES), slide("Corners", CORNERS));
            let shadow = gtk::CheckButton::builder().label("Shadow").focus_on_click(false).build();
            let (lower, edges, keeps) = lower(&space, &corners, &shadow);
            let panel = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).height_request(HEIGHT).build();
            panel.add_css_class("capio-hud");
            panel.add_css_class("background-panel");
            panel.update_property(&[gtk::accessible::Property::Label("Background")]);
            row.set_vexpand(true);
            row.set_valign(gtk::Align::End);
            lower.set_vexpand(true);
            lower.set_valign(gtk::Align::Start);
            panel.append(&row);
            panel.append(&lower);
            panel.set_visible(false);
            listen(me, &space, |b, v| BackgroundChoice { space: v, ..b });
            listen(me, &corners, |b, v| BackgroundChoice { corners: v, ..b });
            let other = me.clone();
            shadow.connect_toggled(move |c| {
                let on = c.is_active();
                other.upgrade().into_iter().for_each(|m| m.set(|b| BackgroundChoice { has_shadow: on, ..b }));
            });
            let last = Cell::new(BackgroundChoice::from_stored(&prefs::get().background).unwrap_or_default());
            let own = (own, own_paint.unwrap_or_else(|| Paint::new(0, 0, |_, _, _| {})));
            Background { panel, style: Cell::new(None), last, swatches, own, space, corners, shadow, edges, keeps, fills: Cell::new(false), on_change }
        })
    }

    pub fn style(&self) -> Option<BackgroundChoice> {
        self.style.get()
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_visible()
    }

    /// G and the button. The first time the last style lies behind it at once.
    pub fn toggle(&self) {
        let opens = !self.is_open();
        if opens && self.style.get().is_none() {
            self.style.set(Some(self.last.get()));
        }
        self.fill();
        self.panel.set_visible(opens);
        (self.on_change)();
    }

    pub fn close(&self) {
        if self.is_open() {
            self.panel.set_visible(false);
            (self.on_change)();
        }
    }

    fn pick(&self, fill: Option<BackgroundFill>) {
        self.style.set(fill.map(|fill| BackgroundChoice { fill, ..self.last.get() }));
        self.remember();
    }

    fn set(&self, f: impl FnOnce(BackgroundChoice) -> BackgroundChoice) {
        if self.fills.get() {
            return;
        }
        self.style.set(Some(f(self.style.get().unwrap_or(self.last.get())).tidy()));
        self.remember();
    }

    fn remember(&self) {
        if let Some(style) = self.style.get().filter(|s| *s != self.last.get()) {
            self.last.set(style);
            prefs::set(|p| p.background = style.stored());
        }
        self.fill();
        (self.on_change)();
    }

    /// The picture is read: small is enough. `is_cut`: it brings its own corners and shadow.
    pub fn found(&self, image: &RgbaImage, is_cut: bool) {
        self.own.0.replace(small(BackgroundFill::Own, Some(image)));
        self.own.1.queue_draw();
        self.edges.set_visible(!is_cut);
        self.keeps.set_visible(is_cut);
    }

    fn fill(&self) {
        self.fills.set(true);
        let shown = self.style.get().unwrap_or(self.last.get());
        for (fill, b) in &self.swatches {
            let on = *fill == self.style.get().map(|s| s.fill);
            if on { b.add_css_class("on") } else { b.remove_css_class("on") }
            b.update_state(&[gtk::accessible::State::Pressed(if on { gtk::AccessibleTristate::True } else { gtk::AccessibleTristate::False })]);
        }
        self.space.set_value(shown.space);
        self.corners.set_value(shown.corners);
        self.shadow.set_active(shown.has_shadow);
        self.fills.set(false);
    }
}

fn listen(me: &Weak<Background>, scale: &gtk::Scale, f: fn(BackgroundChoice, f64) -> BackgroundChoice) {
    let me = me.clone();
    scale.connect_value_changed(move |s| {
        let v = s.value();
        me.upgrade().into_iter().for_each(|m| m.set(|b| f(b, v)));
    });
}

fn small(fill: BackgroundFill, image: Option<&RgbaImage>) -> Option<gdk::Texture> {
    let size = Size::new(f64::from(SWATCH.0 * 2), f64::from(SWATCH.1 * 2));
    background_paint::swatch(fill, image, size).map(|i| pin::texture(&i).upcast())
}

fn draw_swatch(s: &gtk::Snapshot, w: f64, h: f64, picture: Option<&gdk::Texture>) {
    let r = crate::ui::sheet::bounds(&crate::core::geometry::Rect::new(0.0, 0.0, w, h));
    let round = gsk::RoundedRect::from_rect(r, 10.0);
    s.push_rounded_clip(&round);
    match picture {
        Some(p) => s.append_texture(p, &r),
        None => s.append_color(&gdk::RGBA::new(1.0, 1.0, 1.0, 0.1), &r),
    }
    s.pop();
    s.append_border(&round, &[1.0; 4], &[gdk::RGBA::new(1.0, 1.0, 1.0, 0.22); 4]);
}

fn swatch(child: &impl IsA<gtk::Widget>, title: &str) -> gtk::Button {
    let b = gtk::Button::builder().child(child).focus_on_click(false).build();
    b.add_css_class("swatch");
    say(&b, title);
    b
}

fn none() -> gtk::Button {
    let back = Paint::new(SWATCH.0, SWATCH.1, |s, w, h| draw_swatch(s, w, h, None));
    let all = gtk::Overlay::builder().child(&back).build();
    let sign = parts::NONE.image(18);
    sign.add_css_class("dim");
    all.add_overlay(&sign);
    swatch(&all, "None")
}

fn slide(title: &str, (low, high): (f64, f64)) -> gtk::Scale {
    let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, low, high, (high - low) / 10.0);
    s.set_draw_value(false);
    s.set_size_request(TRACK + 18, -1);
    s.set_focus_on_click(false);
    s.update_property(&[gtk::accessible::Property::Label(title)]);
    s
}

/// Space, corners and shadow in a row.
fn lower(space: &gtk::Scale, corners: &gtk::Scale, shadow: &gtk::CheckButton) -> (gtk::Box, gtk::Box, gtk::Label) {
    let row = gtk::Box::builder().spacing(9).height_request(30).build();
    row.append(&label("Space", ""));
    row.append(space);
    let edges = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    edges.append(&label("Corners", ""));
    edges.append(corners);
    edges.append(shadow);
    let keeps = label("It keeps its own corners and shadow", "own");
    keeps.set_visible(false);
    row.append(&edges);
    row.append(&keeps);
    (row, edges, keeps)
}
