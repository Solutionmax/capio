//! Mirrors Capio/HistoryView.swift: the overview under the top bar icon. OWNER: data agent (A).
use crate::core::history::{self, naming, CaptureKind, CaptureRecord};
use crate::core::shortcuts::Shortcut;
use crate::ui::{clipboard, desktop, thumbnails};
use crate::{helper, library, prefs};
use chrono::Utc;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::time::{Duration, Instant};

const WIDTH: i32 = 364;
const HEIGHT: i32 = 540;
/// A click on the top bar button first takes the focus away (which closes the overview); that same click
/// must not open it again.
const REOPEN_GUARD: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Kind(CaptureKind),
    Public,
}

struct Overview {
    window: gtk::Window,
    search: gtk::SearchEntry,
    grid: gtk::FlowBox,
    pages: gtk::Stack,
    empty_title: gtk::Label,
    empty_text: gtk::Label,
    folder: gtk::Label,
    summary: gtk::Label,
    filter: Filter,
    by_size: bool,
}

thread_local! {
    static OVERVIEW: RefCell<Option<Overview>> = const { RefCell::new(None) };
    static CLOSED_AT: RefCell<Option<Instant>> = const { RefCell::new(None) };
    /// A menu of the overview is open; on X11 it takes the focus from the overview, which must stay.
    static MENU_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const CSS: &str = r#"
window.capio-overview { background: transparent; }
.capio-overview .ov-panel { background: @theme_bg_color; border-radius: 14px;
  border: 1px solid alpha(@theme_fg_color, 0.16); }
.capio-overview .ov-search { min-height: 30px; border-radius: 8px; }
.capio-overview button.ov-icon { min-width: 26px; min-height: 30px; padding: 0; }
.capio-overview .ov-tabs button { min-height: 26px; padding: 0 8px; font-size: 12.5px; }
.capio-overview flowboxchild { padding: 0; }
.capio-overview .ov-thumb { border-radius: 8px; background: alpha(@theme_fg_color, 0.05);
  box-shadow: inset 0 0 0 1px alpha(black, 0.2); }
.capio-overview .ov-tile:hover .ov-thumb { box-shadow: inset 0 0 0 2.5px @capio_accent; }
.capio-overview .ov-chip { font-family: monospace; font-size: 10.5px; font-weight: 600; color: white;
  background: alpha(black, 0.65); border-radius: 4px; padding: 0 5px; margin: 6px; min-height: 16px; }
.capio-overview .ov-public { font-size: 10.5px; font-weight: 600; color: white; background: @capio_accent;
  border-radius: 4px; padding: 0 6px; margin: 6px; min-height: 17px; }
.capio-overview .ov-play { background: alpha(white, 0.92); color: #1C1C1C; border-radius: 17px;
  min-width: 34px; min-height: 34px; }
.capio-overview .ov-when { font-size: 12px; color: alpha(@theme_fg_color, 0.6); }
.capio-overview .ov-left { font-size: 11.5px; font-weight: 500; color: @capio_accent; }
.capio-overview .ov-footer { font-family: monospace; font-size: 11.5px; font-weight: 500;
  color: alpha(@theme_fg_color, 0.6); min-height: 36px; padding: 0 14px;
  border-top: 1px solid alpha(@theme_fg_color, 0.12); }
.capio-overview .ov-footer button { padding: 0; min-height: 0; }
.capio-overview .ov-empty-title { font-size: 14px; font-weight: 600; }
.capio-overview .ov-empty-text { font-size: 12px; color: alpha(@theme_fg_color, 0.6); }
"#;

/// Opens the overview, or closes it when it is open. `anchor`: top bar icon position (global logical), if known.
pub fn toggle(anchor: Option<(i32, i32)>) {
    let open = OVERVIEW.with(|o| o.borrow().as_ref().is_some_and(|o| o.window.is_visible()));
    if open {
        close();
        return;
    }
    if CLOSED_AT.with(|c| c.borrow().is_some_and(|t| t.elapsed() < REOPEN_GUARD)) {
        return;
    }
    show(anchor);
}

fn close() {
    let window = OVERVIEW.with(|o| o.borrow().as_ref().map(|o| o.window.clone()));
    if let Some(w) = window.filter(|w| w.is_visible()) {
        CLOSED_AT.with(|c| *c.borrow_mut() = Some(Instant::now()));
        w.set_visible(false);
    }
}

fn show(anchor: Option<(i32, i32)>) {
    let window = ensure();
    // The folder may have changed while the overview was closed (Files, a terminal): look again.
    refresh();
    window.present();
    place(&window, anchor);
    helper::focus(&window);
}

/// Under the top bar button, kept on its monitor; centred without a button.
fn place(window: &gtk::Window, anchor: Option<(i32, i32)>) {
    let Some(geo) = crate::ui::toast::monitor_geometry() else { return };
    let (x, y) = match anchor {
        Some((ax, ay)) => {
            let max_x = geo.x() + geo.width() - WIDTH - 8;
            ((ax - WIDTH / 2).clamp(geo.x() + 8, max_x.max(geo.x() + 8)), ay + 6)
        }
        None => (geo.x() + (geo.width() - WIDTH) / 2, geo.y() + (geo.height() - HEIGHT) / 2),
    };
    helper::place(window, x, y);
}

fn ensure() -> gtk::Window {
    if let Some(w) = OVERVIEW.with(|o| o.borrow().as_ref().map(|o| o.window.clone())) {
        return w;
    }
    crate::ui::style::add(CSS);
    let window = gtk::Window::builder()
        .decorated(false)
        .resizable(false)
        .default_width(WIDTH)
        .default_height(HEIGHT)
        .build();
    window.add_css_class("capio-overview");
    helper::tag(&window, "history");
    window.set_hide_on_close(true);

    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    panel.add_css_class("ov-panel");
    panel.set_size_request(WIDTH, HEIGHT);
    let search = gtk::SearchEntry::builder().placeholder_text("Search text in captures").hexpand(true).build();
    // Typing in the open overview searches at once, as on the Mac.
    search.set_key_capture_widget(Some(&window));
    search.add_css_class("ov-search");
    panel.append(&top_row(&search, &window));
    panel.append(&tabs());

    let grid = gtk::FlowBox::builder()
        .min_children_per_line(2)
        .max_children_per_line(2)
        .homogeneous(true)
        .column_spacing(12)
        .row_spacing(10)
        .selection_mode(gtk::SelectionMode::None)
        .valign(gtk::Align::Start)
        .margin_start(12)
        .margin_end(12)
        .margin_top(2)
        .margin_bottom(12)
        .build();
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&grid).build();
    let (empty, empty_title, empty_text) = empty_page();
    let pages = gtk::Stack::new();
    pages.add_named(&scroller, Some("grid"));
    pages.add_named(&empty, Some("empty"));
    panel.append(&pages);

    let (footer, folder, summary) = footer();
    panel.append(&footer);
    window.set_child(Some(&panel));

    search.connect_search_changed(|_| refresh());
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, key, _, _| {
        if key == gdk::Key::Escape {
            close();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);
    // Closes when another window takes the keyboard, like the Mac popover.
    window.connect_is_active_notify(|w| {
        if !w.is_active() && w.is_visible() && !MENU_OPEN.with(|m| m.get()) {
            close();
        }
    });
    library::connect_changed(refresh_if_open);
    prefs::connect_changed(refresh_if_open);

    OVERVIEW.with(|o| {
        *o.borrow_mut() = Some(Overview {
            window: window.clone(),
            search,
            grid,
            pages,
            empty_title,
            empty_text,
            folder,
            summary,
            filter: Filter::All,
            by_size: false,
        })
    });
    window
}

fn top_row(search: &gtk::SearchEntry, window: &gtk::Window) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.set_margin_top(12);
    row.set_margin_start(12);
    row.set_margin_end(10);
    row.set_margin_bottom(10);
    row.append(search);

    let sort = gio::SimpleAction::new_stateful("sort", Some(glib::VariantTy::STRING), &"date".to_variant());
    sort.connect_activate(|a, value| {
        let Some(v) = value.and_then(|v| v.str().map(str::to_string)) else { return };
        a.set_state(&v.to_variant());
        with(|o| o.by_size = v == "size");
        refresh();
    });
    let group = gio::SimpleActionGroup::new();
    group.add_action(&sort);
    window.insert_action_group("ov", Some(&group));
    let menu = gio::Menu::new();
    let choices = gio::Menu::new();
    choices.append(Some("Date"), Some("ov.sort::date"));
    choices.append(Some("Size"), Some("ov.sort::size"));
    menu.append_section(Some("Sort by"), &choices);
    let sort_button = gtk::MenuButton::builder()
        .icon_name("view-sort-descending-symbolic")
        .menu_model(&menu)
        .tooltip_text("Sort")
        .has_frame(false)
        .build();
    sort_button.add_css_class("ov-icon");
    sort_button.connect_active_notify(|b| MENU_OPEN.with(|m| m.set(b.is_active())));
    row.append(&sort_button);

    let gear = gtk::Button::builder().icon_name("emblem-system-symbolic").tooltip_text("Settings").has_frame(false).build();
    gear.add_css_class("ov-icon");
    gear.connect_clicked(|_| {
        close();
        crate::ui::settings_window::show(None);
    });
    row.append(&gear);
    row
}

