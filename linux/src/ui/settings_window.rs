//! Mirrors Capio/SettingsView.swift: the settings window, with a list of pages on the left and one page on the right. It
//! stays on the page it was left on; a page is made again whenever it shows, so it has what changed elsewhere.
use crate::ui::clear_window::{ClearWindow, at_quit};
use crate::ui::fade::Fade;
use crate::ui::glyphs::{self, Glyph};
use crate::ui::{scenery, settings_parts as parts, style};
use crate::ui::{settings_camera, settings_clipboard, settings_general, settings_inks, settings_look, settings_media, settings_sharing, settings_shortcuts, settings_updates};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};

const WIDTH: i32 = 860;
/// The smallest and the largest it gets; a page that is longer scrolls.
const LOW: f64 = 452.0;
const HIGH: f64 = 590.0;
/// Around the sheet, with its line.
const AROUND: i32 = 2 * (12 + 1);
/// How wide the rows are.
const ROWS_WIDTH: i32 = WIDTH - 212 - 12 - 2 * 26;

/// The pages, in the order of the list on the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    General,
    Look,
    Screenshots,
    Recording,
    Clipboard,
    Sharing,
    Shortcuts,
    Updates,
}

impl Tab {
    const ALL: [Tab; 8] =
        [Tab::General, Tab::Look, Tab::Screenshots, Tab::Recording, Tab::Clipboard, Tab::Sharing, Tab::Shortcuts, Tab::Updates];

