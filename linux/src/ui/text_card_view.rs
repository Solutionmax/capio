//! Mirrors Capio/TextCardView.swift: the card with the words or the address of a code, and its buttons. `text_card` says what
//! they do.
use super::card::{self, WIDTH};
use crate::capture::glass::{self, Glyph, PickRow};
use crate::capture::icons::Icon;
use crate::capture::pin;
use crate::capture::tools::show_picked;
use crate::core::geometry::Rect;
use crate::core::grabbed::GrabbedText;
use crate::ui::sheet::Paint;
use gtk::prelude::*;
use gtk::{glib, pango};
use image::RgbaImage;
use std::rc::Rc;

/// Every line of words is as high, so the ones that fly in know where they go.
pub const LINE: f64 = 22.0;
const TOP: i32 = 15;
const SIDE: i32 = 17;
/// Under the words, for the two tags.
const BOTTOM: i32 = 46;
const LEAST: i32 = 112;
const MOST: i32 = 190;
/// The picture of a code: next to words, and with only an address.
const CODE: i32 = 54;
const LINK_CODE: i32 = 72;
/// The words have some room of their own round them, for the colour behind them while you type.
const ROOM: (i32, i32) = (6, 4);

const CSS: &str = r#"
.capio-paper { background: white; color: #14181D; border-radius: 22px;
  /* GTK paints the first shadow first: the white edge comes last, on top. */
  box-shadow: 0 14px 40px rgba(0,0,0,0.36), 0 0 0 3.5px rgba(0,0,0,0.25), 0 0 0 3px white; }
