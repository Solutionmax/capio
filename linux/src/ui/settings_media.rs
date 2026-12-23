//! Mirrors Capio/SettingsRecording.swift: the page Recording. Looking for cameras, microphones and apps with sound happens
//! off the main thread, so the page is there at once and what is plugged in later shows too.
use crate::core::quality::VideoSize;
use crate::core::recording_choices::{KeysChoice, MicChoice, SystemAudio, countdown};
use crate::helper::watch::{self, KeysReach};
use crate::prefs;
use crate::record::audio::{self, Mic, SoundApp};
use crate::record::webcam;
use crate::ui::background;
use crate::ui::quality_hints::{self as q};
use crate::ui::settings_camera::{self, Stage};
use crate::ui::settings_parts::{Items, Menu, choices, melt, menu, note, row, rows, set_note, switch, switch_row};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const LOOKS_EVERY: std::time::Duration = std::time::Duration::from_secs(3);
const LISTENS_EVERY: std::time::Duration = std::time::Duration::from_millis(100);
const ONE_APP: &str = "app:";

/// What Ubuntu has now. None: still looking.
type Found = Rc<RefCell<Option<Devices>>>;

#[derive(Clone, PartialEq)]
struct Devices {
    cameras: Vec<String>,
    /// The default one first.
    mics: Vec<Mic>,
    apps: Vec<SoundApp>,
}

pub fn page() -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let stage = Stage::new();
    melt(&stage.widget, 0);
    page.append(&stage.widget);
    settings_camera::run(&stage);

    let found = Found::default();
    let menus = [camera_menu(&found, &stage), mic_menu(&found), sound_menu(&found)];
    let meter = Meter::new();
    let p = prefs::get();
    let look = Rc::downgrade(&stage);
    let all = [
        row("Camera", None, &[menus[0].button.upcast_ref()]),
        switch_row("Start with the camera on", "", p.cam_on, |on| prefs::set(|p| p.cam_on = on)),
        switch_row("Mirror", "You see yourself as in a mirror", p.cam_mirror, move |on| {
            prefs::set(|p| p.cam_mirror = on);
            if let Some(stage) = look.upgrade() {
                stage.show_look();
            }
        }),
        row("Microphone", None, &[meter.area.upcast_ref(), menus[1].button.upcast_ref()]),
        row(
            "Computer sound",
            Some(&note("What you hear, with a headset too. Let people know you are recording")),
            &[menus[2].button.upcast_ref()],
        ),
        countdown_row(),
        switch_row("Ring around clicks", "So people see where you press", p.click_rings, |on| prefs::set(|p| p.click_rings = on)),
        zoom_row(p.auto_zoom),
        keys_row(KeysChoice::from_stored(&p.show_keys) == KeysChoice::Shortcuts),
    ];
    page.append(&rows(&[all.to_vec(), quality_rows()].concat(), true, 1));
    meter.run();
    keep_looking(&page, &found, menus.to_vec());
    page
}

/// Fills `found` now and every few seconds while the page is there, and tells the menus.
fn keep_looking(page: &gtk::Box, found: &Found, menus: Vec<Menu>) {
    let look = {
        let (page, found, looking) = (page.downgrade(), found.clone(), Rc::new(Cell::new(false)));
        Rc::new(move || {
            // An open menu is made of what was there when it opened. Nobody looks while the window is hidden.
            if looking.get() || page.upgrade().is_none_or(|p| !p.is_mapped() && found.borrow().is_some()) {
                return;
            }
            looking.set(true);
            let done = background::spawn(|| Devices { cameras: webcam::camera_names(), mics: audio::mics(), apps: audio::sound_apps() });
            let (found, looking, menus) = (found.clone(), looking.clone(), menus.clone());
            glib::spawn_future_local(async move {
                if let Ok(now) = done.recv().await {
                    let is_new = found.borrow().as_ref() != Some(&now);
                    *found.borrow_mut() = Some(now);
                    if is_new {
                        menus.iter().for_each(|m| (m.refresh)());
                    }
                }
                looking.set(false);
            });
        })
    };
    look();
    let page = page.downgrade();
    glib::timeout_add_local(LOOKS_EVERY, move || {
        if page.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        look();
        glib::ControlFlow::Continue
    });
}

// ---- Camera, microphone, computer sound ----

fn standard(name: Option<&String>) -> String {
    name.map_or_else(|| "System default".into(), |n| format!("System default ({n})"))
}

/// What the button says for a stored device: its name, the one Ubuntu uses, or that it is gone.
fn shown(stored: &str, devices: &[(String, String)], is_known: bool) -> String {
    let first = devices.first().map(|(_, n)| n.clone());
    if stored.is_empty() {
        return first.unwrap_or_else(|| "System default".into());
    }
    let name = devices.iter().find(|(id, _)| id == stored).map(|(_, n)| n.clone());
    name.unwrap_or_else(|| if is_known { "Not connected" } else { "One moment" }.into())
}

