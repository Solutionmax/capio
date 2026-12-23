//! Settings, stored as JSON in ~/.config/capio/settings.json. Same keys and defaults as the Mac app's UserDefaults.
//! The Amfora API key lives in the Ubuntu keyring (Secret Service), through `secret-tool`.
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// Amfora address, like https://files.example.net. Empty: no links.
    pub server: String,
    /// "Always create an external link". Off since 0.5: captures stay local until Create External Link.
    pub upload_enabled: bool,
    /// Captures folder; empty means ~/Capio.
    pub folder: String,
    pub screenshot_sound: bool,
    /// Index into the five drawing colours.
    pub draw_color: usize,
    /// "off", "" (system default) or a device id. See `MicChoice`.
    pub mic_device: String,
    pub cam_on: bool,
    /// "" (the first camera Ubuntu lists) or a camera's name.
    pub cam_device: String,
    pub click_rings: bool,
    pub viewer_links: bool,
    /// "png", "jpegHigh", "jpegMedium".
    pub image_format: String,
    /// "retina" (full pixels) or "normal" (1x).
    pub image_size: String,
    pub window_shadow: bool,
    /// "original", "1080p", "720p".
    pub video_size: String,
    /// 0 means the default of `Quality`.
    pub video_rate: u32,
    pub gif_width: u32,
    pub gif_rate: u32,
    pub auto_check: bool,
    pub auto_install: bool,
    pub last_update_check: Option<chrono::DateTime<chrono::Utc>>,
    pub skipped_version: Option<String>,
    /// "off", "all", "app".
    pub system_audio: String,
    pub system_audio_app: String,
    pub countdown: u32,
    /// Action name ("area", "quick", "window", "screencast", "gif") to a GTK accelerator like "<Alt><Super>2".
    /// An action without an entry uses its default; an empty string means no shortcut.
    pub shortcuts: BTreeMap<String, String>,
    /// Restore token of the screen cast portal, so Ubuntu does not ask again.
    pub screencast_token: Option<String>,
    /// "Remember the clipboard". Off until someone turns it on.
    pub clip_on: bool,
    /// How many clips to keep, and for how many days (0: forever). Pinned clips stay anyway.
    pub clip_keep: u32,
    pub clip_days: u32,
    /// Picking a clip pastes it right away; off: it only goes on the clipboard.
    pub clip_paste: bool,
    /// Leave out what a password manager copies.
    pub clip_skip_secrets: bool,
    /// 1.0, see `core::look`: "indigo", "coral", "green", "blue"; "auto", "light", "dark"; "normal", "light", "dark".
    pub accent: String,
    pub look: String,
    pub dim: String,
    /// The colour of every drawing tool ("arrow": "#5B5CF0") and the last ones the user mixed.
    pub inks: BTreeMap<String, String>,
    pub own_inks: Vec<String>,
    /// The webcam bubble: "circle", "soft" or "tall"; its height (0: the middle size); mirrored as in a mirror.
    pub cam_shape: String,
    pub cam_size: f64,
    pub cam_mirror: bool,
    /// "Show the new capture": the card at the top right after a capture. Notices without a picture always show.
    pub show_card: bool,
    /// 1.1, see `core::private_details`: "off", "offer", "hide"; "label", "plain".
    pub private_details: String,
    pub covers: String,
    /// The background that was used last, see `core::background_layout`; empty: Capio's own first one.
    pub background: String,
    /// Copied text keeps its lines.
    pub keep_lines: bool,
    /// For the same area again.
    pub last_areas: crate::core::same_area::LastAreas,
    /// Videos go closer to where you click.
    pub auto_zoom: bool,
    /// `KeysChoice`: "off", "shortcuts".
    pub show_keys: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            server: String::new(),
            upload_enabled: false,
            folder: String::new(),
            screenshot_sound: false,
            draw_color: 0,
            mic_device: String::new(),
            cam_on: false,
            cam_device: String::new(),
            click_rings: true,
            viewer_links: false,
            image_format: "png".into(),
            image_size: "retina".into(),
            window_shadow: true,
            video_size: "original".into(),
            video_rate: 0,
            gif_width: 0,
            gif_rate: 0,
            auto_check: true,
            auto_install: false,
            last_update_check: None,
            skipped_version: None,
            system_audio: "off".into(),
            system_audio_app: String::new(),
            countdown: 3,
            shortcuts: BTreeMap::new(),
            screencast_token: None,
            clip_on: false,
            clip_keep: 100,
            clip_days: 30,
            clip_paste: true,
            clip_skip_secrets: true,
            accent: "indigo".into(),
            look: "auto".into(),
            dim: "normal".into(),
            inks: BTreeMap::new(),
            own_inks: Vec::new(),
            cam_shape: "circle".into(),
            cam_size: 0.0,
            cam_mirror: true,
            show_card: true,
            private_details: "offer".into(),
            covers: "label".into(),
            background: String::new(),
            keep_lines: true,
            last_areas: Default::default(),
            auto_zoom: false,
            show_keys: "off".into(),
        }
    }
}

