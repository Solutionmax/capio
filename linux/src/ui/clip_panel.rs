//! The clipboard list (ClipboardPanel.swift on the Mac): opens at the mouse with its shortcut and nowhere else.
//! Type to search, arrows to move, Return pastes, Ctrl 1 to 9 pastes that line at once, Esc closes.
use crate::core::clips::{Clip, ClipFilter, ClipKind};
use crate::core::history::naming;
use crate::{clips, helper, prefs};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use uuid::Uuid;

const WIDTH: i32 = 380;
const HEIGHT: i32 = 470;
/// The picture next to a copied image fits a square this big, in logical pixels (decoded at three times that).
const THUMB: i32 = 52;
/// As much of a long text as two lines can ever show.
const PREVIEW_CHARS: usize = 220;

struct Panel {
    window: gtk::Window,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    pages: gtk::Stack,
    empty: gtk::Label,
    summary: gtk::Label,
    keys: gtk::Label,
    first_tab: gtk::ToggleButton,
    filter: ClipFilter,
    /// The clips on screen, in the order of the rows.
    shown: Vec<Clip>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    /// The small pictures by file name: the list is built again on every letter typed in the search field.
    static THUMBS: RefCell<std::collections::HashMap<String, gdk::Texture>> = RefCell::new(Default::default());
}

const CSS: &str = r#"
window.capio-clips { background: transparent; }
.capio-clips .cl-panel { background: @theme_bg_color; border-radius: 14px;
  border: 1px solid alpha(@theme_fg_color, 0.16); }
.capio-clips .cl-search { min-height: 30px; border-radius: 8px; margin: 12px 12px 8px; }
.capio-clips .cl-tabs { margin: 0 12px 8px; }
.capio-clips .cl-tabs button { min-height: 26px; padding: 0 8px; font-size: 12.5px; }
.capio-clips list { background: transparent; }
.capio-clips list > row { padding: 7px 8px; margin: 1px 6px; border-radius: 9px; color: @theme_fg_color; }
.capio-clips list > row:selected { background: alpha(@capio_accent, 0.12);
  box-shadow: inset 0 0 0 1.5px @capio_accent; }
.capio-clips .cl-num { font-family: monospace; font-size: 11px; font-weight: 600; min-width: 20px;
  min-height: 20px; border-radius: 6px; background: alpha(@theme_fg_color, 0.08);
  color: alpha(@theme_fg_color, 0.6); }
.capio-clips row:selected .cl-num { background: @capio_accent; color: white; }
.capio-clips .cl-title { font-size: 13px; }
.capio-clips .cl-link { color: @capio_accent; }
.capio-clips .cl-sub { font-size: 11px; color: alpha(@theme_fg_color, 0.55); }
.capio-clips .cl-actions { opacity: 0; }
.capio-clips row:selected .cl-actions, .capio-clips row:hover .cl-actions { opacity: 1; }
.capio-clips .cl-actions button { min-width: 26px; min-height: 26px; padding: 0; }
.capio-clips .cl-actions button.on { color: @capio_accent; }
.capio-clips .cl-footer { font-family: monospace; font-size: 11.5px; font-weight: 500;
  color: alpha(@theme_fg_color, 0.6); min-height: 34px; padding: 0 14px;
  border-top: 1px solid alpha(@theme_fg_color, 0.12); }
.capio-clips .cl-empty { font-size: 12.5px; color: alpha(@theme_fg_color, 0.6); }
"#;

/// The shortcut: opens the list at the mouse, or closes it. Without "Remember the clipboard" (someone ran
/// `capio --clipboard`) it opens the setting instead.
pub fn toggle() {
    if !prefs::get().clip_on {
        crate::ui::settings_window::show(Some("clipboard"));
        return;
    }
    if PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| p.window.is_visible())) {
        close();
        return;
    }
    let window = ensure();
    // Outside the borrow: both calls run handlers that read the panel.
    let parts = PANEL.with(|p| p.borrow().as_ref().map(|p| (p.search.clone(), p.first_tab.clone())));
    let Some((search, first_tab)) = parts else { return };
    search.set_text("");
    first_tab.set_active(true);
    refresh();
    window.present();
    place(&window);
    helper::focus(&window);
    search.grab_focus();
}

