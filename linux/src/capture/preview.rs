//! Pictures of the glass without a desktop, to look at next to the design. Not part of the normal test run:
//! `CAPIO_PREVIEW=<folder> xvfb-run cargo test preview -- --ignored`.
use super::bar::{Bar, Stage};
use super::canvas::Key;
use super::draw_model::DrawModel;
use super::ready_bar::{self, Model, Sources};
use super::{Mode, colour_panel, tools};
use crate::core::annotation::Tool;
use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::recording_choices::{KeysChoice, MicChoice, SystemAudio};
use crate::helper::watch::KeysReach;
use crate::record::bar::{Actions, BarState, RecordingRows};
use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

const SIZE: (i32, i32) = (1280, 800);

fn wait(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        glib::MainContext::default().iteration(false);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The window as it is now, twice as large, like the pictures of the Mac.
fn shoot(window: &gtk::Window, name: &str) {
    let folder = PathBuf::from(std::env::var("CAPIO_PREVIEW").expect("CAPIO_PREVIEW says where the pictures go"));
    let paintable = gtk::WidgetPaintable::new(window.child().as_ref());
    let snapshot = gtk::Snapshot::new();
    snapshot.scale(2.0, 2.0);
    paintable.snapshot(&snapshot, f64::from(SIZE.0), f64::from(SIZE.1));
    let node = snapshot.to_node().expect("something is drawn");
    let renderer = gsk::CairoRenderer::new();
    renderer.realize_for_display(&gdk::Display::default().expect("display")).expect("renderer");
    let area = graphene::Rect::new(0.0, 0.0, (SIZE.0 * 2) as f32, (SIZE.1 * 2) as f32);
    renderer.render_texture(&node, Some(&area)).save_to_png(folder.join(format!("{name}.png"))).expect("picture");
    renderer.unrealize();
}

fn window() -> (gtk::Window, gtk::Overlay) {
    gtk::init().expect("a display");
    crate::ui::style::load();
    let window = gtk::Window::builder().default_width(SIZE.0).default_height(SIZE.1).decorated(false).build();
    let root = gtk::Overlay::new();
    let behind = gtk::DrawingArea::new();
    behind.set_draw_func(|_, cr, w, h| {
        let g = gtk::cairo::LinearGradient::new(0.0, 0.0, w.into(), h.into());
        g.add_color_stop_rgb(0.0, 0.35, 0.52, 0.6);
        g.add_color_stop_rgb(1.0, 0.95, 0.94, 0.9);
        let _ = cr.set_source(&g);
        let _ = cr.paint();
    });
    root.set_child(Some(&behind));
    window.set_child(Some(&root));
    window.present();
    (window, root)
}

#[test]
#[ignore = "needs a display"]
fn preview() {
    let (window, root) = window();
    let model = DrawModel::new(|_, _| {});
    let pod = tools::pod(&model);
    pod.widget.set_halign(gtk::Align::Center);
    pod.widget.set_valign(gtk::Align::End);
    pod.widget.set_margin_bottom(120);
    root.add_overlay(&pod.widget);
    colour_panel::attach(&root, &model, &pod.dot);
    wait(900);
    shoot(&window, "tools-idle");
    model.toggle(Tool::Arrow);
    model.set_can_undo(true);
    wait(900);
    shoot(&window, "tools-arrow");
    model.toggle(Tool::Highlight);
    wait(90);
    shoot(&window, "tools-slide");
    model.key(Key::Char('c'), false);
    wait(120);
    shoot(&window, "colours-opening");
    wait(900);
    model.mix_to(0.93, 0.85, 0.9, true);
    wait(900);
    shoot(&window, "colours");
}

#[test]
#[ignore = "needs a display"]
fn preview_bar() {
    let (window, root) = window();
    let model = DrawModel::new(|_, _| {});
    let bar = Bar::new(Mode::Capture, Some(&model), Rc::new(|_| {}));
    root.add_overlay(&bar.widget);
    bar.show(Rect::new(140.0, 120.0, 900.0, 400.0), Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into()));
    wait(900);
    shoot(&window, "bar-screenshot");
    bar.set_mode(Mode::Screencast);
    let (run, choose): (ready_bar::Run, ready_bar::Choose) = (Rc::new(|| {}), Rc::new(|_| {}));
    let sources = Sources::new(CaptureKind::Screencast, &ready_bar::Actions {
        toggle_mic: run.clone(),
        toggle_computer: run.clone(),
        toggle_camera: run.clone(),
        toggle_keys: run.clone(),
        choose_mic: choose.clone(),
        choose_computer: choose.clone(),
        choose_camera: choose.clone(),
        choose_countdown: choose,
    });
    sources.show(&Model {
        kind: CaptureKind::Screencast,
        mic: MicChoice::SystemDefault,
        mic_muted: false,
        mic_note: None,
        computer: SystemAudio::All,
        computer_muted: false,
        computer_note: Some("Not playing now".into()),
        cam_note: None,
        countdown: 3,
        keys: KeysChoice::Shortcuts,
        keys_reach: KeysReach::All,
        keys_note: None,
    }, None);
    bar.set_sources("video", Some(sources.widget.clone().upcast()));
    wait(100);
    shoot(&window, "bar-morph");
    (0..60).for_each(|_| {
        sources.mic.hear(0.8);
        wait(16);
    });
    shoot(&window, "bar-video");
    bar.set_stage(Stage::Counting);
    wait(900);
    shoot(&window, "bar-counting");
    let rows = RecordingRows::new(CaptureKind::Screencast, &Actions {
        mic: run.clone(),
        computer: run.clone(),
        camera: run.clone(),
        pause: run.clone(),
        discard: run,
    });
    let state = BarState { elapsed: 47.0, has_mic: true, has_computer: true, level: 0.7, computer_level: 0.5, ..BarState::default() };
    bar.set_recording(&rows.time, &rows.controls);
    rows.update(&state, false);
    bar.set_stage(Stage::Recording);
    (0..70).for_each(|i| {
        rows.hear(&BarState { level: 0.5 + 0.5 * (i as f32 * 1.7).sin(), ..state.clone() });
        wait(16);
    });
    shoot(&window, "bar-recording");
    rows.update(&BarState { paused: true, mic_on: false, ..state.clone() }, false);
    wait(400);
    shoot(&window, "bar-paused");
    bar.set_mini(true);
    rows.update(&state, true);
    wait(900);
    shoot(&window, "bar-mini");
    bar.set_stage(Stage::Saving);
    wait(900);
    shoot(&window, "bar-saving");
}
