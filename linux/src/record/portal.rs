//! The screen cast portal: Ubuntu asks once which screens Capio may record, and remembers it (restore token).
//! A recording takes the stream of the monitor the area is on.
use crate::prefs;
use crate::ui::toast;
use gtk::gdk;
use gtk::prelude::*;
use ashpd::desktop::PersistMode;
use ashpd::desktop::Session;
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType, Stream};
use std::os::fd::{AsRawFd, OwnedFd};

/// A running screen cast: the PipeWire remote and the node of the monitor. Close it when the recording is done.
pub struct Cast {
    pub node: u32,
    /// The monitor's size in logical pixels, as the portal says (None when it does not).
    pub size: Option<(i32, i32)>,
    fd: OwnedFd,
    _proxy: Screencast,
    session: Session<Screencast>,
}

impl Cast {
    pub fn fd(&self) -> std::os::fd::RawFd {
        self.fd.as_raw_fd()
    }

    /// Ends the screen cast. Often Ubuntu has ended it already (the stream stopped): that is fine.
    pub async fn close(&self) {
        if let Err(e) = self.session.close().await {
            let text = e.to_string();
            if !text.contains("does not exist") && !text.contains("UnknownObject") {
                eprintln!("capio: screen cast session close: {text}");
            }
        }
    }
}

/// Where a monitor is, in global logical pixels: x, y, width, height.
pub type Spot = (i32, i32, i32, i32);

enum Outcome {
    Found(Cast),
    /// The portal gave other screens (a remembered choice for another monitor, or the wrong one picked).
    OtherScreen,
}

/// How often Ubuntu's Share Screen window is shown before Capio gives up on a wrong choice.
const ASKS: u32 = 2;

/// Opens a screen cast of `monitor`. None when the user or the portal said no (said on stderr or in a notice).
/// With more than one screen, Ubuntu's window lists them all: Capio says beforehand which one holds the area.
pub async fn open(monitor: &gdk::Monitor) -> Option<Cast> {
    let spot = super::windows::monitor_spot(monitor);
    if let Some(token) = prefs::get().screencast_token {
        match attempt(spot, Some(&token)).await {
            Ok(Outcome::Found(cast)) => return Some(cast),
            // Used up and for another screen: forget it, so the next time asks with the hint too.
            Ok(Outcome::OtherScreen) => prefs::set(|p| p.screencast_token = None),
            Err(e) => return quiet(e),
        }
    }
    let hint = choose_hint(monitor);
    for _ in 0..ASKS {
        if let Some(hint) = &hint {
            toast::show_hint("Choose the screen to record", hint);
        }
        let outcome = attempt(spot, None).await;
        toast::hide();
        match outcome {
            Ok(Outcome::Found(cast)) => return Some(cast),
            Ok(Outcome::OtherScreen) => continue,
            Err(e) => return quiet(e),
        }
    }
    let why = hint.unwrap_or_else(|| "Choose the screen with the area you want to record.".into());
    toast::error("Recording stopped", &format!("Ubuntu gave another screen. {why}"));
    None
}

fn quiet(e: ashpd::Error) -> Option<Cast> {
    eprintln!("capio: screen cast portal: {e}");
    None
}