pub const SERVER_EXAMPLE: &str = "https://files.example.net";

thread_local! {
    static CURRENT: RefCell<Option<Prefs>> = const { RefCell::new(None) };
    static WATCHERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

/// `CAPIO_CONFIG_DIR` and `CAPIO_DATA_DIR` let tests and screenshots run without touching the real ones.
pub fn config_dir() -> PathBuf {
    std::env::var_os("CAPIO_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| {
        glib_like_dir("XDG_CONFIG_HOME", ".config").join("capio")
    })
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("CAPIO_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        glib_like_dir("XDG_DATA_HOME", ".local/share").join("capio")
    })
}

fn glib_like_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn file() -> PathBuf {
    config_dir().join("settings.json")
}

fn load() -> Prefs {
    match std::fs::read(file()) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            eprintln!("capio: settings unreadable ({e}), using defaults");
            Prefs::default()
        }),
        Err(_) => Prefs::default(),
    }
}

/// The current settings (a copy).
pub fn get() -> Prefs {
    CURRENT.with(|c| c.borrow_mut().get_or_insert_with(load).clone())
}

/// Changes the settings, writes them atomically and tells the watchers.
pub fn set(change: impl FnOnce(&mut Prefs)) {
    let mut p = get();
    change(&mut p);
    if let Err(e) = write_atomic(&file(), &serde_json::to_vec_pretty(&p).expect("settings serialize")) {
        eprintln!("capio: could not save settings: {e}");
    }
    CURRENT.with(|c| *c.borrow_mut() = Some(p));
    WATCHERS.with(|w| w.borrow().iter().for_each(|f| f()));
}

/// Runs `f` after every change of the settings.
pub fn connect_changed(f: impl Fn() + 'static) {
    WATCHERS.with(|w| w.borrow_mut().push(Box::new(f)));
}