fn close() {
    if let Some(w) = PANEL.with(|p| p.borrow().as_ref().map(|p| p.window.clone())) {
        w.set_visible(false);
    }
}

/// With its top left corner at the mouse, kept on the mouse's monitor. Ubuntu tells no app where the text
/// cursor of another app is.
fn place(window: &gtk::Window) {
    let Some((px, py)) = helper::pointer() else { return };
    let Some(display) = gdk::Display::default() else { return };
    let monitors = display.monitors();
    let all: Vec<gdk::Rectangle> = (0..monitors.n_items())
        .filter_map(|i| monitors.item(i)?.downcast::<gdk::Monitor>().ok())
        .map(|m| m.geometry())
        .collect();
    let inside = |g: &&gdk::Rectangle| px >= g.x() && px < g.x() + g.width() && py >= g.y() && py < g.y() + g.height();
    let Some(g) = all.iter().find(inside).or(all.first()) else { return };
    let (x, y) = spot((px, py), (g.x(), g.y(), g.width(), g.height()));
    helper::place(window, x, y);
}

/// Where the panel's corner goes for a mouse at `at` on a monitor (x, y, w, h): at the mouse, 8 from the edges.
fn spot(at: (i32, i32), monitor: (i32, i32, i32, i32)) -> (i32, i32) {
    let (mx, my, mw, mh) = monitor;
    let fit = |v: i32, from: i32, room: i32, size: i32| v.min(from + room - size - 8).max(from + 8);
    (fit(at.0, mx, mw, WIDTH), fit(at.1, my, mh, HEIGHT))
}

fn ensure() -> gtk::Window {
    if let Some(w) = PANEL.with(|p| p.borrow().as_ref().map(|p| p.window.clone())) {
        return w;
    }
    crate::ui::style::add(CSS);
    let window =
        gtk::Window::builder().decorated(false).resizable(false).default_width(WIDTH).default_height(HEIGHT).build();
    window.add_css_class("capio-clips");
    helper::tag(&window, "clipboard");
    window.set_hide_on_close(true);

    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    panel.add_css_class("cl-panel");
    panel.set_size_request(WIDTH, HEIGHT);
    let search = gtk::SearchEntry::builder().placeholder_text("Search the clipboard").build();
    search.set_key_capture_widget(Some(&window));
    search.add_css_class("cl-search");
    panel.append(&search);
    let (tabs, first_tab) = tabs();
    panel.append(&tabs);

    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).activate_on_single_click(true).build();
    let scroller =
        gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&list).build();
    let empty = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).build();
    empty.add_css_class("cl-empty");
    let pages = gtk::Stack::new();
    pages.add_named(&scroller, Some("list"));
    pages.add_named(&empty, Some("empty"));
    panel.append(&pages);

    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    footer.add_css_class("cl-footer");
    let summary = gtk::Label::builder().xalign(0.0).hexpand(true).build();
    let keys = gtk::Label::new(None);
    footer.append(&summary);
    footer.append(&keys);
    panel.append(&footer);
    window.set_child(Some(&panel));

    search.connect_search_changed(|_| refresh());
    list.connect_row_activated(|_, row| pick(row.index()));
    let controller = gtk::EventControllerKey::new();
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    controller.connect_key_pressed(|_, key, _, mods| on_key(key, mods));
    window.add_controller(controller);
    // Closes when another window takes the keyboard.
    window.connect_is_active_notify(|w| {
        if !w.is_active() && w.is_visible() {
            close();
        }
    });
    let again = || {
        if PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| p.window.is_visible())) {
            refresh();
        }
    };
    clips::connect_changed(again);

    PANEL.with(|p| {
        *p.borrow_mut() = Some(Panel {
            window: window.clone(),
            search,
            list,
            scroller,
            pages,
            empty,
            summary,
            keys,
            first_tab,
            filter: ClipFilter::All,
            shown: Vec::new(),
        })
    });
    window
}

