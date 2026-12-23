//! Mirrors CapioCore/RecordingChoices.swift. OWNER: record agent (C). The types below are shared; keep them.

/// Which microphone a screencast records, as stored in `Prefs::mic_device`: "off", "" for the system default,
/// or the id of one device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MicChoice {
    Off,
    SystemDefault,
    Device(String),
}

impl MicChoice {
    pub fn from_stored(stored: &str) -> MicChoice {
        match stored {
            "off" => MicChoice::Off,
            "" => MicChoice::SystemDefault,
            id => MicChoice::Device(id.to_string()),
        }
    }

    pub fn is_on(&self) -> bool {
        *self != MicChoice::Off
    }
}

/// Sound from the computer itself, stored in `Prefs::system_audio`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemAudio {
    Off,
    All,
    App,
}

impl SystemAudio {
    /// Nothing stored, or something unknown, is off: a screencast never gets sound nobody asked for.
    pub fn from_stored(stored: Option<&str>) -> SystemAudio {
        match stored {
            Some("all") => SystemAudio::All,
            Some("app") => SystemAudio::App,
            _ => SystemAudio::Off,
        }
    }

    pub fn stored(self) -> &'static str {
        match self {
            SystemAudio::Off => "off",
            SystemAudio::All => "all",
            SystemAudio::App => "app",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            SystemAudio::Off => "Off",
            SystemAudio::All => "All apps",
            SystemAudio::App => "One app",
        }
    }
}

/// Which keys are shown in a video, stored in `Prefs::show_keys`. What is typed is never shown on Ubuntu: a terminal asks
/// for a password without telling anyone, so there is no "All keys" here as on the Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysChoice {
    Off,
    Shortcuts,
}

impl KeysChoice {
    pub fn from_stored(stored: &str) -> KeysChoice {
        if matches!(stored, "shortcuts" | "all") { KeysChoice::Shortcuts } else { KeysChoice::Off }
    }

    pub fn stored(self) -> &'static str {
        if self == KeysChoice::Shortcuts { "shortcuts" } else { "off" }
    }
}

/// What the ready bar settled on, handed to the recording.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingOptions {
    pub mic: MicChoice,
    pub mic_muted: bool,
    pub computer: SystemAudio,
    pub computer_app: String,
    pub computer_muted: bool,
    pub keys: KeysChoice,
}

impl RecordingOptions {
    /// What Settings say, nothing muted: where the ready bar starts.
    pub fn from_prefs(p: &crate::prefs::Prefs) -> RecordingOptions {
        RecordingOptions {
            mic: MicChoice::from_stored(&p.mic_device),
            mic_muted: false,
            computer: SystemAudio::from_stored(Some(&p.system_audio)),
            computer_app: p.system_audio_app.clone(),
            computer_muted: false,
            keys: KeysChoice::from_stored(&p.show_keys),
        }
    }
}

/// Where a running countdown is: the number on screen, how far the ring has run through this second (0 to 1),
/// and whether it is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CountdownState {
    pub number: u32,
    pub progress: f64,
    pub done: bool,
}

/// Seconds counted down before a screencast or GIF starts.
pub mod countdown {
    use super::CountdownState;

    pub const CHOICES: [u32; 4] = [0, 3, 5, 10];
    pub const STANDARD: u32 = 3;

    /// Nothing stored means the standard 3, and so does a number that is no longer a choice.
    pub fn value(stored: Option<u32>) -> u32 {
        stored.filter(|s| CHOICES.contains(s)).unwrap_or(STANDARD)
    }

    /// "Off" or "3 s", for the chip.
    pub fn title(seconds: u32) -> String {
        if seconds == 0 { "Off".into() } else { format!("{seconds} s") }
    }

    /// Where a countdown of `total` seconds is after `elapsed` seconds.
    pub fn state(total: u32, elapsed: f64) -> CountdownState {
        if elapsed >= f64::from(total) {
            return CountdownState { number: 0, progress: 1.0, done: true };
        }
        let gone = elapsed.max(0.0);
        let whole = gone.floor();
        CountdownState { number: total - whole as u32, progress: gone - whole, done: false }
    }
}

/// The size of a file as the recording bar shows it: decimal units, short.
pub fn recording_size_text(bytes: i64) -> String {
    let mb = bytes.max(0) as f64 / 1_000_000.0;
    if mb < 10.0 {
        return format!("{mb:.1} MB");
    }
    if mb < 999.5 {
        return format!("{} MB", mb.round() as i64);
    }
    let gb = mb / 1000.0;
    if gb < 10.0 { format!("{gb:.1} GB") } else { format!("{} GB", gb.round() as i64) }
}