fn tabs() -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("linked");
    bar.add_css_class("ov-tabs");
    bar.set_homogeneous(false);
    bar.set_margin_start(12);
    bar.set_margin_end(12);
    bar.set_margin_bottom(10);
    let items = [
        ("All", Filter::All),
        ("Screenshots", Filter::Kind(CaptureKind::Screenshot)),
        ("Screencasts", Filter::Kind(CaptureKind::Screencast)),
        ("GIFs", Filter::Kind(CaptureKind::Gif)),
        ("Public", Filter::Public),
    ];
    let mut first: Option<gtk::ToggleButton> = None;
    for (label, filter) in items {
        let b = gtk::ToggleButton::with_label(label);
        b.set_hexpand(true);
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => {
                b.set_active(true);
                first = Some(b.clone());
            }
        }
        b.connect_toggled(move |b| {
            if b.is_active() {
                with(|o| o.filter = filter);
                refresh();
            }
        });
        bar.append(&b);
    }
    bar
}

fn empty_page() -> (gtk::Box, gtk::Label, gtk::Label) {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    page.set_valign(gtk::Align::Center);
    let icon = gtk::Image::from_icon_name("net.solutionmax.capio");
    icon.set_pixel_size(44);
    icon.set_opacity(0.9);
    let title = gtk::Label::new(None);
    title.add_css_class("ov-empty-title");
    let text = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).max_width_chars(36).build();
    text.add_css_class("ov-empty-text");
    page.append(&icon);
    page.append(&title);
    page.append(&text);
    (page, title, text)
}

