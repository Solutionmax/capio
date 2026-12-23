//! Mirrors `StepCanvasView` in Capio/StepCanvas.swift: a step (or the name of the guide) on the screen, drawn by the same
//! functions as the files. A click on a text turns it into a field that lies exactly on the drawn words.
use super::page::{self, RULE, SHADOW_ROOM};
use super::pane::StepPane;
use super::tools::{StepTools, Tool};
use super::typing::{Editor, End};
use crate::capture::{covers, style as fonts};
use crate::core::annotation::NUMBER_RADIUS;
use crate::core::geometry::{Point, Rect};
use crate::core::private_details::{CoverChoice, PrivateDetail};
use crate::core::step_guide::{GuideStep, StepShot, Typing};
use crate::core::step_page::{self, COLUMN, GAP, LEFT, StepBlock, StepItem, StepText, WIDTH};
use crate::ui::sheet::{Paint, bounds};
use crate::ui::style;
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// Room above a step for the edge of its number, which is a little higher than its first line.
pub const OVER: f64 = 8.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Head(String),
    Step(Box<(StepItem, StepBlock)>),
}

/// All a view needs to know.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub content: Content,
    pub typing: Option<StepText>,
    pub is_picked: bool,
    pub is_last: bool,
    /// The step itself; None for the name.
    pub step: Option<GuideStep>,
    pub covers: Vec<PrivateDetail>,
    pub choice: CoverChoice,
}

/// What a picture was made of.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    shot: Arc<StepShot>,
    part: Rect,
    place: Rect,
    covers: Vec<PrivateDetail>,
    choice: CoverChoice,
    scale: f64,
}

pub struct StepView {
    pub root: gtk::Overlay,
    paint: Paint,
    pane: Weak<StepPane>,
    shown: RefCell<Option<Shown>>,
    /// The picture with its shadow. Only there when it is near what is in view.
    picture: RefCell<Option<gdk::Texture>>,
    made: RefCell<Option<Key>>,
    is_near: Cell<bool>,
    over: Cell<Option<StepText>>,
    is_hovered: Cell<bool>,
    editor: RefCell<Option<Editor>>,
    tools: RefCell<Option<StepTools>>,
    /// Where the number of the arrow is while it is dragged, in points of the block.
    dragged: Cell<Option<Point>>,
}

impl StepView {
    pub fn new(pane: &Weak<StepPane>) -> Rc<StepView> {
        let view = Rc::new_cyclic(|me: &Weak<StepView>| {
            let me = me.clone();
            let paint = Paint::new(WIDTH as i32, 1, move |s, _, _| {
                if let Some(v) = me.upgrade() {
                    v.draw(s);
                }
            });
            let root = gtk::Overlay::builder().child(&paint).accessible_role(gtk::AccessibleRole::Group).build();
            StepView {
                root,
                paint,
                pane: pane.clone(),
                shown: RefCell::default(),
                picture: RefCell::default(),
                made: RefCell::default(),
                is_near: Cell::new(false),
                over: Cell::new(None),
                is_hovered: Cell::new(false),
                editor: RefCell::default(),
                tools: RefCell::default(),
                dragged: Cell::new(None),
            }
        });
        view.listen();
        view
    }

    pub fn show(self: &Rc<Self>, next: Shown, height: f64) {
        self.paint.set_size_request(WIDTH as i32, height as i32);
        let old = self.shown.replace(Some(next.clone()));
        if old.as_ref() == Some(&next) {
            return;
        }
        if let Content::Step(s) = &next.content {
            let note = if s.0.note.trim().is_empty() { String::new() } else { format!(", {}", s.0.note) };
            self.name(&format!("Step {}, {}{note}", s.0.number, s.0.title));
        } else if let Content::Head(text) = &next.content {
            self.name(if text.is_empty() { "Name of the guide" } else { text });
        }
        if old.as_ref().and_then(|o| o.typing) != next.typing {
            if let Some(e) = self.editor.take() {
                self.root.remove_overlay(&e.view);
            }
            if let Some(kind) = next.typing {
                self.start_typing(kind);
            }
        }
        if let (Some(e), Some(r)) = (self.editor.borrow().as_ref(), next.typing.and_then(|k| self.frame(k))) {
            e.place(&r);
        }
        self.show_tools();
        self.make_picture();
        self.paint.queue_draw();
    }