/// Whether an app plays sound, from the ids of the programs that play right now. A program can play through a
/// helper named after it ("chrome.helper"), so a helper counts for its app.
pub fn sound_is_playing(app_id: &str, playing: &std::collections::HashSet<String>) -> bool {
    if app_id.is_empty() {
        return false;
    }
    let prefix = format!("{app_id}.");
    playing.contains(app_id) || playing.iter().any(|p| p.starts_with(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn microphone_choice_round_trips() {
        assert_eq!(MicChoice::from_stored("off"), MicChoice::Off);
        assert_eq!(MicChoice::from_stored(""), MicChoice::SystemDefault);
        assert_eq!(MicChoice::from_stored("x"), MicChoice::Device("x".into()));
        assert!(!MicChoice::Off.is_on() && MicChoice::SystemDefault.is_on() && MicChoice::Device("x".into()).is_on());
    }

    #[test]
    fn computer_audio_choices() {
        assert_eq!(SystemAudio::from_stored(None), SystemAudio::Off);
        assert_eq!(SystemAudio::from_stored(Some("")), SystemAudio::Off);
        assert_eq!(SystemAudio::from_stored(Some("loud")), SystemAudio::Off);
        assert_eq!(SystemAudio::from_stored(Some("all")), SystemAudio::All);
        assert_eq!(SystemAudio::from_stored(Some("app")), SystemAudio::App);
        let all = [SystemAudio::Off, SystemAudio::All, SystemAudio::App];
        let titles: Vec<&str> = all.iter().map(|s| s.title()).collect();
        assert_eq!(titles, ["Off", "All apps", "One app"]);
        for s in all {
            assert_eq!(SystemAudio::from_stored(Some(s.stored())), s);
        }
    }

    #[test]
    fn options_start_from_settings() {
        let p = crate::prefs::Prefs { mic_device: "off".into(), system_audio: "all".into(), ..Default::default() };
        let o = RecordingOptions::from_prefs(&p);
        assert_eq!(o.mic, MicChoice::Off);
        assert_eq!(o.computer, SystemAudio::All);
        assert!(!o.mic_muted && !o.computer_muted);
    }

    #[test]
    fn countdown_values_and_chip() {
        assert_eq!(countdown::value(None), 3);
        assert_eq!(countdown::value(Some(7)), 3);
        assert_eq!(countdown::value(Some(0)), 0);
        assert_eq!(countdown::value(Some(10)), 10);
        assert_eq!(countdown::title(0), "Off");
        assert_eq!(countdown::title(10), "10 s");
    }

    #[test]
    fn countdown_runs_down() {
        let t0 = countdown::state(3, 0.0);
        assert_eq!((t0.number, t0.progress, t0.done), (3, 0.0, false));
        let t1 = countdown::state(3, 1.25);
        assert!(t1.number == 2 && (t1.progress - 0.25).abs() < 1e-9 && !t1.done);
        let t2 = countdown::state(3, 2.99);
        assert!(t2.number == 1 && !t2.done);
        assert!(countdown::state(3, 3.0).done);
    }

    #[test]
    fn size_text_is_short() {
        assert_eq!(recording_size_text(0), "0.0 MB");
        assert_eq!(recording_size_text(3_400_000), "3.4 MB");
        assert_eq!(recording_size_text(201_000_000), "201 MB");
        assert_eq!(recording_size_text(1_400_000_000), "1.4 GB");
        assert_eq!(recording_size_text(999_600_000), "1.0 GB");
        assert_eq!(recording_size_text(12_400_000_000), "12 GB");
        assert_eq!(recording_size_text(-5), "0.0 MB");
    }

    #[test]
    fn an_app_plays_itself_or_through_its_helper() {
        let playing: HashSet<String> = ["chrome.helper", "zoom"].iter().map(|s| s.to_string()).collect();
        assert!(sound_is_playing("chrome", &playing) && sound_is_playing("zoom", &playing));
        assert!(!sound_is_playing("firefox", &playing) && !sound_is_playing("chrome.canary", &playing));
        let empty: HashSet<String> = [String::new()].into_iter().collect();
        assert!(!sound_is_playing("", &empty));
    }
}
