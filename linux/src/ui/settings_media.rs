//! Settings, Screencasts (ScreencastsPane in SettingsView.swift). OWNER: data agent (A).
use crate::prefs;
use crate::ui::quality_hints::{self as q};
use crate::ui::settings_window::{choices, footnote, group, heading, page, row, switch};
use gtk::prelude::*;

/// Off, System default, then the microphones Ubuntu sees; a chosen one that is unplugged stays as Not connected.
fn microphone() -> gtk::DropDown {
    let stored = prefs::get().mic_device;
    let mut ids = vec!["off".to_string(), String::new()];
    let mut names = vec!["Off".to_string(), "System default".to_string()];
    for m in crate::record::audio::mics() {
        ids.push(m.id);
        names.push(m.name);
    }
    if !ids.contains(&stored) {
        ids.push(stored.clone());
        names.push("Not connected".into());
    }
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let menu = gtk::DropDown::from_strings(&labels);
    menu.set_selected(ids.iter().position(|i| *i == stored).unwrap_or(0) as u32);
    menu.connect_selected_notify(move |d| {
        if let Some(id) = ids.get(d.selected() as usize).cloned() {
            prefs::set(|p| p.mic_device = id);
        }
    });
    menu
}

/// System default, then the cameras Ubuntu sees; a chosen one that is unplugged stays as Not connected.
fn camera() -> gtk::DropDown {
    let stored = prefs::get().cam_device;
    let mut ids = vec![String::new()];
    let mut names = vec!["System default".to_string()];
    for name in crate::record::webcam::camera_names() {
        ids.push(name.clone());
        names.push(name);
    }
    if !ids.contains(&stored) {
        ids.push(stored.clone());
        names.push("Not connected".into());
    }
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let menu = gtk::DropDown::from_strings(&labels);
    menu.set_selected(ids.iter().position(|i| *i == stored).unwrap_or(0) as u32);
    menu.connect_selected_notify(move |d| {
        if let Some(id) = ids.get(d.selected() as usize).cloned() {
            prefs::set(|p| p.cam_device = id);
        }
    });
    menu
}

/// One app: the apps with sound now, filled again whenever the menu shows (apps start and stop playing).
fn sound_app_menu() -> gtk::DropDown {
    let menu = gtk::DropDown::from_strings(&[]);
    let ids = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let filling = std::rc::Rc::new(std::cell::Cell::new(false));
    let fill = {
        let (ids, filling) = (ids.clone(), filling.clone());
        move |menu: &gtk::DropDown| {
            let chosen = prefs::get().system_audio_app;
            let choices = crate::record::audio::app_choices(&crate::record::audio::sound_apps(), &chosen);
            let labels: Vec<&str> = choices.iter().map(|(_, l)| l.as_str()).collect();
            filling.set(true);
            menu.set_model(Some(&gtk::StringList::new(&labels)));
            menu.set_selected(choices.iter().position(|(id, _)| *id == chosen).unwrap_or(0) as u32);
            filling.set(false);
            *ids.borrow_mut() = choices.into_iter().map(|(id, _)| id).collect();
        }
    };
    fill(&menu);
    menu.connect_map(fill);
    menu.connect_selected_notify(move |d| {
        if filling.get() {
            return;
        }
        if let Some(id) = ids.borrow().get(d.selected() as usize).filter(|id| !id.is_empty()).cloned() {
            prefs::set(|p| p.system_audio_app = id);
        }
    });
    menu
}

/// The full display in pixels, for the megabytes in the hint.
fn screen_pixels() -> (u32, u32) {
    let monitor = gtk::gdk::Display::default().and_then(|d| d.monitors().item(0)?.downcast::<gtk::gdk::Monitor>().ok());
    monitor
        .map(|m| {
            let g = m.geometry();
            let s = m.scale().max(1.0);
            ((g.width() as f64 * s) as u32, (g.height() as f64 * s) as u32)
        })
        .unwrap_or((2880, 1800))
}

fn numbers(options: &[u32], word_for_zero: &str) -> Vec<(u32, String)> {
    options.iter().map(|&n| (n, if n == 0 { word_for_zero.to_string() } else { n.to_string() })).collect()
}

