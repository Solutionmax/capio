//! Mirrors Capio/RecordingSession.swift, Recorder.swift, RecordingBar.swift, Audio*.swift, TrimView.swift,
//! TrimWindow.swift and the camera bubble. OWNER: record agent (C). Keep the signatures below.
pub mod audio;
pub(crate) mod bar;
pub(crate) mod bubble;
mod film;
mod gif;
mod pipeline;
mod portal;
mod session;
mod stage;
mod timeline;
mod trimmer;
mod trim_strip;
pub mod trim_window;
pub mod webcam;
pub mod windows;
mod zoom;

pub(crate) use session::tell_later;
pub use trimmer::tidy;

use crate::core::geometry::Rect;
use crate::core::history::CaptureKind;
use crate::core::recording_choices::RecordingOptions;

/// What the ready step hands over when the countdown ends.
pub struct Request {
    pub kind: CaptureKind,
    pub monitor: gtk::gdk::Monitor,
    /// The area, in logical pixels relative to the monitor's top left.
    pub rect: Rect,
    pub options: RecordingOptions,
    /// The webcam bubble from the ready step, if it was on; the recording keeps it on screen.
    pub camera: Option<bubble::Bubble>,
    /// Takes the overlays away. Runs once the recording has a window of its own on the screen, before anything is recorded.
    pub cover: Box<dyn FnOnce()>,
}

pub fn start(request: Request) {
    session::start(request);
}

/// Stops the running recording (second press of the shortcut, the top bar icon, or Stop).
pub fn stop() {
    session::stop();
}

pub fn is_recording() -> bool {
    session::is_recording()
}

/// Capio quits: what is recorded until now is saved, all of it, without the trim strip. False when there is nothing to wait for.
pub fn finish_for_quit() -> bool {
    session::finish_for_quit()
}

/// Length in seconds and picture size of a video that can be opened. Blocks: call it off the main thread.
pub fn probe(video: &std::path::Path) -> Option<(f64, (u32, u32))> {
    trimmer::probe(video).map(|p| (p.duration, (p.width, p.height)))
}
