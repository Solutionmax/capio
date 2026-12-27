//! The top bar icon when the helper is not there: a StatusNotifierItem (Ubuntu shows these out of the box).
//! Left click opens the overview, the menu has every action. With the helper, the helper's own button
//! replaces this, so there is never a second icon. OWNER: main (me).
use gtk::glib;
use gtk::prelude::*;

struct Tray {
    send: async_channel::Sender<&'static str>,
}

impl Tray {
    fn send(&self, action: &'static str) {
        let _ = self.send.try_send(action);
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        crate::APP_ID.into()
    }
    fn title(&self) -> String {
        "Capio".into()
    }
    fn icon_name(&self) -> String {
        "net.solutionmax.capio-symbolic".into()
    }
    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        self.send("history");
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let item = |label: &str, action: &'static str| {
            StandardItem { label: label.into(), activate: Box::new(move |t: &mut Self, _token| t.send(action)), ..Default::default() }
                .into()
        };
        vec![
            // Mac order; "Show Captures" only here, since the tray has no left click of its own.
            item("Show Captures", "history"),
            ksni::MenuItem::Separator,
            item("Select an Area", "area"),
            item("Quick Screenshot", "quick"),
            item("Window Screenshot", "window"),
            item("Same Area Again", "again"),
            item("Full Page", "full-page"),
            item("Copy Text", "text"),
            item("Make a Step Guide", "guide"),
            item("Record Screencast", "screencast"),
            item("Record GIF", "gif"),
            ksni::MenuItem::Separator,
            item("Open Capio Folder", "open-folder"),
            item("Check for Updates…", "check-updates"),
            ksni::MenuItem::Separator,
            item("Settings…", "settings"),
            item("Quit Capio", "quit"),
        ]
    }
}

pub fn start(app: &gtk::Application) {
    let (send, recv) = async_channel::unbounded::<&'static str>();
    let app = app.downgrade();
    glib::spawn_future_local(async move {
        while let Ok(action) = recv.recv().await {
            if let Some(app) = app.upgrade() {
                app.activate_action(action, None);
            }
        }
    });
    // The helper may start a moment after Capio at login; look twice before showing a second icon.
    glib::timeout_add_seconds_local_once(3, move || {
        if crate::helper::available() {
            return;
        }
        std::thread::spawn(move || {
            use ksni::blocking::TrayMethods;
            match (Tray { send }).spawn() {
                Ok(handle) => std::mem::forget(handle),
                Err(e) => eprintln!("capio: no top bar icon: {e}"),
            }
        });
    });
}
