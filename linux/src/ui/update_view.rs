//! Mirrors Capio/UpdateView.swift: a new version: what is new, one button, and the icon itself fills up while it comes in.
use crate::VERSION;
use crate::capture::icons::rounded;
use crate::core::annotation::Rgba;
use crate::core::spring::Spring;
use crate::core::update_notes::{UpdateNote, megabytes, megabytes_like, short};
use crate::core::updater::UpdateInfo;
use crate::prefs;
use crate::ui::clear_window::ClearWindow;
use crate::ui::fade::Fade;
use crate::ui::settings_parts::{self as parts, button, switch};
use crate::ui::update::{self, Phase};
use crate::ui::{scenery, style, update_news};
use gtk::accessible::Property;
use gtk::cairo;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const WIDTH: i32 = 468;
const TALLEST: i32 = 650;
/// Between the rows and the foot when there is room.
const GAP: i32 = 36;
const ICON: i32 = 116;
/// A title longer than this gets smaller letters.
const SHORT_TITLE: usize = 16;
/// "Skip 1.0.12" fits next to the other buttons.
const SHORT_VERSION: usize = 6;

const CSS: &str = r#"
.upd { background: radial-gradient(250px circle at 50% 60px, alpha(@accent, 0.2), alpha(@accent, 0)); }
.upd-icon { border-radius: 26px; box-shadow: 0 10px 26px rgba(4,18,28,0.28); }
@keyframes upd-land { 0% { transform: scale(1); } 35% { transform: scale(1.09); } 100% { transform: scale(1); } }
.upd-icon.landed { animation: upd-land 520ms cubic-bezier(0.3, 1.4, 0.5, 1); }
.upd-title { font-size: 34px; font-weight: 700; letter-spacing: -1.2px; }
.upd-title.long { font-size: 23px; letter-spacing: -0.5px; }
.upd-line { color: @pane_mute; font-size: 14px; font-weight: 500; font-feature-settings: "tnum"; }
.upd scrolledwindow, .upd viewport { background: none; border: none; }
.upd undershoot, .upd overshoot { background: none; box-shadow: none; }
.upd-auto { padding: 0 6px; font-size: 14px; font-weight: 500; }
button.capio-go.upd-go { min-height: 48px; border-radius: 24px; font-size: 15.5px; }
.upd-load { color: white; font-size: 15px; font-weight: 700; font-feature-settings: "tnum"; }
"#;

pub struct UpdateView {
    clear: ClearWindow,
    icon: gtk::DrawingArea,
    title: gtk::Label,
    line: gtk::Label,
    head: gtk::Box,
    news: gtk::ScrolledWindow,
    foot: gtk::Box,
    bar: gtk::DrawingArea,
    bar_words: gtk::Label,
    /// How full the icon and the bar are, 0 to 100, on a spring.
    level: Cell<Spring>,
    /// Where the wave on the icon is.
    wave: Cell<f64>,
    ticking: Cell<bool>,
    /// What the rows and the buttons were made for, so that progress does not make them again.
    made_for: RefCell<Option<Phase>>,
}

impl UpdateView {
    pub fn new() -> Rc<UpdateView> {
        load_css();
        let (head, icon, title, line) = head();
        let news = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let foot = gtk::Box::new(gtk::Orientation::Vertical, 14);
        foot.set_margin_top(10);
        foot.set_margin_bottom(20);
        foot.set_margin_start(24);
        foot.set_margin_end(24);
        let bar = gtk::DrawingArea::builder().height_request(48).hexpand(true).accessible_role(gtk::AccessibleRole::ProgressBar).build();
        bar.update_property(&[Property::Label("Downloading")]);
        let bar_words = gtk::Label::new(None);
        bar_words.add_css_class("upd-load");

        let all = gtk::Box::new(gtk::Orientation::Vertical, 0);
        all.add_css_class("upd");
        all.append(&head);
        all.append(&Fade::new(&news));
        all.append(&foot);
        let clear = ClearWindow::new("Software Update", WIDTH, 360, &all);
        clear.window.add_css_class("round34");
        let view = Rc::new(UpdateView {
            clear,
            icon,
            title,
            line,
            head,
            news,
            foot,
            bar,
            bar_words,
            level: Cell::new(Spring::new(0.0)),
            wave: Cell::new(0.0),
            ticking: Cell::new(false),
            made_for: RefCell::new(None),
        });
        view.connect_drawing();
        view
    }

    pub fn window(&self) -> &gtk::Window {
        &self.clear.window
    }

    pub fn open(&self) {
        self.clear.open();
    }

