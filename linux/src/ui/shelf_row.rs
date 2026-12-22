//! The row of the overview (ShelfTrack in Capio/ShelfView.swift): cards by day, next to each other. Only the cards in
//! sight exist, so a thousand captures open as quickly as ten.
use crate::core::geometry::Rect;
use crate::core::shelf_plan::{FACE, START, ShelfPlan};
use crate::core::spring::Spring;
use crate::ui::paint::Edges;
use crate::ui::shelf_card::{Card, OnWish, Shown};
use crate::ui::style;
use crate::library;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use uuid::Uuid;

/// Where the cards start under the headings.
const CARDS: f64 = 26.0;
const HEADING: f64 = 2.0;
/// One notch of a wheel, in points.
const NOTCH: f64 = 120.0;
/// So many cards fall into place one after the other when the overview opens.
const FALLING: usize = 14;
const LEAVES: Duration = Duration::from_millis(260);

pub const CSS: &str = "
.shelf-row, .shelf-row viewport { background: none; }
.shelf-day { font-size: 13px; font-weight: 600; color: @pane_mute; }
";

struct Live {
    card: Rc<Card>,
    x: Spring,
}

/// What the row shows besides the plan.
#[derive(Clone, Default)]
pub struct Look {
    pub picked: Option<Uuid>,
    /// In the large view: its place stays empty.
    pub away: Option<Uuid>,
    /// Goes down as it goes: deleted, not filtered.
    pub dropping: Option<Uuid>,
    pub query: String,
    pub shows_size: bool,
}

pub struct Row {
    pub root: Edges,
    scroller: gtk::ScrolledWindow,
    fixed: gtk::Fixed,
    plan: RefCell<ShelfPlan>,
    look: RefCell<Look>,
    live: RefCell<HashMap<Uuid, Live>>,
    days: RefCell<Vec<(String, gtk::Label)>>,
    glide: Cell<Option<Spring>>,
    /// The first cards fall into place, once, when the sheet opens.
    lands: Cell<bool>,
    last: Cell<i64>,
    ticks: Cell<bool>,
    wish: OnWish,
}

impl Row {
    pub fn new(wish: OnWish) -> Rc<Row> {
        style::add(&format!("{CSS}{}{}", crate::ui::shelf_card::CSS, delays()));
        let fixed = gtk::Fixed::new();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .child(&fixed)
            .build();
        scroller.add_css_class("shelf-row");
        // The row scrolls to what the arrow keys are on by itself.
        if let Some(v) = scroller.child().and_downcast::<gtk::Viewport>() {
            v.set_scroll_to_focus(false);
        }
        let row = Rc::new(Row {
            root: Edges::new(&scroller),
            scroller,
            fixed,
            plan: RefCell::default(),
            look: RefCell::default(),
            live: RefCell::default(),
            days: RefCell::default(),
            glide: Cell::new(None),
            lands: Cell::new(true),
            last: Cell::new(0),
            ticks: Cell::new(false),
            wish,
        });
        let me = Rc::downgrade(&row);
        row.scroller.hadjustment().connect_value_changed(move |_| {
            if let Some(r) = me.upgrade() {
                r.sync(false);
            }
        });
        // How wide the row is: known once the window is there. Not in the middle of GTK giving everything its place.
        let me = Rc::downgrade(&row);
        row.scroller.hadjustment().connect_page_size_notify(move |_| {
            let me = me.clone();
            glib::idle_add_local_once(move || {
                if let Some(r) = me.upgrade() {
                    r.sync(true);
                }
            });
        });
        row.connect_wheel();
        row
    }

    /// Up and down scrolls the row too; sideways on a touchpad is what GTK does by itself.
    fn connect_wheel(self: &Rc<Self>) {
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        wheel.connect_scroll(move |c, dx, dy| {
            let Some(r) = me.upgrade() else { return glib::Propagation::Proceed };
            if c.unit() == gdk::ScrollUnit::Wheel {
                let d = if dx.abs() > dy.abs() { dx } else { dy };
                let from = r.glide.get().map_or(r.offset(), |g| g.target);
                r.glide_to(from + d * NOTCH);
                return glib::Propagation::Stop;
            }
            r.glide.set(None);
            if dx.abs() >= dy.abs() {
                return glib::Propagation::Proceed;
            }
            r.scroller.hadjustment().set_value(r.offset() + dy);
            glib::Propagation::Stop
        });
        self.root.add_controller(wheel);
    }

    pub fn offset(&self) -> f64 {
        self.scroller.hadjustment().value()
    }

    fn span(&self) -> f64 {
        f64::from(self.scroller.width().max(1))
    }

