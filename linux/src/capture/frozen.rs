//! Mirrors Capio/ScreenGrabber.swift: the screen frozen at the moment the shortcut was pressed. On Ubuntu one
//! screenshot through the desktop portal covers all monitors; it is cut into one picture per monitor.
use crate::core::geometry::{Rect, SelectionMath};
use crate::ui::desk;
use ashpd::desktop::screenshot::Screenshot;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::os::unix::fs::DirBuilderExt;

/// One monitor, frozen.
#[derive(Clone)]
pub struct Frozen {
    pub monitor: gdk::Monitor,
    /// The monitor at its place (`desk`), in points.
    pub frame: Rect,
    /// This monitor's pixels.
    pub image: Arc<RgbaImage>,
    /// Pixels per logical point.
    pub scale: f64,
}

/// The whole desktop in one picture.
pub struct Shot {
    pub image: RgbaImage,
    parts: Vec<Part>,
}

/// One monitor in that picture.
struct Part {
    monitor: gdk::Monitor,
    frame: Rect,
    pixels: Rect,
    scale: f64,
}

#[derive(Debug)]
pub enum GrabError {
    /// The user closed Ubuntu's own picker.
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for GrabError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GrabError::Cancelled => f.write_str("Cancelled."),
            GrabError::Failed(e) => f.write_str(e),
        }
    }
}

/// Every monitor at its place (`desk`).
pub fn monitors() -> Vec<(gdk::Monitor, Rect)> {
    let rect = |g: gdk::Rectangle| Rect::new(g.x().into(), g.y().into(), g.width().into(), g.height().into());
    desk::monitors().into_iter().map(|(m, g)| (m, rect(g))).collect()
}

pub fn union(frames: &[Rect]) -> Option<Rect> {
    frames.iter().copied().reduce(|a, b| a.union(&b))
}

impl Shot {
    fn new(image: RgbaImage) -> Result<Shot, GrabError> {
        let monitors = monitors();
        let frames: Vec<Rect> = monitors.iter().map(|(_, f)| *f).collect();
        let union = union(&frames).ok_or_else(|| GrabError::Failed("No screen found.".into()))?;
        let in_pixels = monitors.iter().any(|(m, _)| m.scale() > 1.0) && desk::in_pixels();
        let parts = monitors
            .into_iter()
            .map(|(monitor, frame)| {
                let (pixels, scale) = desk::pixels(&frame, monitor.scale(), &union, image.dimensions(), in_pixels);
                Part { monitor, frame, pixels, scale }
            })
            .collect();
        Ok(Shot { image, parts })
    }

    /// Where something on the desktop lies in the picture, in whole pixels inside it, and the pixels per point there: those of
    /// the monitor that has most of it.
    pub fn pixels_of(&self, r: &Rect) -> (Rect, f64) {
        let on = |p: &Part| {
            let i = p.frame.intersection(r);
            if i.is_empty() { 0.0 } else { i.w * i.h }
        };
        let most = self.parts.iter().reduce(|p, q| if on(q) > on(p) { q } else { p });
        let Some(p) = most else { return (*r, 1.0) };
        let px = SelectionMath::pixel_rect(&r.offset(-p.frame.x, -p.frame.y), p.scale).offset(p.pixels.x, p.pixels.y);
        let (w, h) = self.image.dimensions();
        (px.intersection(&Rect::new(0.0, 0.0, w.into(), h.into())), p.scale)
    }
}

/// The picture of every monitor.
pub fn split(shot: &Shot) -> Vec<Frozen> {
    shot.parts
        .iter()
        .filter_map(|p| {
            let image = super::export::crop(&shot.image, &shot.pixels_of(&p.frame).0)?;
            Some(Frozen { monitor: p.monitor.clone(), frame: p.frame, image: Arc::new(image), scale: p.scale })
        })
        .collect()
}

/// A full screenshot of all monitors, without asking (Ubuntu asks once the first time).
pub async fn grab_screen() -> Result<Shot, GrabError> {
    if let Some(image) = shell_screenshot().await {
        return Shot::new(image);
    }
    match screenshot_permission().as_deref() {
        Some("yes") => {}
        // Ubuntu has no switch to undo a "Deny", so without this Capio could never take a screenshot again. The user
        // just asked for one, so the old answer goes and Ubuntu asks once more.
        Some("no") => {
            forget_screenshot_answer();
            ask_permission().await?;
        }
        _ => ask_permission().await?,
    }
    let path = portal_screenshot(false).await?;
    Shot::new(load(path).await.map_err(GrabError::Failed)?)
}

