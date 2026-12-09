//! Mirrors Capio/AudioSources.swift and the meters of AudioTap.swift: microphones, apps with sound, level meters.
//! Sound goes through PipeWire's pulse server (`pulsesrc`, `pactl`). OWNER: record agent (C).
use crate::core::recording_choices::{MicChoice, sound_is_playing};
use gst::prelude::*;
use gtk::glib;
use std::cell::Cell;
use std::collections::HashSet;
use std::process::Command;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

/// The microphones Ubuntu knows, default first.
pub fn mics() -> Vec<Mic> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Source"), None);
    if monitor.start().is_err() {
        eprintln!("capio: no audio device monitor");
        return Vec::new();
    }
    let devices = monitor.devices();
    monitor.stop();
    let default_source = pactl(&["get-default-source"]).map(|s| s.trim().to_string());
    let mut seen = HashSet::new();
    let mut found: Vec<(bool, Mic)> = devices
        .iter()
        .filter_map(|d| {
            let (id, is_default) = device_id(d)?;
            seen.insert(id.clone()).then(|| {
                let default = is_default || default_source.as_deref() == Some(id.as_str());
                (default, Mic { id, name: d.display_name().to_string() })
            })
        })
        .collect();
    found.sort_by_key(|(default, _)| !default);
    found.into_iter().map(|(_, m)| m).collect()
}

/// The pulse source name of a device, and whether it is the default one; None for a monitor of an output.
fn device_id(d: &gst::Device) -> Option<(String, bool)> {
    let props = d.properties();
    let text = |key: &str| props.as_ref().and_then(|p| p.get::<String>(key).ok());
    if text("device.class").as_deref() == Some("monitor") {
        return None;
    }
    let id = if d.has_property("internal-name") {
        d.property::<Option<String>>("internal-name")
    } else {
        None
    };
    let id = id.or_else(|| text("node.name")).or_else(|| text("device.name"))?;
    if id.ends_with(".monitor") {
        return None;
    }
    let is_default = props.as_ref().and_then(|p| p.get::<bool>("is-default").ok()).unwrap_or(false);
    Some((id, is_default))
}

/// The source to record for a choice: None for none (Off, or no microphone at all), Some(None) for the default,
/// Some(Some(id)) for one device. A chosen device that is not connected falls back to the default.
pub fn mic_source(choice: &MicChoice) -> Option<Option<String>> {
    let all = mics();
    if !choice.is_on() || all.is_empty() {
        return None;
    }
    match choice {
        MicChoice::Device(id) if all.iter().any(|m| &m.id == id) => Some(Some(id.clone())),
        MicChoice::Device(id) => {
            eprintln!("capio: microphone {id} is not connected, using the system default");
            Some(None)
        }
        _ => Some(None),
    }
}

/// What the computer plays, all apps: the monitor of the default output.
pub fn computer_source() -> String {
    pactl(&["get-default-sink"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| format!("{s}.monitor"))
        .unwrap_or_else(|| "@DEFAULT_MONITOR@".into())
}

/// Runs pactl; its output, or None when it failed (pactl missing, no sound server).
fn pactl(args: &[&str]) -> Option<String> {
    let out = Command::new("pactl").args(args).output().ok()?;
    if !out.status.success() {
        eprintln!("capio: pactl {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

// ---- apps with sound ----

/// An app whose sound can be recorded on its own (Computer audio, One app). `id` is its program name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundApp {
    pub id: String,
    pub name: String,
    pub is_playing: bool,
}

/// One stream an app plays, from `pactl -f json list sink-inputs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SinkInput {
    pub index: u32,
    pub sink: u32,
    pub app_id: String,
    pub app_name: String,
    pub corked: bool,
    pub pid: Option<u32>,
}

/// The streams in pactl's JSON. Capio's own are left out.
pub fn parse_sink_inputs(json: &str) -> Vec<SinkInput> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let props = item.get("properties")?;
            let prop = |k: &str| props.get(k).and_then(|v| v.as_str()).map(str::to_string);
            let app_name = prop("application.name").unwrap_or_default();
            let app_id = prop("application.process.binary").or_else(|| prop("application.name"))?;
            let pid = prop("application.process.id").and_then(|p| p.parse().ok());
            let own = pid == Some(std::process::id()) || app_id == "capio";
            let index = item.get("index")?.as_u64()? as u32;
            (!own).then(|| SinkInput {
                index,
                sink: item.get("sink").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                app_name: if app_name.is_empty() { app_id.clone() } else { app_name },
                app_id,
                corked: item.get("corked").and_then(|v| v.as_bool()).unwrap_or(false),
                pid,
            })
        })
        .collect()
}

pub fn sink_inputs() -> Vec<SinkInput> {
    pactl(&["-f", "json", "list", "sink-inputs"]).map(|j| parse_sink_inputs(&j)).unwrap_or_default()
}