    fn name(&self, text: &str) {
        self.root.update_property(&[gtk::accessible::Property::Label(text)]);
    }

    fn with_step<T>(&self, f: impl FnOnce(&Shown, &StepItem, &StepBlock) -> T) -> Option<T> {
        let shown = self.shown.borrow();
        let shown = shown.as_ref()?;
        match &shown.content {
            Content::Step(s) => Some(f(shown, &s.0, &s.1)),
            Content::Head(_) => None,
        }
    }

    fn id(&self) -> Option<u32> {
        self.shown.borrow().as_ref()?.step.as_ref().map(|s| s.id)
    }

    // ---- The picture ----

    /// Far from what is in view the picture is let go: sixty of them would fill the memory.
    pub fn set_near(self: &Rc<Self>, on: bool) {
        if self.is_near.replace(on) == on {
            return;
        }
        if on {
            self.make_picture();
        } else {
            self.picture.take();
            self.made.take();
        }
    }

    fn scale(&self) -> f64 {
        self.root.native().and_then(|n| n.surface()).map_or(1.0, |s| s.scale())
    }

    /// Off the GTK thread; the old one stays until the new one is there.
    fn make_picture(self: &Rc<Self>) {
        if !self.is_near.get() {
            return;
        }
        let scale = self.scale();
        let key = self.with_step(|shown, _, b| {
            let step = shown.step.as_ref()?;
            Some((Key { shot: step.shot.clone(), part: step.part(), place: b.picture, covers: shown.covers.clone(), choice: shown.choice, scale }, b.clone()))
        });
        let Some((key, block)) = key.flatten().filter(|(k, _)| self.made.borrow().as_ref() != Some(k)) else { return };
        self.made.replace(Some(key.clone()));
        let (me, family) = (Rc::downgrade(self), fonts::system_family());
        glib::spawn_future_local(async move {
            let wanted = key.clone();
            let texture = gio::spawn_blocking(move || {
                fonts::set_family(&family);
                render(&key, &block)
            });
            let texture = texture.await.ok().flatten();
            let Some(view) = me.upgrade().filter(|v| v.made.borrow().as_ref() == Some(&wanted)) else { return };
            view.picture.replace(texture);
            view.paint.queue_draw();
        });
    }

    // ---- Drawing ----