/// Writes a file through a temporary file in the same folder, so a crash never leaves half a file.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A temp name of its own per write: two writes at once never share one. On disk before the rename, so a power
    // cut leaves the old file or the new one, never an empty one.
    let tmp = path.with_extension(format!("tmp{}", uuid::Uuid::new_v4().simple()));
    let written = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut file, bytes)?;
        file.sync_all()
    })()
    .and_then(|_| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Where captures go: the folder from Settings, or ~/Capio.
pub fn folder() -> PathBuf {
    let p = get();
    if p.folder.is_empty() { home().join("Capio") } else { PathBuf::from(p.folder) }
}

/// "~/Capio" style text for Settings and the overview.
pub fn folder_display() -> String {
    let f = folder();
    match f.strip_prefix(home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => f.display().to_string(),
    }
}

pub fn history_path() -> PathBuf {
    data_dir().join("history.json")
}

/// The clipboard history: the list and its pictures, in a folder only this user can open.
pub fn clips_dir() -> PathBuf {
    data_dir().join("clipboard")
}

pub const DEFAULT_SHORTCUTS: [(&str, &str); 10] = [
    ("window", "<Alt><Super>1"),
    ("area", "<Alt><Super>2"),
    ("quick", "<Alt><Super>3"),
    ("screencast", "<Alt><Super>4"),
    ("gif", "<Alt><Super>5"),
    ("clipboard", "<Alt><Super>v"),
    ("full-page", "<Alt><Super>6"),
    ("text", "<Alt><Super>7"),
    // 8 on the Mac; in GNOME that is the magnifier.
    ("again", "<Alt><Super>0"),
    ("guide", "<Alt><Super>9"),
];

/// The colour of every drawing tool.
pub fn inks() -> crate::core::look::ToolInks {
    let p = get();
    crate::core::look::ToolInks::new(&p.inks, &p.own_inks, crate::core::annotation::Palette::stored(p.draw_color))
}

pub fn set_inks(inks: &crate::core::look::ToolInks) {
    set(|p| {
        p.inks = inks.stored();
        p.own_inks = inks.stored_own();
    });
}

/// The accelerator for an action: the user's choice, else the default. Empty means none.
pub fn shortcut(action: &str) -> String {
    let p = get();
    p.shortcuts.get(action).cloned().unwrap_or_else(|| {
        DEFAULT_SHORTCUTS.iter().find(|(a, _)| *a == action).map(|(_, k)| k.to_string()).unwrap_or_default()
    })
}

// ---- Amfora API key in the keyring ----

const SECRET_ATTRS: [&str; 4] = ["service", "net.solutionmax.capio", "account", "amfora-api-key"];

/// For every thread: a locked keyring waits for a password, so Settings asks it off the main thread.
static KEY_CACHE: Mutex<Option<Option<String>>> = Mutex::new(None);

fn key_cache() -> std::sync::MutexGuard<'static, Option<Option<String>>> {
    KEY_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The Amfora API key, or None. Read once, then cached.
pub fn api_key() -> Option<String> {
    let cached = key_cache().clone();
    if let Some(k) = cached {
        return k;
    }
    let key = Command::new("secret-tool")
        .arg("lookup")
        .args(SECRET_ATTRS)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|k| !k.is_empty());
    // Only a found key is kept: the keyring can be locked at start, or the key stored later.
    if key.is_some() {
        *key_cache() = Some(key.clone());
    }
    key
}

/// Stores the key in the keyring; false if that failed (nothing changes then).
pub fn save_api_key(key: &str) -> bool {
    let child = Command::new("secret-tool")
        .args(["store", "--label=Capio Amfora API key"])
        .args(SECRET_ATTRS)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    let wrote = child.stdin.take().map(|mut s| s.write_all(key.as_bytes()).is_ok()).unwrap_or(false);
    let ok = wrote && child.wait().map(|s| s.success()).unwrap_or(false);
    if ok {
        *key_cache() = Some(Some(key.to_string()));
    }
    ok
}

pub fn delete_api_key() {
    // First, so nothing is uploaded with it while the keyring takes its time.
    *key_cache() = Some(None);
    let _ = Command::new("secret-tool").arg("clear").args(SECRET_ATTRS).status();
}

// ---- Open at login ----

fn autostart_file() -> PathBuf {
    glib_like_dir("XDG_CONFIG_HOME", ".config").join("autostart/net.solutionmax.capio.desktop")
}

pub fn opens_at_login() -> bool {
    autostart_file().exists()
}

pub fn set_open_at_login(on: bool) {
    let f = autostart_file();
    let result = if on {
        write_atomic(&f, b"[Desktop Entry]\nType=Application\nName=Capio\nExec=capio --background\nIcon=net.solutionmax.capio\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n")
    } else if f.exists() {
        std::fs::remove_file(&f)
    } else {
        Ok(())
    };
    if let Err(e) = result {
        eprintln!("capio: open at login: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_and_missing_keys_fall_back_to_defaults() {
        let p: Prefs = serde_json::from_str(r#"{"server":"https://a.b","nope":1}"#).unwrap();
        assert_eq!(p.server, "https://a.b");
        assert!(!p.upload_enabled);
        assert!(p.click_rings && p.window_shadow && p.auto_check);
        assert_eq!(p.countdown, 3);
        assert_eq!(p.image_format, "png");
        assert!(p.show_card && p.cam_mirror, "what 1.0 added starts at its default after an update");
        assert!(p.keep_lines && p.private_details == "offer" && p.show_keys == "off", "and what 1.1 added too");
    }

    #[test]
    fn default_shortcuts_mirror_the_mac() {
        assert_eq!(DEFAULT_SHORTCUTS.len(), crate::core::shortcuts::ShortcutAction::COUNT);
        assert!(DEFAULT_SHORTCUTS.iter().all(|(_, k)| k.starts_with("<Alt><Super>")));
    }
}
