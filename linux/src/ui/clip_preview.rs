//! The picked thing of the clipboard list, large (Capio/ClipboardPreview.swift): text as text, code with its colours, a
//! colour with its codes, a link, a picture. Under it where it came from.
use crate::core::annotation::Rgba;
use crate::core::clip_look::{ClipLook, SpanKind, codes, host, spans};
use crate::core::clips::{Clip, ClipKind};
use crate::core::geometry::Size;
use crate::core::look::hex_text;
use crate::ui::clip_row::{picture, sign};
use crate::ui::paint::Painted;
use crate::ui::pane_parts::label;
use gtk::prelude::*;
use gtk::{gdk, pango};
use std::cell::RefCell;
use std::rc::Rc;

pub const CSS: &str = "
.clip-card { border-radius: 24px; background-color: @tile; box-shadow: inset 0 0 0 1px alpha(@pane_ink, 0.1); }
.clip-shown { animation: clip-show 260ms cubic-bezier(0.3, 1.3, 0.5, 1); }
@keyframes clip-show { from { opacity: 0; transform: translateY(8px); } }
.clip-meta { padding: 0 17px; min-height: 57px; border-top: 1px solid alpha(@pane_ink, 0.1); }
.clip-meta .app { font-size: 14px; font-weight: 600; }
.clip-meta .fact { font-size: 13px; }
.clip-text { font-size: 19px; line-height: 1.35; padding: 20px; }
.clip-text.code { font-family: monospace; font-size: 13.5px; line-height: 1.6; }
.clip-color { padding: 20px; }
.clip-color .hex { font-size: 34px; font-weight: 700; }
.clip-color .codes { font-size: 15px; font-weight: 500; opacity: 0.85; }
.clip-color.on-dark { color: white; }
.clip-color.on-light { color: #14171C; }
.clip-page { background: @theme_base_color; border-radius: 18px; margin: 18px; box-shadow: 0 8px 18px rgba(0,0,0,0.16); }
.clip-page .clip-sign { border-radius: 18px 18px 0 0; min-height: 176px; }
.clip-page .words { padding: 16px; }
.clip-page .host { font-size: 17px; font-weight: 700; }
.clip-page .address { font-size: 13.5px; }
.clip-picture { border-radius: 14px; background: white; box-shadow: 0 10px 24px rgba(0,0,0,0.24); }
.clip-none { font-size: 14px; }
";
/// A preview, not an editor: of a very long text the start is enough.
const MOST: usize = 6_000;
/// Around a picture.
const ROOM: f64 = 18.0;
const META: f64 = 58.0;

/// The card with `clip` on it; `size` is how large the card is.
pub fn show(card: &gtk::Box, clip: Option<&Clip>, size: Size) {
    while let Some(old) = card.first_child() {
        card.remove(&old);
    }
    let Some(clip) = clip else { return };
    let look = clip.look();
    let content = match look {
        ClipLook::Text | ClipLook::Code => text(&clip.text, look == ClipLook::Code),
        ClipLook::Color(c) => colour(c),
        ClipLook::Link => link(clip.text.trim()),
        ClipLook::Image => image(clip, Size::new(size.w - 2.0 * ROOM, size.h - META - 2.0 * ROOM)),
    };
    content.add_css_class("clip-shown");
    content.set_vexpand(true);
    card.append(&content);
    card.append(&meta(clip, look));
}

fn meta(clip: &Clip, look: ClipLook) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    row.add_css_class("clip-meta");
    let app = Some(clip.app.as_str()).filter(|a| !a.is_empty());
    let kind = sign(look, 22, 14);
    kind.add_css_class("small");
    kind.set_valign(gtk::Align::Center);
    row.append(&kind);
    let name = label(app.unwrap_or("Unknown app"), "app");
    name.set_hexpand(true);
    row.append(&name);
    row.append(&gtk::Label::builder().label(fact(clip, look)).css_classes(["fact", "num", "dim"]).build());
    row
}

fn fact(clip: &Clip, look: ClipLook) -> String {
    match look {
        ClipLook::Image => clip.text.clone(),
        ClipLook::Color(c) => codes(c).0,
        _ => match clip.text.chars().count() {
            1 => "1 character".into(),
            n => format!("{} characters", thousands(n)),
        },
    }
}

/// 12345 as "12,345".
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let parts: Vec<&str> = digits.as_bytes().rchunks(3).rev().filter_map(|c| std::str::from_utf8(c).ok()).collect();
    parts.join(",")
}

fn text(all: &str, is_code: bool) -> gtk::Widget {
    let all = all.trim_matches(['\n', '\r']);
    let shown = match all.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}\u{2026}", &all[..end]),
        None => all.to_string(),
    };
    let view = gtk::Label::builder().label(&shown).xalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).build();
    // A short one in the middle, a long one from the top.
    view.set_valign(gtk::Align::Center);
    view.add_css_class("clip-text");
    if is_code {
        view.add_css_class("code");
        let paint = view.clone();
        // The colours by name are known once it is on the sheet.
        view.connect_realize(move |_| paint.set_attributes(Some(&coloured(&paint, &shown))));
    }
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&view).build();
    scroller.upcast()
}