    fn draw(&self, s: &gtk::Snapshot) {
        let shown = self.shown.borrow();
        let Some(shown) = shown.as_ref() else { return };
        if let Some(r) = self.over.get().and_then(|k| self.frame(k)) {
            s.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds(&r.inset(-8.0, -2.0)), 9.0));
            s.append_color(&gdk::RGBA::new(0.08, 0.1, 0.12, 0.05), &bounds(&r.inset(-8.0, -2.0)));
            s.pop();
        }
        match &shown.content {
            Content::Head(text) if shown.typing.is_none() => {
                let r = step_page::head_rect(if text.is_empty() { " " } else { text }, RULE);
                let cr = s.append_cairo(&bounds(&r.inset(-4.0, -4.0)));
                if text.is_empty() { page::draw_hint(&cr, StepText::Head, "Step guide", &r) } else { page::draw_words(&cr, StepText::Head, text, &r, None) }
            }
            Content::Head(_) => {}
            Content::Step(step) => {
                s.save();
                s.translate(&graphene::Point::new(0.0, OVER as f32));
                self.draw_step(s, shown, &step.0, &step.1);
                s.restore();
            }
        }
    }

    fn draw_step(&self, s: &gtk::Snapshot, shown: &Shown, item: &StepItem, b: &StepBlock) {
        let accent = style::accent().shades().base;
        let done = |r: Result<(), cairo::Error>| r.unwrap_or_else(|e| eprintln!("capio: drawing a step: {e}"));
        match self.picture.borrow().as_ref() {
            Some(p) => s.append_texture(p, &bounds(&roomy(&b.picture))),
            None => done(page::draw_picture(&s.append_cairo(&bounds(&roomy(&b.picture))), b, None)),
        }
        let words = s.append_cairo(&bounds(&Rect::new(0.0, -OVER, WIDTH, b.picture.y + OVER)));
        page::draw_texts(&words, item, b, accent, shown.typing);
        if item.title.is_empty() && shown.typing != Some(StepText::Title) {
            page::draw_hint(&words, StepText::Title, "What to do", &b.title);
        }
        let moved = self.dragged.get().map(|p| {
            let at = Point::new((p.x - b.picture.x) / b.zoom, (p.y - b.picture.y) / b.zoom);
            step_page::block(&StepItem { badge: Some(at), ..item.clone() }, 1.0, RULE)
        });
        let b = moved.as_ref().unwrap_or(b);
        done(page::draw_arrow(&s.append_cairo(&bounds(&b.picture)), item, b, accent));
        if shown.is_picked {
            const LINE: f64 = 3.0;
            let c = accent;
            let ring = gsk::RoundedRect::from_rect(bounds(&b.picture.inset(-LINE / 2.0, -LINE / 2.0)), (b.radius() + LINE / 2.0) as f32);
            s.append_border(&ring, &[LINE as f32; 4], &[gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, 1.0); 4]);
        }
    }

    // ---- The texts ----

    /// Where a text is in this view.
    fn frame(&self, kind: StepText) -> Option<Rect> {
        let shown = self.shown.borrow();
        match (&shown.as_ref()?.content, kind) {
            (Content::Head(text), StepText::Head) => Some(step_page::head_rect(if text.is_empty() { " " } else { text }, RULE)),
            (Content::Step(s), StepText::Title) => Some(s.1.title.offset(0.0, OVER)),
            (Content::Step(s), StepText::Note) => s.1.note.map(|n| n.offset(0.0, OVER)),
            _ => None,
        }
    }

    fn text_at(&self, p: Point) -> Option<StepText> {
        [StepText::Head, StepText::Title, StepText::Note].into_iter().find(|k| self.frame(*k).is_some_and(|r| r.inset(-8.0, -2.0).contains(p)))
    }

    fn start_typing(self: &Rc<Self>, kind: StepText) {
        let Some(r) = self.frame(kind) else { return };
        let text = match &self.shown.borrow().as_ref().map(|s| s.content.clone()) {
            Some(Content::Head(t)) => t.clone(),
            Some(Content::Step(s)) if kind == StepText::Title => s.0.title.clone(),
            Some(Content::Step(s)) => s.0.note.trim().to_string(),
            None => return,
        };
        let (typed, ended) = (self.pane.clone(), self.pane.clone());
        let typing = Typing { step: self.id(), kind };
        let editor = Editor::new(
            kind,
            &text,
            r.w,
            move |text| {
                if let Some(p) = typed.upgrade() {
                    p.change(|m| m.typed(text));
                }
            },
            move |end| {
                if let Some(p) = ended.upgrade() {
                    p.typing_ended(typing, end == End::Next);
                }
            },
        );
        editor.place(&r);
        self.root.add_overlay(&editor.view);
        editor.view.grab_focus();
        self.editor.replace(Some(editor));
    }

    // ---- Tools ----

    fn show_tools(self: &Rc<Self>) {
        let wanted = self.with_step(|shown, item, b| {
            let step = shown.step.as_ref()?;
            let is_whole = step.is_large().then_some(step.is_whole);
            (self.is_hovered.get() || shown.is_picked).then_some((is_whole, item.number == 1, shown.is_last, b.picture.y))
        });
        let Some((is_whole, is_first, is_last, top)) = wanted.flatten() else {
            if let Some(t) = self.tools.take() {
                self.root.remove_overlay(&t.root);
            }
            return;
        };
        if self.tools.borrow().is_none() {
            let me = Rc::downgrade(self);
            let tools = StepTools::new(move |t| {
                if let Some(v) = me.upgrade() {
                    v.use_tool(t);
                }
            });
            tools.root.set_margin_end((WIDTH - LEFT - COLUMN + 12.0) as i32);
            self.root.add_overlay(&tools.root);
            self.tools.replace(Some(tools));
        }
        if let Some(t) = self.tools.borrow().as_ref() {
            t.root.set_margin_top((OVER + top + 12.0) as i32);
            t.show(is_whole, is_first, is_last);
        }
    }

    fn use_tool(&self, tool: Tool) {
        let (Some(pane), Some(id)) = (self.pane.upgrade(), self.id()) else { return };
        pane.change(|m| match tool {
            Tool::Whole => m.toggle_whole(id),
            Tool::Note => m.start_typing(Typing { step: Some(id), kind: StepText::Note }),
            Tool::Up => m.shift(id, -1),
            Tool::Down => m.shift(id, 1),
            Tool::Delete => m.delete(id),
        });
    }

    // ---- Mouse ----

    fn listen(self: &Rc<Self>) {
        let motion = gtk::EventControllerMotion::new();
        let me = Rc::downgrade(self);
        motion.connect_motion(move |_, x, y| {
            if let Some(v) = me.upgrade() {
                v.hover(Some(Point::new(x, y)));
            }
        });
        let me = Rc::downgrade(self);
        motion.connect_leave(move |_| {
            if let Some(v) = me.upgrade() {
                v.hover(None);
            }
        });
        self.root.add_controller(motion);
        let drag = gtk::GestureDrag::new();
        let me = Rc::downgrade(self);
        drag.connect_drag_begin(move |g, x, y| {
            if let Some(v) = me.upgrade().filter(|v| v.press(Point::new(x, y))) {
                // Not the window: a drag on the page does not move it.
                g.set_state(gtk::EventSequenceState::Claimed);
                v.paint.queue_draw();
            }
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_update(move |g, dx, dy| {
            let (Some(v), Some((x, y))) = (me.upgrade(), g.start_point()) else { return };
            // A click that shakes a little is no drag.
            if v.dragged.get().is_some() || (v.is_on_number(Point::new(x, y)) && dx.hypot(dy) > 4.0) {
                v.dragged.set(Some(Point::new(x + dx, y + dy - OVER)));
                v.paint.queue_draw();
            }
        });
        let me = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(v) = me.upgrade() {
                v.drop_number();
            }
        });
        self.root.add_controller(drag);
    }

    fn hover(self: &Rc<Self>, p: Option<Point>) {
        let typing = self.shown.borrow().as_ref().and_then(|s| s.typing);
        let kind = p.and_then(|p| self.text_at(p));
        let over = kind.filter(|k| Some(*k) != typing);
        if self.over.replace(over) != over {
            self.paint.queue_draw();
        }
        let hand = p.is_some_and(|p| self.cover_at(p).is_some());
        let cursor = match p {
            _ if kind.is_some() => Some("text"),
            Some(p) if self.is_on_number(p) => Some("grab"),
            _ if hand => Some("pointer"),
            _ => None,
        };
        self.root.set_cursor_from_name(cursor);
        if self.is_hovered.replace(p.is_some()) != p.is_some() {
            self.show_tools();
        }
    }

    /// False when it is for something on top of the page.
    fn press(self: &Rc<Self>, p: Point) -> bool {
        let is_on = |w: &gtk::Widget| w.compute_bounds(&self.root).is_some_and(|b| b.contains_point(&graphene::Point::new(p.x as f32, p.y as f32)));
        if self.tools.borrow().as_ref().is_some_and(|t| is_on(t.root.upcast_ref())) || self.editor.borrow().as_ref().is_some_and(|e| is_on(e.view.upcast_ref())) {
            return false;
        }
        let Some(pane) = self.pane.upgrade() else { return false };
        let id = self.id();
        if let Some(kind) = self.text_at(p) {
            self.over.set(None);
            pane.change(|m| m.start_typing(Typing { step: id, kind }));
            if let (Some(e), Some(r)) = (self.editor.borrow().as_ref(), self.frame(kind)) {
                e.put_caret(Point::new(p.x - r.x, p.y - r.y));
            }
            return true;
        }
        let cover = self.cover_at(p);
        pane.change(|m| {
            m.end_typing();
            let Some(id) = id else { return };
            if let Some(which) = cover {
                m.toggle_cover(id, which);
            }
            m.picked = Some(id);
        });
        true
    }

    fn is_on_number(&self, p: Point) -> bool {
        self.with_step(|_, _, b| (b.arrow.badge.x - p.x).hypot(b.arrow.badge.y + OVER - p.y) <= NUMBER_RADIUS + 3.0).unwrap_or(false)
    }

    fn drop_number(&self) {
        let Some(p) = self.dragged.take() else { return };
        let at = self.with_step(|_, _, b| Point::new((p.x - b.picture.x) / b.zoom, (p.y - b.picture.y) / b.zoom));
        if let (Some(pane), Some(id), Some(at)) = (self.pane.upgrade(), self.id(), at) {
            pane.change(|m| m.move_badge(id, at));
        }
    }

    /// The cover at a place in this view, open or not.
    fn cover_at(&self, p: Point) -> Option<usize> {
        let at = self.with_step(|shown, _, b| {
            let (r, part) = (b.picture.offset(0.0, OVER), shown.step.as_ref()?.part());
            r.contains(p).then(|| Point::new((p.x - r.x) / b.zoom + part.x, (p.y - r.y) / b.zoom + part.y))
        });
        let (at, pane) = (at.flatten()?, self.pane.upgrade()?);
        pane.model.borrow().cover_at(self.id()?, at, |r| covers::frame(r, 1.0))
    }
}