fn tabs() -> (gtk::Box, gtk::ToggleButton) {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("linked");
    bar.add_css_class("cl-tabs");
    bar.set_homogeneous(true);
    let mut first: Option<gtk::ToggleButton> = None;
    for (filter, title) in ClipFilter::ALL {
        let b = gtk::ToggleButton::with_label(title);
        b.set_focusable(false);
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => {
                b.set_active(true);
                first = Some(b.clone());
            }
        }
        b.connect_toggled(move |b| {
            if b.is_active() {
                let changed = PANEL.with(|p| p.borrow_mut().as_mut().map(|p| std::mem::replace(&mut p.filter, filter) != filter));
                if changed == Some(true) {
                    refresh();
                }
            }
        });
        bar.append(&b);
    }
    (bar, first.expect("five tabs"))
}

fn on_key(key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
    let digit = key.to_unicode().and_then(|c| c.to_digit(10)).filter(|d| (1..=9).contains(d));
    match key {
        gdk::Key::Escape => close(),
        gdk::Key::Up => step(-1),
        gdk::Key::Down => step(1),
        gdk::Key::Return | gdk::Key::KP_Enter => pick(selected()),
        _ if mods.contains(gdk::ModifierType::CONTROL_MASK) && digit.is_some() => pick(digit.unwrap_or(1) as i32 - 1),
        _ => return glib::Propagation::Proceed,
    }
    glib::Propagation::Stop
}

fn selected() -> i32 {
    PANEL.with(|p| p.borrow().as_ref().and_then(|p| p.list.selected_row()).map(|r| r.index()).unwrap_or(-1))
}

/// Moves the selection a row up or down and keeps it in view.
fn step(by: i32) {
    PANEL.with(|p| {
        let p = p.borrow();
        let Some(p) = p.as_ref().filter(|p| !p.shown.is_empty()) else { return };
        let Some(row) = p.list.row_at_index((selected() + by).clamp(0, p.shown.len() as i32 - 1)) else { return };
        p.list.select_row(Some(&row));
        if let Some(b) = row.compute_bounds(&p.list) {
            p.scroller.vadjustment().clamp_page(f64::from(b.y()), f64::from(b.y() + b.height()));
        }
    });
}

/// Row `index` was chosen: the list goes, the clip goes on the clipboard and into the app underneath.
fn pick(index: i32) {
    let clip = PANEL.with(|p| p.borrow().as_ref().and_then(|p| p.shown.get(usize::try_from(index).ok()?).cloned()));
    let Some(clip) = clip else { return };
    close();
    clips::paste(&clip);
}

fn refresh() {
    PANEL.with(|p| {
        let mut p = p.borrow_mut();
        let Some(p) = p.as_mut() else { return };
        let prefs = prefs::get();
        let query = p.search.text().to_string();
        let (shown, total) =
            clips::with(|c| (c.shown(p.filter, &query).into_iter().cloned().collect::<Vec<_>>(), c.items.len()));
        while let Some(row) = p.list.row_at_index(0) {
            p.list.remove(&row);
        }
        for (i, clip) in shown.iter().enumerate() {
            p.list.append(&row(i, clip));
        }
        if let Some(first) = p.list.row_at_index(0) {
            p.list.select_row(Some(&first));
        }
        p.scroller.vadjustment().set_value(0.0);
        p.empty.set_text(if total == 0 {
            "Nothing copied yet.\nCopy something and it shows up here."
        } else {
            "No clips found."
        });
        p.pages.set_visible_child_name(if shown.is_empty() { "empty" } else { "list" });
        p.summary.set_text(&summary(total, prefs.clip_days));
        p.keys.set_text(if prefs.clip_paste { "Enter paste" } else { "Enter copy" });
        p.shown = shown;
    });
}

/// "42 items · 30 days", as in the footer.
fn summary(total: usize, days: u32) -> String {
    let items = if total == 1 { "1 item".to_string() } else { format!("{total} items") };
    match days {
        0 => items,
        1 => format!("{items} · 1 day"),
        n => format!("{items} · {n} days"),
    }
}

/// One line of the text for the row: line breaks and runs of spaces become one space.
fn preview(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars().take(PREVIEW_CHARS).collect()
}