    /// The words, and the rows and buttons when those are other ones than before.
    pub fn show(self: &Rc<Self>, phase: &Phase) {
        let title = title(phase);
        self.title.set_css_classes(if title.chars().count() > SHORT_TITLE { &["upd-title", "long"] } else { &["upd-title"] });
        self.title.set_text(&title);
        self.line.set_text(&line(phase));
        if let Phase::Downloading(info, fraction) = phase {
            let text = loaded(info, *fraction);
            self.bar_words.set_text(&text);
            self.bar.update_property(&[Property::ValueNow(fraction * 100.0), Property::ValueText(&text)]);
        }
        self.fill_to(level(phase) * 100.0);
        if self.made_for.borrow().as_ref().is_some_and(|old| is_same_step(old, phase)) {
            return;
        }
        let same_news = self.made_for.borrow().as_ref().is_some_and(|old| info(old).is_some() && info(old) == info(phase));
        *self.made_for.borrow_mut() = Some(phase.clone());
        if !same_news {
            let notes = info(phase).map(|i| UpdateNote::all(&i.notes)).unwrap_or_default();
            self.news.set_visible(!notes.is_empty());
            self.news.set_child(Some(&update_news::rows(&notes)));
        }
        self.make_foot(phase);
        self.fit();
        // Once more when the letters have the size of their new class: that is after the frame that comes now.
        let (me, frames) = (Rc::downgrade(self), Cell::new(0));
        self.head.add_tick_callback(move |_, _| {
            if frames.replace(frames.get() + 1) == 0 {
                return glib::ControlFlow::Continue;
            }
            if let Some(v) = me.upgrade() {
                v.fit();
            }
            glib::ControlFlow::Break
        });
    }

    fn fit(&self) {
        let high = |w: &gtk::Widget| w.measure(gtk::Orientation::Vertical, WIDTH).1;
        let rows = self.news.child().filter(|_| self.news.is_visible()).and_then(|v| v.first_child()).map_or(8, |r| high(&r) + GAP);
        self.clear.grow(f64::from((high(self.head.upcast_ref()) + rows + high(self.foot.upcast_ref())).min(TALLEST)));
    }

    // ---- The foot ----

    fn make_foot(&self, phase: &Phase) {
        while let Some(old) = self.foot.first_child() {
            self.foot.remove(&old);
        }
        if matches!(phase, Phase::Available(_) | Phase::Downloading(..) | Phase::Ready(_)) {
            self.foot.append(&auto_row());
        }
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        let soft = |title: &str, tip: &str, run: fn()| {
            let b = button(title, tip, run);
            b.add_css_class("tall");
            line.append(&b);
        };
        let main = match phase {
            Phase::Available(i) => {
                // A beta has a long number; the title says it already.
                let version = short(&i.version);
                let skip = if version.len() > SHORT_VERSION { "Skip".to_string() } else { format!("Skip {version}") };
                soft(&skip, "Do not offer this version again", update::skip);
                soft("Later", "Not now (Esc)", update::close);
                Some(go("Install update", "Downloads it and checks the signature (Return)", update::install))
            }
            Phase::Downloading(..) => {
                soft("Cancel", "Stop downloading (Esc)", update::cancel_download);
                self.bar.unparent();
                self.bar_words.unparent();
                let all = gtk::Overlay::builder().child(&self.bar).hexpand(true).build();
                all.add_overlay(&self.bar_words);
                line.append(&all);
                None
            }
            Phase::Ready(_) => {
                soft("When I quit", "Installs it when you quit Capio (Esc is not now)", update::install_on_quit);
                Some(go("Restart now", "Installs it and starts Capio again (Return)", update::relaunch))
            }
            Phase::Checking | Phase::Installing(_) => {
                soft("Close", "Close (Esc)", update::close);
                None
            }
            Phase::UpToDate | Phase::Failed(..) => Some(go("OK", "Close (Return)", update::close)),
        };
        if let Some(b) = &main {
            line.append(b);
        }
        self.foot.append(&line);
        self.clear.window.set_default_widget(main.as_ref());
        if let Some(b) = main {
            b.grab_focus();
        }
    }

    // ---- The icon and the bar ----

    fn connect_drawing(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.icon.set_draw_func(move |_, cr, _, _| {
            if let Some(v) = me.upgrade() {
                draw_icon(cr, v.level.get().value / 100.0, v.wave.get());
            }
        });
        let me = Rc::downgrade(self);
        self.bar.set_draw_func(move |_, cr, w, h| {
            if let Some(v) = me.upgrade() {
                draw_bar(cr, f64::from(w), f64::from(h), v.level.get().value / 100.0);
            }
        });
    }