/// Apps with a sound stream now, playing ones first, then by name.
pub fn apps_from(inputs: &[SinkInput]) -> Vec<SoundApp> {
    let playing: HashSet<String> = inputs.iter().filter(|i| !i.corked).map(|i| i.app_id.clone()).collect();
    let mut seen = HashSet::new();
    let mut apps: Vec<SoundApp> = inputs
        .iter()
        .filter(|i| seen.insert(i.app_id.clone()))
        .map(|i| SoundApp { id: i.app_id.clone(), name: i.app_name.clone(), is_playing: sound_is_playing(&i.app_id, &playing) })
        .collect();
    apps.sort_by(|a, b| b.is_playing.cmp(&a.is_playing).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    apps
}

/// The apps for "One app" in Settings.
pub fn sound_apps() -> Vec<SoundApp> {
    apps_from(&sink_inputs())
}

/// The One app list in Settings, like the Mac: "Choose an app" until one is chosen, then the apps with a sound
/// stream (playing ones first), and the chosen app at the end when it has none now. (id, label) pairs.
pub fn app_choices(apps: &[SoundApp], chosen: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    if chosen.is_empty() {
        out.push((String::new(), "Choose an app".into()));
    }
    out.extend(apps.iter().map(|a| (a.id.clone(), a.name.clone())));
    if !chosen.is_empty() && !apps.iter().any(|a| a.id == chosen) {
        out.push((chosen.to_string(), format!("{} (not running)", sound_app_name(chosen))));
    }
    out
}

/// The name of an app that may not be playing now, for the picker and messages.
pub fn sound_app_name(id: &str) -> String {
    sink_inputs().into_iter().find(|i| i.app_id == id).map(|i| i.app_name).unwrap_or_else(|| id.to_string())
}

/// Whether a program with this name runs now (it may be quiet, with no stream yet).
fn is_running(program: &str) -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    dir.flatten().any(|e| {
        std::fs::read_to_string(e.path().join("comm")).map(|c| c.trim() == program).unwrap_or(false)
    })
}

const APP_SINK: &str = "capio_app";

/// One app's sound on its own: its streams move to a sink of Capio's for the recording, and a loopback plays
/// that sink on the speakers as before. New streams of the app follow (`follow`). `stop` puts everything back.
pub struct AppCapture {
    pub app_id: String,
    /// Record this source.
    pub source: String,
    modules: Vec<String>,
    /// Streams moved, with the output they came from.
    moved: Vec<(u32, u32)>,
}

impl AppCapture {
    /// None when the app does not run (or the sink could not be made).
    pub fn start(app_id: &str) -> Option<AppCapture> {
        clean_up_leftovers();
        let inputs: Vec<SinkInput> = sink_inputs().into_iter().filter(|i| i.app_id == app_id).collect();
        if app_id.is_empty() || (inputs.is_empty() && !is_running(app_id)) {
            return None;
        }
        let sink = pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={APP_SINK}"),
            "sink_properties=device.description=Capio",
        ])?;
        let speakers = pactl(&["get-default-sink"]).map(|s| s.trim().to_string()).unwrap_or_default();
        let mut modules = vec![sink.trim().to_string()];
        let mut loopback = vec!["load-module".to_string(), "module-loopback".into(), format!("source={APP_SINK}.monitor")];
        if !speakers.is_empty() && speakers != APP_SINK {
            loopback.push(format!("sink={speakers}"));
        }
        loopback.extend(["latency_msec=30".into(), "source_dont_move=true".into()]);
        let args: Vec<&str> = loopback.iter().map(String::as_str).collect();
        match pactl(&args) {
            Some(m) => modules.push(m.trim().to_string()),
            None => eprintln!("capio: no loopback, the app is not heard while recording"),
        }
        let mut capture = AppCapture { app_id: app_id.into(), source: format!("{APP_SINK}.monitor"), modules, moved: Vec::new() };
        capture.follow_inputs(&inputs);
        Some(capture)
    }

    /// Moves the app's streams that are not ours yet.
    pub fn follow(&mut self) {
        let inputs: Vec<SinkInput> = sink_inputs().into_iter().filter(|i| i.app_id == self.app_id).collect();
        self.follow_inputs(&inputs);
    }

    fn follow_inputs(&mut self, inputs: &[SinkInput]) {
        let ours = sink_index(APP_SINK);
        for i in inputs {
            if Some(i.sink) == ours || self.moved.iter().any(|(idx, _)| *idx == i.index) {
                continue;
            }
            if pactl(&["move-sink-input", &i.index.to_string(), APP_SINK]).is_some() {
                self.moved.push((i.index, i.sink));
            }
        }
    }

    /// Streams back where they were, Capio's sink and loopback gone.
    pub fn stop(&mut self) {
        for (index, sink) in self.moved.drain(..) {
            if pactl(&["move-sink-input", &index.to_string(), &sink.to_string()]).is_none() {
                let _ = pactl(&["move-sink-input", &index.to_string(), "@DEFAULT_SINK@"]);
            }
        }
        for m in self.modules.drain(..).rev() {
            let _ = pactl(&["unload-module", &m]);
        }
    }
}