/// The devices as choices; a chosen one that is unplugged stays in the list.
fn device_choices(stored: &str, devices: &[(String, String)]) -> Vec<(String, String)> {
    let gone = !stored.is_empty() && stored != "off" && !devices.iter().any(|(id, _)| id == stored);
    let first = (String::new(), standard(devices.first().map(|(_, n)| n)));
    let lost = gone.then(|| (stored.to_string(), "Not connected".to_string()));
    std::iter::once(first).chain(devices.iter().cloned()).chain(lost).collect()
}

fn camera_menu(found: &Found, stage: &Rc<Stage>) -> Menu {
    let (found, stage) = (found.clone(), Rc::downgrade(stage));
    let items = move || {
        let stored = prefs::get().cam_device;
        let known = found.borrow().as_ref().map(|d| d.cameras.iter().map(|n| (n.clone(), n.clone())).collect::<Vec<_>>());
        let devices = known.clone().unwrap_or_default();
        let value = if known.as_ref().is_some_and(Vec::is_empty) && stored.is_empty() { "None".into() } else { shown(&stored, &devices, known.is_some()) };
        Items { value, sections: vec![(None, device_choices(&stored, &devices))], picked: stored }
    };
    menu("Camera", items, move |id| {
        prefs::set(|p| p.cam_device = id.to_string());
        if let Some(stage) = stage.upgrade() {
            stage.restart();
        }
    })
}

fn mic_menu(found: &Found) -> Menu {
    let found = found.clone();
    let items = move || {
        let stored = prefs::get().mic_device;
        let known = found.borrow().as_ref().map(|d| d.mics.iter().map(|m| (m.id.clone(), m.name.clone())).collect::<Vec<_>>());
        let devices = known.clone().unwrap_or_default();
        let value = if stored == "off" { "Off".into() } else { shown(&stored, &devices, known.is_some()) };
        let off = vec![("off".to_string(), "Off".to_string())];
        Items { value, sections: vec![(None, device_choices(&stored, &devices)), (None, off)], picked: stored }
    };
    menu("Microphone", items, |id| prefs::set(|p| p.mic_device = id.to_string()))
}

/// Off, all of it, or one app: those that play sound now on top, and the chosen one also when it is not running.
fn sound_menu(found: &Found) -> Menu {
    let found = found.clone();
    let items = move || {
        let p = prefs::get();
        let apps = found.borrow().as_ref().map(|d| d.apps.clone()).unwrap_or_default();
        sound_items(SystemAudio::from_stored(Some(&p.system_audio)), &p.system_audio_app, &apps)
    };
    menu("Computer sound", items, |id| {
        prefs::set(|p| match id.strip_prefix(ONE_APP) {
            Some(app) => {
                p.system_audio = SystemAudio::App.stored().into();
                p.system_audio_app = app.to_string();
            }
            None => p.system_audio = id.to_string(),
        })
    })
}

fn sound_items(audio: SystemAudio, chosen: &str, apps: &[SoundApp]) -> Items {
    let as_choice = |a: &SoundApp| (format!("{ONE_APP}{}", a.id), a.name.clone());
    let playing: Vec<_> = apps.iter().filter(|a| a.is_playing).map(as_choice).collect();
    let quiet: Vec<_> = apps.iter().filter(|a| !a.is_playing).map(as_choice).collect();
    let name = apps.iter().find(|a| a.id == chosen).map_or(chosen, |a| &a.name).to_string();
    let lost = (!chosen.is_empty() && !apps.iter().any(|a| a.id == chosen)).then(|| (format!("{ONE_APP}{chosen}"), format!("{chosen} (not running)")));
    let whole = [SystemAudio::Off, SystemAudio::All].map(|a| (a.stored().to_string(), a.title().to_string())).to_vec();
    let others = if playing.is_empty() { "One app" } else { "Other apps" };
    let (value, picked) = match audio {
        SystemAudio::App if chosen.is_empty() => (audio.title().to_string(), String::new()),
        SystemAudio::App => (name, format!("{ONE_APP}{chosen}")),
        _ => (audio.title().to_string(), audio.stored().to_string()),
    };
    let sections =
        vec![(None, whole), (Some("Apps with sound now".to_string()), playing), (Some(others.to_string()), quiet.into_iter().chain(lost).collect())];
    Items { value, picked, sections }
}

/// Five bars that move with the microphone, while it is on in the settings and the page can be seen.
struct Meter {
    area: gtk::DrawingArea,
    level: Rc<Cell<f64>>,
}

