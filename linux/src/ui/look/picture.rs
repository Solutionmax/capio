//! The picture in the large view, with new marks on top (Capio/LookPicture.swift). Marks are kept in picture points (top
//! left origin), the space the export uses, so what is saved looks like what is on the screen at any size. Marks that
//! were saved before are part of the picture: they can be drawn over, not moved.
use crate::capture::canvas::{Canvas, Down, Drag, Key as DrawKey};
use crate::capture::draw_model::{DrawEvent, DrawModel};
use crate::capture::hide_pill::{Ask, HidePill};
use crate::capture::reading::Reader;
use crate::capture::{glass, render, style, taking};
use crate::core::annotation::{self, Palette, Rgba, Tool};
use crate::core::geometry::{Point, Rect, SelectionMath, Size};
use crate::core::private_details::{CoverChoice, PrivateChoice};
use crate::ui::background_paint;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, graphene, gsk, pango};
use image::RgbaImage;
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// How wide the small one for its background is.
const SMALL: u32 = 200;
/// So many rows of the picture in one texture: a very long picture is more than a graphics card takes at once.
const PIECE: u32 = 4096;
const PLACEHOLDER: &str = "Type, then Return";
/// The bar at the side of a long picture, and how far from the edge it is.
const THUMB: f64 = 6.0;
const THUMB_ROOM: f64 = 11.0;
/// Over the picture is as much room as a tag with its size would take, for the pill about private details.
const TAG_ROOM: f64 = 40.0;

/// A part of the picture, from `top` to `bottom` in shares of its height.
struct Tile {
    texture: gdk::Texture,
    top: f64,
    bottom: f64,
}

pub struct Picture {
    /// In points, and how many pixels one of those has.
    pub size: Size,
    pub scale: f64,
    pub model: Rc<DrawModel>,
    /// What draws it, and what the text field lies in.
    view: gtk::Widget,
    root: gtk::Overlay,
    /// Where it is on the screen once it has landed, and that with its background.
    frame: Cell<Rect>,
    all: Cell<Rect>,
    tiles: RefCell<Vec<Tile>>,
    /// None until the file is read; until then a small version stands in for it.
    canvas: RefCell<Option<Canvas>>,
    /// How far a long picture is scrolled, in picture points.
    scrolled: Cell<f64>,
    /// Takes the mouse; not while it flies.
    live: Cell<bool>,
    /// The words of a text mark that is being typed, and where they start.
    typing: RefCell<Option<(gtk::Text, Point)>>,
    changed: Box<dyn Fn()>,
    /// Offers to cover what is private in it, once it is read. Covers that were saved before are part of the picture, like marks.
    reader: Rc<Reader>,
    pill: Rc<HidePill>,
    /// The covers move.
    moves: Cell<bool>,
    me: Weak<Picture>,
}

/// How large a picture is in pixels and how dense, from the start of its file.
pub fn head(path: &Path) -> Option<(u32, u32, Option<f64>)> {
    const HEAD: u64 = 1 << 20;
    let mut start = Vec::new();
    std::fs::File::open(path).ok()?.take(HEAD).read_to_end(&mut start).ok()?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&start)).with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok().filter(|(w, h)| *w > 0 && *h > 0)?;
    Some((w, h, crate::capture::export::density_scale(&start)))
}

impl Picture {
    /// `small` is what shows until `read` is done; `changed` runs when marks come or go.
    pub fn new(
        pixels: (u32, u32), scale: f64, frame: Rect, small: Option<gdk::Texture>, root: &gtk::Overlay,
        view: &impl IsA<gtk::Widget>, changed: impl Fn() + 'static,
    ) -> Rc<Picture> {
        style::load();
        Rc::new_cyclic(|weak: &std::rc::Weak<Picture>| {
            let (me, for_pill) = (weak.clone(), weak.clone());
            Picture {
                size: Size::new(f64::from(pixels.0) / scale, f64::from(pixels.1) / scale),
                scale,
                model: DrawModel::new(move |model, event| {
                    if let Some(p) = me.upgrade() {
                        p.drawn(model, event);
                    }
                }),
                view: view.clone().upcast(),
                root: root.clone(),
                frame: Cell::new(frame),
                all: Cell::new(frame),
                tiles: RefCell::new(small.map(|texture| Tile { texture, top: 0.0, bottom: 1.0 }).into_iter().collect()),
                canvas: RefCell::new(None),
                scrolled: Cell::new(0.0),
                live: Cell::new(false),
                typing: RefCell::new(None),
                changed: Box::new(changed),
                reader: Rc::default(),
                pill: HidePill::new(root, move |ask| for_pill.upgrade().into_iter().for_each(|p| p.asked(ask))),
                moves: Cell::new(false),
                me: weak.clone(),
            }
        })
    }