impl Drop for AppCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn sink_index(name: &str) -> Option<u32> {
    let list = pactl(&["list", "short", "sinks"])?;
    list.lines().find_map(|l| {
        let mut cols = l.split('\t');
        let index = cols.next()?.parse().ok()?;
        (cols.next()? == name).then_some(index)
    })
}

/// A sink or loopback of an earlier recording that did not end cleanly.
fn clean_up_leftovers() {
    let Some(list) = pactl(&["list", "short", "modules"]) else { return };
    for line in list.lines().filter(|l| l.contains(APP_SINK)) {
        if let Some(index) = line.split('\t').next() {
            let _ = pactl(&["unload-module", index]);
        }
    }
}

// ---- meters ----

/// A running level meter. Dropping it stops it.
pub struct Meter {
    pipeline: gst::Pipeline,
    level: Rc<Cell<f32>>,
    _watch: gst::bus::BusWatchGuard,
}

impl Meter {
    pub fn mic(choice: &MicChoice) -> Option<Meter> {
        let device = mic_source(choice)?;
        Meter::of(device.as_deref())
    }

    /// What the computer plays (all apps).
    pub fn computer() -> Option<Meter> {
        Meter::of(Some(&computer_source()))
    }

    fn of(device: Option<&str>) -> Option<Meter> {
        let pipeline = gst::Pipeline::new();
        let src = gst::ElementFactory::make("pulsesrc").build().ok()?;
        if let Some(device) = device {
            src.set_property("device", device);
        }
        src.set_property("client-name", "Capio");
        let level = gst::ElementFactory::make("level").build().ok()?;
        level.set_property("post-messages", true);
        level.set_property_from_str("interval", "100000000");
        let sink = gst::ElementFactory::make("fakesink").build().ok()?;
        sink.set_property("sync", false);
        pipeline.add_many([&src, &level, &sink]).ok()?;
        gst::Element::link_many([&src, &level, &sink]).ok()?;
        let value = Rc::new(Cell::new(0.0f32));
        let watch = {
            let value = value.clone();
            pipeline
                .bus()?
                .add_watch_local(move |_, msg| {
                    if let gst::MessageView::Element(e) = msg.view() {
                        if let Some(rms) = e.structure().filter(|s| s.name() == "level").and_then(|s| s.get::<glib::ValueArray>("rms").ok()) {
                            let db: Vec<f64> = rms.iter().filter_map(|v| v.get::<f64>().ok()).collect();
                            value.set(super::pipeline::meter_level(&db));
                        }
                    }
                    glib::ControlFlow::Continue
                })
                .ok()?
        };
        if pipeline.set_state(gst::State::Playing).is_err() {
            let _ = pipeline.set_state(gst::State::Null);
            return None;
        }
        Some(Meter { pipeline, level: value, _watch: watch })
    }

    /// 0 to 1, for the bars in the ready bar and the recording bar.
    pub fn level(&self) -> f32 {
        self.level.get()
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"[
      {"index": 41, "sink": 52, "corked": false, "properties": {"application.name": "Firefox",
        "application.process.binary": "firefox", "application.process.id": "1234"}},
      {"index": 42, "sink": 52, "corked": true, "properties": {"application.name": "Zoom",
        "application.process.binary": "zoom"}},
      {"index": 43, "sink": 52, "corked": false, "properties": {"application.name": "Firefox",
        "application.process.binary": "firefox"}},
      {"index": 44, "sink": 52, "corked": false, "properties": {"application.name": "Capio",
        "application.process.binary": "capio"}},
      {"index": 45, "sink": 52, "properties": {}}
    ]"#;

    #[test]
    fn sink_inputs_come_from_pactl_json() {
        let inputs = parse_sink_inputs(JSON);
        assert_eq!(inputs.len(), 3, "Capio itself and a stream without an app are left out");
        assert_eq!(inputs[0], SinkInput { index: 41, sink: 52, app_id: "firefox".into(), app_name: "Firefox".into(), corked: false, pid: Some(1234) });
        assert!(parse_sink_inputs("not json").is_empty());
    }

    #[test]
    fn playing_apps_come_first_once_each() {
        let apps = apps_from(&parse_sink_inputs(JSON));
        let names: Vec<(&str, bool)> = apps.iter().map(|a| (a.name.as_str(), a.is_playing)).collect();
        assert_eq!(names, [("Firefox", true), ("Zoom", false)]);
    }

    #[test]
    fn app_list_reads_like_the_mac() {
        let apps = apps_from(&parse_sink_inputs(JSON));
        let labels = |chosen: &str| app_choices(&apps, chosen).into_iter().map(|(_, l)| l).collect::<Vec<_>>();
        assert_eq!(labels(""), ["Choose an app", "Firefox", "Zoom"]);
        assert_eq!(labels("firefox"), ["Firefox", "Zoom"]);
        assert_eq!(labels("no-such-app-here"), ["Firefox", "Zoom", "no-such-app-here (not running)"]);
    }
}