/// The marks of a text as colours: numbers, strings, comments.
fn coloured(view: &gtk::Label, code: &str) -> pango::AttrList {
    let list = pango::AttrList::new();
    for (range, kind) in spans(code) {
        let name = match kind {
            SpanKind::Number => "pane_mark",
            SpanKind::String => "pane_ok",
            SpanKind::Comment => "pane_mute",
        };
        // Pango wants the colour itself; GTK has no other way to ask for one by name.
        #[allow(deprecated)]
        let Some(c) = view.style_context().lookup_color(name) else { continue };
        let part = |v: f32| (v * 65535.0) as u16;
        let mut mark = pango::AttrColor::new_foreground(part(c.red()), part(c.green()), part(c.blue()));
        mark.set_start_index(range.start as u32);
        mark.set_end_index(range.end as u32);
        list.insert(mark);
    }
    list
}

fn colour(c: Rgba) -> gtk::Widget {
    let shade = gdk::RGBA::new(c.r as f32, c.g as f32, c.b as f32, 1.0);
    let fill = Painted::new(-1, -1, move |_, snapshot, w, h| {
        snapshot.append_color(&shade, &gtk::graphene::Rect::new(0.0, 0.0, w, h));
    });
    let words = gtk::Box::new(gtk::Orientation::Vertical, 5);
    words.set_valign(gtk::Align::End);
    words.add_css_class("clip-color");
    // Dark letters on a light colour.
    words.add_css_class(if c.r * 0.3 + c.g * 0.59 + c.b * 0.11 > 0.59 { "on-light" } else { "on-dark" });
    let (rgb, hsl) = codes(c);
    words.append(&label(&hex_text(c), "hex num"));
    words.append(&gtk::Label::builder().label(format!("{rgb}\n{hsl}")).xalign(0.0).css_classes(["codes", "num"]).build());
    let all = gtk::Overlay::builder().child(&fill).build();
    all.add_overlay(&words);
    all.upcast()
}

fn link(address: &str) -> gtk::Widget {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.add_css_class("clip-page");
    page.set_valign(gtk::Align::Center);
    page.append(&sign(ClipLook::Link, -1, 64));
    let words = gtk::Box::new(gtk::Orientation::Vertical, 4);
    words.add_css_class("words");
    words.append(&label(&host(address), "host"));
    let whole = label(address, "address dim");
    whole.set_wrap(true);
    whole.set_wrap_mode(pango::WrapMode::Char);
    whole.set_lines(3);
    whole.set_ellipsize(pango::EllipsizeMode::Middle);
    words.append(&whole);
    page.append(&words);
    page.upcast()
}

/// The picture as large as `room` lets it, never larger than it is.
fn image(clip: &Clip, room: Size) -> gtk::Widget {
    debug_assert!(clip.kind == ClipKind::Image);
    let holder = gtk::CenterBox::new();
    let (texture, target) = (Rc::new(RefCell::new(None::<gdk::Texture>)), holder.downgrade());
    // Twice the size of the card, for a sharp screen.
    picture(clip, (room.w.max(room.h) * 2.0) as u32, move |t| {
        let Some(holder) = target.upgrade() else { return };
        let Some(t) = t else {
            holder.set_center_widget(Some(&gtk::Label::builder().label("The picture is no longer there").css_classes(["clip-none", "dim"]).build()));
            return;
        };
        let (w, h) = (f64::from(t.width()), f64::from(t.height()));
        let k = (room.w / w).min(room.h / h).min(1.0);
        texture.replace(Some(t));
        let shown = texture.clone();
        let view = Painted::new((w * k).round() as i32, (h * k).round() as i32, move |_, snapshot, w, h| {
            if let Some(t) = shown.borrow().as_ref() {
                let whole = gtk::graphene::Rect::new(0.0, 0.0, w, h);
                snapshot.append_scaled_texture(t, gtk::gsk::ScalingFilter::Trilinear, &whole);
            }
        });
        view.set_valign(gtk::Align::Center);
        view.set_overflow(gtk::Overflow::Hidden);
        view.add_css_class("clip-picture");
        holder.set_center_widget(Some(&view));
    });
    holder.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fact_under_a_preview() {
        let of = |text: &str| {
            let clip = Clip { text: text.into(), ..Clip::default() };
            fact(&clip, clip.look())
        };
        assert_eq!(of("a"), "1 character");
        assert_eq!(of("é is four"), "9 characters");
        assert_eq!(of(&"long words ".repeat(1200)), "13,200 characters");
        assert_eq!(of("#E4572E"), "rgb 228 87 46");
        assert_eq!((thousands(999), thousands(1000), thousands(1234567)), ("999".into(), "1,000".into(), "1,234,567".into()));
    }
}
