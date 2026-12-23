//! The page on the screen (`StepScroll` in Capio/StepPaneView.swift): the name and the steps under each other. Only the
//! pictures near what is in view are in memory.
use super::pane::StepPane;
use super::step_view::{self, Content, OVER, Shown, StepView};
use crate::capture::glass;
use crate::core::private_details::CoverChoice;
use crate::core::step_guide::StepModel;
use crate::core::step_page::{self, BOTTOM, LEFT, StepItem, WIDTH};
use crate::prefs;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const CSS: &str = "
.guide-sheet { background: white; border-radius: 20px; box-shadow: 0 0 0 1px rgba(0,0,0,0.12); }
.guide-sheet scrolledwindow, .guide-sheet viewport { background: none; border: none; }
.guide-sheet undershoot, .guide-sheet overshoot { background: none; box-shadow: none; }
.guide-sheet scrollbar { background: none; border: none; }
.guide-sheet scrollbar slider { background-color: rgba(20,24,29,0.3); border: none; }
.guide-sheet .none { font-size: 17px; font-weight: 400; color: #47515B; }
";

/// Room over a step that was scrolled to: its number a little under the edge.
const ABOVE: f64 = 28.0;

pub struct Canvas {
    pub root: gtk::Box,
    scroller: gtk::ScrolledWindow,
    list: gtk::Box,
    head: Rc<StepView>,
    rows: RefCell<Vec<Row>>,
    none: gtk::Label,
    pane: Weak<StepPane>,
}

struct Row {
    id: u32,
    view: Rc<StepView>,
    top: Cell<f64>,
    height: Cell<f64>,
}

impl Canvas {
    pub fn new(pane: &Weak<StepPane>) -> Rc<Canvas> {
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let head = StepView::new(pane);
        list.append(&head.root);
        let none = gtk::Label::builder().label("No steps left. Ctrl Z brings the last one back.").xalign(0.0).margin_start(LEFT as i32).visible(false).build();
        none.add_css_class("none");
        list.append(&none);
        list.set_margin_bottom(BOTTOM as i32);
        list.set_size_request(WIDTH as i32, -1);
        let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).hexpand(true).child(&list).build();
        let root = gtk::Box::builder().overflow(gtk::Overflow::Hidden).build();
        root.add_css_class("guide-sheet");
        root.append(&scroller);
        let canvas = Rc::new(Canvas { root, scroller, list, head, rows: RefCell::default(), none, pane: pane.clone() });
        let look = |c: &Rc<Canvas>| {
            let me = Rc::downgrade(c);
            move |_: &gtk::Adjustment| {
                if let Some(c) = me.upgrade() {
                    c.look();
                }
            }
        };
        canvas.scroller.vadjustment().connect_value_changed(look(&canvas));
        canvas.scroller.vadjustment().connect_changed(look(&canvas));
        canvas
    }

    pub fn show(&self, m: &StepModel, items: Vec<StepItem>) {
        let steps = &m.guide.steps;
        let choice = CoverChoice::from_stored(&prefs::get().covers);
        let typing = |id: Option<u32>| m.typing.filter(|t| t.step == id).map(|t| t.kind);
        let head = Content::Head(m.head());
        let mut y = step_view::height(&head, false);
        self.head.show(Shown { content: head, typing: typing(None), is_picked: false, is_last: false, step: None, covers: vec![], choice }, y);
        let mut old = self.rows.take();
        let mut after = self.head.root.clone();
        let mut rows = Vec::with_capacity(steps.len());
        for (i, (step, item)) in steps.iter().zip(items).enumerate() {
            let known = old.iter().position(|r| r.id == step.id).map(|at| old.remove(at));
            let row = known.unwrap_or_else(|| {
                let view = StepView::new(&self.pane);
                self.list.append(&view.root);
                Row { id: step.id, view, top: Cell::new(0.0), height: Cell::new(0.0) }
            });
            self.list.reorder_child_after(&row.view.root, Some(&after));
            after = row.view.root.clone();
            let (is_last, block) = (i + 1 == steps.len(), step_page::block(&item, 1.0, super::page::RULE));
            let content = Content::Step(Box::new((item, block)));
            let height = step_view::height(&content, is_last);
            let shown = Shown {
                content,
                typing: typing(Some(step.id)),
                is_picked: m.picked == Some(step.id),
                is_last,
                step: Some(step.clone()),
                covers: m.covered(step.id),
                choice,
            };
            row.view.show(shown, height);
            row.top.set(y);
            row.height.set(height);
            y += height;
            rows.push(row);
        }
        old.into_iter().for_each(|r| self.list.remove(&r.view.root));
        self.rows.replace(rows);
        self.none.set_visible(steps.is_empty());
        self.look();
    }

    /// The pictures in view and one screen above and below it.
    fn look(&self) {
        let a = self.scroller.vadjustment();
        let page = a.page_size().max(600.0);
        let (from, to) = (a.value() - page, a.value() + 2.0 * page);
        for r in self.rows.borrow().iter() {
            r.view.set_near(r.top.get() < to && r.top.get() + r.height.get() > from);
        }
    }

    /// Scrolls to a step, once everything has its place.
    pub fn reveal(self: &Rc<Self>, id: u32) {
        let me = self.clone();
        gtk::glib::idle_add_local_once(move || {
            let rows = me.rows.borrow();
            let Some(i) = rows.iter().position(|r| r.id == id) else { return };
            let a = me.scroller.vadjustment();
            let to = if i == 0 { 0.0 } else { rows[i].top.get() + OVER - ABOVE }.min(a.upper() - a.page_size()).max(0.0);
            let (from, gone) = (a.value(), Cell::new(0.0));
            glass::animate(&me.scroller, move |dt| {
                gone.set(f64::min(gone.get() + dt / 0.25, 1.0));
                let t = gone.get();
                a.set_value(from + (to - from) * t * t * (3.0 - 2.0 * t));
                t >= 1.0
            });
        });
    }
}
