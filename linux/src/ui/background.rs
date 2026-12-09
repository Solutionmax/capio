//! Work off the GTK thread: network, encoding, text recognition. OWNER: data agent (A).

/// Runs `work` on a thread of its own; the answer arrives on the returned channel (await it on the GTK thread).
pub fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> async_channel::Receiver<T> {
    let (send, recv) = async_channel::bounded(1);
    let started = std::thread::Builder::new().name("capio-work".into()).spawn(move || {
        let _ = send.send_blocking(work());
    });
    if let Err(e) = started {
        eprintln!("capio: no worker thread: {e}");
    }
    recv
}