pub fn pane() -> gtk::Box {
    let page = page();
    let p = prefs::get();

    let app_row = row("App", None, &sound_app_menu());
    // The App line sits in a list row of its own: that row comes and goes with One app.
    let shown = app_row.clone();
    let computer_choices = crate::core::recording_choices::SystemAudio::ALL.map(|a| (a.stored().to_string(), a.title().to_string()));
    let computer = choices(&computer_choices, &p.system_audio, move |v| {
        if let Some(r) = shown.parent() {
            r.set_visible(v == "app");
        }
        prefs::set(|p| p.system_audio = v);
    });
    let sound = group(&[row("Microphone", None, &microphone()), row("Computer audio", None, &computer), app_row.clone()]);
    if let Some(r) = app_row.parent() {
        r.set_visible(p.system_audio == "app");
    }
    page.append(&sound);
    page.append(&footnote(
        "Records what you hear, also through a headset. Microphone and computer audio end up in one sound track. Let people know you are recording.",
    ));

    use crate::core::recording_choices::countdown;
    let countdown = choices(&numbers(&countdown::CHOICES, "Off"), &countdown::value(Some(p.countdown)), |v| {
        prefs::set(|p| p.countdown = v)
    });
    page.append(&group(&[row("Countdown", None, &countdown)]));
    page.append(&footnote("Also for GIFs. Return starts at once, Esc cancels."));

    let cam = switch(p.cam_on, |on| prefs::set(|p| p.cam_on = on));
    let rings = switch(p.click_rings, |on| prefs::set(|p| p.click_rings = on));
    page.append(&group(&[
        row("Camera", None, &camera()),
        row("Webcam on when a screencast starts", None, &cam),
        row("Show a ring around mouse clicks", None, &rings),
    ]));

    page.append(&heading("Video"));
    let video_hint = footnote("");
    let show_video = {
        let hint = video_hint.clone();
        move || {
            let p = prefs::get();
            let fps = q::choice(p.video_rate, &q::VIDEO_RATES, q::DEFAULT_VIDEO_RATE);
            hint.set_text(&q::video_hint(&p.video_size, fps, screen_pixels()));
        }
    };
    show_video();
    let again = show_video.clone();
    let sizes = crate::core::quality::VideoSize::ALL.map(|s| (s.stored().to_string(), s.title().to_string()));
    let size = choices(&sizes, &p.video_size, move |v| {
        prefs::set(|p| p.video_size = v);
        again();
    });
    let rate = q::choice(p.video_rate, &q::VIDEO_RATES, q::DEFAULT_VIDEO_RATE);
    let fps = choices(&numbers(&q::VIDEO_RATES, ""), &rate, move |v| {
        prefs::set(|p| p.video_rate = v);
        show_video();
    });
    page.append(&group(&[row("Size", None, &size), row("Frames per second", None, &fps)]));
    page.append(&video_hint);

    page.append(&heading("GIF"));
    let gif_hint = footnote("");
    let show_gif = {
        let hint = gif_hint.clone();
        move || {
            let p = prefs::get();
            let width = q::choice(p.gif_width, &q::GIF_WIDTHS, q::GIF_ORIGINAL);
            hint.set_text(&q::gif_hint(width, q::choice(p.gif_rate, &q::GIF_RATES, q::DEFAULT_GIF_RATE)));
        }
    };
    show_gif();
    let again = show_gif.clone();
    let width = choices(&numbers(&q::GIF_WIDTHS, "Original"), &q::choice(p.gif_width, &q::GIF_WIDTHS, q::GIF_ORIGINAL), move |v| {
        prefs::set(|p| p.gif_width = v);
        again();
    });
    let gif_rate = q::choice(p.gif_rate, &q::GIF_RATES, q::DEFAULT_GIF_RATE);
    let frames = choices(&numbers(&q::GIF_RATES, ""), &gif_rate, move |v| {
        prefs::set(|p| p.gif_rate = v);
        show_gif();
    });
    page.append(&group(&[row("Width", None, &width), row("Frames per second", None, &frames)]));
    page.append(&gif_hint);
    page
}