/// The screen taken by the helper inside GNOME Shell. None without the helper; then the portal takes it.
async fn shell_screenshot() -> Option<RgbaImage> {
    let folder = glib::user_runtime_dir().join("capio");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder).ok()?;
    let path = folder.join(format!("screen-{}.png", uuid::Uuid::new_v4().simple()));
    let taken = crate::helper::screenshot(&path).await;
    let image = if taken { load(path.clone()).await.map_err(|e| eprintln!("capio: {e}")).ok() } else { None };
    let _ = std::fs::remove_file(&path);
    image
}

/// The portal's screenshot, as a file. `interactive` opens Ubuntu's own picker.
pub async fn portal_screenshot(interactive: bool) -> Result<PathBuf, GrabError> {
    let _quiet = QuietShutter::new();
    let request = Screenshot::request().interactive(interactive).modal(false).send().await.map_err(portal_error)?;
    let shot = request.response().map_err(portal_error)?;
    gio::File::for_uri(shot.uri().as_str())
        .path()
        .ok_or_else(|| GrabError::Failed("The screenshot is not a local file.".into()))
}

const SOUND_SCHEMA: &str = "org.gnome.desktop.sound";
const EVENT_SOUNDS: &str = "event-sounds";

/// GNOME plays its own shutter sound for every portal screenshot, also when Capio only freezes the screen before
/// anything is chosen. Capio's own sound (on or off in Settings) plays once the picture is saved, so GNOME's event
/// sounds are off while the portal works. A file marks that, so a crash in between cannot leave them off.
struct QuietShutter(Option<gio::Settings>);

impl QuietShutter {
    fn new() -> Self {
        // Without the marker a crash could leave the sounds off for good: then they stay on.
        let settings = sound_settings()
            .filter(|s| s.boolean(EVENT_SOUNDS))
            .filter(|_| std::fs::create_dir_all(crate::prefs::config_dir()).and_then(|_| std::fs::write(muted_marker(), b"")).is_ok());
        if let Some(s) = &settings {
            let _ = s.set_boolean(EVENT_SOUNDS, false);
            // Written before the portal asks GNOME, which reads the setting when it plays the sound.
            gio::Settings::sync();
        }
        Self(settings)
    }
}

impl Drop for QuietShutter {
    fn drop(&mut self) {
        if self.0.is_some() {
            restore_event_sounds();
        }
    }
}

/// Event sounds Capio turned off go back on: after a portal screenshot, and at start after a crash during one.
pub fn restore_event_sounds() {
    if !muted_marker().exists() {
        return;
    }
    if let Some(s) = sound_settings() {
        let _ = s.set_boolean(EVENT_SOUNDS, true);
        gio::Settings::sync();
    }
    let _ = std::fs::remove_file(muted_marker());
}

/// None when the schema is missing: `gio::Settings::new` would abort.
fn sound_settings() -> Option<gio::Settings> {
    gio::SettingsSchemaSource::default()?.lookup(SOUND_SCHEMA, true)?;
    Some(gio::Settings::new(SOUND_SCHEMA))
}

fn muted_marker() -> PathBuf {
    crate::prefs::config_dir().join("event-sounds-muted")
}

fn permission_store(method: &str, args: glib::Variant) -> Option<glib::Variant> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?.call_sync(
        Some("org.freedesktop.impl.portal.PermissionStore"),
        "/org/freedesktop/impl/portal/PermissionStore",
        "org.freedesktop.impl.portal.PermissionStore",
        method,
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    )
    .ok()
}

/// Ubuntu's stored answer to "may Capio take screenshots": "yes", "no", or None when it never asked (Lookup fails
/// while nobody was ever asked).
pub(crate) fn screenshot_permission() -> Option<String> {
    let reply = permission_store("Lookup", ("screenshot", "screenshot").to_variant())?;
    let apps = reply.child_value(0).get::<std::collections::HashMap<String, Vec<String>>>()?;
    apps.get(crate::APP_ID)?.first().cloned()
}