/// How high a view is.
pub fn height(content: &Content, is_last: bool) -> f64 {
    match content {
        // On the screen there is always room for the name, also when it is not on the page yet.
        Content::Head(text) => step_page::start(if text.is_empty() { " " } else { text }, RULE) - OVER,
        Content::Step(s) => s.1.height + OVER + if is_last { 0.0 } else { GAP - OVER },
    }
}

fn roomy(r: &Rect) -> Rect {
    let (side, up, down) = SHADOW_ROOM;
    Rect::new(r.x - side, r.y - up, r.w + 2.0 * side, r.h + up + down)
}

/// The picture with its shadow, as it lies on the page.
fn render(key: &Key, b: &StepBlock) -> Option<gdk::Texture> {
    let image = image::open(&key.shot.file).map_err(|e| eprintln!("capio: the picture of a step: {e}")).ok()?.to_rgba8();
    let shot = page::shot(&image, key.shot.size, &key.part, &key.covers, key.choice, COLUMN * key.scale).ok()?;
    let r = roomy(&key.place);
    let (w, h) = ((r.w * key.scale).round() as i32, (r.h * key.scale).round() as i32);
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        cr.scale(f64::from(w) / r.w, f64::from(h) / r.h);
        cr.translate(-r.x, -r.y);
        page::draw_picture(&cr, b, Some(&shot)).ok()?;
    }
    let stride = surface.stride() as usize;
    let bytes = glib::Bytes::from_owned(surface.take_data().ok()?);
    // Four bytes in one number, so blue first on the machines Ubuntu runs on.
    Some(gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::B8g8r8a8Premultiplied, &bytes, stride).upcast())
}