    /// Reading a 5K picture takes a moment: next to GTK's thread, the small one flies meanwhile.
    /// `then` gets it small, and whether it has see through edges.
    pub fn read(self: &Rc<Self>, path: std::path::PathBuf, then: impl FnOnce(RgbaImage, bool) + 'static) {
        let me = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let read = gtk::gio::spawn_blocking(move || {
                let full = image::load_from_memory(&std::fs::read(path).ok()?).ok()?.to_rgba8();
                let k = f64::from(SMALL) / f64::from(full.width().max(1));
                let small = image::imageops::thumbnail(&full, SMALL, ((f64::from(full.height()) * k) as u32).clamp(1, SMALL * 4));
                let is_cut = background_paint::is_cut(&full);
                Some((full, small, is_cut))
            });
            let (Some(p), Some((full, small, is_cut))) = (me.upgrade(), read.await.ok().flatten()) else { return };
            p.show(Arc::new(full));
            then(small, is_cut);
        });
    }

    fn show(&self, full: Arc<RgbaImage>) {
        self.tiles.replace(pieces(&full));
        let whole = self.bounds();
        self.find_private(full.clone());
        let mut canvas = Canvas::new(whole, full, self.scale, self.model.inks());
        canvas.selection = Some(whole);
        canvas.tool = self.model.tool();
        self.canvas.replace(Some(canvas));
        self.view.queue_draw();
    }

    // ---- private details ----

    /// Only an offer, also with Hide at once: opening a picture does not change it.
    fn find_private(&self, full: Arc<RgbaImage>) {
        if taking::choice() == PrivateChoice::Off {
            return;
        }
        let me = self.me.clone();
        self.reader.start(full, self.scale, move |read| {
            let Some(p) = me.upgrade() else { return };
            if let Some(c) = p.canvas.borrow_mut().as_mut() {
                c.hide.style = CoverChoice::from_stored(&crate::prefs::get().covers);
                c.hide.look(read.details.clone());
                c.reading = Some(read);
            }
            p.follow_hide();
        });
    }

    /// The pill once the picture has landed, and the covers on their way.
    fn follow_hide(&self) {
        let hide = self.canvas.borrow().as_ref().map(|c| c.hide.clone());
        let Some(hide) = hide.filter(|h| self.live.get() && h.found() > 0) else { return self.pill.hide() };
        let f = self.all.get();
        let tag = Rect::new(f.x, f.y - TAG_ROOM, 0.0, TAG_ROOM - 12.0);
        self.pill.show(&hide, f, tag, Rect::new(0.0, 0.0, self.root.width().into(), self.root.height().into()));
        if hide.is_at_rest() || self.moves.replace(true) {
            return;
        }
        let me = self.me.clone();
        glass::animate(&self.view, move |dt| {
            let Some(p) = me.upgrade() else { return true };
            let rests = p.canvas.borrow_mut().as_mut().is_none_or(|c| c.step(dt));
            p.moves.set(!rests);
            p.view.queue_draw();
            rests
        });
    }

    fn asked(&self, ask: Ask) {
        if let Some(c) = self.canvas.borrow_mut().as_mut() {
            c.asked(ask);
        }
        if matches!(ask, Ask::Hide | Ask::Kind(..)) { self.refresh() } else { self.follow_hide() }
    }

    /// X, the digits of the list of what is hidden, and Esc that puts it away.
    pub fn hide_key(&self, key: DrawKey) -> bool {
        let is_done = self.live.get() && self.canvas.borrow_mut().as_mut().is_some_and(|c| {
            let shuts = key == DrawKey::Escape && c.hide.shows_menu();
            if shuts {
                c.hide.show_menu(false);
            }
            shuts || c.hide_key(key)
        });
        if is_done {
            self.refresh();
        }
        is_done
    }

    /// Nobody waits for the words any more.
    pub fn stop_reading(&self) {
        self.pill.hide();
        self.reader.reset();
    }

    // ---- where things are ----

    /// Another place: there is a background behind it, or no more. `all`: that with its edge.
    pub fn set_frame(self: &Rc<Self>, frame: Rect, all: Rect) {
        self.commit_text();
        self.frame.set(frame);
        self.all.set(all);
        self.follow_hide();
    }

    fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, self.size.w, self.size.h)
    }

    /// View points for a picture point when it is drawn in `r`: it fills that, from the top.
    fn zoom(&self, r: &Rect) -> f64 {
        (r.w / self.size.w).max(r.h / self.size.h).max(0.001)
    }

    /// How much taller the picture is than what shows of it, in picture points.
    fn below(&self) -> f64 {
        (self.size.h - self.frame.get().h / self.zoom(&self.frame.get())).max(0.0)
    }

    fn is_long(&self) -> bool {
        self.below() > 1.0
    }

    /// Where the top left corner of the picture is when it is drawn in `r`.
    fn origin(&self, r: &Rect) -> Point {
        let k = self.zoom(r);
        Point::new(r.x + (r.w - self.size.w * k) / 2.0, r.y - self.scrolled.get() * k)
    }

    fn to_picture(&self, v: Point) -> Point {
        let (o, k) = (self.origin(&self.frame.get()), self.zoom(&self.frame.get()));
        Point::new((v.x - o.x) / k, (v.y - o.y) / k)
    }

    /// The part that shows, in picture points: a mark ends where the screen does.
    fn visible_part(&self) -> Rect {
        let high = (self.frame.get().h / self.zoom(&self.frame.get())).min(self.size.h);
        Rect::new(0.0, self.scrolled.get(), self.size.w, high)
    }

    /// `d` in view points.
    pub fn scroll(self: &Rc<Self>, d: f64) {
        if !self.live.get() || !self.is_long() {
            return;
        }
        self.commit_text();
        self.scrolled.set((self.scrolled.get() + d / self.zoom(&self.frame.get())).clamp(0.0, self.below()));
        self.view.queue_draw();
    }

    /// Back at the top, where the card starts too, and no more drawing.
    pub fn leave(&self, keeps_marks: bool) {
        self.live.set(false);
        self.scrolled.set(0.0);
        if let Some(c) = self.canvas.borrow_mut().as_mut().filter(|_| !keeps_marks) {
            c.annotations.clear();
            c.hide.reset();
        }
        self.stop_reading();
        self.view.queue_draw();
    }

    pub fn land(&self) {
        self.live.set(true);
        self.follow_hide();
        self.view.queue_draw();
    }

    // ---- the mouse ----

    pub fn cursor(&self, v: Point) -> &'static str {
        match self.model.tool() {
            Some(t) if self.live.get() && self.frame.get().contains(v) => if t == Tool::Text { "text" } else { "crosshair" },
            None if self.live.get() && self.frame.get().contains(v) && self.is_over_cover(v) => "pointer",
            _ => "default",
        }
    }

    fn is_over_cover(&self, v: Point) -> bool {
        let p = self.to_picture(v);
        self.canvas.borrow().as_ref().is_some_and(|c| c.hide.is_over(p))
    }

    pub fn down(self: &Rc<Self>, v: Point) {
        self.commit_text();
        if !self.live.get() || !self.frame.get().contains(v) {
            return;
        }
        if self.model.tool().is_none() {
            // A click on a cover opens it.
            let p = self.to_picture(v);
            if self.canvas.borrow_mut().as_mut().is_some_and(|c| c.hide.toggle(p)) {
                self.refresh();
            }
            return;
        }
        let p = SelectionMath::clamp(self.to_picture(v), &self.visible_part());
        let down = self.canvas.borrow_mut().as_mut().map(|c| c.press_to_draw(p));
        match down {
            Some(Down::BeginText(at)) => self.begin_text(at),
            _ => self.refresh(),
        }
    }

    pub fn dragged(&self, v: Point) {
        let p = SelectionMath::clamp(self.to_picture(v), &self.visible_part());
        if self.canvas.borrow_mut().as_mut().is_some_and(|c| c.mouse_dragged(p)) {
            self.view.queue_draw();
        }
    }

    pub fn up(&self, v: Point) {
        let p = self.to_picture(v);
        if let Some(c) = self.canvas.borrow_mut().as_mut().filter(|c| !matches!(c.drag, Drag::None)) {
            c.mouse_up(p, None);
        }
        self.refresh();
    }

    // ---- marks ----

    fn drawn(self: &Rc<Self>, model: &DrawModel, event: DrawEvent) {
        if let DrawEvent::Tool(_) = event {
            self.commit_text();
        }
        let is_typing = self.typing.borrow().is_some();
        if let Some(c) = self.canvas.borrow_mut().as_mut() {
            match event {
                DrawEvent::Tool(t) => c.tool = t,
                // The words being typed are the newest mark.
                DrawEvent::Color(Tool::Text, _) if is_typing => c.inks = model.inks(),
                DrawEvent::Color(tool, color) => c.recolor(tool, color, model.inks()),
                DrawEvent::Undo => {
                    c.undo_last();
                }
            }
        }
        self.dress_text();
        self.refresh();
    }

    fn refresh(&self) {
        self.model.set_can_undo(self.canvas.borrow().as_ref().is_some_and(Canvas::can_undo));
        self.view.queue_draw();
        self.follow_hide();
        (self.changed)();
    }

    /// Something to save: a mark, a cover, or text still being typed.
    pub fn has_marks(&self) -> bool {
        let types = self.typing.borrow().as_ref().is_some_and(|(t, _)| !t.text().trim().is_empty());
        types || self.canvas.borrow().as_ref().is_some_and(Canvas::is_marked)
    }

    /// The picture with the new marks and covers burnt in, at full pixel size.
    pub fn export(self: &Rc<Self>) -> Option<RgbaImage> {
        self.commit_text();
        self.canvas.borrow().as_ref()?.export()
    }

    // ---- typing a text mark ----

    fn begin_text(self: &Rc<Self>, at: Point) {
        let field = gtk::Text::builder().placeholder_text(PLACEHOLDER).build();
        field.update_property(&[gtk::accessible::Property::Label("Text on the picture")]);
        let me = Rc::downgrade(self);
        field.connect_activate(move |_| {
            if let Some(p) = me.upgrade() {
                p.commit_text();
            }
        });
        let me = Rc::downgrade(self);
        field.connect_changed(move |_| {
            if let Some(p) = me.upgrade() {
                p.dress_text();
                p.refresh();
            }
        });
        // Esc while typing drops the text and goes back to the picture.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(p) = me.upgrade().filter(|_| key == gdk::Key::Escape) else { return glib::Propagation::Proceed };
            p.end_text();
            glib::Propagation::Stop
        });
        field.add_controller(keys);
        self.typing.replace(Some((field.clone(), at)));
        self.dress_text();
        self.root.add_overlay(&field);
        field.grab_focus();
        self.refresh();
    }

    /// The words in their colour, and the field as wide as they are.
    fn dress_text(&self) {
        let typing = self.typing.borrow();
        let Some((field, _)) = typing.as_ref() else { return };
        let k = self.zoom(&self.frame.get());
        field.set_attributes(Some(&style::entry_attributes(annotation::TEXT_SIZE * k, self.model.inks().get(Tool::Text))));
        let words = field.create_pango_layout(Some(&words(field)));
        words.set_font_description(Some(&style::font(annotation::TEXT_SIZE * k, pango::Weight::Bold)));
        field.set_size_request(words.pixel_size().0 + 6, -1);
    }

    /// Where the field goes when `child` is it: over the words of the tag.
    pub fn place_of(&self, child: &gtk::Widget) -> Option<gdk::Rectangle> {
        if child == self.pill.widget.upcast_ref::<gtk::Widget>() {
            return self.pill.place();
        }
        let typing = self.typing.borrow();
        let (field, at) = typing.as_ref().filter(|(f, _)| f.upcast_ref::<gtk::Widget>() == child)?;
        let (o, k) = (self.origin(&self.frame.get()), self.zoom(&self.frame.get()));
        let (_, wants) = field.preferred_size();
        Some(gdk::Rectangle::new((o.x + at.x * k).round() as i32, (o.y + at.y * k).round() as i32, wants.width(), wants.height()))
    }

    pub fn commit_text(self: &Rc<Self>) {
        let words = self.typing.borrow().as_ref().map(|(f, at)| (f.text(), *at));
        let Some((text, at)) = words else { return };
        if let Some(c) = self.canvas.borrow_mut().as_mut() {
            c.commit_text(at, &text);
        }
        self.end_text();
    }

    fn end_text(&self) {
        // Out of the cell first: taking the field away moves the focus, which must not come back here.
        let Some((field, _)) = self.typing.take() else { return };
        self.view.grab_focus();
        self.root.remove_overlay(&field);
        self.refresh();
    }

    // ---- drawing ----

    /// Everything of it in `r`; what stands out is cut off by whoever draws it.
    pub fn draw(&self, snapshot: &gtk::Snapshot, r: &Rect, unit: f64) {
        let (o, k) = (self.origin(r), self.zoom(r));
        // On whole pixels, else a line shows between two pieces.
        let edge = |share: f64| ((o.y + share * self.size.h * k) * unit).round() / unit;
        for t in self.tiles.borrow().iter() {
            let (top, bottom) = (edge(t.top), edge(t.bottom));
            let at = graphene::Rect::new(o.x as f32, top as f32, (self.size.w * k) as f32, (bottom - top) as f32);
            snapshot.append_scaled_texture(&t.texture, gsk::ScalingFilter::Trilinear, &at);
        }
        let canvas = self.canvas.borrow();
        let marks = canvas.as_ref().map(Canvas::marks).unwrap_or_default();
        let hide = canvas.as_ref().map(|c| &c.hide).filter(|h| h.is_seen());
        if !marks.is_empty() || hide.is_some() || self.typing.borrow().is_some() {
            let cr = snapshot.append_cairo(&graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32));
            cr.translate(o.x, o.y);
            cr.scale(k, k);
            render::draw_over(&cr, &marks, |cr| hide.iter().for_each(|h| h.draw_covers(cr)));
            hide.iter().for_each(|h| h.draw_light(&cr, &self.bounds(), 1.0 / k, style::accent()));
            self.draw_typing(&cr);
        }
        if self.live.get() && self.is_long() {
            self.draw_thumb(snapshot, r);
        }
    }

    /// The tag under the words with a ring in their colour, so you see it is not done yet.
    fn draw_typing(&self, cr: &cairo::Context) {
        let typing = self.typing.borrow();
        let Some((field, at)) = typing.as_ref() else { return };
        let color = self.model.inks().get(Tool::Text);
        let layout = style::layout(cr, &words(field), &style::font(annotation::TEXT_SIZE, pango::Weight::Bold));
        let paper = if color.is_pale() { Palette::OUTLINE } else { Rgba::gray(1.0, 1.0) };
        cr.new_path();
        render::rounded(cr, &render::tag_rect(*at, style::size(&layout)), annotation::TAG_RADIUS);
        cr.set_source_rgba(paper.r, paper.g, paper.b, 1.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(color.r, color.g, color.b, 1.0);
        cr.set_line_width(2.0);
        let _ = cr.stroke();
    }

    fn draw_thumb(&self, snapshot: &gtk::Snapshot, r: &Rect) {
        let share = r.h / (self.size.h * self.zoom(r));
        let y = r.y + THUMB + self.scrolled.get() * self.zoom(r) * share;
        let at = graphene::Rect::new((r.max_x() - THUMB_ROOM) as f32, y as f32, THUMB as f32, (r.h * share - 2.0 * THUMB).max(24.0) as f32);
        snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(at, THUMB as f32 / 2.0));
        snapshot.append_color(&gdk::RGBA::new(0.08, 0.1, 0.13, 0.45), &at);
        snapshot.pop();
    }
}

