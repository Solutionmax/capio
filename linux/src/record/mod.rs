//! Mirrors Capio/RecordingSession.swift, Recorder.swift, RecordingBar.swift, Audio*.swift, TrimView.swift,
//! TrimWindow.swift and the camera bubble. OWNER: record agent (C). Keep the signatures below.
pub mod audio;
mod bar;
mod frame;
mod gif;
mod pipeline;
mod portal;
mod session;
mod timeline;
mod trimmer;
pub mod trim_window;
pub mod webcam;
mod windows;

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
    pub camera: Option<webcam::Bubble>,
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