fn forget_screenshot_answer() {
    permission_store("DeletePermission", ("screenshot", "screenshot", crate::APP_ID).to_variant());
}

/// GNOME asks "Allow screenshots?" only while the asking app has focus, and Capio works from the background.
/// So the first time a small Capio window takes focus and asks; that screenshot is thrown away.
async fn ask_permission() -> Result<(), GrabError> {
    let window = super::app_window(
        gtk::Window::builder().title("capio:permission").default_width(380).resizable(false).build(),
    );
    let text = gtk::Label::builder()
        .label("Ubuntu asks once whether Capio may take screenshots. Choose Allow.")
        .wrap(true)
        .margin_top(28)
        .margin_bottom(28)
        .margin_start(24)
        .margin_end(24)
        .build();
    window.set_child(Some(&text));
    let bar = gtk::HeaderBar::new();
    bar.set_title_widget(Some(&gtk::Label::new(Some("Capio"))));
    window.set_titlebar(Some(&bar));
    window.present();
    crate::helper::focus(&window);
    glib::timeout_future(std::time::Duration::from_millis(400)).await;
    let asked = portal_screenshot(false).await;
    window.destroy();
    let path = asked?;
    if is_disposable(&path, &scratch_dirs()) {
        let _ = std::fs::remove_file(&path);
    }
    // The question fades out first; the real screenshot must not show it.
    glib::timeout_future(std::time::Duration::from_millis(400)).await;
    Ok(())
}

fn portal_error(e: ashpd::Error) -> GrabError {
    match e {
        ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled) => GrabError::Cancelled,
        ashpd::Error::Response(_) => GrabError::Failed("Ubuntu did not allow Capio to take a screenshot.".into()),
        other => GrabError::Failed(other.to_string()),
    }
}

/// Reads the picture off the main thread, then deletes the file if the portal left it in a temporary place.
pub async fn load(path: PathBuf) -> Result<RgbaImage, String> {
    gio::spawn_blocking(move || {
        let image = image::open(&path).map(|i| i.to_rgba8()).map_err(|e| format!("Could not read the screenshot: {e}"));
        if is_disposable(&path, &scratch_dirs()) {
            if let Err(e) = std::fs::remove_file(&path) {
                eprintln!("capio: could not remove {}: {e}", path.display());
            }
        }
        image
    })
    .await
    .unwrap_or_else(|_| Err("Reading the screenshot failed.".into()))
}

/// Temporary and cache folders: the only places Capio removes a portal screenshot from.
pub fn scratch_dirs() -> Vec<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| crate::prefs::home().join(".cache"));
    vec![std::env::temp_dir(), PathBuf::from("/tmp"), PathBuf::from("/var/tmp"), cache]
}

/// Whether `path` is a file somewhere under one of `dirs` (links resolved, so nothing elsewhere is touched).
pub fn is_disposable(path: &Path, dirs: &[PathBuf]) -> bool {
    let Ok(real) = path.canonicalize() else { return false };
    if !real.is_file() {
        return false;
    }
    dirs.iter().filter_map(|d| d.canonicalize().ok()).any(|d| real.starts_with(&d) && real != d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_in_scratch_folders_are_removed() {
        let base = std::env::temp_dir().join(format!("capio-frozen-{}", std::process::id()));
        let scratch = base.join("scratch");
        let keep = base.join("keep");
        std::fs::create_dir_all(&scratch).expect("dir");
        std::fs::create_dir_all(&keep).expect("dir");
        let shot = scratch.join("Screenshot.png");
        let mine = keep.join("Screenshot.png");
        std::fs::write(&shot, b"x").expect("write");
        std::fs::write(&mine, b"x").expect("write");
        let dirs = vec![scratch.clone()];
        assert!(is_disposable(&shot, &dirs));
        assert!(!is_disposable(&mine, &dirs), "a file elsewhere is never removed");
        assert!(!is_disposable(&scratch, &dirs), "never a folder");
        assert!(!is_disposable(&scratch.join("../keep/Screenshot.png"), &dirs), "no way out through ..");
        assert!(!is_disposable(&scratch.join("missing.png"), &dirs));
        let _ = std::fs::remove_dir_all(&base);
    }
}