    fn glide_to(self: &Rc<Self>, to: f64) {
        let end = (self.plan.borrow().width - self.span()).max(0.0);
        let to = to.clamp(0.0, end);
        if !style::moves() {
            self.scroller.hadjustment().set_value(to);
            return;
        }
        let now = self.glide.get().unwrap_or(Spring::new(self.offset()));
        self.glide.set(Some(now.going(to, 0.3, 0.95, 0.0)));
        self.run();
    }

    /// Card `i` comes in sight when it is not.
    pub fn reveal(self: &Rc<Self>, i: usize) {
        let from = self.glide.get().map_or(self.offset(), |g| g.target);
        let to = self.plan.borrow().offset_showing(i, from, self.span());
        if to != from {
            self.glide_to(to);
        }
    }

    /// Another plan. `from_start` for another search or tab: the row starts at its beginning again.
    pub fn show(self: &Rc<Self>, plan: ShelfPlan, look: Look, from_start: bool) {
        self.fixed.set_size_request(plan.width.ceil() as i32, -1);
        // GTK learns the new width with the next layout; the end must be right before that.
        let bar = self.scroller.hadjustment();
        bar.set_upper(plan.width.max(self.span()));
        self.plan.replace(plan);
        self.look.replace(look);
        if from_start {
            self.glide.set(None);
            bar.set_value(0.0);
        }
        self.sync(true);
    }

    /// Only who is picked, in the large view or on its way out changed.
    pub fn mark(&self, look: Look) {
        self.look.replace(look);
        self.live.borrow().iter().for_each(|(id, l)| self.dress(*id, &l.card));
    }

    /// Empty, and the next cards fall into place.
    pub fn clear(&self) {
        for (_, l) in self.live.borrow_mut().drain() {
            self.fixed.remove(&l.card.root);
        }
        for (_, label) in self.days.borrow_mut().drain(..) {
            self.fixed.remove(&label);
        }
        self.glide.set(None);
        self.scroller.hadjustment().set_value(0.0);
        self.lands.set(true);
    }

    /// The first cards are there; what comes from now on just appears.
    pub fn landed(&self) {
        self.lands.set(false);
    }

    /// Where the picture of a capture is in the row; None when its card is out of sight.
    pub fn picture(&self, id: Uuid) -> Option<Rect> {
        const EDGE: f64 = 20.0;
        let plan = self.plan.borrow();
        let card = plan.cards.iter().find(|c| c.record.id == id)?;
        let x = card.x - self.offset();
        (x < self.span() - EDGE && x + card.width > EDGE).then(|| Rect::new(x, CARDS, card.width, FACE))
    }

    /// Where the card of a new capture will be: the first one.
    pub fn first(&self, width: f64) -> Rect {
        Rect::new(START, CARDS, width, FACE)
    }

    /// The menu of a card, for the keyboard.
    pub fn menu(&self, id: Uuid) {
        if let Some(l) = self.live.borrow().get(&id) {
            l.card.menu((24.0, 60.0));
        }
    }

    /// The cards that are in sight now, and nothing else. `moves` when the plan is another one: cards slide to their new
    /// places then.
    fn sync(self: &Rc<Self>, moves: bool) {
        let plan = self.plan.borrow();
        let shows_size = self.look.borrow().shows_size;
        let range = plan.visible(self.offset(), self.span().max(1.0));
        let seen = &plan.cards[range];
        let mut live = self.live.borrow_mut();
        let gone: Vec<Uuid> = live.keys().filter(|id| !seen.iter().any(|c| c.record.id == **id)).copied().collect();
        for id in gone {
            if let Some(l) = live.remove(&id) {
                self.dismiss(id, l, moves);
            }
        }
        for (i, c) in seen.iter().enumerate() {
            let id = c.record.id;
            let shown =
                Shown { is_uploading: library::is_uploading(id), is_trimming: library::is_trimming(id), shows_size };
            let same = |l: &Live| l.card.record == c.record && l.card.shown == shown;
            let was = live.get(&id).map(|l| l.x);
            if !live.get(&id).is_some_and(same) {
                if let Some(old) = live.remove(&id) {
                    self.fixed.remove(&old.card.root);
                }
                let card = Card::new(c, shown, self.wish.clone());
                if was.is_none() && moves {
                    self.enter(&card, i);
                }
                self.dress(id, &card);
                let x = was.unwrap_or(Spring::new(c.x));
                self.fixed.put(&card.root, x.value.round(), CARDS);
                live.insert(id, Live { card, x });
            }
            if let Some(l) = live.get_mut(&id).filter(|l| l.x.target != c.x) {
                l.x = if style::moves() && moves { l.x.going(c.x, 0.42, 0.8, 0.0) } else { Spring::new(c.x) };
                self.fixed.move_(&l.card.root, l.x.value.round(), CARDS);
            }
        }
        let slides = live.values().any(|l| !l.x.is_at_rest());
        drop(live);
        self.sync_days(&plan);
        drop(plan);
        if slides {
            self.run();
        }
    }