async fn attempt(spot: Spot, token: Option<&str>) -> ashpd::Result<Outcome> {
    let proxy = Screencast::new().await?;
    let session = proxy.create_session(Default::default()).await?;
    let options = SelectSourcesOptions::default()
        .set_cursor_mode(CursorMode::EMBEDDED)
        .set_sources(SourceType::MONITOR)
        .set_multiple(true)
        .set_restore_token(token)
        .set_persist_mode(PersistMode::ExplicitlyRevoked);
    proxy.select_sources(&session, options).await?;
    let streams = proxy.start(&session, None, Default::default()).await?.response()?;
    let Some(stream) = pick(streams.streams(), spot) else {
        // Not remembered: "Remember this selection" must not keep the wrong screen for next time.
        eprintln!("capio: screen cast gave {:?}, the area is at {spot:?}", streams.streams().iter().map(Stream::position).collect::<Vec<_>>());
        let _ = session.close().await;
        return Ok(Outcome::OtherScreen);
    };
    if let Some(new) = streams.restore_token().filter(|new| token != Some(*new)) {
        let new = new.to_string();
        prefs::set(|p| p.screencast_token = Some(new));
    }
    let (node, size) = (stream.pipe_wire_node_id(), stream.size());
    let fd = proxy.open_pipe_wire_remote(&session, Default::default()).await?;
    Ok(Outcome::Found(Cast { node, size, fd, _proxy: proxy, session }))
}

/// "Choose “AOC 34"” …" for the monitor with the area; None with one screen (Ubuntu then shows only that one).
fn choose_hint(monitor: &gdk::Monitor) -> Option<String> {
    let all: Vec<gdk::Monitor> = gdk::Display::default()?.monitors().iter::<gdk::Monitor>().flatten().collect();
    if all.len() < 2 {
        return None;
    }
    // Limit: Ubuntu's own list order is not documented; left to right, then top to bottom, matches it on one row.
    let mut screens: Vec<((i32, i32), String, bool)> =
        all.iter().map(|m| ((m.geometry().x(), m.geometry().y()), monitor_name(m), m == monitor)).collect();
    screens.sort_by_key(|s| s.0);
    let names: Vec<String> = screens.iter().map(|s| s.1.clone()).collect();
    let index = screens.iter().position(|s| s.2)?;
    Some(format!("Choose {} in Ubuntu's window, then click Share.", screen_label(&names, index)))
}

/// The name Ubuntu's window shows for a screen ("Built-in display", "AOC 34\"").
fn monitor_name(m: &gdk::Monitor) -> String {
    m.description().or_else(|| m.model()).or_else(|| m.connector()).map(|s| s.to_string()).unwrap_or_default()
}

/// The screen at `index` (left to right) by its name, plus where it is when another screen has the same name.
fn screen_label(names: &[String], index: usize) -> String {
    let name = format!("\u{201c}{}\u{201d}", names[index]);
    if names.iter().filter(|n| **n == names[index]).count() < 2 {
        return name;
    }
    let place = match (index, names.len()) {
        (0, _) => "the left one".to_string(),
        (i, n) if i + 1 == n => "the right one".to_string(),
        (_, 3) => "the middle one".to_string(),
        (i, _) => format!("number {} from the left", i + 1),
    };
    format!("{name}, {place}")
}

/// The stream of the monitor at `spot`: by position, or the only stream when the portal gives no positions.
fn pick(streams: &[Stream], spot: Spot) -> Option<&Stream> {
    let at = |s: &&Stream| s.position() == Some((spot.0, spot.1));
    if let Some(s) = streams.iter().find(at) {
        return Some(s);
    }
    match streams {
        [only] if only.position().is_none() => Some(only),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_is_named_and_placed_only_when_its_name_repeats() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mixed = names(&["Built-in display", "AOC 34\"", "Microstep 27\""]);
        assert_eq!(screen_label(&mixed, 1), "\u{201c}AOC 34\"\u{201d}");
        let same = names(&["Dell 27\"", "Dell 27\"", "Dell 27\""]);
        assert_eq!(screen_label(&same, 0), "\u{201c}Dell 27\"\u{201d}, the left one");
        assert_eq!(screen_label(&same, 1), "\u{201c}Dell 27\"\u{201d}, the middle one");
        assert_eq!(screen_label(&same, 2), "\u{201c}Dell 27\"\u{201d}, the right one");
        let four = names(&["A", "A", "A", "A"]);
        assert_eq!(screen_label(&four, 2), "\u{201c}A\u{201d}, number 3 from the left");
    }
}
