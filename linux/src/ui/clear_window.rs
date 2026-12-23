//! Mirrors Capio/ClearWindow.swift: an ordinary window (overview, dock, behind other windows) made of the light or dark
//! glass, with a height that follows what is in it. Settings and the update are one. GNOME itself moves it in and out.
use crate::core::spring::Spring;
use crate::helper;
use crate::ui::style;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const CSS: &str = r#"
window.capio-pane-window, window.capio-pane-window.background {
  color: @pane_ink; background: linear-gradient(@pane_top, @pane_low); border-radius: 30px; border: none; outline: none;
  box-shadow: inset 0 1px 0 @pane_shine, 0 0 0 1px rgba(0,0,0,0.22), 0 5px 12px rgba(0,0,0,0.14), 0 20px 40px rgba(0,0,0,0.3);
}
window.capio-pane-window:backdrop { box-shadow: inset 0 1px 0 @pane_shine, 0 0 0 1px rgba(0,0,0,0.2), 0 4px 10px rgba(0,0,0,0.1), 0 14px 30px rgba(0,0,0,0.18); }
window.capio-pane-window.round34, window.capio-pane-window.background.round34 { border-radius: 34px; }
window.capio-pane-window > .titlebar { min-height: 0; padding: 0; margin: 0; border: none; background: none; box-shadow: none; }
window.capio-pane-window { font-family: Inter, "Adwaita Sans", Cantarell, Ubuntu, sans-serif; font-size: 14px; font-weight: 500; }
window.capio-pane-window .dim { color: @pane_mute; }
window.capio-pane-window windowcontrols { margin: 0; padding: 0; }
window.capio-pane-window windowcontrols button { all: unset; min-width: 28px; min-height: 28px; margin-left: 6px; border-radius: 14px; -gtk-icon-size: 16px;
  color: @pane_ink; background-color: alpha(@pane_ink, 0.08); transition: background-color 120ms ease-out; }
window.capio-pane-window windowcontrols button > image { background: none; box-shadow: none; }
window.capio-pane-window windowcontrols button:hover { background-color: alpha(@pane_ink, 0.16); }
window.capio-pane-window windowcontrols button:focus-visible { outline: 2px solid @accent_text; outline-offset: 2px; }
"#;

/// Room between the window and the edges of the screen, the top bar included.
const SCREEN_ROOM: i32 = 90;

#[derive(Clone)]
pub struct ClearWindow {
    pub window: gtk::Window,
    root: gtk::Box,
    width: i32,
    height: Rc<Cell<Spring>>,
    ticking: Rc<Cell<bool>>,
}

impl ClearWindow {
    /// `width` never changes. The window hides when it closes, so it comes back as it was.
    pub fn new(title: &str, width: i32, height: i32, content: &impl IsA<gtk::Widget>) -> ClearWindow {
        load_css();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_size_request(width, height);
        content.set_vexpand(true);
        root.append(content);
        let window = gtk::Window::builder()
            .title(title)
            .resizable(false)
            .hide_on_close(true)
            .icon_name("net.solutionmax.capio")
            // Every free spot moves the window: there is no bar for that.
            .child(&gtk::WindowHandle::builder().child(&root).build())
            .build();
        // With a title bar of our own GTK draws the edge and the shadow; this one is empty.
        window.set_titlebar(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        window.add_css_class("capio-pane-window");
        if let Some(app) = gio::Application::default().and_then(|a| a.downcast::<gtk::Application>().ok()) {
            window.set_application(Some(&app));
        }
        window.add_controller(closing_keys());
        ClearWindow { window, root, width, height: Rc::new(Cell::new(Spring::new(height.into()))), ticking: Rc::default() }
    }

    /// To the front, also when it was open behind something else.
    pub fn open(&self) {
        self.window.present();
        helper::focus(&self.window);
    }

    /// Another height, on a spring while the window is on the screen.
    pub fn grow(&self, to: f64) {
        let to = to.min(self.tallest()).round();
        if self.height.get().target == to {
            return;
        }
        if !self.window.is_mapped() || !style::moves() {
            self.height.set(Spring::new(to));
            self.root.set_size_request(self.width, to as i32);
            return;
        }
        self.height.set(self.height.get().going(to, 0.32, 0.9, 0.0));
        if self.ticking.replace(true) {
            return;
        }
        let (height, ticking, width, last) = (self.height.clone(), self.ticking.clone(), self.width, Cell::new(None));
        self.root.add_tick_callback(move |root, clock| {
            let now = clock.frame_time();
            let dt = last.replace(Some(now)).map_or(1.0 / 60.0, |t: i64| (now - t) as f64 / 1e6).min(0.05);
            height.set(height.get().stepped(dt));
            root.set_size_request(width, height.get().value.round() as i32);
            ticking.set(!height.get().is_at_rest());
            if ticking.get() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    /// As much as fits on the screen.
    fn tallest(&self) -> f64 {
        let monitor = self.window.surface().and_then(|s| s.display().monitor_at_surface(&s));
        monitor.map_or(f64::MAX, |m| f64::from(m.geometry().height() - SCREEN_ROOM))
    }
}

fn load_css() {
    thread_local!(static DONE: Cell<bool> = const { Cell::new(false) });
    if !DONE.replace(true) {
        style::add(CSS);
    }
}

/// Runs `f` when the app ends and GTK still works. A window that a thread local holds has to go then: after that its last
/// words reach things that are gone, and the process aborts.
pub fn at_quit(f: impl Fn() + 'static) {
    if let Some(app) = gio::Application::default() {
        app.connect_shutdown(move |_| f());
    }
}

/// Esc and Ctrl W close it. After everything inside had its turn: a menu or a field that listens for keys goes first.
fn closing_keys() -> gtk::ShortcutController {
    let keys = gtk::ShortcutController::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Bubble);
    for key in ["Escape", "<Control>w"] {
        let close = gtk::CallbackAction::new(|w, _| {
            if let Some(w) = w.downcast_ref::<gtk::Window>() {
                w.close();
            }
            glib::Propagation::Stop
        });
        keys.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(key), Some(close)));
    }
    keys
}
