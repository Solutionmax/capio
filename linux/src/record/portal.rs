//! The screen cast portal: Ubuntu asks once which screens Capio may record, and remembers it (restore token).
//! A recording takes the stream of the monitor the area is on.
use crate::prefs;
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
    /// The portal gave other screens (a remembered choice for another monitor).
    OtherScreen,
}

/// Opens a screen cast of the monitor at `spot`. None when the user or the portal said no (said on stderr).
pub async fn open(spot: Spot) -> Option<Cast> {
    let token = prefs::get().screencast_token;
    match attempt(spot, token.as_deref()).await {
        Ok(Outcome::Found(cast)) => Some(cast),
        // The remembered choice is for another screen: ask again, once.
        Ok(Outcome::OtherScreen) if token.is_some() => match attempt(spot, None).await {
            Ok(Outcome::Found(cast)) => Some(cast),
            Ok(Outcome::OtherScreen) => {
                crate::ui::toast::error("Recording stopped", "Choose the screen with the area you want to record.");
                None
            }
            Err(e) => quiet(e),
        },
        Ok(Outcome::OtherScreen) => {
            crate::ui::toast::error("Recording stopped", "Choose the screen with the area you want to record.");
            None
        }
        Err(e) => quiet(e),
    }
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
    if let Some(new) = streams.restore_token() {
        if token != Some(new) {
            let new = new.to_string();
            prefs::set(|p| p.screencast_token = Some(new));
        }
    }
    let Some(stream) = pick(streams.streams(), spot) else {
        let _ = session.close().await;
        return Ok(Outcome::OtherScreen);
    };
    let (node, size) = (stream.pipe_wire_node_id(), stream.size());
    let fd = proxy.open_pipe_wire_remote(&session, Default::default()).await?;
    Ok(Outcome::Found(Cast { node, size, fd, _proxy: proxy, session }))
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