.capio-paper textview, .capio-paper textview text { background: none; color: #14181D; caret-color: @accent; font-size: 15px; font-weight: 500; }
.capio-paper textview text selection { background: alpha(@accent, 0.28); color: #14181D; }
.capio-paper scrolledwindow { border-radius: 10px; transition: background-color 120ms ease-out; }
.capio-paper scrolledwindow.typing { background: #EEEEFD; }
.capio-paper .cover { background: white; }
.capio-paper .shown { font-size: 15px; font-weight: 600; }
.capio-paper .what { font-size: 12.5px; color: #5B646A; }
.capio-card button.capio-link.words { padding: 0 18px; }
.capio-card .pick button { padding: 0 11px; }
.capio-card .pick.small button { padding: 0; }
"#;

#[derive(Clone)]
pub struct View {
    pub widget: gtk::Box,
    pub words: gtk::TextView,
    pub open: Option<gtk::Button>,
    pub trash: gtk::Button,
    /// Lines, and One line.
    pub shape: Option<(gtk::Button, gtk::Button)>,
    row: Option<Rc<PickRow>>,
    paper: gtk::Overlay,
    scroller: gtk::ScrolledWindow,
    /// White over the words that did not arrive yet.
    cover: gtk::Box,
    code: Option<Paint>,
    copied: gtk::Box,
    count: gtk::Label,
    has_words: bool,
}

/// How wide the words are.
fn wide(grabbed: &GrabbedText) -> i32 {
    WIDTH - 2 * SIDE - if grabbed.code.is_some() && !grabbed.lines.is_empty() { CODE + 6 } else { 0 }
}

/// How high the paper is with words this high, or with only an address.
fn paper_height(words: i32, is_link: bool) -> i32 {
    if is_link { LINK_CODE + TOP + BOTTOM } else { (words + TOP + BOTTOM).max(LEAST) }
}

impl View {
    pub fn new(grabbed: &GrabbedText, text: &str, picture: Option<&RgbaImage>, keeps_lines: bool) -> View {
        card::load();
        glass::load();
        crate::record::windows::load_css(CSS);
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 11);
        ["capio-card", "landed"].iter().for_each(|c| widget.add_css_class(c));
        widget.set_accessible_role(gtk::AccessibleRole::Group);
        widget.update_property(&[gtk::accessible::Property::Label("Copied text")]);
        let (words, scroller) = words_field();
        let side = if grabbed.is_link() { LINK_CODE } else { CODE };
        let code = picture.map(|p| code_picture(p, side));
        let cover = gtk::Box::default();
        ["cover"].iter().for_each(|c| cover.add_css_class(c));
        cover.set_valign(gtk::Align::End);
        cover.set_can_target(false);
        cover.set_visible(false);
        let paper = gtk::Overlay::new();
        paper.add_css_class("capio-paper");
        paper.set_child(Some(&inside(grabbed, &scroller, &cover, code.as_ref())));
        let (copied, count) = (copied_tag(), gtk::Label::new(None));
        count.add_css_class("tag");
        count.set_halign(gtk::Align::End);
        count.set_valign(gtk::Align::End);
        paper.add_overlay(&copied);
        paper.add_overlay(&count);
        widget.append(&paper);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        let open = grabbed.link().map(open_button);
        let picks = (!grabbed.lines.is_empty()).then(|| shape(open.is_some(), keeps_lines));
        let (bin, trash) = trash_button(open.is_none() && picks.is_none());
        open.iter().for_each(|b| buttons.append(b));
        picks.iter().for_each(|(pod, ..)| buttons.append(pod));
        buttons.append(&bin);
        widget.append(&buttons);
        let (shape, row) = picks.map_or((None, None), |(_, row, lines, one)| (Some((lines, one)), Some(row)));
        let v = View { widget, words, open, trash, shape, row, paper, scroller, cover, code, copied, count, has_words: !grabbed.is_link() };
        v.set_text(text);
        v.fit(grabbed);
        v
    }

    pub fn text(&self) -> String {
        let b = self.words.buffer();
        b.text(&b.start_iter(), &b.end_iter(), false).into()
    }

    pub fn set_text(&self, text: &str) {
        self.words.buffer().set_text(text);
    }

    /// As high as the words are now, and how many there are.
    pub fn fit(&self, grabbed: &GrabbedText) {
        let text = self.text();
        self.count.set_text(&grabbed.count(&text));
        let layout = self.words.create_pango_layout(Some(if text.is_empty() { " " } else { &text }));
        layout.set_wrap(pango::WrapMode::WordChar);
        layout.set_width(wide(grabbed) * pango::SCALE);
        let high = (layout.line_count() * LINE as i32).min(MOST);
        self.scroller.set_size_request(wide(grabbed) + 2 * ROOM.0, high + 2 * ROOM.1);
        self.paper.set_size_request(WIDTH, paper_height(high, !self.has_words));
    }

    pub fn set_typing(&self, on: bool) {
        self.words.set_can_focus(on);
        self.words.set_editable(on);
        self.words.set_cursor_visible(on);
        self.copied.set_opacity(if on { 0.0 } else { 1.0 });
        if on {
            self.scroller.add_css_class("typing");
            self.words.grab_focus();
        } else {
            self.scroller.remove_css_class("typing");
            if let Some(w) = self.widget.root().and_downcast::<gtk::Window>() {
                gtk::prelude::GtkWindowExt::set_focus(&w, gtk::Widget::NONE);
            }
        }
    }

    pub fn pick(&self, lines: bool) {
        let (Some((a, b)), Some(row)) = (&self.shape, &self.row) else { return };
        show_picked(a, lines);
        show_picked(b, !lines);
        row.pick(Some(if lines { a } else { b }.upcast_ref()));
    }

    /// How much of the words is there: they come in line by line. 0 to 1.
    pub fn arrived(&self, share: f64) {
        let high = f64::from(self.scroller.size_request().1);
        self.cover.set_size_request(-1, (high * (1.0 - share)).round() as i32);
        self.cover.set_visible(share < 1.0 && self.has_words);
        if let Some(c) = &self.code {
            c.set_opacity(if share < 1.0 { 0.0 } else { 1.0 });
        }
    }

    /// Where the words are when the card is at `card`.
    pub fn words_place(&self, card: &Rect) -> Rect {
        let (w, h) = self.scroller.size_request();
        Rect::new(card.x + f64::from(SIDE), card.y + f64::from(TOP), f64::from(w - 2 * ROOM.0), f64::from(h - 2 * ROOM.1))
    }

    pub fn code_place(&self, card: &Rect) -> Rect {
        let side = f64::from(if self.has_words { CODE } else { LINK_CODE });
        let x = if self.has_words { card.max_x() - f64::from(SIDE) - side } else { card.x + f64::from(SIDE) };
        Rect::new(x, card.y + f64::from(TOP), side, side)
    }
}

/// The words, or what the code opens; and the picture of the code.
fn inside(grabbed: &GrabbedText, scroller: &gtk::ScrolledWindow, cover: &gtk::Box, code: Option<&Paint>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, if grabbed.is_link() { 13 } else { 0 });
    row.set_valign(gtk::Align::Start);
    if let Some(c) = grabbed.code.as_ref().filter(|_| grabbed.is_link()) {
        code.iter().for_each(|p| row.append(*p));
        (row.set_margin_top(TOP), row.set_margin_start(SIDE), row.set_margin_end(SIDE));
        let (says, shown, what) = (gtk::Box::new(gtk::Orientation::Vertical, 4), gtk::Label::new(Some(c.shown())), gtk::Label::new(Some("Link in the QR code")));
        shown.add_css_class("shown");
        what.add_css_class("what");
        shown.set_wrap(true);
        shown.set_wrap_mode(pango::WrapMode::WordChar);
        shown.set_lines(3);
        shown.set_ellipsize(pango::EllipsizeMode::End);
        for l in [&shown, &what] {
            l.set_xalign(0.0);
            says.append(l);
        }
        says.set_hexpand(true);
        says.set_margin_top(2);
        says.set_tooltip_text(Some(&c.text));
        row.append(&says);
        return row;
    }
    (row.set_margin_top(TOP - ROOM.1), row.set_margin_start(SIDE - ROOM.0), row.set_margin_end(SIDE - ROOM.0));
    let words = gtk::Overlay::new();
    words.set_child(Some(scroller));
    words.add_overlay(cover);
    row.append(&words);
    if let Some(p) = code {
        p.set_margin_top(ROOM.1);
        row.append(p);
    }
    row
}

/// A text view that only takes the keyboard after a click.
fn words_field() -> (gtk::TextView, gtk::ScrolledWindow) {
    let v = gtk::TextView::new();
    v.set_wrap_mode(gtk::WrapMode::WordChar);
    (v.set_left_margin(ROOM.0), v.set_right_margin(ROOM.0), v.set_top_margin(ROOM.1), v.set_bottom_margin(ROOM.1));
    (v.set_editable(false), v.set_cursor_visible(false), v.set_can_focus(false));
    v.set_accepts_tab(false);
    v.update_property(&[gtk::accessible::Property::Label("Copied text")]);
    v.set_tooltip_text(Some("Click to change the words. They are copied again when you are done"));
    // Every line is as high, whatever the font of the desktop is.
    v.connect_map(|v| {
        let natural = v.create_pango_layout(Some("Hg")).pixel_size().1;
        let more = (LINE as i32 - natural).max(0);
        (v.set_pixels_above_lines(more / 2), v.set_pixels_below_lines(more - more / 2), v.set_pixels_inside_wrap(more));
    });
    let s = gtk::ScrolledWindow::new();
    s.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    s.set_child(Some(&v));
    (v, s)
}

fn code_picture(picture: &RgbaImage, side: i32) -> Paint {
    let texture = pin::texture(picture);
    let p = Paint::new(side, side, move |s, w, h| {
        let (pw, ph) = (f64::from(texture.width()), f64::from(texture.height()));
        let k = (w / pw).min(h / ph);
        let r = Rect::new((w - pw * k) / 2.0, (h - ph * k) / 2.0, pw * k, ph * k);
        s.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(super::sheet::bounds(&r), 6.0));
        s.append_scaled_texture(&texture, gtk::gsk::ScalingFilter::Trilinear, &super::sheet::bounds(&r));
        s.pop();
    });
    p.set_valign(gtk::Align::Start);
    p
}

fn copied_tag() -> gtk::Box {
    let tag = card::copied_tag();
    tag.set_halign(gtk::Align::Start);
    tag.set_valign(gtk::Align::End);
    tag
}

/// `link` is the tip: you see all of what you open.
fn open_button(link: &str) -> gtk::Button {
    let (b, row) = (gtk::Button::new(), gtk::Box::new(gtk::Orientation::Horizontal, 8));
    row.set_halign(gtk::Align::Center);
    row.append(&Glyph::new(Icon::Globe, 18.0).area);
    row.append(&gtk::Label::new(Some("Open link")));
    ["capio-link", "words", "drop"].iter().for_each(|c| b.add_css_class(c));
    b.set_child(Some(&row));
    b.set_hexpand(true);
    b.set_tooltip_text(Some(link));
    b.update_property(&[gtk::accessible::Property::Label("Open link")]);
    b
}

/// With its lines, or as one. `is_small`: only the icons.
fn shape(is_small: bool, keeps_lines: bool) -> (gtk::Box, Rc<PickRow>, gtk::Button, gtk::Button) {
    let row = Rc::new(PickRow::new(0, "patch-light"));
    let button = |icon, title: &str, tip: &str| {
        let words = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        words.set_halign(gtk::Align::Center);
        words.append(&Glyph::new(icon, 18.0).area);
        if !is_small {
            words.append(&gtk::Label::new(Some(title)));
        }
        let b = glass::button(&words, tip);
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        b.set_valign(gtk::Align::Center);
        b.set_hexpand(!is_small);
        row.append(&b);
        b
    };
    let lines = button(Icon::Lines, "Lines", "Keep the lines");
    let one = button(Icon::OneLine, "One line", "Everything as one line");
    let pod = gtk::Box::default();
    ["capio-hud", "drop", "pick"].iter().for_each(|c| pod.add_css_class(c));
    if is_small {
        pod.add_css_class("small");
    } else {
        row.spread();
    }
    row.widget.set_hexpand(!is_small);
    row.widget.set_valign(gtk::Align::Center);
    pod.set_hexpand(!is_small);
    pod.set_size_request(-1, card::BAR);
    pod.append(&row.widget);
    show_picked(&lines, keeps_lines);
    show_picked(&one, !keeps_lines);
    let (r, first) = (row.clone(), if keeps_lines { lines.clone() } else { one.clone() });
    // It has no place before it is on the screen.
    glib::idle_add_local_once(move || r.pick(Some(first.upcast_ref())));
    (pod, row, lines, one)
}

/// In a pod of its own. `is_alone`: nothing next to it, it stays at the right.
fn trash_button(is_alone: bool) -> (gtk::Box, gtk::Button) {
    let b = glass::button(&card::glyph(card::TRASH, 20, 1.6), "Delete, also from the clipboard");
    b.set_valign(gtk::Align::Center);
    let pod = gtk::Box::default();
    ["capio-hud", "drop", "right"].iter().for_each(|c| pod.add_css_class(c));
    pod.set_size_request(-1, card::BAR);
    pod.set_hexpand(is_alone);
    if is_alone {
        pod.set_halign(gtk::Align::End);
    }
    pod.append(&b);
    (pod, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::read_code::ReadCode;
    use crate::core::read_text::TextLine;

    #[test]
    fn the_paper_fits_what_is_on_it() {
        assert_eq!((paper_height(22, false), paper_height(88, false), paper_height(22, true)), (112, 149, 133));
        let code = Some(ReadCode { text: "https://a.test".into(), frame: Rect::default() });
        let words = GrabbedText { lines: vec![TextLine::default()], code: None };
        assert_eq!((wide(&words), wide(&GrabbedText { code: code.clone(), ..words })), (266, 206));
        assert_eq!(wide(&GrabbedText { lines: Vec::new(), code }), 266);
    }
}