    fn fill_to(self: &Rc<Self>, level: f64) {
        let from = self.level.get();
        // Only a download fills it; a window that opens with a full icon has it at once.
        let is_filling = self.clear.window.is_mapped() && style::moves() && level >= from.value && from.value + level > 0.0 && from.target < 100.0;
        if !is_filling {
            self.level.set(Spring::new(level));
            self.icon.queue_draw();
            self.bar.queue_draw();
            return;
        }
        self.level.set(from.going(level, 0.4, 0.95, 0.0));
        if level < 100.0 {
            self.icon.remove_css_class("landed");
        }
        if self.ticking.replace(true) {
            return;
        }
        let (me, last) = (Rc::downgrade(self), Cell::new(None));
        self.icon.add_tick_callback(move |_, clock| {
            let Some(v) = me.upgrade() else { return glib::ControlFlow::Break };
            let now = clock.frame_time();
            let dt = last.replace(Some(now)).map_or(1.0 / 60.0, |t: i64| (now - t) as f64 / 1e6).min(0.05);
            v.step(dt)
        });
    }

    fn step(&self, dt: f64) -> glib::ControlFlow {
        self.level.set(self.level.get().stepped(dt));
        self.wave.set((self.wave.get() + dt * 6.6) % std::f64::consts::TAU);
        self.icon.queue_draw();
        self.bar.queue_draw();
        let level = self.level.get();
        // The wave goes on until it is full or gone.
        let goes_on = !level.is_at_rest() || (level.target > 0.0 && level.target < 100.0);
        self.ticking.set(goes_on);
        if goes_on {
            return glib::ControlFlow::Continue;
        }
        if level.target >= 100.0 {
            self.icon.add_css_class("landed");
        }
        glib::ControlFlow::Break
    }
}

/// The icon, the title and the line under it.
fn head() -> (gtk::Box, gtk::DrawingArea, gtk::Label, gtk::Label) {
    let icon = gtk::DrawingArea::builder().content_width(ICON).content_height(ICON).halign(gtk::Align::Center).build();
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    icon.add_css_class("upd-icon");
    icon.set_margin_top(44);
    icon.set_margin_bottom(20);
    let text = || gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).max_width_chars(44).build();
    let (title, line) = (text(), text());
    title.set_accessible_role(gtk::AccessibleRole::Heading);
    title.set_height_request(40);
    line.add_css_class("upd-line");
    line.set_margin_top(4);
    line.set_margin_bottom(21);
    let head = gtk::Box::new(gtk::Orientation::Vertical, 0);
    head.set_margin_start(24);
    head.set_margin_end(24);
    head.append(&icon);
    head.append(&title);
    head.append(&line);
    (head, icon, title, line)
}

fn load_css() {
    thread_local!(static DONE: Cell<bool> = const { Cell::new(false) });
    if !DONE.replace(true) {
        style::add(parts::CSS);
        style::add(&[CSS, update_news::CSS, &parts::melt_css()].concat());
    }
}

// ---- What it says ----

fn info(phase: &Phase) -> Option<&UpdateInfo> {
    match phase {
        Phase::Available(i) | Phase::Downloading(i, _) | Phase::Ready(i) | Phase::Installing(i) => Some(i),
        Phase::Checking | Phase::UpToDate | Phase::Failed(..) => None,
    }
}

/// The same rows and buttons: only a number moved.
fn is_same_step(a: &Phase, b: &Phase) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b) && info(a) == info(b)
}

fn level(phase: &Phase) -> f64 {
    match phase {
        Phase::Downloading(_, f) => *f,
        Phase::Checking => 0.0,
        _ => 1.0,
    }
}

fn title(phase: &Phase) -> String {
    match phase {
        Phase::Checking => "One moment".into(),
        Phase::Available(i) | Phase::Downloading(i, _) => format!("Capio {}", short(&i.version)),
        Phase::Ready(_) => "Ready".into(),
        Phase::Installing(_) => "Installing".into(),
        Phase::UpToDate => "Up to date".into(),
        Phase::Failed(what, _) => what.clone(),
    }
}