fn footer() -> (gtk::Box, gtk::Label, gtk::Label) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.add_css_class("ov-footer");
    let folder = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::Middle).xalign(0.0).build();
    let open = gtk::Button::builder().child(&folder).has_frame(false).tooltip_text("Open Capio Folder").hexpand(true).build();
    open.connect_clicked(|_| {
        close();
        desktop::open_folder(&prefs::folder());
    });
    let summary = gtk::Label::new(None);
    row.append(&open);
    row.append(&summary);
    (row, folder, summary)
}

fn with(f: impl FnOnce(&mut Overview)) {
    OVERVIEW.with(|o| {
        if let Some(o) = o.borrow_mut().as_mut() {
            f(o)
        }
    });
}

fn refresh_if_open() {
    if OVERVIEW.with(|o| o.borrow().as_ref().is_some_and(|o| o.window.is_visible())) {
        refresh();
    }
}

/// Only captures still in the folder. Hidden, not forgotten: a file put back shows again,
/// and a link on a hidden capture still comes down after its week.
fn refresh() {
    let Some((filter, by_size, query)) =
        OVERVIEW.with(|o| o.borrow().as_ref().map(|o| (o.filter, o.by_size, o.search.text().to_string())))
    else {
        return;
    };
    let on_disk: Vec<CaptureRecord> = library::records().into_iter().filter(library::exists).collect();
    let kind = match filter {
        Filter::Kind(k) => Some(k),
        _ => None,
    };
    let mut items = history::filter(&on_disk, kind, &query, filter == Filter::Public);
    if by_size {
        items.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    }
    let public = on_disk.iter().filter(|r| r.link.is_some()).count();
    let (title, text) = empty_words(filter, &query);
    let folder_markup = format!(
        "{} · <b>{}</b>",
        glib::markup_escape_text(&prefs::folder_display()),
        naming::size(history::total_bytes(&items))
    );
    let summary = format!("{} captures · {public} public", on_disk.len());
    OVERVIEW.with(|o| {
        let o = o.borrow();
        let Some(o) = o.as_ref() else { return };
        o.folder.set_markup(&folder_markup);
        o.summary.set_text(&summary);
        o.empty_title.set_text(&title);
        o.empty_text.set_text(&text);
        o.grid.remove_all();
        // ponytail: every tile is built at once (thumbnails load lazily); a GridView with a model if thousands lag.
        for r in &items {
            o.grid.append(&tile(r));
        }
        o.pages.set_visible_child_name(if items.is_empty() { "empty" } else { "grid" });
    });
}