fn row(index: usize, clip: &Clip) -> gtk::Widget {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let num = gtk::Label::new(Some(&if index < 9 { (index + 1).to_string() } else { String::new() }));
    num.add_css_class("cl-num");
    num.set_valign(gtk::Align::Center);
    num.set_opacity(if index < 9 { 1.0 } else { 0.0 });
    line.append(&num);

    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    let title = match clip.kind {
        ClipKind::Text => preview(&clip.text),
        ClipKind::Image => format!("Image, {}", clip.text),
    };
    let title = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .lines(2)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(30)
        .build();
    title.add_css_class("cl-title");
    if clip.is_link() {
        title.add_css_class("cl-link");
    }
    words.append(&title);
    let when = naming::when(clip.date);
    let sub = if clip.app.is_empty() { when } else { format!("{} · {when}", clip.app) };
    let sub = gtk::Label::builder().label(sub).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    sub.add_css_class("cl-sub");
    words.append(&sub);
    line.append(&words);

    if clip.kind == ClipKind::Image {
        // An Image, not a Picture: a Picture grows to the size of what it shows.
        let thumb = gtk::Image::new();
        thumb.set_pixel_size(THUMB);
        thumb.set_valign(gtk::Align::Center);
        load_thumb(clip, &thumb);
        line.append(&thumb);
    }

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    actions.add_css_class("cl-actions");
    actions.set_valign(gtk::Align::Center);
    let id: Uuid = clip.id;
    let pin = small_button("view-pin-symbolic", if clip.pinned { "Unpin" } else { "Pin: keep it on top, never cleaned up" });
    if clip.pinned {
        pin.add_css_class("on");
        // A pinned clip shows its pin all the time.
        actions.set_opacity(1.0);
    }
    pin.connect_clicked(move |_| clips::toggle_pin(id));
    let delete = small_button("user-trash-symbolic", "Remove from the list");
    delete.connect_clicked(move |_| clips::remove(id));
    actions.append(&pin);
    actions.append(&delete);
    line.append(&actions);
    line.upcast()
}

fn small_button(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::builder().icon_name(icon).tooltip_text(tip).has_frame(false).build();
    b.set_focusable(false);
    b
}

/// The picture, made small on another thread, once per file.
fn load_thumb(clip: &Clip, into: &gtk::Image) {
    if let Some(texture) = THUMBS.with(|t| t.borrow().get(&clip.image).cloned()) {
        into.set_paintable(Some(&texture));
        return;
    }
    let (name, path) = (clip.image.clone(), clips::image_path(clip));
    let target = into.downgrade();
    glib::spawn_future_local(async move {
        let small = gio::spawn_blocking(move || {
            image::open(&path).ok().map(|i| i.thumbnail(THUMB as u32 * 3, THUMB as u32 * 3).to_rgba8())
        })
        .await
        .ok()
        .flatten();
        if let Some(img) = small {
            let shown = target.upgrade();
            let (w, h) = img.dimensions();
            let bytes = glib::Bytes::from_owned(img.into_raw());
            let texture = gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8a8, &bytes, w as usize * 4);
            if let Some(shown) = shown {
                shown.set_paintable(Some(&texture));
            }
            THUMBS.with(|t| {
                let mut t = t.borrow_mut();
                // ponytail: emptied when it grows past the longest list Settings allows, not per removed clip.
                if t.len() > 256 {
                    t.clear();
                }
                t.insert(name, texture.upcast());
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_stays_on_the_monitor() {
        let monitor = (1920, 0, 1920, 1080);
        assert_eq!(spot((2500, 300), monitor), (2500, 300), "at the mouse when there is room");
        assert_eq!(spot((3830, 1070), monitor), (1920 + 1920 - WIDTH - 8, 1080 - HEIGHT - 8), "pushed in at the corner");
        assert_eq!(spot((1921, 1), monitor), (1928, 8));
    }

    #[test]
    fn footer_and_preview_words() {
        assert_eq!(summary(42, 30), "42 items · 30 days");
        assert_eq!(summary(1, 1), "1 item · 1 day");
        assert_eq!(summary(0, 0), "0 items");
        assert_eq!(preview("Hi Mara,\n\n  the invoice\tis attached."), "Hi Mara, the invoice is attached.");
        assert_eq!(preview(&"é".repeat(500)).chars().count(), PREVIEW_CHARS);
    }
}
