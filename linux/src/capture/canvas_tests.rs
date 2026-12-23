//! The checks of `Canvas`, in a file of their own: that one is long enough.
use super::*;

fn inks() -> ToolInks {
    ToolInks::new(&std::collections::BTreeMap::new(), &[], Palette::INDIGO)
}

fn canvas() -> Canvas {
    let picture = Arc::new(RgbaImage::from_pixel(2000, 1200, image::Rgba([10, 20, 30, 255])));
    Canvas::new(Rect::new(0.0, 0.0, 1000.0, 600.0), picture, 2.0, inks())
}

fn drag(c: &mut Canvas, a: Point, b: Point) -> Outcome {
    c.mouse_down(a);
    c.mouse_dragged(b);
    c.mouse_up(b, None)
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

#[test]
fn a_drag_selects_and_a_click_takes_the_window_or_screen() {
    let mut c = canvas();
    assert_eq!(c.mouse_down(p(100.0, 100.0)), Down::BeganSelection);
    c.mouse_dragged(p(300.0, 250.0));
    assert_eq!(c.mouse_up(p(300.0, 250.0), None), Outcome::Layout);
    assert_eq!(c.selection, Some(Rect::new(100.0, 100.0, 200.0, 150.0)));
    assert_eq!(c.picked_window(), None);

    let mut c = canvas();
    let window = Rect::new(50.0, 40.0, 400.0, 300.0);
    c.mouse_down(p(60.0, 60.0));
    c.mouse_up(p(60.0, 60.0), Some(window));
    assert_eq!(c.selection, Some(window));
    assert_eq!(c.picked_window(), Some(window));
    assert_eq!(c.cursor(p(100.0, 100.0)), "crosshair", "a picked window draws a new selection, not a move");

    let mut c = canvas();
    c.mouse_down(p(800.0, 500.0));
    c.mouse_up(p(800.0, 500.0), Some(window));
    assert_eq!(c.selection, Some(c.bounds), "no window there: the whole screen");
}

#[test]
fn quick_mode_takes_the_picture_on_release() {
    let mut c = canvas();
    c.quick = true;
    assert_eq!(drag(&mut c, p(10.0, 10.0), p(200.0, 200.0)), Outcome::Go);
}

#[test]
fn the_edge_follows_the_mouse_and_glides_to_what_is_under_it() {
    let mut c = canvas();
    assert!(c.hover(None), "the whole screen");
    assert_eq!(c.tag(), ("Whole screen".into(), "1000 × 600".into()));
    assert!(!c.hover(None), "nothing new");
    let window = Rect::new(50.0, 40.0, 400.0, 300.0);
    assert!(c.hover(Some((window, "Files".into()))));
    assert_eq!((c.shown.rect(), c.shown.target()), (c.bounds, window), "on its way");
    assert_eq!(c.hint()[1], "Click to take this window");
    assert!(c.leave() && c.hover.is_none(), "the pointer is on another screen");
    c.mouse_down(p(100.0, 100.0));
    c.mouse_dragged(p(300.0, 250.0));
    assert_eq!(c.shown.rect(), Rect::new(100.0, 100.0, 200.0, 150.0), "no spring under the mouse");
    assert_eq!(c.tag(), (String::new(), "200 × 150".into()));
}

#[test]
fn a_click_beside_a_recording_keeps_its_area_and_a_drag_makes_a_new_one() {
    let mut c = canvas();
    drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
    c.mode = Mode::Screencast;
    let area = c.selection;
    assert_eq!(drag(&mut c, p(800.0, 500.0), p(800.0, 500.0)), Outcome::Layout);
    assert_eq!(c.selection, area);
    drag(&mut c, p(700.0, 100.0), p(900.0, 300.0));
    assert_eq!(c.selection, Some(Rect::new(700.0, 100.0, 200.0, 200.0)));
    c.mode = Mode::Capture;
    drag(&mut c, p(20.0, 500.0), p(20.0, 500.0));
    assert_eq!(c.selection, Some(c.bounds), "for a picture a click takes what is there");
}

#[test]
fn a_page_goes_to_its_window_and_marks_only_belong_to_a_picture() {
    let mut c = canvas();
    drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
    c.key(Key::Char('n'), false);
    c.mouse_down(p(200.0, 200.0));
    c.mouse_up(p(200.0, 200.0), None);
    assert!(c.shows_marks() && c.can_undo());
    c.mode = Mode::FullPage;
    c.place(Rect::new(50.0, 40.0, 600.0, 500.0), true);
    assert_eq!(c.tag().0, "Full page");
    assert_eq!(c.picked_window(), c.selection);
    assert_eq!(c.cursor(p(300.0, 300.0)), "crosshair", "a picked window does not move, and the number tool rests");
    assert_eq!(c.key(Key::Char('a'), false), Outcome::Ignored);
    assert_eq!(c.annotations.len(), 1, "it is there again for the next picture");
}

#[test]
fn move_resize_and_nudge_stay_on_screen() {
    let mut c = canvas();
    drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
    drag(&mut c, p(150.0, 150.0), p(1500.0, 150.0));
    assert_eq!(c.selection, Some(Rect::new(800.0, 100.0, 200.0, 100.0)));
    drag(&mut c, p(800.0, 100.0), p(998.0, 199.0));
    assert_eq!(c.selection, Some(Rect::new(998.0, 199.0, 2.0, 20.0)), "too small grows back, inside the screen");
    let mut c = canvas();
    drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
    c.key(Key::Right, true);
    c.key(Key::Up, false);
    assert_eq!(c.selection, Some(Rect::new(110.0, 99.0, 200.0, 100.0)));
}

#[test]
fn drawing_tools_marks_undo_and_keys() {
    let mut c = canvas();
    drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
    assert_eq!(c.key(Key::Char('r'), false), Outcome::Layout);
    assert_eq!(c.tool, Some(Tool::Rectangle));
    drag(&mut c, p(150.0, 150.0), p(250.0, 250.0));
    assert_eq!(c.annotations.len(), 1);
    drag(&mut c, p(150.0, 150.0), p(151.0, 151.0));
    assert_eq!(c.annotations.len(), 1, "a stray click leaves no mark");
    c.key(Key::Char('n'), false);
    assert_eq!(c.mouse_down(p(200.0, 200.0)), Down::Redraw);
    c.mouse_up(p(200.0, 200.0), None);
    c.mouse_down(p(220.0, 200.0));
    c.mouse_up(p(220.0, 200.0), None);
    assert_eq!(c.annotations.iter().map(|a| a.number).collect::<Vec<_>>(), [0, 1, 2]);
    c.key(Key::Char('3'), false);
    assert_eq!(c.inks.get(Tool::Highlight), Palette::YELLOW);
    c.key(Key::Ctrl('z'), false);
    assert_eq!(c.annotations.len(), 2);
    c.key(Key::Char('t'), false);
    assert_eq!(c.mouse_down(p(300.0, 300.0)), Down::BeginText(p(300.0, 300.0)));
    c.commit_text(p(300.0, 300.0), "  ");
    c.commit_text(p(300.0, 300.0), "Here");
    assert_eq!(c.annotations.len(), 3);
    assert_eq!(c.mouse_down(p(900.0, 550.0)), Down::Ignore, "a stray click keeps the drawings");
}

#[test]
fn marks_have_the_colour_of_their_tool_and_blur_is_pixelated() {
    let mut c = canvas();
    drag(&mut c, p(100.0, 100.0), p(500.0, 400.0));
    c.key(Key::Char('h'), false);
    drag(&mut c, p(150.0, 150.0), p(250.0, 250.0));
    assert_eq!(c.annotations[0].color, Palette::YELLOW, "the marker starts yellow");
    c.recolor(Tool::Highlight, Palette::PINK, inks().setting(Palette::PINK, Tool::Highlight));
    assert_eq!(c.annotations[0].color, Palette::PINK, "the newest mark follows its colour");
    c.key(Key::Char('o'), false);
    drag(&mut c, p(150.0, 150.0), p(600.0, 250.0));
    let patch = c.annotations[1].image.as_ref().expect("patch");
    assert_eq!(c.annotations[1].rect(), Some(Rect::new(150.0, 150.0, 350.0, 100.0)), "cut to the selection");
    assert_eq!((patch.width(), patch.height()), (700, 200));
}

#[test]
fn keys_take_leave_and_change_the_kind() {
    let mut c = canvas();
    assert_eq!(c.key(Key::Escape, false), Outcome::Back);
    assert_eq!(c.key(Key::Ctrl('c'), false), Outcome::Ignored, "nothing to copy yet");
    drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
    assert_eq!(c.key(Key::Return, false), Outcome::Go);
    assert_eq!(c.key(Key::Ctrl('c'), false), Outcome::Go);
    assert_eq!((c.key(Key::Tab, false), c.key(Key::Tab, true)), (Outcome::Kind(1), Outcome::Kind(-1)));
    c.counting = true;
    assert_eq!((c.key(Key::Tab, false), c.key(Key::Left, false)), (Outcome::Ignored, Outcome::Ignored));
    assert_eq!((c.key(Key::Return, false), c.key(Key::Escape, false)), (Outcome::Go, Outcome::Back));
    assert_eq!(c.mouse_down(p(150.0, 150.0)), Down::Ignore);
    assert_eq!(c.cursor(p(150.0, 150.0)), "default");
}

#[test]
fn export_crops_at_full_pixels() {
    let mut c = canvas();
    drag(&mut c, p(100.0, 100.0), p(300.0, 200.0));
    let img = c.export().expect("picture");
    assert_eq!((img.width(), img.height()), (400, 200));
}

#[test]
fn texts_match_the_mac() {
    assert_eq!(size_text(&Rect::new(0.0, 0.0, 524.4, 274.6)), "524 × 275");
    let mut c = canvas();
    assert_eq!(c.hint()[0], "Drag to select an area");
    c.quick = true;
    assert_eq!(c.hint()[..2], ["Drag to capture an area", "Click to capture the whole screen"]);
}

// MARK: what was read

use crate::core::private_details::PrivateKind;
use crate::core::read_code::ReadCode;
use crate::core::read_text::{TextLine, TextWord};

fn line(text: &str, x: f64, y: f64) -> TextLine {
    let words = text.split(' ').scan(x, |at, w| {
        let word = TextWord::new(w, Rect::new(*at, y, 8.0 * w.len() as f64, 14.0));
        *at += 8.0 * (w.len() as f64 + 1.0);
        Some(word)
    });
    TextLine { words: words.collect() }
}

/// An address and a line above it, and a code far to the right.
fn read() -> Canvas {
    let mut c = canvas();
    let mail = PrivateDetail { kind: PrivateKind::Email, text: "a@b.test".into(), frame: Rect::new(100.0, 120.0, 64.0, 14.0) };
    c.reading = Some(Rc::new(Reading {
        lines: vec![line("Send it to", 100.0, 100.0), line("a@b.test", 100.0, 120.0)],
        codes: vec![ReadCode { text: "https://capio.test".into(), frame: Rect::new(700.0, 300.0, 90.0, 90.0) }],
        details: vec![mail],
        failed: false,
    }));
    c
}

#[test]
fn covers_are_in_what_is_saved_and_undo_takes_them_away() {
    let mut c = read();
    drag(&mut c, p(80.0, 80.0), p(400.0, 300.0));
    let plain = c.export().expect("picture");
    let at = |i: &RgbaImage| i.get_pixel(2 * (130 - 80), 2 * (127 - 80)).0;
    c.hide.look(hide_model::inside(&c.selection.expect("area"), &c.reading.clone().expect("read").details));
    assert_eq!(c.export().expect("picture"), plain, "an offer covers nothing");
    assert!(c.hide_key(Key::Char('x')) && c.can_undo());
    assert_ne!(at(&c.export().expect("picture")), at(&plain));
    assert_eq!(c.cursor(p(120.0, 127.0)), "pointer");
    assert_eq!(c.mouse_down(p(120.0, 127.0)), Down::Redraw, "a click opens the cover, it does not move the area");
    assert_eq!(c.export().expect("picture"), plain);
    c.mouse_down(p(120.0, 127.0));
    assert!(c.hide_key(Key::Char('x')) && c.hide.shows_menu());
    assert_eq!((c.key(Key::Escape, false), c.hide.shows_menu()), (Outcome::Layout, false), "Esc closes the list first");
    assert_eq!(c.key(Key::Ctrl('z'), false), Outcome::Layout);
    assert!(!c.can_undo() && c.export().expect("picture") == plain);
    assert_eq!(c.key(Key::Escape, false), Outcome::Back);
}

#[test]
fn hide_at_once_covers_what_was_taken_before_anybody_saw_it() {
    let mut c = read();
    c.hide.is_auto = true;
    c.quick = true;
    let plain = canvas().export();
    assert!(plain.is_none(), "nothing is selected");
    assert_eq!(drag(&mut c, p(80.0, 80.0), p(400.0, 300.0)), Outcome::Go);
    let out = c.export().expect("picture");
    assert_ne!(out.get_pixel(100, 94).0, [10, 20, 30, 255]);
}

#[test]
fn text_goes_to_blocks_and_codes_and_says_what_a_click_does() {
    let mut c = read();
    c.mode = Mode::Text;
    assert_eq!(c.hover_block(p(120.0, 110.0)), None, "the words did not come yet");
    c.words_came();
    assert_eq!((c.hover_block(p(120.0, 110.0)), c.hover_block(p(121.0, 110.0))), (Some(true), Some(false)));
    assert_eq!((c.tag().0.as_str(), c.hint()[1].as_str()), ("Text", "Click to copy this text"));
    assert_eq!(c.hover_block(p(690.0, 310.0)), Some(true), "close by is enough");
    assert_eq!((c.tag().0.as_str(), c.hint()[1].as_str()), ("QR code", "Click to copy what is in this code"));
    assert_eq!(c.hover_block(p(500.0, 550.0)), None);
    c.mouse_down(p(120.0, 110.0));
    c.mouse_up(p(120.0, 110.0), None);
    let (lines, codes) = c.grabbed().expect("something is selected");
    assert_eq!((lines.len(), codes.len()), (2, 0));
    assert!(!c.hide_key(Key::Char('x')), "covers are for a screenshot");
}

#[test]
fn the_same_area_comes_in_by_itself_and_a_later_picture_is_read_again() {
    let mut c = read();
    let area = Rect::new(80.0, 80.0, 320.0, 220.0);
    c.snap(area);
    assert_eq!((c.selection, c.tag().0.as_str(), c.is_at_rest()), (Some(area), "Same area", false));
    assert_eq!(c.mouse_down(p(120.0, 127.0)), Down::Ignore);
    (0..200).for_each(|_| {
        c.step(1.0 / 60.0);
    });
    assert!(c.is_at_rest() && c.shown.rect() == area);
    c.refreeze(Arc::new(RgbaImage::from_pixel(1000, 600, image::Rgba([200, 0, 0, 255]))), 1.0);
    assert!(c.reading.is_none());
    assert_eq!(c.export().expect("picture").dimensions(), (320, 220));
}