    fn enter(&self, card: &Card, i: usize) {
        if !self.lands.get() {
            card.root.add_css_class("come");
        } else if i < FALLING {
            card.root.add_css_class("fall");
            card.root.add_css_class(&format!("fall-{i}"));
        }
    }

    fn dress(&self, id: Uuid, card: &Card) {
        let look = self.look.borrow();
        let set = |class: &str, on: bool| {
            if on { card.root.add_css_class(class) } else { card.root.remove_css_class(class) }
        };
        set("picked", look.picked == Some(id));
        set("away", look.away == Some(id));
        card.search(&look.query);
    }

    /// Takes a card away: down when it was deleted, out when it is filtered, at once when it only scrolled away.
    fn dismiss(&self, id: Uuid, l: Live, moves: bool) {
        if !moves || !style::moves() {
            self.fixed.remove(&l.card.root);
            return;
        }
        let class = if self.look.borrow().dropping == Some(id) { "drop" } else { "leave" };
        ["come", "fall"].iter().for_each(|c| l.card.root.remove_css_class(c));
        l.card.root.add_css_class(class);
        l.card.root.set_can_target(false);
        let (fixed, root) = (self.fixed.clone(), l.card.root.clone());
        glib::timeout_add_local_once(LEAVES, move || {
            if root.parent().as_ref() == Some(fixed.upcast_ref()) {
                fixed.remove(&root);
            }
        });
    }

    /// A heading over the cards of each day in sight, that stays in sight as long as one of them is.
    fn sync_days(&self, plan: &ShelfPlan) {
        const EDGE: f64 = 40.0;
        let (offset, span) = (self.offset(), self.span());
        let seen: Vec<_> = plan.days.iter().filter(|d| d.max_x > offset - EDGE && d.min_x < offset + span + EDGE).collect();
        let mut days = self.days.borrow_mut();
        days.retain(|(title, label)| {
            let stays = seen.iter().any(|d| d.title == *title);
            if !stays {
                self.fixed.remove(label);
            }
            stays
        });
        for d in seen {
            let label = match days.iter().find(|(t, _)| *t == d.title) {
                Some((_, l)) => l.clone(),
                None => {
                    let l = gtk::Label::builder().label(&d.title).accessible_role(gtk::AccessibleRole::Heading).build();
                    l.add_css_class("shelf-day");
                    self.fixed.put(&l, 0.0, HEADING);
                    days.push((d.title.clone(), l.clone()));
                    l
                }
            };
            let (_, wide) = label.preferred_size();
            self.fixed.move_(&label, d.place(offset, f64::from(wide.width())).round(), HEADING);
        }
    }

    fn run(self: &Rc<Self>) {
        self.last.set(0);
        if self.ticks.replace(true) {
            return;
        }
        let me = Rc::downgrade(self);
        self.fixed.add_tick_callback(move |_, clock| {
            let Some(r) = me.upgrade() else { return glib::ControlFlow::Break };
            let before = r.last.replace(clock.frame_time());
            let dt = if before == 0 { 0.0 } else { (clock.frame_time() - before).clamp(0, 50_000) as f64 / 1e6 };
            let goes_on = r.step(dt);
            r.ticks.set(goes_on);
            if goes_on { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    fn step(&self, dt: f64) -> bool {
        let mut goes_on = false;
        for l in self.live.borrow_mut().values_mut().filter(|l| !l.x.is_at_rest() || l.x.value != l.x.target) {
            l.x = l.x.stepped(dt);
            self.fixed.move_(&l.card.root, l.x.value.round(), CARDS);
            goes_on = true;
        }
        if let Some(g) = self.glide.get().map(|g| g.stepped(dt)) {
            self.glide.set(Some(g).filter(|g| !g.is_at_rest()));
            self.scroller.hadjustment().set_value(g.value);
            goes_on |= !g.is_at_rest();
        }
        goes_on
    }
}

/// Every falling card a little after the one before it.
fn delays() -> String {
    (0..FALLING).map(|i| format!(".capio-glass.shown .shelf-card.fall-{i} {{ animation-delay: {}ms; }}\n", 90 + 34 * i)).collect()
}