fn words(field: &gtk::Text) -> String {
    let text = field.text();
    if text.is_empty() { PLACEHOLDER.into() } else { text.into() }
}

fn pieces(full: &Arc<RgbaImage>) -> Vec<Tile> {
    let (w, h) = full.dimensions();
    let stride = w as usize * 4;
    let piece = |y: u32| {
        let rows = PIECE.min(h - y);
        let part = Rows { picture: full.clone(), from: y as usize * stride, to: (y + rows) as usize * stride };
        let texture = gdk::MemoryTexture::new(w as i32, rows as i32, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(part), stride);
        Tile { texture: texture.upcast(), top: f64::from(y) / f64::from(h), bottom: f64::from(y + rows) / f64::from(h) }
    };
    (0..h).step_by(PIECE as usize).map(piece).collect()
}

/// Some rows of the picture, without a copy of them.
struct Rows {
    picture: Arc<RgbaImage>,
    from: usize,
    to: usize,
}

impl AsRef<[u8]> for Rows {
    fn as_ref(&self) -> &[u8] {
        &self.picture.as_raw()[self.from..self.to]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_very_long_picture_comes_in_pieces_without_a_gap() {
        let full = Arc::new(RgbaImage::from_fn(3, 9000, |_, y| image::Rgba([(y / 4096) as u8, 0, 0, 255])));
        let rows = |y: u32, n: u32| Rows { picture: full.clone(), from: y as usize * 12, to: (y + n) as usize * 12 };
        assert_eq!(rows(4096, 4096).as_ref().len(), 4096 * 12);
        assert_eq!(rows(8192, 808).as_ref()[0], 2);
    }

    #[test]
    fn the_start_of_a_file_says_how_large_its_picture_is() {
        let at = std::env::temp_dir().join(format!("capio-head-{}.png", std::process::id()));
        let picture = RgbaImage::from_pixel(120, 80, image::Rgba([1, 2, 3, 255]));
        let (png, _) = crate::library::encode(picture, 2.0, "png", "full").expect("png");
        std::fs::write(&at, png).expect("file");
        assert_eq!(head(&at), Some((120, 80, Some(2.0))));
        std::fs::write(&at, b"not a picture").expect("file");
        assert_eq!(head(&at), None);
        let _ = std::fs::remove_file(at);
    }
}