fn empty_words(filter: Filter, query: &str) -> (String, String) {
    if query.is_empty() && filter == Filter::Public {
        return ("Nothing is public".into(), "Right click a capture and choose Create External Link to share it.".into());
    }
    if query.is_empty() {
        let keys = Shortcut::parse(&prefs::shortcut("area")).map(|s| s.display());
        let text = keys
            .map(|k| format!("Press {k} and drag over what you want to capture.{}", crate::core::shortcuts::super_hint(&k)))
            .unwrap_or_else(|| "Click Capio in the top bar and drag over what you want to capture.".into());
        return ("No captures yet".into(), text);
    }
    (format!("Nothing matches \u{201C}{query}\u{201D}"), "Search looks in names, links and the text in your screenshots.".into())
}

/// Recordings say what they are; a screenshot needs no badge.
fn badge(r: &CaptureRecord) -> Option<String> {
    match r.kind {
        CaptureKind::Screenshot => None,
        CaptureKind::Gif => Some("GIF".into()),
        CaptureKind::Screencast => Some(r.duration.map(naming::duration).unwrap_or_else(|| "MP4".into())),
    }
}

fn chip(text: &str, css: &str, h: gtk::Align, v: gtk::Align) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(css);
    l.set_halign(h);
    l.set_valign(v);
    l
}

fn tile(r: &CaptureRecord) -> gtk::Box {
    let tile = gtk::Box::new(gtk::Orientation::Vertical, 0);
    tile.add_css_class("ov-tile");
    tile.set_tooltip_text(Some(&format!("{} · {}", r.file_name, naming::size(r.bytes))));

    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
    let thumb = gtk::Overlay::builder().child(&picture).overflow(gtk::Overflow::Hidden).build();
    thumb.add_css_class("ov-thumb");
    thumb.set_size_request(-1, 104);
    if r.kind == CaptureKind::Screencast {
        let play = gtk::Image::from_icon_name("media-playback-start-symbolic");
        play.add_css_class("ov-play");
        play.set_halign(gtk::Align::Center);
        play.set_valign(gtk::Align::Center);
        thumb.add_overlay(&play);
    }
    if let Some(b) = badge(r) {
        thumb.add_overlay(&chip(&b, "ov-chip", gtk::Align::Start, gtk::Align::End));
    }
    if r.bytes > 0 {
        thumb.add_overlay(&chip(&naming::size(r.bytes), "ov-chip", gtk::Align::End, gtk::Align::End));
    }
    if r.link.is_some() {
        let public = chip("Public", "ov-public", gtk::Align::End, gtk::Align::Start);
        public.set_tooltip_text(Some("Public link"));
        thumb.add_overlay(&public);
    }
    tile.append(&thumb);

    let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    line.set_size_request(-1, 24);
    line.set_margin_start(2);
    line.set_margin_end(2);
    let when = gtk::Label::builder().label(naming::when(r.created_at)).xalign(0.0).hexpand(true).build();
    when.add_css_class("ov-when");
    when.set_ellipsize(gtk::pango::EllipsizeMode::End);
    line.append(&when);
    if let Some(left) = r.link_time_left(Utc::now()) {
        let l = gtk::Label::new(Some(&left));
        l.add_css_class("ov-left");
        l.set_tooltip_text(Some("The public link ends by itself a week after it was made"));
        line.append(&l);
    }
    tile.append(&line);

    let weak = picture.downgrade();
    thumbnails::load(r, move |texture| {
        if let (Some(p), Some(t)) = (weak.upgrade(), texture) {
            p.set_paintable(Some(&t));
        }
    });

    let id = r.id;
    let clicks = gtk::GestureClick::new();
    clicks.set_button(0);
    clicks.connect_pressed(move |g, n, x, y| {
        let Some(r) = library::record(id) else { return };
        match (g.current_button(), n) {
            (gdk::BUTTON_SECONDARY, 1) => {
                if let Some(w) = g.widget() {
                    context_menu(&w, &r, x, y);
                }
            }
            (gdk::BUTTON_PRIMARY, 2) => desktop::open_file(&library::path(&r)),
            _ => {}
        }
    });
    tile.add_controller(clicks);
    tile
}

