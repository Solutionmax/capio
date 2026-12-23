//! Mirrors Capio/StepPane.swift: the window with a guide. The page as it will be saved, to put the last words right, and
//! what to do with it. The files are made in `saving.rs`.
use super::canvas::{self, Canvas};
use super::head::{self, Act, Head, State};
use super::reading::{self, StepFolder};
use super::tools;
use crate::core::step_guide::{StepModel, Typing};
use crate::core::step_page::{StepText, WIDTH};
use crate::prefs;
use crate::ui::clear_window::ClearWindow;
use crate::ui::{desk, style, toast};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

const SIDE: i32 = 14;
const HEAD: i32 = 54;
const TALLEST: i32 = 1_180;
/// Over and under the window.
const SCREEN_ROOM: i32 = 90;
const TICK: Duration = Duration::from_millis(1_600);
/// So many pictures are read at once: Tesseract uses a processor each.
const READERS: usize = 4;

/// What was made last, for a moment on its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    Copied,
    Pdf,
    Picture,
}

pub struct StepPane {
    pub model: RefCell<StepModel>,
    clear: ClearWindow,
    head: Head,
    pub canvas: Rc<Canvas>,
    pub state: Cell<State>,
    /// So many are reading now, and what they tried this time.
    readers: Cell<usize>,
    tried: RefCell<HashSet<u32>>,
    /// The answer was Discard, or it is being kept without a question.
    is_free: Cell<bool>,
    ticks: Cell<u32>,
    /// The pictures: gone with the window.
    _folder: Rc<StepFolder>,
}

fn load_css() {
    thread_local!(static LOADED: Cell<bool> = const { Cell::new(false) });
    if !LOADED.replace(true) {
        style::add(&[head::CSS, canvas::CSS, tools::CSS].concat());
    }
}

impl StepPane {
    pub fn new(model: StepModel, folder: Rc<StepFolder>) -> Rc<StepPane> {
        load_css();
        crate::capture::glass::load();
        let pane = Rc::new_cyclic(|me: &std::rc::Weak<StepPane>| {
            let on = me.clone();
            let head = Head::new(move |a| {
                if let Some(p) = on.upgrade() {
                    p.act(a);
                }
            });
            let canvas = Canvas::new(me);
            let whole = whole(&head, &canvas);
            let high = desk::monitors().iter().map(|(_, f)| f.height()).min().map_or(TALLEST, |h| (h - SCREEN_ROOM).min(TALLEST));
            StepPane {
                model: RefCell::new(model),
                clear: ClearWindow::new("Step guide", WIDTH as i32 + 2 * SIDE, high, &whole),
                head,
                canvas,
                state: Cell::default(),
                readers: Cell::new(0),
                tried: RefCell::default(),
                is_free: Cell::new(false),
                ticks: Cell::new(0),
                _folder: folder,
            }
        });
        pane.listen();
        pane.refresh();
        pane
    }