fn line(phase: &Phase) -> String {
    match phase {
        Phase::Checking => "Looking for a new version".into(),
        Phase::Available(i) => {
            let signed = if i.size > 0 { format!("{}, signed", megabytes(i.size)) } else { "Signed".into() };
            format!("You have {}. {signed} by SolutionMAX", short(VERSION))
        }
        Phase::Downloading(_, f) => {
            let left = update::time_left_at(*f);
            if left.is_empty() { "Downloading. You can keep working".into() } else { format!("Downloading, {left} left. You can keep working") }
        }
        Phase::Ready(_) => "Ubuntu asks for your password. Nothing you kept is lost".into(),
        Phase::Installing(_) => "Type your password when Ubuntu asks for it. Capio opens again by itself".into(),
        Phase::UpToDate => format!("Capio {} is the newest version", short(VERSION)),
        Phase::Failed(_, why) => why.clone(),
    }
}

/// "11 of 24 MB", or a part of a hundred when the feed does not say how large it is.
fn loaded(info: &UpdateInfo, fraction: f64) -> String {
    if info.size == 0 {
        return format!("{} %", (fraction * 100.0) as i32);
    }
    format!("{} of {}", megabytes_like((info.size as f64 * fraction) as u64, info.size), megabytes(info.size))
}

// ---- Parts ----

fn go(title: &str, tip: &str, run: fn()) -> gtk::Button {
    let b = gtk::Button::builder().label(title).hexpand(true).tooltip_text(tip).build();
    b.add_css_class("capio-go");
    b.add_css_class("upd-go");
    b.connect_clicked(move |_| run());
    b
}

fn auto_row() -> gtk::Box {
    const WORDS: &str = "Install updates by itself from now on";
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("upd-auto");
    row.append(&gtk::Label::builder().label(WORDS).xalign(0.0).hexpand(true).build());
    let control = switch(WORDS, prefs::get().auto_install, |on| prefs::set(|p| p.auto_install = on));
    control.set_valign(gtk::Align::Center);
    row.append(&control);
    row
}

/// Fills with a colour that gets darker downwards.
pub fn shade(cr: &cairo::Context, h: f64, top: Rgba, bottom: Rgba) {
    let g = cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
    g.add_color_stop_rgb(0.0, top.r, top.g, top.b);
    g.add_color_stop_rgb(1.0, bottom.r, bottom.g, bottom.b);
    let _ = cr.set_source(&g);
}

/// The grey icon fills with the coloured one, with a little swell on top while it does.
fn draw_icon(cr: &cairo::Context, level: f64, wave: f64) {
    let side = f64::from(ICON);
    if level < 0.999 {
        scenery::draw_mark(cr, side, scenery::GREY);
    }
    if level <= 0.001 {
        return;
    }
    let _ = cr.save();
    if level < 0.999 {
        let (top, swell) = (side * (1.0 - level), 4.0 * (level * std::f64::consts::PI).sin());
        cr.move_to(0.0, side);
        for x in (0..=ICON).step_by(4) {
            cr.line_to(f64::from(x), top + swell * (f64::from(x) / 9.6 * 0.95 + wave).sin());
        }
        cr.line_to(side, side);
        cr.close_path();
        cr.clip();
    }
    scenery::draw_mark(cr, side, scenery::INDIGO);
    let _ = cr.restore();
}

/// The big button while it counts.
fn draw_bar(cr: &cairo::Context, w: f64, h: f64, level: f64) {
    let s = style::accent().shades();
    rounded(cr, 0.0, 0.0, w, h, h / 2.0);
    cr.clip();
    cr.set_source_rgb(s.track.r, s.track.g, s.track.b);
    let _ = cr.paint();
    cr.rectangle(0.0, 0.0, w * level.clamp(0.0, 1.0), h);
    shade(cr, h, s.high, s.low);
    let _ = cr.fill();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(size: u64) -> UpdateInfo {
        UpdateInfo { version: "1.0.0".into(), notes: Vec::new(), url: String::new(), signature: String::new(), size }
    }

    #[test]
    fn the_words_of_every_step() {
        assert_eq!(title(&Phase::Available(offer(0))), "Capio 1.0");
        assert!(line(&Phase::Available(offer(24_300_000))).ends_with(". 24 MB, signed by SolutionMAX"));
        assert!(line(&Phase::Available(offer(0))).ends_with(". Signed by SolutionMAX"));
        assert_eq!([loaded(&offer(24_000_000), 0.46), loaded(&offer(0), 0.46)], ["11 of 24 MB", "46 %"]);
        assert_eq!(line(&Phase::Failed("No".into(), "Because".into())), "Because");
    }

    #[test]
    fn progress_makes_no_new_buttons() {
        let at = |f| Phase::Downloading(offer(1), f);
        assert!(is_same_step(&at(0.1), &at(0.9)));
        assert!(!is_same_step(&at(1.0), &Phase::Ready(offer(1))));
        assert!(!is_same_step(&Phase::UpToDate, &Phase::Checking));
    }
}