impl Meter {
    fn new() -> Meter {
        let area = gtk::DrawingArea::builder().content_width(25).content_height(18).visible(false).build();
        area.set_accessible_role(gtk::AccessibleRole::Presentation);
        let level = Rc::new(Cell::new(0.0));
        let now = level.clone();
        area.set_draw_func(move |_, cr, _, h| {
            let (c, h) = (crate::ui::style::accent().shades().base, f64::from(h));
            cr.set_source_rgb(c.r, c.g, c.b);
            for i in 0..5 {
                let part = (now.get() * 1.5 - f64::from((i - 2_i32).abs()) * 0.24).clamp(0.0, 1.0);
                let high = h * (0.17 + 0.83 * part);
                crate::capture::icons::rounded(cr, f64::from(i) * 5.5, (h - high) / 2.0, 3.0, high, 1.5);
                let _ = cr.fill();
            }
        });
        Meter { area, level }
    }

    /// Listens while it should. The first look waits until the page is in.
    fn run(&self) {
        let (area, level) = (self.area.downgrade(), self.level.clone());
        let on: Rc<RefCell<Heard>> = Rc::default();
        let mut turn = 0u32;
        glib::timeout_add_local(LISTENS_EVERY, move || {
            let Some(area) = area.upgrade() else { return glib::ControlFlow::Break };
            turn += 1;
            if turn % 5 == 0 {
                let stored = prefs::get().mic_device;
                // The row is on the screen; the bars themselves are not while nobody listens.
                let is_seen = area.parent().is_some_and(|r| r.is_mapped()) && !settings_camera::is_out_of_sight(&area);
                let may = is_seen && stored != "off" && !crate::record::is_recording() && !crate::capture::is_busy();
                if !may {
                    on.take();
                } else if on.borrow().as_ref().is_none_or(|(id, _)| *id != stored) {
                    listen(&on, stored);
                }
                area.set_visible(on.borrow().as_ref().is_some_and(|(_, m)| m.is_some()));
            }
            let now = on.borrow().as_ref().and_then(|(_, m)| m.as_ref()).map_or(0.0, |m| f64::from(m.level()));
            if (level.replace(now) - now).abs() > 0.01 {
                area.queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }
}

/// The microphone of the settings, and its meter once it was found.
type Heard = Option<(String, Option<audio::Meter>)>;

/// Looks for the microphone off the main thread: with a camera that hangs, Ubuntu does not answer that question either.
fn listen(on: &Rc<RefCell<Heard>>, stored: String) {
    let choice = MicChoice::from_stored(&stored);
    *on.borrow_mut() = Some((stored.clone(), None));
    let found = background::spawn(move || audio::mic_source(&choice));
    let on = Rc::downgrade(on);
    glib::spawn_future_local(async move {
        let Ok(Some(device)) = found.recv().await else { return };
        let Some(on) = on.upgrade() else { return };
        if let Some((id, meter @ None)) = &mut *on.borrow_mut()
            && *id == stored
        {
            *meter = audio::Meter::of(device.as_deref());
        }
    });
}

// ---- Countdown and quality ----

fn numbers(options: &[u32], word_for_zero: &str) -> Vec<(u32, String)> {
    options.iter().map(|&n| (n, if n == 0 { word_for_zero.to_string() } else { n.to_string() })).collect()
}

fn countdown_row() -> gtk::Widget {
    let now = countdown::value(Some(prefs::get().countdown));
    let seconds = choices("Countdown", &numbers(&countdown::CHOICES, "Off"), &now, |v| prefs::set(|p| p.countdown = v));
    row("Countdown", Some(&note("In seconds, for GIFs too. Return starts at once")), &[&seconds])
}

fn zoom_row(is_on: bool) -> gtk::Widget {
    let words = if watch::can_watch() {
        "The video goes closer to where you clicked. Your webcam and your keys can fall outside it then"
    } else {
        "This needs the new Capio helper. Log out and back in once"
    };
    switch_row("Zoom to clicks", words, is_on, |on| prefs::set(|p| p.auto_zoom = on))
}

fn keys_row(is_on: bool) -> gtk::Widget {
    let words = || match watch::keys_reach() {
        KeysReach::TextFields => "At the bottom of a video or GIF. This Ubuntu only tells them while you are in a text field",
        _ => "At the bottom of a video or GIF, for a moment. What you type is never shown",
    };
    let problem = if is_on { watch::keys_problem() } else { None };
    let line = note(words());
    set_note(&line, problem.unwrap_or(words()), problem.is_some());
    let told = line.clone();
    // Without what it needs it stays on here: it works once that is there, and the bar says so until then.
    let control = switch("Show the shortcuts you press", is_on, move |on| {
        prefs::set(|p| p.show_keys = if on { KeysChoice::Shortcuts } else { KeysChoice::Off }.stored().into());
        let problem = if on { watch::keys_problem() } else { None };
        set_note(&told, problem.unwrap_or(words()), problem.is_some());
    });
    row("Show the shortcuts you press", Some(&line), &[&control])
}

/// The full display in pixels, for the megabytes in the hint.
fn screen_pixels() -> (u32, u32) {
    let monitor = gtk::gdk::Display::default().and_then(|d| d.monitors().item(0)?.downcast::<gtk::gdk::Monitor>().ok());
    monitor
        .map(|m| {
            let (g, s) = (m.geometry(), m.scale().max(1.0));
            ((f64::from(g.width()) * s) as u32, (f64::from(g.height()) * s) as u32)
        })
        .unwrap_or((2880, 1800))
}

fn video_words() -> String {
    let p = prefs::get();
    q::video_hint(&p.video_size, q::choice(p.video_rate, &q::VIDEO_RATES, q::DEFAULT_VIDEO_RATE), screen_pixels())
}

fn gif_words() -> String {
    let p = prefs::get();
    let width = q::choice(p.gif_width, &q::GIF_WIDTHS, q::GIF_ORIGINAL);
    q::gif_hint(width, q::choice(p.gif_rate, &q::GIF_RATES, q::DEFAULT_GIF_RATE))
}

fn quality_rows() -> Vec<gtk::Widget> {
    let p = prefs::get();
    let (video, gif) = (note(&video_words()), note(&gif_words()));
    let sizes = VideoSize::ALL.map(|s| (s.stored().to_string(), s.title().to_string()));
    let line = video.clone();
    let size = choices("Video size", &sizes, &VideoSize::from_stored(&p.video_size).stored().to_string(), move |v| {
        prefs::set(|p| p.video_size = v);
        set_note(&line, &video_words(), false);
    });
    let line = video.clone();
    let rate = q::choice(p.video_rate, &q::VIDEO_RATES, q::DEFAULT_VIDEO_RATE);
    let rate = choices("Frames per second", &numbers(&q::VIDEO_RATES, ""), &rate, move |v| {
        prefs::set(|p| p.video_rate = v);
        set_note(&line, &video_words(), false);
    });
    let line = gif.clone();
    let width = q::choice(p.gif_width, &q::GIF_WIDTHS, q::GIF_ORIGINAL);
    let width = choices("GIF width", &numbers(&q::GIF_WIDTHS, "Original"), &width, move |v| {
        prefs::set(|p| p.gif_width = v);
        set_note(&line, &gif_words(), false);
    });
    let line = gif.clone();
    let frames = q::choice(p.gif_rate, &q::GIF_RATES, q::DEFAULT_GIF_RATE);
    let frames = choices("GIF frames per second", &numbers(&q::GIF_RATES, ""), &frames, move |v| {
        prefs::set(|p| p.gif_rate = v);
        set_note(&line, &gif_words(), false);
    });
    vec![
        row("Video size", Some(&video), &[&size]),
        row("Frames per second", None, &[&rate]),
        row("GIF width", Some(&gif), &[&width]),
        row("GIF frames per second", None, &[&frames]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(id: &str, name: &str) -> (String, String) {
        (id.into(), name.into())
    }

    #[test]
    fn a_device_that_is_gone_stays_chosen() {
        let mics = [pair("a", "Headset"), pair("b", "Desk")];
        assert_eq!(shown("", &mics, true), "Headset", "the one Ubuntu uses");
        assert_eq!([shown("b", &mics, true), shown("c", &mics, true), shown("c", &[], false)], ["Desk", "Not connected", "One moment"]);
        assert_eq!(device_choices("c", &mics).last(), Some(&pair("c", "Not connected")));
        assert_eq!(device_choices("off", &mics).len(), 3);
        assert_eq!(device_choices("", &mics)[0], pair("", "System default (Headset)"));
    }

    #[test]
    fn computer_sound_is_off_all_or_one_app() {
        let app = |id: &str, on| SoundApp { id: id.into(), name: format!("The {id}"), is_playing: on };
        let apps = [app("tune", true), app("web", false)];
        let one = sound_items(SystemAudio::App, "tune", &apps);
        assert_eq!((one.value.as_str(), one.picked.as_str()), ("The tune", "app:tune"));
        assert_eq!([one.sections[1].1.len(), one.sections[2].1.len()], [1, 1]);
        let gone = sound_items(SystemAudio::App, "old", &apps);
        assert_eq!((gone.value.as_str(), gone.sections[2].1.last()), ("old", Some(&pair("app:old", "old (not running)"))));
        assert_eq!(sound_items(SystemAudio::All, "tune", &apps).value, "All apps");
        assert_eq!(sound_items(SystemAudio::App, "", &[]).value, "One app");
    }
}