    fn listen(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.clear.window.connect_close_request(move |_| match me.upgrade() {
            Some(p) if !p.may_close() => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        let me = Rc::downgrade(self);
        self.clear.window.connect_hide(move |_| {
            if let Some(p) = me.upgrade() {
                super::closed(&p);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, flags| match me.upgrade() {
            Some(p) if p.key(key, flags) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        self.clear.window.add_controller(keys);
    }

    pub fn open(self: &Rc<Self>) {
        self.clear.open();
        // Read while the user looks at the page, so the button can say how many there are.
        match prefs::get().private_details.as_str() {
            "hide" => self.hide(true),
            "offer" => self.read(),
            _ => {}
        }
    }

    pub fn window(&self) -> &gtk::Window {
        &self.clear.window
    }

    // ---- What is on the screen ----

    /// Every change goes through here, so the page always shows what the guide is.
    pub fn change(self: &Rc<Self>, f: impl FnOnce(&mut StepModel)) {
        f(&mut self.model.borrow_mut());
        self.refresh();
    }

    pub fn set_state(&self, f: impl FnOnce(&mut State)) {
        let mut state = self.state.get();
        f(&mut state);
        self.state.set(state);
        self.head.show(&self.model.borrow(), state);
    }

    fn refresh(&self) {
        let m = self.model.borrow();
        let items = m.items();
        let is_too_long = super::export::is_too_long(&m.head(), &items);
        self.canvas.show(&m, items);
        drop(m);
        let is_reading = self.readers.get() > 0;
        self.set_state(|s| (s.is_too_long, s.is_reading) = (is_too_long, is_reading));
    }

    /// "Saved" on the button, for a moment.
    pub fn tick(self: &Rc<Self>, what: Done) {
        self.ticks.set(self.ticks.get() + 1);
        self.set_state(|s| s.done = Some(what));
        let (me, mine) = (Rc::downgrade(self), self.ticks.get());
        glib::timeout_add_local_once(TICK, move || {
            if let Some(p) = me.upgrade().filter(|p| p.ticks.get() == mine) {
                p.set_state(|s| s.done = None);
            }
        });
    }

    /// Tab goes on to the next text; else the page has the keys again.
    pub fn typing_ended(self: &Rc<Self>, typing: Typing, goes_on: bool) {
        if self.model.borrow().typing != Some(typing) {
            return;
        }
        let next = self.model.borrow().next_text(typing).filter(|_| goes_on);
        self.change(|m| match next {
            Some(t) => m.start_typing(t),
            None => m.end_typing(),
        });
        if let Some(id) = next.and_then(|t| t.step) {
            self.canvas.reveal(id);
        }
    }

    // ---- Closing ----

    fn may_close(self: &Rc<Self>) -> bool {
        if self.is_free.get() {
            return true;
        }
        self.change(StepModel::end_typing);
        if self.state.get().is_making {
            return false;
        }
        if !self.model.borrow().has_unsaved() {
            return true;
        }
        self.clear.open();
        self.set_state(|s| s.asks = true);
        false
    }

    pub fn has_unsaved(&self) -> bool {
        !self.is_free.get() && (self.state.get().is_making || self.model.borrow().has_unsaved())
    }

    /// False when it has to ask first.
    pub fn leave(self: &Rc<Self>) -> bool {
        if !self.may_close() {
            self.clear.open();
            return false;
        }
        self.clear.window.set_visible(false);
        true
    }

    /// Without a question from here on.
    pub fn set_free(&self) {
        self.is_free.set(true);
    }

    fn act(self: &Rc<Self>, a: Act) {
        match a {
            Act::Undo => self.change(StepModel::undo),
            Act::Hide => {
                let on = !self.model.borrow().hides;
                self.hide(on);
            }
            Act::Copy => self.copy_picture(),
            Act::Pdf => self.save_pdf(),
            Act::Picture => self.save_picture(),
            Act::Discard => {
                self.set_free();
                self.clear.window.close();
            }
            Act::Keep => self.set_state(|s| s.asks = false),
        }
    }

    // ---- Private details ----

    fn hide(self: &Rc<Self>, on: bool) {
        self.change(|m| m.hide(on));
        if on {
            self.read();
        }
    }

    pub fn is_reading(&self) -> bool {
        self.readers.get() > 0
    }

    /// Reads the pictures that were not read yet, a few at a time and not on the GTK thread.
    pub fn read(self: &Rc<Self>) {
        if self.is_reading() || self.model.borrow().unread().is_empty() {
            return;
        }
        self.tried.borrow_mut().clear();
        let many = std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, READERS);
        self.readers.set(many);
        self.refresh();
        for _ in 0..many {
            let me = Rc::downgrade(self);
            glib::spawn_future_local(async move {
                while let Some((id, shot)) = me.upgrade().and_then(|p| p.next_unread()) {
                    let found = gio::spawn_blocking(move || reading::private(&shot)).await.ok().flatten();
                    // One that could not be read stays unread: that is not the same as nothing private.
                    if let (Some(p), Some(details)) = (me.upgrade(), found) {
                        p.change(|m| m.found(id, details));
                    }
                }
                if let Some(p) = me.upgrade() {
                    p.readers.set(p.readers.get() - 1);
                    p.read_ended();
                }
            });
        }
    }

    fn next_unread(&self) -> Option<(u32, std::sync::Arc<crate::core::step_guide::StepShot>)> {
        let m = self.model.borrow();
        let mut tried = self.tried.borrow_mut();
        let next = m.unread().into_iter().find(|s| !tried.contains(&s.id))?;
        tried.insert(next.id);
        Some((next.id, next.shot.clone()))
    }

    fn read_ended(self: &Rc<Self>) {
        if self.is_reading() {
            return;
        }
        self.refresh();
        self.warn_unread();
    }

    fn warn_unread(&self) {
        let m = self.model.borrow();
        if !m.may_leave() {
            let which = m.unread_words();
            toast::show_error(
                "Not everything is covered",
                &format!("Capio could not read the picture of {which}. Copy or save to try again, or show the private details first."),
            );
        }
    }

    // ---- Keys ----

    fn key(self: &Rc<Self>, key: gdk::Key, flags: gdk::ModifierType) -> bool {
        let (control, shift) = (flags.contains(gdk::ModifierType::CONTROL_MASK), flags.contains(gdk::ModifierType::SHIFT_MASK));
        let is_other = flags.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK);
        if self.state.get().asks {
            return self.answer(key.to_lower(), control);
        }
        if is_other {
            return false;
        }
        if control {
            return self.command(key.to_lower(), shift);
        }
        self.model.borrow().typing.is_none() && self.plain_key(key.to_lower())
    }

    fn answer(self: &Rc<Self>, key: gdk::Key, control: bool) -> bool {
        match key {
            gdk::Key::d if control => self.act(Act::Discard),
            gdk::Key::Escape => self.act(Act::Keep),
            // Return and Tab work as ever for whoever goes past the buttons with the keyboard.
            gdk::Key::Return | gdk::Key::KP_Enter if !self.is_on_button() => self.act(Act::Keep),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space => return !self.is_on_button(),
            gdk::Key::Tab | gdk::Key::ISO_Left_Tab => return false,
            _ => {}
        }
        true
    }

    fn is_on_button(&self) -> bool {
        gtk::prelude::GtkWindowExt::focus(&self.clear.window).is_some_and(|w| w.is::<gtk::Button>())
    }

    fn command(self: &Rc<Self>, key: gdk::Key, shift: bool) -> bool {
        let picked = self.model.borrow().picked;
        match key {
            gdk::Key::s if shift => self.save_pdf(),
            gdk::Key::s => self.save_picture(),
            _ if self.model.borrow().typing.is_some() => return false,
            gdk::Key::Up => self.move_step(picked, -1),
            gdk::Key::Down => self.move_step(picked, 1),
            gdk::Key::c => self.copy_picture(),
            gdk::Key::z if !shift => self.change(StepModel::undo),
            _ => return false,
        }
        true
    }

    fn move_step(self: &Rc<Self>, picked: Option<u32>, by: i32) {
        if let Some(id) = picked {
            self.change(|m| m.shift(id, by));
            self.canvas.reveal(id);
        }
    }

    fn plain_key(self: &Rc<Self>, key: gdk::Key) -> bool {
        let picked = self.model.borrow().picked;
        match (key, picked) {
            (gdk::Key::Escape, Some(_)) => self.change(|m| m.picked = None),
            (gdk::Key::Up, _) => self.pick(-1),
            (gdk::Key::Down, _) => self.pick(1),
            (gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space, _) if self.is_on_button() => return false,
            (gdk::Key::Return | gdk::Key::KP_Enter, None) => self.change(|m| m.start_typing(Typing::HEAD)),
            (gdk::Key::Return | gdk::Key::KP_Enter, step) => self.change(|m| m.start_typing(Typing { step, kind: StepText::Title })),
            (gdk::Key::BackSpace | gdk::Key::Delete, Some(id)) => {
                self.change(|m| m.delete(id));
                let next = self.model.borrow().picked;
                next.into_iter().for_each(|id| self.canvas.reveal(id));
            }
            (gdk::Key::h, _) => self.act(Act::Hide),
            (gdk::Key::n, Some(id)) => self.change(|m| m.start_typing(Typing { step: Some(id), kind: StepText::Note })),
            (gdk::Key::w | gdk::Key::space, Some(id)) => self.change(|m| m.toggle_whole(id)),
            _ => return false,
        }
        true
    }

    fn pick(self: &Rc<Self>, d: i32) {
        self.change(|m| m.pick(d));
        let picked = self.model.borrow().picked;
        picked.into_iter().for_each(|id| self.canvas.reveal(id));
    }
}

/// The buttons, and under them the page.
fn whole(head: &Head, canvas: &Canvas) -> gtk::Box {
    let bar = gtk::Box::builder().height_request(HEAD).margin_start(SIDE + 4).margin_end(SIDE).spacing(10).build();
    let controls = |side| {
        let c = gtk::WindowControls::builder().side(side).valign(gtk::Align::Center).build();
        // On the side where this Ubuntu has none it takes no room.
        c.bind_property("empty", &c, "visible").invert_boolean().sync_create().build();
        c
    };
    bar.append(&controls(gtk::PackType::Start));
    bar.append(&head.root);
    bar.append(&controls(gtk::PackType::End));
    canvas.root.set_margin_start(SIDE);
    canvas.root.set_margin_end(SIDE);
    canvas.root.set_margin_bottom(SIDE);
    canvas.root.set_vexpand(true);
    let all = gtk::Box::new(gtk::Orientation::Vertical, 0);
    all.append(&bar);
    all.append(&canvas.root);
    all
}