    /// What the rest of Capio calls it. "screencasts" is what it was before 1.0.
    fn named(name: &str) -> Tab {
        match name {
            "look" => Tab::Look,
            "screenshots" => Tab::Screenshots,
            "recording" | "screencasts" => Tab::Recording,
            "clipboard" => Tab::Clipboard,
            "sharing" => Tab::Sharing,
            "shortcuts" => Tab::Shortcuts,
            "updates" => Tab::Updates,
            _ => Tab::General,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Look => "Appearance",
            Tab::Screenshots => "Screenshots",
            Tab::Recording => "Recording",
            Tab::Clipboard => "Clipboard",
            Tab::Sharing => "Sharing",
            Tab::Shortcuts => "Shortcuts",
            Tab::Updates => "Updates",
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Tab::General => Glyph::Sliders,
            Tab::Look => Glyph::Look,
            Tab::Screenshots => Glyph::Photo,
            Tab::Recording => Glyph::Video,
            Tab::Clipboard => Glyph::Clip,
            Tab::Sharing => Glyph::Share,
            Tab::Shortcuts => Glyph::Keys,
            Tab::Updates => Glyph::Fresh,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    fn rows(self, window: &gtk::Window) -> gtk::Box {
        match self {
            Tab::General => settings_general::page(window),
            Tab::Look => settings_look::look_page(),
            Tab::Screenshots => settings_look::screenshots_page(),
            Tab::Recording => settings_media::page(),
            Tab::Clipboard => settings_clipboard::page(window),
            Tab::Sharing => settings_sharing::page(),
            Tab::Shortcuts => settings_shortcuts::page(window),
            Tab::Updates => settings_updates::page(),
        }
    }
}

struct Settings {
    clear: ClearWindow,
    items: Vec<gtk::Button>,
    patch: gtk::Box,
    title: gtk::Label,
    scroller: gtk::ScrolledWindow,
    tab: Cell<Tab>,
}

thread_local! {
    static SETTINGS: RefCell<Option<std::rc::Rc<Settings>>> = const { RefCell::new(None) };
}

const CSS: &str = r#"
.set-app { font-size: 14px; font-weight: 600; }
button.set-item { all: unset; min-height: 42px; padding: 0 13px; border-radius: 16px; font-size: 14px; font-weight: 600;
  transition: background-color 120ms ease-out, transform 160ms cubic-bezier(0.3, 1.6, 0.5, 1); }
button.set-item:hover:not(.on) { background-color: alpha(@pane_ink, 0.06); }
button.set-item:active { transform: scale(0.98); }
button.set-item:focus-visible { outline: 2px solid @accent_text; outline-offset: -2px; }
.set-here { min-height: 42px; border-radius: 16px; background: @tile; transition: transform 320ms cubic-bezier(0.3, 1.35, 0.5, 1);
  box-shadow: inset 0 0 0 1px @pane_line, 0 3px 12px rgba(4,18,28,0.1); }
.set-sheet { border-radius: 24px; background: @tile; border: 1px solid alpha(@pane_ink, 0.1); }
.set-title { font-size: 26px; font-weight: 700; letter-spacing: -0.6px; }
.set-sheet scrolledwindow, .set-sheet viewport { background: none; border: none; }
.set-sheet undershoot, .set-sheet overshoot { background: none; box-shadow: none; }
.capio-settings windowcontrols { margin: 0; padding: 0; }
.capio-settings windowcontrols button { all: unset; min-width: 28px; min-height: 28px; margin-left: 6px; border-radius: 14px; -gtk-icon-size: 16px;
  color: @pane_ink; background-color: alpha(@pane_ink, 0.08); transition: background-color 120ms ease-out; }
.capio-settings windowcontrols button > image { background: none; box-shadow: none; }
.capio-settings windowcontrols button:hover { background-color: alpha(@pane_ink, 0.16); }
.capio-settings windowcontrols button:focus-visible { outline: 2px solid @accent_text; outline-offset: 2px; }
"#;

/// Opens Settings, on `tab` when the caller needs that page: "general", "look", "screenshots", "recording", "clipboard",
/// "sharing", "shortcuts" or "updates".
pub fn show(tab: Option<&str>) {
    let settings = SETTINGS.with(|s| s.borrow_mut().get_or_insert_with(build).clone());
    let was_hidden = !settings.clear.window.is_visible();
    let next = tab.map_or(settings.tab.get(), Tab::named);
    if was_hidden || next != settings.tab.get() {
        settings.go(next);
    }
    settings.clear.open();
}

/// The height of the page changed: a line got other words. Once they have their size.
pub fn fit_soon() {
    glib::idle_add_local_once(|| {
        if let Some(s) = SETTINGS.with(|s| s.borrow().clone()) {
            s.fit();
        }
    });
}

impl Settings {
    fn go(&self, tab: Tab) {
        let up = tab.index() < self.tab.get().index();
        self.tab.set(tab);
        settings_shortcuts::stop_listening();
        self.title.set_text(tab.title());
        for (i, b) in self.items.iter().enumerate() {
            let on = i == tab.index();
            if on { b.add_css_class("on") } else { b.remove_css_class("on") }
            b.update_state(&[gtk::accessible::State::Selected(Some(on))]);
        }
        (0..Tab::ALL.len()).for_each(|i| self.patch.remove_css_class(&format!("at{i}")));
        self.patch.add_css_class(&format!("at{}", tab.index()));
        let rows = tab.rows(&self.clear.window);
        rows.set_margin_top(14);
        rows.set_margin_bottom(26);
        rows.set_margin_start(26);
        rows.set_margin_end(26);
        if up {
            rows.add_css_class("goes-up");
        }
        self.scroller.set_child(Some(&rows));
        self.scroller.vadjustment().set_value(0.0);
        self.fit();
    }

    fn fit(&self) {
        let Some(rows) = self.scroller.child().and_then(|v| v.first_child()) else { return };
        // The margins of the rows count too.
        let (_, natural, ..) = rows.measure(gtk::Orientation::Vertical, ROWS_WIDTH + 52);
        // The letters of this computer decide how high the title is.
        let above = self.title.parent().map_or(0, |top| top.measure(gtk::Orientation::Vertical, -1).1);
        self.clear.grow(f64::from(natural + above + AROUND).clamp(LOW, HIGH));
    }
}

fn build() -> std::rc::Rc<Settings> {
    style::add(parts::CSS);
    let spots: String = (0..Tab::ALL.len()).map(|i| format!(".set-here.at{i} {{ transform: translateY({}px); }}\n", 44 * i)).collect();
    let pages = [settings_look::CSS, settings_inks::CSS, settings_camera::CSS, settings_shortcuts::CSS, settings_updates::CSS];
    style::add(&[CSS, &pages.concat(), &settings_look::dots_css(), &settings_camera::bubble_css(), &parts::melt_css(), &spots].concat());

    let patch = gtk::Box::builder().valign(gtk::Align::Start).can_target(false).build();
    patch.add_css_class("set-here");
    let title = gtk::Label::builder().xalign(0.0).hexpand(true).accessible_role(gtk::AccessibleRole::Heading).build();
    title.add_css_class("set-title");
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    let items: Vec<gtk::Button> = Tab::ALL.iter().map(|t| item(*t)).collect();

    let whole = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    whole.append(&side(&items, &patch));
    whole.append(&sheet(&title, &scroller));
    let clear = ClearWindow::new("Capio Settings", WIDTH, HIGH as i32, &whole);
    clear.window.add_css_class("capio-settings");
    clear.window.add_controller(page_keys());
    clear.window.connect_close_request(|_| {
        settings_shortcuts::stop_listening();
        glib::Propagation::Proceed
    });
    // Nothing of a page stays behind a closed window: no camera, no microphone.
    let page = scroller.downgrade();
    clear.window.connect_hide(move |_| {
        if let Some(s) = page.upgrade() {
            s.set_child(None::<&gtk::Widget>);
        }
    });
    at_quit(|| {
        if let Some(s) = SETTINGS.take() {
            s.clear.window.destroy();
        }
    });
    std::rc::Rc::new(Settings { clear, items, patch, title, scroller, tab: Cell::new(Tab::General) })
}

/// One page in the list.
fn item(tab: Tab) -> gtk::Button {
    let inside = gtk::Box::new(gtk::Orientation::Horizontal, 11);
    inside.append(&glyphs::image(tab.glyph(), 20));
    inside.append(&gtk::Label::new(Some(tab.title())));
    let b = gtk::Button::builder().child(&inside).accessible_role(gtk::AccessibleRole::Tab).build();
    b.add_css_class("set-item");
    parts::say(&b, tab.title(), &format!("{} (Ctrl {})", tab.title(), tab.index() + 1));
    b.connect_clicked(move |_| go(tab));
    b
}

fn go(tab: Tab) {
    if let Some(s) = SETTINGS.with(|s| s.borrow().clone()).filter(|s| s.tab.get() != tab) {
        s.go(tab);
    }
}

/// The name of the app and the list, with the light patch behind the page that shows.
fn side(items: &[gtk::Button], patch: &gtk::Box) -> gtk::Box {
    let icon = gtk::DrawingArea::builder().content_width(20).content_height(20).valign(gtk::Align::Center).build();
    icon.set_accessible_role(gtk::AccessibleRole::Presentation);
    icon.set_draw_func(|_, cr, _, _| scenery::draw_mark(cr, 20.0, scenery::INDIGO));
    let name = gtk::Label::new(Some("Capio"));
    name.add_css_class("set-app");
    let top = gtk::Box::builder().spacing(11).margin_start(13).height_request(44).build();
    let controls = gtk::WindowControls::new(gtk::PackType::Start);
    controls.bind_property("empty", &controls, "visible").invert_boolean().sync_create().build();
    top.append(&controls);
    top.append(&icon);
    top.append(&name);

    let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).accessible_role(gtk::AccessibleRole::TabList).build();
    items.iter().for_each(|b| list.append(b));
    let stack = gtk::Overlay::builder().child(patch).valign(gtk::Align::Start).build();
    stack.add_overlay(&list);
    stack.set_measure_overlay(&list, true);
    let side = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(190).build();
    side.set_margin_start(12);
    side.set_margin_top(12);
    side.set_margin_end(10);
    side.append(&top);
    side.append(&stack);
    side
}

/// The sheet on the right: the name of the page and its rows. A long page scrolls under its name.
fn sheet(title: &gtk::Label, scroller: &gtk::ScrolledWindow) -> gtk::Box {
    let top = gtk::Box::builder().height_request(30).build();
    top.set_margin_top(21);
    top.set_margin_start(26);
    top.set_margin_end(16);
    top.append(title);
    let controls = gtk::WindowControls::builder().side(gtk::PackType::End).valign(gtk::Align::Center).build();
    top.append(&controls);
    let sheet = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).overflow(gtk::Overflow::Hidden).build();
    sheet.add_css_class("set-sheet");
    sheet.set_margin_top(12);
    sheet.set_margin_bottom(12);
    sheet.set_margin_end(12);
    sheet.append(&top);
    sheet.append(&Fade::new(scroller));
    sheet
}

/// Ctrl 1 to Ctrl 8, in the order of the list. The focus goes along: Tab goes on from the page that shows.
fn page_keys() -> gtk::ShortcutController {
    let keys = gtk::ShortcutController::new();
    for tab in Tab::ALL {
        let open = gtk::CallbackAction::new(move |_, _| {
            go(tab);
            if let Some(b) = SETTINGS.with(|s| s.borrow().as_ref().map(|s| s.items[tab.index()].clone())) {
                b.grab_focus();
            }
            glib::Propagation::Stop
        });
        keys.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(&format!("<Control>{}", tab.index() + 1)), Some(open)));
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_the_rest_of_capio_uses_opens_its_page() {
        assert_eq!(Tab::named("screencasts"), Tab::Recording, "the name from before 1.0");
        assert_eq!([Tab::named("sharing"), Tab::named("clipboard"), Tab::named("?")], [Tab::Sharing, Tab::Clipboard, Tab::General]);
        assert!(Tab::ALL.iter().enumerate().all(|(i, t)| t.index() == i));
        assert!(Tab::ALL.iter().all(|t| Tab::named(&t.title().to_lowercase()) == *t || *t == Tab::Look));
    }
}