/// Plain text entries. Only Create External Link sends a capture to Amfora.
fn context_menu(tile: &gtk::Widget, r: &CaptureRecord, x: f64, y: f64) {
    let group = gio::SimpleActionGroup::new();
    let add = |name: &str, enabled: bool, run: Box<dyn Fn(&CaptureRecord)>| {
        let a = gio::SimpleAction::new(name, None);
        a.set_enabled(enabled);
        let r = r.clone();
        a.connect_activate(move |_, _| run(&r));
        group.add_action(&a);
    };
    let file = |r: &CaptureRecord| library::path(r);
    add("open", true, Box::new(move |r| desktop::open_file(&file(r))));
    add("reveal", true, Box::new(move |r| desktop::show_in_folder(&file(r))));
    add("copy-file", true, Box::new(move |r| clipboard::copy_file(&file(r))));
    add("copy-link", true, Box::new(|r| r.link.iter().for_each(|l| clipboard::copy_text(l))));
    add("open-link", true, Box::new(|r| r.link.iter().for_each(|l| desktop::open_uri(l))));
    add("delete-link", true, Box::new(library::delete_upload));
    // Off while the video is being trimmed: the link would get the old video.
    add("create-link", !library::is_trimming(r.id), Box::new(create_link));
    add("edit", true, Box::new(|r| {
        close();
        crate::capture::edit_image(r);
    }));
    add("pin", true, Box::new(|r| crate::capture::pin(r)));
    let has_text = r.ocr_text.as_deref().is_some_and(|t| !t.is_empty());
    add("copy-text", has_text, Box::new(|r| r.ocr_text.iter().for_each(|t| clipboard::copy_text(t))));
    add("trim", true, Box::new(|r| {
        close();
        crate::record::trim_window::open(r);
    }));
    add("delete", true, Box::new(library::delete));
    tile.insert_action_group("tile", Some(&group));

    let menu = gio::Menu::new();
    let section = |items: &[(&str, &str)]| {
        let s = gio::Menu::new();
        items.iter().for_each(|(label, action)| s.append(Some(label), Some(&format!("tile.{action}"))));
        menu.append_section(None, &s);
    };
    section(&[("Open File", "open"), ("Show in Folder", "reveal"), ("Copy File", "copy-file")]);
    if r.link.is_some() {
        section(&[("Copy Link", "copy-link"), ("Open Link", "open-link"), ("Delete External Link", "delete-link")]);
    } else {
        section(&[("Create External Link", "create-link")]);
    }
    match r.kind {
        CaptureKind::Screenshot => section(&[("Edit Image", "edit"), ("Pin to Screen", "pin"), ("Copy Text", "copy-text")]),
        CaptureKind::Screencast => section(&[("Trim Video", "trim")]),
        CaptureKind::Gif => {}
    }
    section(&[("Delete", "delete")]);

    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(tile);
    popover.set_has_arrow(false);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    // Unparented after the chosen entry ran, which needs the tile's actions.
    popover.connect_closed(|p| {
        MENU_OPEN.with(|m| m.set(false));
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    MENU_OPEN.with(|m| m.set(true));
    popover.popup();
}

fn create_link(r: &CaptureRecord) {
    if library::amfora_config().is_none() {
        close();
        crate::ui::settings_window::show(Some("sharing"));
        return;
    }
    // The overview sits above the notice; close it so "Link copied" is not hidden behind it.
    close();
    library::upload(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_say_what_a_recording_is() {
        let at = Utc::now();
        let shot = CaptureRecord::new("a.png".into(), CaptureKind::Screenshot, at, 1, 1, 1, None);
        let gif = CaptureRecord::new("a.gif".into(), CaptureKind::Gif, at, 1, 1, 1, Some(3.0));
        let video = CaptureRecord::new("a.mp4".into(), CaptureKind::Screencast, at, 1, 1, 1, Some(747.0));
        let old = CaptureRecord::new("b.mp4".into(), CaptureKind::Screencast, at, 1, 1, 1, None);
        assert_eq!(badge(&shot), None);
        assert_eq!(badge(&gif).as_deref(), Some("GIF"));
        assert_eq!(badge(&video).as_deref(), Some("12:27"));
        assert_eq!(badge(&old).as_deref(), Some("MP4"));
    }

    #[test]
    fn empty_overview_words() {
        assert_eq!(empty_words(Filter::Public, "").0, "Nothing is public");
        assert_eq!(empty_words(Filter::All, "invoice").0, "Nothing matches \u{201C}invoice\u{201D}");
    }
}
